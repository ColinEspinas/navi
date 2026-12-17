//! Which pages the engine should hold for a session.
//!
//! A page is the engine's live copy of a site, and costs memory. A tab has one
//! only while it is awake, and never while it is on a built-in page, which
//! the browser draws itself. A peek has a page as a tab has, shown above
//! the page of the tab it is over while that tab is the active one. The
//! tabs of a split have their pages side by side, each in its place of the
//! page area. The shell asks here what to change whenever the session
//! changed, and carries the answer out on the engine.

use crate::{Session, Tab, TabId};
use std::collections::BTreeSet;

/// One change to make to the engine's pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageOp {
    /// Create the tab's page and load `url` in it. A private page keeps
    /// what sites store apart from the other pages'.
    Open {
        tab: TabId,
        url: String,
        private: bool,
    },
    /// Destroy the tab's page.
    Close { tab: TabId },
    /// Make these tabs' pages the visible ones, side by side, each at its
    /// place of the page area from the left: one alone, or those of a
    /// split. `None` is a place where the shell shows something of its
    /// own. One of them at least is a page.
    Show { tabs: Vec<Option<TabId>> },
    /// Make no page visible: no tab in view has one to show.
    HideAll,
    /// Show this peek's page above the visible one.
    ShowAbove { tab: TabId },
    /// Show no page above the visible one: the active tab has no peek to
    /// show.
    HideAbove,
}

/// What the engine currently holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePages {
    /// The tabs that have a page.
    pub open: BTreeSet<TabId>,
    /// The tabs whose pages are visible, at their places from the left.
    /// Empty when none is: it never holds places that are all `None`.
    pub shown: Vec<Option<TabId>>,
    /// The peek whose page is shown above the visible one.
    pub above: Option<TabId>,
}

impl LivePages {
    /// Records that `op` was carried out.
    pub fn apply(&mut self, op: &PageOp) {
        match op {
            PageOp::Open { tab, .. } => {
                self.open.insert(*tab);
            }
            PageOp::Close { tab } => {
                self.open.remove(tab);
                self.shown = without(&self.shown, *tab);
                if self.above == Some(*tab) {
                    self.above = None;
                }
            }
            PageOp::Show { tabs } => self.shown = tabs.clone(),
            PageOp::HideAll => self.shown.clear(),
            PageOp::ShowAbove { tab } => self.above = Some(*tab),
            PageOp::HideAbove => self.above = None,
        }
    }

    /// Whether the page of `tab` is one of the visible ones.
    pub fn shows(&self, tab: TabId) -> bool {
        self.shown.contains(&Some(tab))
    }
}

/// The places of `shown` once the page of `gone` is no longer at its own,
/// and nothing when no page is left.
fn without(shown: &[Option<TabId>], gone: TabId) -> Vec<Option<TabId>> {
    let left: Vec<Option<TabId>> = shown
        .iter()
        .map(|tab| tab.filter(|tab| *tab != gone))
        .collect();
    if left.iter().all(Option::is_none) {
        Vec::new()
    } else {
        left
    }
}

