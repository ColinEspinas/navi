//! Which pages the engine should hold for a session.
//!
//! A page is the engine's live copy of a site, and costs memory. A tab has one
//! only while it is awake, and never while it is on a built-in page, which
//! the browser draws itself. The shell asks here what to change whenever the
//! session changed, and carries the answer out on the engine.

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
    /// Make this tab's page the visible one.
    Show { tab: TabId },
    /// Make no page visible: the active tab has none to show.
    HideAll,
}

/// What the engine currently holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LivePages {
    /// The tabs that have a page.
    pub open: BTreeSet<TabId>,
    /// The tab whose page is visible.
    pub shown: Option<TabId>,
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
                if self.shown == Some(*tab) {
                    self.shown = None;
                }
            }
            PageOp::Show { tab } => self.shown = Some(*tab),
            PageOp::HideAll => self.shown = None,
        }
    }
}

/// The changes that bring `live` in line with `session`: a page for every
/// tab that is to have one and for no other, the active tab's page visible.
/// A page that stopped working, or that could not be loaded, is kept and not
/// shown: it has nothing to show, and the shell says so in its place.
///
/// Pages are closed before others are opened, so that memory is given back first.
pub fn plan(session: &Session, live: &LivePages) -> Vec<PageOp> {
    let mut ops = Vec::new();
    for tab in &live.open {
        if !session.tab(*tab).is_some_and(Tab::has_page) {
            ops.push(PageOp::Close { tab: *tab });
        }
    }
    for tab in session.tabs() {
        if tab.has_page() && !live.open.contains(&tab.id()) {
            ops.push(PageOp::Open {
                tab: tab.id(),
                url: tab.url().to_string(),
                private: tab.is_private(),
            });
        }
    }
    let shown = session
        .active()
        .filter(|tab| tab.has_working_page())
        .map(Tab::id);
    match shown {
        Some(tab) if live.shown != Some(tab) => ops.push(PageOp::Show { tab }),
        // A page closed above is hidden by its closing.
        None if live
            .shown
            .is_some_and(|tab| session.tab(tab).is_some_and(Tab::has_page)) =>
        {
            ops.push(PageOp::HideAll)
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
                PageOp::Show { tab }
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
        assert_eq!(live.shown, None);
        assert_eq!(sync(&session, &mut live), []);

        session.activate(site);
        assert_eq!(sync(&session, &mut live), [PageOp::Show { tab: site }]);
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
                PageOp::Show { tab }
            ]
        );

        session.navigate(tab, "about:settings");
        assert_eq!(sync(&session, &mut live), [PageOp::Close { tab }]);
        assert_eq!(live.shown, None);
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
        assert_eq!(sync(&session, &mut live), [PageOp::Show { tab }]);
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
        assert_eq!(live.shown, Some(second));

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
        assert_eq!(sync(&session, &mut live), [PageOp::Show { tab }]);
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
        assert_eq!(live.shown, Some(first));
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
            [PageOp::Close { tab: second }, PageOp::Show { tab: first }]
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
                PageOp::Show { tab: active }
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
                PageOp::Show { tab: asleep }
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
}
