//! Clearing browsing data, forgetting a site, and clearing as the browser
//! quits: what the browser keeps itself is cleared here, at once, and the
//! engine is asked for what sites stored.
//!
//! What is to be cleared as the browser quits is cleared at the next start
//! when the quit was cut short: a file in the profile says, from the start
//! of a run with the setting on, that it is to be done at its end, and goes
//! once it is.

use super::{Browser, BrowserEvent};
use crate::system;
use browser_core::{
    History, StorageId, address,
    archive::Archive,
    clearing::{self, Choice, Plan, Scope, Span},
    permissions,
};
use engine::{Clearing, ClearingId};
use gpui::{App, Context, Entity};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// The file that says the browser is to clear what the settings say as it
/// quits, and has not yet.
const CLEAR_AT_QUIT: &str = "clear-at-quit";

/// The number of the last clearing asked of the engine.
static LAST_CLEARING: AtomicU64 = AtomicU64::new(0);

fn next_clearing() -> ClearingId {
    ClearingId(LAST_CLEARING.fetch_add(1, Ordering::Relaxed) + 1)
}

/// What the engine is asked to clear for `plan`.
fn engine_clearing(plan: Plan, now: u64) -> Clearing {
    Clearing {
        profile: plan.storages.profile,
        separate: plan.storages.separate,
        made_within: plan
            .since
            .map(|since| Duration::from_secs(now.saturating_sub(since))),
        cookies: plan.cookies,
        cache: plan.cache,
        // Gone with the private pages anyway.
        private: false,
        before_pages: false,
        origins: plan.origins,
        sites: None,
    }
}

impl Browser {
    /// Clears what `choice` names over `span`: what the browser keeps at
    /// once, what sites stored in the storages of `scope`, among those of
    /// `separate` and of the saved session, by the engine. Gives the
    /// clearing the engine works on, told as [`BrowserEvent::Cleared`]
    /// once it is done; `None` when all is done already.
    pub fn clear_browsing_data(
        &mut self,
        choice: Choice,
        span: Span,
        scope: Scope,
        separate: &[StorageId],
        cx: &mut Context<Self>,
    ) -> Option<ClearingId> {
        self.clear(choice, span, scope, separate, false, cx)
    }

    /// Clears as [`Self::clear_browsing_data`] does; with `before_pages`,
    /// the pages wait to load until the engine is done.
    fn clear(
        &mut self,
        choice: Choice,
        span: Span,
        scope: Scope,
        separate: &[StorageId],
        before_pages: bool,
        cx: &mut Context<Self>,
    ) -> Option<ClearingId> {
        let now = system::now();
        let since = span.since(now);
        let separate = self.separate_storages(separate);
        // The sites visited are read before the history goes.
        let plan = Plan::new(choice, span, scope, &separate, &self.history, now);
        if choice.history {
            self.forget_icons_since(since);
            self.history.forget_since(since);
            self.history_changed();
            self.archive.forget_since(since);
            self.archive_changed();
        }
        if choice.downloads {
            self.downloads.forget_since(since);
            self.profile.save_downloads(&self.downloads);
        }
        if choice.permissions {
            let sites = self.permissions.forget_since(since);
            self.profile.save_permissions(&self.permissions);
            self.engine
                .forget_permissions(sites.iter().flat_map(|site| permissions::origins_of(site)));
        }
        self.save();
        cx.notify();
        let plan = plan?;
        let id = next_clearing();
        self.engine.clear(
            id,
            Clearing {
                before_pages,
                ..engine_clearing(plan, now)
            },
        );
        Some(id)
    }

    /// Forgets `site`: its pages in the history and the archive, what was
    /// decided about its permissions and else chosen for it (see
    /// [`Self::reset_sites`]), and its cookies and site data in every storage,
    /// among those of `separate` and of the saved session.
    /// Gives the clearing the engine works on, told as
    /// [`BrowserEvent::Cleared`] once it is done.
    pub fn forget_site(
        &mut self,
        site: &str,
        separate: &[StorageId],
        cx: &mut Context<Self>,
    ) -> Option<ClearingId> {
        if site.is_empty() {
            return None;
        }
        self.icons.forget_sites([site]);
        self.history.forget_site(site);
        self.history_changed();
        self.archive.forget_site(site);
        self.archive_changed();
        self.save();
        self.reset_sites(Some(site), cx);
        self.clear_site_data(site, separate)
    }

    /// Clears what `site` stored, in every storage, among those of
    /// `separate` and of the saved session, and in the private pages' one:
    /// its cookies and its site data. The user is signed out there. Gives
    /// the clearing the engine works on, told as [`BrowserEvent::Cleared`]
    /// once it is done.
    pub fn clear_site_data(&self, site: &str, separate: &[StorageId]) -> Option<ClearingId> {
        if site.is_empty() {
            return None;
        }
        let id = next_clearing();
        self.engine.clear(
            id,
            Clearing {
                profile: true,
                separate: self
                    .separate_storages(separate)
                    .iter()
                    .map(|id| id.as_u64())
                    .collect(),
                made_within: None,
                cookies: true,
                cache: false,
                private: true,
                before_pages: false,
                origins: clearing::site_origins(site),
                sites: Some(vec![site.to_string()]),
            },
        );
        Some(id)
    }

    /// Deletes from the profile the icons of the sites of the pages and the
    /// archived tabs the history is about to forget, those since `since`:
    /// every icon when it is `None`. A site with older pages kept loses its
    /// icon too: when it was used would tell when it was last visited.
    fn forget_icons_since(&self, since: Option<u64>) {
        match since {
            None => self.icons.forget_all(),
            Some(_) => {
                self.icons
                    .forget_sites(sites_seen_since(&self.history, &self.archive, since))
            }
        }
    }

