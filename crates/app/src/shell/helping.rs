//! The helpers in a window: the tabs whose long titles are tidied,
//! the downloads offered a better name, the peeks summed up. Each does
//! nothing, and sends nothing, while its switch in the settings is off;
//! none looks at a private tab. See [`crate::helpers`].

use super::{Shell, pages};
use crate::{
    helpers::{
        DownloadNames, HelperAsk, Source, model,
        prompts::{self, PAGE_TEXT_AT_MOST},
        says_nothing,
        tab_titles::{Change, Seen, TabTitles},
    },
    page_calls,
    peek_card::PeekSummary,
    reader,
};
use browser_core::{
    TabId, address,
    downloads::{DownloadId, DownloadState},
    settings::ClaudeHelpers,
};
use engine::PageEvent;
use gpui::Context;
use std::{collections::HashMap, time::Instant};

/// What the helpers of a window wait on and offer.
#[derive(Default)]
pub(super) struct Helping {
    titles: TabTitles,
    /// A look at the titles waiting to be asked about is planned.
    checking: bool,
    /// The pages the downloads under way came from, by download.
    sources: HashMap<DownloadId, Source>,
    /// The summaries of the peeks, by peek.
    summaries: HashMap<TabId, PeekSummary>,
}

impl Shell {
    fn helpers_on(&self, cx: &Context<Self>) -> ClaudeHelpers {
        self.browser.read(cx).settings().claude_helpers
    }

    /// A page tells what happened in it: a peek that shows another
    /// document has no summary any more.
    pub(super) fn helping_page_event(&mut self, tab: TabId, event: &PageEvent) {
        if matches!(event, PageEvent::NewDocument) {
            self.helping.summaries.remove(&tab);
        }
    }

    /// The title or the address of `tab` changed: its tidied name follows
    /// it, when the user turned tidying on.
    pub(super) fn tidy_tab_title(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if !self.helpers_on(cx).tidy_tab_titles {
            return;
        }
        let Some(found) = self.session.tab(tab) else {
            self.helping.titles.forget(tab);
            return;
        };
        // A peek and a favorite are not named so, nor is a private tab.
        let left_out =
            found.is_private() || found.is_favorite() || self.session.peeked_from(tab).is_some();
        let seen = Seen {
            tab,
            url: found.url(),
            title: found.title(),
            name: found.name(),
            tidied: found.is_tidied(),
            private: left_out,
        };
        match self.helping.titles.seen(seen, Instant::now()) {
            Some(Change::Name(name)) => self.session.tidy_tab_name(tab, Some(&name)),
            Some(Change::Reset) => self.session.tidy_tab_name(tab, None),
            None => {}
        }
        self.check_titles(cx);
    }

