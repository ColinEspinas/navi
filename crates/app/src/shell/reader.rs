//! Reader view in a window: which tabs' pages have an article, told by the
//! button at the end of the address field, and which show theirs alone.
//!
//! Each page of the web is weighed once it has loaded (see
//! [`crate::reader`]). Reader view is drawn by the page, over its own
//! document: the tab keeps its address and its history, and a page that
//! goes elsewhere or loads again has left it. What the user sets in it is
//! kept in the settings, for the next article.

use super::{Shell, pages};
use crate::{page_calls, reader};
use browser_core::TabId;
use engine::PageEvent;
use gpui::Context;
use std::collections::HashSet;

/// What a window knows of reader view in its tabs.
#[derive(Default)]
pub(super) struct Reading {
    /// The tabs whose page has an article.
    readable: HashSet<TabId>,
    /// The tabs whose page shows its article alone.
    on: HashSet<TabId>,
}

/// What goes of reader view with a page to another window: whether it
/// has an article, and shows it alone. The page draws it, and goes on
/// showing it.
#[derive(Clone, Copy, Default)]
pub(super) struct ReadingCarried {
    readable: bool,
    on: bool,
}

impl Reading {
    /// Lets go of what is known of the page of `tab`, which goes to another
    /// window.
    pub(super) fn let_go(&mut self, tab: TabId) -> ReadingCarried {
        ReadingCarried {
            readable: self.readable.remove(&tab),
            on: self.on.remove(&tab),
        }
    }

    /// Takes up what another window knew of the page of `tab`.
    pub(super) fn take_up(&mut self, tab: TabId, carried: ReadingCarried) {
        if carried.readable {
            self.readable.insert(tab);
        }
        if carried.on {
            self.on.insert(tab);
        }
    }
}

impl Shell {
    /// A page tells what happened in it: one that loaded is weighed, one
    /// that has another document is out of reader view.
    pub(super) fn reader_page_event(
        &mut self,
        tab: TabId,
        event: &PageEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            PageEvent::NewDocument => {
                self.reading.readable.remove(&tab);
                self.reading.on.remove(&tab);
            }
            PageEvent::Load { loading: false, .. } => self.weigh_article(tab, cx),
            _ => {}
        }
    }

    /// Whether the page of `tab` offers reader view, and whether it is in
    /// it: `None` when it has no article. A page of the browser's own
    /// has none, whatever the page the tab showed before it had: going to
    /// one tells the engine nothing, so the mark of that page stays.
    pub(super) fn reader_offered(&self, tab: TabId) -> Option<bool> {
        let web = self
            .session
            .tab(tab)
            .is_some_and(|tab| tab.built_in().is_none());
        if !web {
            None
        } else if self.reading.on.contains(&tab) {
            Some(true)
        } else {
            self.reading.readable.contains(&tab).then_some(false)
        }
    }

    /// Has the page of `tab` tell its blocks of text, and weighs them.
    fn weigh_article(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let told = page_calls::evaluate(&self.engine, pages::page_of(tab), reader::BLOCKS);
        cx.spawn(async move |shell, cx| {
            let Ok(told) = told.await else { return };
            let readable = reader::readable(told).has_article();
            let _ = shell.update(cx, |shell, cx| {
                let changed = if readable {
                    shell.reading.readable.insert(tab)
                } else {
                    shell.reading.readable.remove(&tab)
                };
                if changed {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Whether the page in view shows its article alone.
    pub(super) fn reading_in_view(&self) -> bool {
        self.session
            .in_view()
            .is_some_and(|tab| self.reading.on.contains(&tab.id()))
    }

    /// Shows the article of the page in view alone, or leaves reader view.
    pub(super) fn toggle_reader(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self
            .session
            .in_view()
            .filter(|tab| tab.has_working_page())
            .map(|tab| tab.id())
        else {
            return;
        };
        let page = pages::page_of(tab);
        if self.reading.on.remove(&tab) {
            drop(page_calls::evaluate(&self.engine, page, reader::CLOSE));
            cx.notify();
            return;
        }
        let look = self.browser.read(cx).settings().reader;
        let opened = page_calls::evaluate(&self.engine, page, &reader::open(&look));
        cx.spawn(async move |shell, cx| {
            let opened = opened.await;
            let _ = shell.update(cx, |shell, cx| match opened {
                Ok(value) if reader::opened(&value) => {
                    shell.reading.on.insert(tab);
                    shell.reading.readable.insert(tab);
                    shell.follow_reader(tab, cx);
                    cx.notify();
                }
                Ok(_) => shell.tell(tab, "No article on this page", cx),
                Err(error) => log::debug!("reader view did not open: {error}"),
            });
        })
        .detach();
    }

    /// Waits for what the user does next in reader view in `tab`.
    fn follow_reader(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let done = page_calls::evaluate(&self.engine, pages::page_of(tab), reader::NEXT);
        cx.spawn(async move |shell, cx| {
            let done = done.await;
            let _ = shell.update(cx, |shell, cx| {
                if !shell.reading.on.contains(&tab) {
                    return;
                }
                match done.ok().as_ref().and_then(reader::done) {
                    Some(reader::Done::Look(look)) => {
                        let mut settings = shell.browser.read(cx).settings().clone();
                        settings.reader = look;
                        shell.change_settings(settings, cx);
                        shell.follow_reader(tab, cx);
                    }
                    Some(reader::Done::Closed) | None => {
                        shell.reading.on.remove(&tab);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