    /// The storages of the separate spaces: `known`, those of the windows
    /// that asked, and those of the saved session.
    fn separate_storages(&self, known: &[StorageId]) -> Vec<StorageId> {
        let mut storages: Vec<StorageId> = known.to_vec();
        storages.extend(
            self.profile
                .kept_storages()
                .unwrap_or_default()
                .into_iter()
                .map(StorageId::from_u64),
        );
        storages.sort_unstable();
        storages.dedup();
        storages
    }

    /// Clears the history now, as the settings have it cleared as the
    /// browser quits, and gives what the engine is to clear as it stops:
    /// `None` when it is to clear nothing.
    pub fn clear_at_quit(&mut self) -> Option<Clearing> {
        let chosen = self.settings.clear_on_quit;
        if !chosen.any() {
            return None;
        }
        let now = system::now();
        let choice = Choice {
            history: chosen.history,
            cookies: chosen.cookies,
            cache: false,
            downloads: false,
            permissions: false,
        };
        let separate = self.separate_storages(&[]);
        let plan = Plan::new(
            choice,
            Span::AllTime,
            Scope::AllSpaces,
            &separate,
            &self.history,
            now,
        );
        if chosen.history {
            self.forget_icons_since(None);
            self.history.forget_since(None);
            self.history_changed();
            self.archive.forget_since(None);
            self.archive_changed();
            self.save();
            // Before the browser is gone.
            self.icons.wait(super::ICONS_WRITTEN_WITHIN);
        }
        match plan {
            Some(plan) => Some(engine_clearing(plan, now)),
            None => {
                self.cleared_at_quit();
                None
            }
        }
    }

    /// What was to be cleared as the browser quit is: nothing is left to
    /// clear at the next start.
    pub fn cleared_at_quit(&self) {
        let path = self.clear_at_quit_file();
        if path.exists()
            && let Err(error) = std::fs::remove_file(&path)
        {
            log::warn!("{} could not be deleted: {error}", path.display());
        }
    }

    /// As the browser starts: clears what the last run was to clear as it
    /// quit, if it ended before it could, and says that this one is to,
    /// if the settings ask.
    pub(super) fn clear_what_the_last_quit_left(&mut self, cx: &mut Context<Self>) {
        let chosen = self.settings.clear_on_quit;
        if chosen.any() && self.clear_at_quit_file().exists() {
            log::info!("the last run ended before it cleared what it was to: cleared now");
            let choice = Choice {
                history: chosen.history,
                cookies: chosen.cookies,
                cache: false,
                downloads: false,
                permissions: false,
            };
            // Before the pages of the session load: what they would store or
            // read as they do would race with it.
            self.clear(choice, Span::AllTime, Scope::AllSpaces, &[], true, cx);
        }
        self.follow_clear_on_quit();
    }

    /// Says, or stops saying, in the profile, that this run is to clear
    /// what the settings say as it quits.
    pub(super) fn follow_clear_on_quit(&self) {
        let path = self.clear_at_quit_file();
        if self.settings.clear_on_quit.any() {
            if !path.exists()
                && let Err(error) = std::fs::write(&path, b"")
            {
                log::warn!("{} could not be written: {error}", path.display());
            }
        } else {
            self.cleared_at_quit();
        }
    }

    fn clear_at_quit_file(&self) -> PathBuf {
        self.profile.directory().join(CLEAR_AT_QUIT)
    }
}

/// The sites of the pages of `history` last visited since `since`, and of
/// the tabs of `archive` closed since then: those clearing the history
/// over that span forgets.
fn sites_seen_since<'a>(
    history: &'a History,
    archive: &'a Archive,
    since: Option<u64>,
) -> HashSet<&'a str> {
    let pages = history
        .entries()
        .filter(|entry| clearing::is_within(entry.last_visit, since))
        .map(|entry| entry.url.as_str());
    let tabs = archive
        .tabs()
        .iter()
        .filter(|tab| clearing::is_within(tab.at, since))
        .map(|tab| tab.url.as_str());
    pages
        .chain(tabs)
        .map(address::site_of)
        .filter(|site| !site.is_empty())
        .collect()
}

/// The engine is done with the clearing `id`: the windows are told.
pub fn cleared(browser: &Entity<Browser>, id: ClearingId, cx: &mut App) {
    browser.update(cx, |_, cx| cx.emit(BrowserEvent::Cleared(id)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{TabId, archive::Why, session::LeftTab};

    const NOW: u64 = 1_800_000_000;
    const HOUR: u64 = 3_600;

    #[test]
    fn clearing_the_last_hour_forgets_the_icons_of_the_sites_seen_in_it() {
        let mut history = History::new();
        history.record_visit("https://old.example/", NOW - 3 * HOUR);
        history.record_visit("https://www.recent.example/a", NOW - 10);
        // Visited before, and again in the hour: its icon goes too.
        history.record_visit("https://both.example/", NOW - 5 * HOUR);
        history.record_visit("https://both.example/b", NOW - 60);
        let mut archive = Archive::new();
        let left = |url: &str| LeftTab {
            id: TabId::from_u64(1),
            url: url.into(),
            title: String::new(),
            name: None,
            space: "Home".into(),
        };
        archive.keep(left("https://closed.example/"), Why::Closed, NOW - 30);
        archive.keep(
            left("https://closed-long-ago.example/"),
            Why::Closed,
            NOW - 2 * HOUR,
        );

        let mut sites: Vec<&str> = sites_seen_since(&history, &archive, Some(NOW - HOUR))
            .into_iter()
            .collect();
        sites.sort_unstable();
        assert_eq!(sites, ["both.example", "closed.example", "recent.example"]);
    }
}