    /// Plans a look at the titles waiting, for when they may be asked
    /// about.
    fn check_titles(&mut self, cx: &mut Context<Self>) {
        if self.helping.checking {
            return;
        }
        let Some(wait) = self.helping.titles.next_check(Instant::now()) else {
            return;
        };
        self.helping.checking = true;
        cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(wait).await;
            let _ = shell.update(cx, |shell, cx| {
                shell.helping.checking = false;
                shell.ask_titles(cx);
            });
        })
        .detach();
    }

    /// Asks the model for short names of the titles due, all in one question.
    fn ask_titles(&mut self, cx: &mut Context<Self>) {
        // Turned off meanwhile: nothing goes.
        if !self.helpers_on(cx).tidy_tab_titles {
            return;
        }
        let now = Instant::now();
        let Some(batch) = self.helping.titles.due(now) else {
            return self.check_titles(cx);
        };
        let Some(model) = model::for_browser(self.browser.read(cx)) else {
            self.helping
                .titles
                .answered(Err("neither an agent nor an API key".into()), now);
            return;
        };
        let asked = model.ask(prompts::tab_titles(&batch));
        cx.spawn(async move |shell, cx| {
            let answer = asked.await;
            let _ = shell.update(cx, |shell, cx| {
                let tabs = shell.helping.titles.answered(answer, Instant::now());
                for tab in tabs {
                    shell.tidy_tab_title(tab, cx);
                }
                shell.schedule_save(cx);
                shell.check_titles(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// A download of `tab`'s page began: where it came from is kept, to
    /// name it once it arrived, when the user turned that on. Never a
    /// private tab's.
    pub(super) fn note_download_source(
        &mut self,
        download: DownloadId,
        tab: TabId,
        cx: &mut Context<Self>,
    ) {
        if !self.helpers_on(cx).name_downloads {
            return;
        }
        let Some(found) = self.session.tab(tab).filter(|tab| !tab.is_private()) else {
            return;
        };
        // A tab opened for the file alone has no page of its own: the one
        // that opened it says where it came from.
        let page = Some(found)
            .filter(|tab| tab.built_in().is_none() && tab.title() != address::display(tab.url()))
            .or_else(|| {
                let opener = found.opener()?;
                self.session.tab(opener).filter(|tab| !tab.is_private())
            });
        if let Some(page) = page.filter(|page| page.built_in().is_none()) {
            self.helping.sources.insert(
                download,
                Source {
                    title: page.title().to_string(),
                    site: address::site_of(page.url()).to_string(),
                },
            );
        }
    }

    /// A download ended: one saved under a name that says nothing is
    /// offered a better one, made of the page it came from.
    pub(super) fn offer_download_name(&mut self, download: DownloadId, cx: &mut Context<Self>) {
        let Some(source) = self.helping.sources.remove(&download) else {
            return;
        };
        if !self.helpers_on(cx).name_downloads {
            return;
        }
        let Some(name) = self
            .browser
            .read(cx)
            .downloads()
            .iter()
            .find(|one| one.id() == download && one.state() == DownloadState::Saved)
            .map(|one| one.name())
            .filter(|name| says_nothing(name))
        else {
            return;
        };
        let Some(model) = model::for_browser(self.browser.read(cx)) else {
            return;
        };
        let asked = model.ask(prompts::download_name(&name, &source.title, &source.site));
        cx.spawn(async move |shell, cx| {
            let offered = match asked.await {
                Ok(answer) => prompts::read_download_name(&answer, &name),
                Err(why) => {
                    log::warn!("helpers: no name was offered for a download: {why}");
                    None
                }
            };
            if let Some(offered) = offered {
                let _ = shell.update(cx, |_, cx| DownloadNames::offer(download, offered, cx));
            }
        })
        .detach();
    }

    /// Does what the user chose of what a helper offered.
    pub(super) fn on_helper(&mut self, asked: HelperAsk, cx: &mut Context<Self>) {
        match asked {
            HelperAsk::RenameDownload(download) => {
                let Some(name) = DownloadNames::take(download, cx) else {
                    return;
                };
                let renamed = self.browser.update(cx, |browser, cx| {
                    browser.rename_download(download, &name, cx)
                });
                let said = match renamed {
                    Ok(name) => format!("Renamed to {name}"),
                    Err(why) => why,
                };
                if let Some(tab) = self.session.in_view_id() {
                    self.tell(tab, said, cx);
                }
            }
            HelperAsk::KeepDownloadName(download) => {
                DownloadNames::take(download, cx);
            }
        }
        cx.notify();
    }

    /// The summary of the peek `peek`, as its card shows it.
    pub(super) fn peek_summary(&self, peek: TabId) -> Option<PeekSummary> {
        self.helping.summaries.get(&peek).cloned()
    }

    /// Has the model sum up the page of the peek in view in three points, at
    /// the top of its card: when the user turned that on, and never for a
    /// private page.
    pub(super) fn summarize_peek(&mut self, cx: &mut Context<Self>) {
        let Some(peek) = self.peek_in_view() else {
            return;
        };
        let over = self.session.active_id();
        let tell = |shell: &mut Self, text: &'static str, cx: &mut Context<Self>| {
            if let Some(tab) = over {
                shell.tell(tab, text, cx);
            }
        };
        if !self.helpers_on(cx).summarize_links {
            return tell(self, "Turn on Summarize links in Settings first", cx);
        }
        let Some(found) = self.session.tab(peek) else {
            return;
        };
        if found.is_private() {
            return tell(self, "Private pages aren't summarized", cx);
        }
        if self.helping.summaries.get(&peek) == Some(&PeekSummary::Asking) {
            return;
        }
        // What is kept is for the peeks still open.
        let peeks: Vec<TabId> = self.session.peeks().map(|tab| tab.id()).collect();
        self.helping.summaries.retain(|tab, _| peeks.contains(tab));
        let site = address::site_of(found.url()).to_string();
        let Some(model) = model::for_browser(self.browser.read(cx)) else {
            self.helping.summaries.insert(
                peek,
                PeekSummary::Failed(
                    "Install a coding agent or add an API key in Settings, under Agents.".into(),
                ),
            );
            cx.notify();
            return;
        };
        self.helping.summaries.insert(peek, PeekSummary::Asking);
        cx.notify();
        let read = page_calls::evaluate(
            &self.engine,
            pages::page_of(peek),
            &reader::article_text(PAGE_TEXT_AT_MOST),
        );
        cx.spawn(async move |shell, cx| {
            let summary = match read.await.ok().as_ref().and_then(reader::article) {
                None => PeekSummary::Failed("This page has no text to summarize.".into()),
                Some((title, text)) => {
                    match model.ask(prompts::summary(&title, &site, &text)).await {
                        Ok(answer) => match prompts::read_summary(&answer) {
                            Some(points) => {
                                PeekSummary::Points(points.into_iter().map(Into::into).collect())
                            }
                            None => PeekSummary::Failed("The answer couldn't be read.".into()),
                        },
                        Err(why) => PeekSummary::Failed(why.into()),
                    }
                }
            };
            let _ = shell.update(cx, |shell, cx| {
                // Not for a peek that went, or showed another page.
                if shell.helping.summaries.get(&peek) == Some(&PeekSummary::Asking) {
                    shell.helping.summaries.insert(peek, summary);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}
