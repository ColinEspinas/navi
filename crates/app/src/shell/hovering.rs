//! The link under the pointer in a page: its address told in a pill at the
//! page's corner (see [`crate::link_status`]), and the page it leads to
//! peeked at when the pointer rests on it with Shift held, as Arc previews
//! a link.
//!
//! The engine tells which link the pointer is over, not which keys are
//! held: while it is over one, the shell asks the system about Shift a few
//! times a second. Pressed on a link and held there for [`HOLD`], Shift
//! opens it in a peek over the tab of its page, once: Shift is let go
//! before the next link is peeked at. Shift already held as the pointer, or
//! the keyboard's focus, comes to a link does nothing.

use super::Shell;
use crate::link_status::{self, LinkStatus};
use browser_core::TabId;
use gpui::{Context, Window};
use std::time::{Duration, Instant};

/// How long Shift is held on a link before the link is peeked at: long
/// enough not to open one as Shift is pressed for a capital on the way.
const HOLD: Duration = Duration::from_millis(400);
/// How often the system is asked whether Shift is held, while the pointer
/// is over a link.
const POLL: Duration = Duration::from_millis(50);

/// What the shell keeps of the link under the pointer.
#[derive(Default)]
pub(super) struct Hovering {
    /// The page the pointer is in and the link it is over, while it is.
    link: Option<(TabId, String)>,
    /// The last link told, for its pill to fade with its words.
    last: Option<(TabId, String)>,
    /// Since when Shift has been held on the link, while it is.
    held_since: Option<Instant>,
    /// Shift is to be let go before a link is peeked at: it opened a
    /// peek, or was held as the link was reached.
    spent: bool,
    /// The shell asks about Shift, until the pointer is over no link.
    watching: bool,
}

impl Shell {
    /// The page of `tab` says the pointer is over the link to `url`, or
    /// over none with `None`.
    pub(super) fn link_hovered(
        &mut self,
        tab: TabId,
        url: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let url = url.filter(|url| !url.is_empty());
        let hovering = &mut self.hovering;
        match url {
            Some(url) => {
                if hovering.link.as_ref().map(|(_, at)| at) != Some(&url) {
                    hovering.held_since = None;
                    // Shift held as the link is reached was pressed for
                    // something else: going back through the links with
                    // Shift and Tab, or a capital on the way. It is pressed
                    // on the link to peek.
                    hovering.spent = crate::system::shift_held();
                }
                hovering.link = Some((tab, url.clone()));
                hovering.last = Some((tab, url));
                if !hovering.watching {
                    hovering.watching = true;
                    cx.spawn_in(window, async move |shell, cx| {
                        loop {
                            cx.background_executor().timer(POLL).await;
                            let on = shell
                                .update_in(cx, |shell, window, cx| shell.watch_shift(window, cx));
                            if !matches!(on, Ok(true)) {
                                break;
                            }
                        }
                    })
                    .detach();
                }
            }
            None => {
                // Off the link, the pill fades: the page said so, or the
                // page is gone.
                if hovering.link.as_ref().is_some_and(|(on, _)| *on == tab) {
                    hovering.link = None;
                    hovering.held_since = None;
                }
            }
        }
        cx.notify();
    }

    /// Looks whether Shift is held on the link under the pointer, and
    /// peeks at the link once it was held long enough. Says whether to go
    /// on looking: the pointer is still over a link.
    fn watch_shift(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((tab, url)) = self.hovering.link.clone() else {
            self.hovering.watching = false;
            return false;
        };
        let held = crate::system::shift_held();
        if !held {
            self.hovering.held_since = None;
            self.hovering.spent = false;
            return true;
        }
        let since = *self.hovering.held_since.get_or_insert_with(Instant::now);
        if self.hovering.spent || since.elapsed() < HOLD || !self.may_peek_from(tab, &url) {
            return true;
        }
        self.hovering.spent = true;
        // The pane the link is in is the one a peek goes over.
        self.focus_side(tab);
        self.peek(tab, &url);
        self.hovering.link = None;
        self.hovering.watching = false;
        self.settle(window, cx);
        false
    }

    /// Whether the link to `url` under the pointer in the page of `tab` may
    /// be peeked at: a page of the web, in a tab in view, not a peek.
    fn may_peek_from(&self, tab: TabId, url: &str) -> bool {
        link_status::peekable(url)
            && self.session.peeked_from(tab).is_none()
            && self.session.shown_tabs().contains(&tab)
            && self.bar.is_none()
            && self.menu.is_none()
    }

    /// What the pill over the page of `tab` tells, if it tells anything:
    /// the link under the pointer, or the last one while it fades.
    pub(super) fn link_status(&self, tab: TabId) -> Option<LinkStatus> {
        let (on, url) = self.hovering.last.as_ref()?;
        (*on == tab).then(|| LinkStatus {
            address: link_status::told(url),
            showing: self
                .hovering
                .link
                .as_ref()
                .is_some_and(|(on, _)| *on == tab),
        })
    }
}