/// The changes that bring `live` in line with `session`: a page for every
/// tab and every peek that is to have one and for no other, the active
/// tab's page visible, with those of the other tabs of its split beside it,
/// and the page of the peek over it above that one. A page that stopped
/// working, or that could not be loaded, is kept and not shown: it has
/// nothing to show, and the shell says so in its place.
///
/// Pages are closed before others are opened, so that memory is given back
/// first. A peek that was kept is made the visible page before it stops
/// being the one above, so that it is never out of sight in between.
pub fn plan(session: &Session, live: &LivePages) -> Vec<PageOp> {
    let mut ops = Vec::new();
    let mut shown_after = live.shown.clone();
    for tab in &live.open {
        if !session.tab(*tab).is_some_and(Tab::has_page) {
            ops.push(PageOp::Close { tab: *tab });
            // A page closed is hidden by its closing.
            shown_after = without(&shown_after, *tab);
        }
    }
    for tab in session.all_tabs().chain(session.peeks()) {
        if tab.has_page() && !live.open.contains(&tab.id()) {
            ops.push(PageOp::Open {
                tab: tab.id(),
                url: tab.url().to_string(),
                private: tab.is_private(),
            });
        }
    }
    let shown: Vec<Option<TabId>> = session
        .shown_tabs()
        .into_iter()
        .map(|tab| session.tab(tab).filter(|tab| tab.has_working_page()))
        .map(|tab| tab.map(Tab::id))
        .collect();
    let shown = if shown.iter().all(Option::is_none) {
        Vec::new()
    } else {
        shown
    };
    if shown != shown_after {
        ops.push(match shown.is_empty() {
            true => PageOp::HideAll,
            false => PageOp::Show { tabs: shown },
        });
    }
    // The peek is shown whatever becomes of the page under it: they are
    // two pages, and each is shown while it has something to show.
    let above = session
        .active()
        .and_then(|tab| session.peek_over(tab.id()))
        .filter(|peek| peek.has_working_page())
        .map(Tab::id);
    match above {
        Some(tab) if live.above != Some(tab) => ops.push(PageOp::ShowAbove { tab }),
        // A page closed above is hidden by its closing.
        None if live
            .above
            .is_some_and(|tab| session.tab(tab).is_some_and(Tab::has_page)) =>
        {
            ops.push(PageOp::HideAbove)
        }
        _ => {}
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Placement;

    /// Carries a plan out, as the shell does.
    fn sync(session: &Session, live: &mut LivePages) -> Vec<PageOp> {
        let ops = plan(session, live);
        for op in &ops {
            live.apply(op);
        }
        ops
    }

    /// Shows the page of `tab` alone.
    fn show(tab: TabId) -> PageOp {
        PageOp::Show {
            tabs: vec![Some(tab)],
        }
    }

    /// A session of three tabs on sites, the first two split, and the
    /// pages the engine holds for it.
    fn splitting() -> (Session, LivePages, Vec<TabId>) {
        let mut session = Session::new();
        let tabs: Vec<TabId> = [
            "https://a.example",
            "https://b.example",
            "https://c.example",
        ]
        .into_iter()
        .map(|url| session.open(url, Placement::End, true))
        .collect();
        let mut live = LivePages::default();
        sync(&session, &mut live);
        session.split(tabs[0], tabs[1]);
        session.activate(tabs[1]);
        (session, live, tabs)
    }

    #[test]
    fn the_pages_of_a_split_are_shown_side_by_side() {
        let (session, mut live, tabs) = splitting();
        assert_eq!(
            sync(&session, &mut live),
            [PageOp::Show {
                tabs: vec![Some(tabs[0]), Some(tabs[1])]
            }]
        );
        assert!(live.shows(tabs[0]) && live.shows(tabs[1]) && !live.shows(tabs[2]));
        // Going to the other side moves nothing.
        let mut session = session;
        session.activate(tabs[0]);
        assert_eq!(sync(&session, &mut live), []);
    }

    #[test]
    fn a_side_with_nothing_to_show_keeps_its_place_empty() {
        use crate::session::{LoadFailure, PageUpdate};

        let (mut session, mut live, tabs) = splitting();
        sync(&session, &mut live);
        session.update(
            tabs[0],
            PageUpdate::LoadFailed {
                url: "https://a.example".into(),
                failure: LoadFailure::Refused,
            },
        );
        assert_eq!(
            sync(&session, &mut live),
            [PageOp::Show {
                tabs: vec![None, Some(tabs[1])]
            }]
        );
    }

    #[test]
    fn leaving_a_split_shows_the_tab_gone_to_alone_and_a_side_closed_leaves_the_other() {
        let (mut session, mut live, tabs) = splitting();
        sync(&session, &mut live);
        session.activate(tabs[2]);
        assert_eq!(sync(&session, &mut live), [show(tabs[2])]);
        session.activate(tabs[0]);
        sync(&session, &mut live);

        session.close(tabs[0]);
        assert_eq!(
            sync(&session, &mut live),
            [PageOp::Close { tab: tabs[0] }, show(tabs[1])]
        );
    }

    #[test]
    fn a_peek_is_shown_over_the_side_the_user_works_in() {
        let (mut session, mut live, tabs) = splitting();
        sync(&session, &mut live);
        let peek = session.peek(tabs[1], "https://d.example");
        let ops = sync(&session, &mut live);
        assert_eq!(
            ops.last(),
            peek.map(|tab| PageOp::ShowAbove { tab }).as_ref()
        );
        // Over the other side, it is out of sight.
        session.activate(tabs[0]);
        assert_eq!(sync(&session, &mut live), [PageOp::HideAbove]);
    }

    #[test]
    fn a_private_tab_gets_a_private_page() {
        let mut session = Session::new();
        let mut live = LivePages::default();
        let tab = session.open_private("https://a.example", Placement::End, true);
        assert_eq!(
            sync(&session, &mut live)[0],
            PageOp::Open {
                tab,
                url: "https://a.example".into(),
                private: true,
            }
        );
    }

    #[test]
    fn an_opened_tab_gets_a_page_that_is_shown() {
        let mut session = Session::new();
        let tab = session.open("a", Placement::End, true);
        let mut live = LivePages::default();
        assert_eq!(
            sync(&session, &mut live),
            [
                PageOp::Open {
                    tab,
                    url: "a".into(),
                    private: false,
                },
                show(tab)
            ]
        );
    }

    #[test]
    fn a_tab_on_a_built_in_page_has_no_page_and_hides_the_others() {
        let mut session = Session::new();
        let site = session.open("https://a.example", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        session.open("about:settings", Placement::End, true);
        assert_eq!(sync(&session, &mut live), [PageOp::HideAll]);
        assert!(live.shown.is_empty());
        assert_eq!(sync(&session, &mut live), []);

        session.activate(site);
        assert_eq!(sync(&session, &mut live), [show(site)]);
    }

    #[test]
    fn a_tab_gets_its_page_when_it_leaves_a_built_in_page_and_loses_it_going_back() {
        let mut session = Session::new();
        let tab = session.open("about:newtab", Placement::End, true);
        let mut live = LivePages::default();
        assert_eq!(sync(&session, &mut live), []);

        session.navigate(tab, "https://a.example");
        assert_eq!(
            sync(&session, &mut live),
            [
                PageOp::Open {
                    tab,
                    url: "https://a.example".into(),
                    private: false,
                },
                show(tab)
            ]
        );

        session.navigate(tab, "about:settings");
        assert_eq!(sync(&session, &mut live), [PageOp::Close { tab }]);
        assert!(live.shown.is_empty());
    }

    #[test]
    fn a_page_that_stopped_working_is_kept_out_of_sight_until_it_loads() {
        use crate::session::{PageUpdate, Stoppage};

        let mut session = Session::new();
        let tab = session.open("https://a.example", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        session.update(tab, PageUpdate::StoppedWorking(Stoppage::Failed));
        assert_eq!(sync(&session, &mut live), [PageOp::HideAll]);
        assert!(live.open.contains(&tab));
        assert_eq!(sync(&session, &mut live), []);

        session.update(
            tab,
            PageUpdate::Load {
                loading: true,
                can_go_back: false,
                can_go_forward: false,
            },
        );
        assert_eq!(sync(&session, &mut live), [show(tab)]);
    }

    #[test]
    fn a_page_that_stopped_working_out_of_sight_changes_nothing() {
        use crate::session::{PageUpdate, Stoppage};

        let mut session = Session::new();
        let first = session.open("https://a.example", Placement::End, true);
        let second = session.open("https://b.example", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        session.update(first, PageUpdate::StoppedWorking(Stoppage::Failed));
        assert_eq!(sync(&session, &mut live), []);
        assert_eq!(live.shown, [Some(second)]);

        // Gone to, it is not shown, and the page that was is hidden.
        session.activate(first);
        assert_eq!(sync(&session, &mut live), [PageOp::HideAll]);
    }

    #[test]
    fn a_page_that_could_not_be_loaded_is_kept_out_of_sight_until_it_loads() {
        use crate::session::{LoadFailure, PageUpdate};

        let mut session = Session::new();
        let tab = session.open("https://a.example", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        session.update(
            tab,
            PageUpdate::LoadFailed {
                url: "https://a.example".into(),
                failure: LoadFailure::Refused,
            },
        );
        assert_eq!(sync(&session, &mut live), [PageOp::HideAll]);
        // It is the page that tries again.
        assert!(live.open.contains(&tab));
        assert_eq!(sync(&session, &mut live), []);

        session.update(
            tab,
            PageUpdate::Load {
                loading: true,
                can_go_back: false,
                can_go_forward: false,
            },
        );
        assert_eq!(sync(&session, &mut live), [show(tab)]);
    }

    #[test]
    fn nothing_changes_when_the_engine_already_matches() {
        let mut session = Session::new();
        session.open("a", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);
        assert_eq!(plan(&session, &live), []);
    }

    #[test]
    fn a_background_tab_gets_a_page_without_being_shown() {
        let mut session = Session::new();
        let first = session.open("a", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        let background = session.open("b", Placement::OpenedBy(first), false);
        assert_eq!(
            sync(&session, &mut live),
            [PageOp::Open {
                tab: background,
                url: "b".into(),
                private: false,
            }]
        );
        assert_eq!(live.shown, [Some(first)]);
    }

    #[test]
    fn a_closed_tab_loses_its_page_and_the_next_one_is_shown() {
        let mut session = Session::new();
        let first = session.open("a", Placement::End, true);
        let second = session.open("b", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        session.close(second);
        assert_eq!(
            sync(&session, &mut live),
            [PageOp::Close { tab: second }, show(first)]
        );
    }

    #[test]
    fn asleep_tabs_have_no_page_until_they_are_activated() {
        let mut session = Session::new();
        session.open("a", Placement::End, true);
        session.open("b", Placement::End, true);
        let mut restored = Session::restore(session.snapshot());
        let asleep = restored.tabs()[0].id();
        let active = restored.tabs()[1].id();

        let mut live = LivePages::default();
        assert_eq!(
            sync(&restored, &mut live),
            [
                PageOp::Open {
                    tab: active,
                    url: "b".into(),
                    private: false,
                },
                show(active)
            ]
        );

        restored.activate(asleep);
        assert_eq!(
            sync(&restored, &mut live),
            [
                PageOp::Open {
                    tab: asleep,
                    url: "a".into(),
                    private: false,
                },
                show(asleep)
            ]
        );
    }

    #[test]
    fn closing_every_tab_closes_every_page() {
        let mut session = Session::new();
        let tab = session.open("a", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);

        session.close(tab);
        assert_eq!(sync(&session, &mut live), [PageOp::Close { tab }]);
        assert_eq!(live, LivePages::default());
    }
    /// A session with one tab in view and a peek over it, and the pages the
    /// engine holds for it.
    fn peeking() -> (Session, LivePages, TabId, TabId) {
        let mut session = Session::new();
        let tab = session.open("https://a.example", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);
        let Some(peek) = session.peek(tab, "https://b.example") else {
            panic!("a page can be peeked from");
        };
        (session, live, tab, peek)
    }

    #[test]
    fn a_peek_gets_a_page_shown_above_the_one_of_its_tab() {
        let (session, mut live, tab, peek) = peeking();
        assert_eq!(
            sync(&session, &mut live),
            [
                PageOp::Open {
                    tab: peek,
                    url: "https://b.example".into(),
                    private: false,
                },
                PageOp::ShowAbove { tab: peek }
            ]
        );
        // The page of the tab stays the visible one, under it.
        assert_eq!(live.shown, [Some(tab)]);
        assert_eq!(live.above, Some(peek));
        assert_eq!(sync(&session, &mut live), []);
    }

    #[test]
    fn the_peek_of_a_private_tab_gets_a_private_page() {
        let mut session = Session::new();
        let tab = session.open_private("https://a.example", Placement::End, true);
        let mut live = LivePages::default();
        sync(&session, &mut live);
        let peek = session.peek(tab, "https://b.example");
        assert!(sync(&session, &mut live).contains(&PageOp::Open {
            tab: peek.unwrap_or(tab),
            url: "https://b.example".into(),
            private: true,
        }));
    }

    #[test]
    fn a_closed_peek_loses_its_page_and_its_tab_keeps_its_own() {
        let (mut session, mut live, tab, peek) = peeking();
        sync(&session, &mut live);

        session.close(peek);
        assert_eq!(sync(&session, &mut live), [PageOp::Close { tab: peek }]);
        assert_eq!(live.above, None);
        assert_eq!(live.shown, [Some(tab)]);
    }

    #[test]
    fn a_tab_closed_with_a_peek_over_it_loses_both_pages() {
        let (mut session, mut live, tab, peek) = peeking();
        let other = session.open("https://c.example", Placement::End, false);
        sync(&session, &mut live);

        session.close(tab);
        assert_eq!(
            sync(&session, &mut live),
            [
                PageOp::Close { tab },
                PageOp::Close { tab: peek },
                show(other)
            ]
        );
        assert_eq!(live.above, None);
    }

    #[test]
    fn a_peek_keeps_its_page_out_of_sight_while_another_tab_is_in_view() {
        let (mut session, mut live, tab, peek) = peeking();
        let other = session.open("https://c.example", Placement::End, false);
        sync(&session, &mut live);

        session.activate(other);
        assert_eq!(sync(&session, &mut live), [show(other), PageOp::HideAbove]);
        assert!(live.open.contains(&peek));

        session.activate(tab);
        assert_eq!(
            sync(&session, &mut live),
            [show(tab), PageOp::ShowAbove { tab: peek }]
        );
    }

    #[test]
    fn a_peek_that_is_kept_keeps_its_page_which_becomes_the_visible_one() {
        let (mut session, mut live, _, peek) = peeking();
        sync(&session, &mut live);

        assert!(session.keep(peek));
        // No page is closed nor opened: the page goes on as it is.
        assert_eq!(sync(&session, &mut live), [show(peek), PageOp::HideAbove]);
        assert_eq!(live.shown, [Some(peek)]);
        assert_eq!(live.above, None);
        assert_eq!(sync(&session, &mut live), []);
    }

    #[test]
    fn a_peek_whose_page_has_nothing_to_show_is_kept_out_of_sight_until_it_loads() {
        use crate::session::{LoadFailure, PageUpdate};

        let (mut session, mut live, tab, peek) = peeking();
        sync(&session, &mut live);

        session.update(
            peek,
            PageUpdate::LoadFailed {
                url: "https://b.example".into(),
                failure: LoadFailure::Refused,
            },
        );
        assert_eq!(sync(&session, &mut live), [PageOp::HideAbove]);
        assert!(live.open.contains(&peek));
        assert_eq!(live.shown, [Some(tab)]);

        session.update(
            peek,
            PageUpdate::Load {
                loading: true,
                can_go_back: false,
                can_go_forward: false,
            },
        );
        assert_eq!(sync(&session, &mut live), [PageOp::ShowAbove { tab: peek }]);
    }

    #[test]
    fn a_peek_stays_in_view_when_the_page_under_it_has_nothing_to_show() {
        use crate::session::{PageUpdate, Stoppage};

        let (mut session, mut live, tab, peek) = peeking();
        sync(&session, &mut live);

        session.update(tab, PageUpdate::StoppedWorking(Stoppage::Failed));
        assert_eq!(sync(&session, &mut live), [PageOp::HideAll]);
        assert_eq!(live.above, Some(peek));
    }
}
