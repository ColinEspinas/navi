//! What is saved of a window beside the shared part: its own tabs in each
//! space, the tab it had active there, the space it showed and where it
//! was on the screen. The pinned tabs and the favorites are the shared
//! part's ([`super::shared`]), saved once for all the windows.
//!
//! The windows open when the browser quits are saved together, the one in
//! front as one window was saved before there were several, so that an
//! older browser reads its tabs whole: see [`SessionSnapshot::of_windows`].

use super::{
    EntrySnapshot, Session, SessionSnapshot, Shared, SplitSnapshot, Tab, TabId, TabIds,
    TabSnapshot, WindowPlacement, split,
};
use crate::closed_window::ClosedWindow;
use serde::{Deserialize, Serialize};

/// What is saved of one window beside the shared part.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    /// Where it was on the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlacement>,
    /// The position of the space it showed among the spaces.
    #[serde(default)]
    pub shown: usize,
    /// Its own tabs in each space, the spaces in their order.
    #[serde(default)]
    pub spaces: Vec<WindowSpaceSnapshot>,
}

/// What is saved of a window's own tabs in one space.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowSpaceSnapshot {
    /// The name of the space, to find it by when the spaces changed since
    /// the window was saved, as they may before a closed window is opened
    /// again.
    #[serde(default)]
    pub name: String,
    /// Its tabs that are not pinned, in their order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<TabSnapshot>,
    /// The position of its active tab in `tabs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<usize>,
    /// The pinned tab that is its active tab, by its position among the
    /// pinned tabs of the space: `active` is then none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_pinned: Option<usize>,
    /// The favorite that is its active tab, by its position among the
    /// favorites.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_favorite: Option<usize>,
    /// Its tabs shown side by side, by their position in `tabs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<SplitSnapshot>,
    /// Its tabs in their groups, by their position in `tabs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<EntrySnapshot>,
}

impl WindowSnapshot {
    /// How many tabs of its own it has.
    pub fn tab_count(&self) -> usize {
        self.spaces.iter().map(|space| space.tabs.len()).sum()
    }
}

impl SessionSnapshot {
    /// What is saved of the windows open, `windows`, the one last in front
    /// first, which share `shared`, and of those closed while the browser
    /// ran, `closed`: the one in front with the shared part, as one window
    /// was saved before there were several, and the others beside it.
    /// With no window open, the one closed last is saved as the one in
    /// front: the next start brings it back.
    pub fn of_windows(
        shared: &Shared,
        windows: &[WindowSnapshot],
        mut closed: Vec<ClosedWindow>,
    ) -> Self {
        let (front, others) = match windows.split_first() {
            Some((front, others)) => (front.clone(), others.to_vec()),
            None => match closed.pop() {
                Some(last) => (last.window, Vec::new()),
                None => (WindowSnapshot::default(), Vec::new()),
            },
        };
        let placement = front.window.clone();
        let session = Session::restore_window(shared, front, shared.ids_past(), true, &[]);
        Self {
            window: placement,
            other_windows: others,
            closed_windows: closed,
            ..session.snapshot()
        }
    }

    /// The windows this says were open, the one in front first, each as a
    /// session to open with where it was on the screen, their tabs named
    /// from `ids`. Without `own_tabs`, each has the pinned tabs and the
    /// favorites alone, asleep, on the space it showed, as a start that
    /// does not bring the tabs back has them.
    pub fn windows(&self, ids: &TabIds, own_tabs: bool) -> Vec<(Session, Option<WindowPlacement>)> {
        let front = match own_tabs {
            true => Session::restore_from(self.clone(), ids.clone()),
            false => Session::restore_pinned_from(self.clone(), ids.clone()),
        };
        let Some(shared) = front.shared() else {
            return vec![(front, self.window.clone())];
        };
        let others = self.other_windows.iter().map(|window| {
            let session =
                Session::restore_window(&shared, window.clone(), ids.clone(), own_tabs, &[]);
            (session, window.window.clone())
        });
        std::iter::once((front, self.window.clone()))
            .chain(others)
            .collect()
    }
}

impl Session {
    /// What is saved of this window beside the shared part: its own tabs,
    /// those that are kept, and its active tab in each space. Nothing of a
    /// private window is.
    pub fn window_snapshot(&self) -> WindowSnapshot {
        if self.private {
            return WindowSnapshot::default();
        }
        let spaces = self.spaces.iter().map(|space| {
            let pinned: Vec<&Tab> = space
                .tabs
                .iter()
                .take_while(|tab| tab.is_pinned())
                .collect();
            let own: Vec<&Tab> = space.tabs[pinned.len()..]
                .iter()
                .filter(|tab| !tab.private)
                .collect();
            let position = |tabs: &[&Tab], id: TabId| tabs.iter().position(|tab| tab.id == id);
            WindowSpaceSnapshot {
                name: space.name.clone(),
                tabs: own.iter().map(|tab| tab.saved()).collect(),
                active: space.active.and_then(|id| position(&own, id)),
                active_pinned: space.active.and_then(|id| position(&pinned, id)),
                active_favorite: space
                    .active
                    .and_then(|id| self.favorites.iter().position(|tab| tab.id == id)),
                splits: split::saved(&space.splits, &own),
                groups: space.groups_snapshot(&own),
            }
        });
        WindowSnapshot {
            window: None,
            shown: self.shown_index(),
            spaces: spaces.collect(),
        }
    }

    /// Brings back a window saved beside the shared part `shared`: its own
    /// tabs in each space, asleep but for the active tab of the space it
    /// shows, after the pinned tabs, or none of them without `own_tabs`.
    /// Each space of the window goes to the space of `shared` at its place
    /// when that one has its name, or else to the one of its name, or else
    /// to the one at its place, or to the first. A pinned tab or a favorite
    /// in `held_elsewhere` is not made the active tab: another window has
    /// its page, and the space is on its last tab of its own instead.
    pub fn restore_window(
        shared: &Shared,
        window: WindowSnapshot,
        ids: TabIds,
        own_tabs: bool,
        held_elsewhere: &[TabId],
    ) -> Self {
        let mut session = Self::sharing(shared, ids);
        let favorites: Vec<TabId> = session.favorites.iter().map(|tab| tab.id).collect();
        for (place, saved) in window.spaces.into_iter().enumerate() {
            let at = session.space_for(place, &saved.name);
            let pinned: Vec<TabId> = session.spaces[at]
                .tabs
                .iter()
                .take_while(|tab| tab.is_pinned())
                .map(|tab| tab.id)
                .collect();
            if !own_tabs {
                continue;
            }
            let brought: Vec<Option<TabId>> = saved
                .tabs
                .into_iter()
                .map(|tab| {
                    Some(session.bring_back(
                        at,
                        TabSnapshot {
                            pinned: false,
                            ..tab
                        },
                    ))
                })
                .collect();
            session.bring_back_splits(at, &saved.splits, &brought);
            session.bring_back_groups(at, &saved.groups, &brought);
            let shared_active = saved
                .active_pinned
                .and_then(|at| pinned.get(at).copied())
                .or_else(|| {
                    saved
                        .active_favorite
                        .and_then(|at| favorites.get(at).copied())
                })
                .filter(|tab| !held_elsewhere.contains(tab));
            let active = saved
                .active
                .and_then(|at| brought.get(at).copied().flatten())
                .or(shared_active)
                .or_else(|| brought.last().copied().flatten());
            session.spaces[at].active = active;
        }
        if let Some(shown) = session.spaces.get(window.shown) {
            session.shown = shown.id;
        }
        if let Some(active) = session.active_id() {
            session.activate(active);
        }
        session
    }

    /// The place among the spaces of the space a window saved at `place`,
    /// named `name`, goes to: see [`Session::restore_window`].
    fn space_for(&self, place: usize, name: &str) -> usize {
        let named = |space: &super::Space| space.name == name;
        if self.spaces.get(place).is_some_and(named) {
            return place;
        }
        self.spaces
            .iter()
            .position(named)
            .or_else(|| (place < self.spaces.len()).then_some(place))
            .unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Placement, SpaceIcon, closed_window::ClosedWindow};

    fn placement(x: f32) -> WindowPlacement {
        WindowPlacement {
            display: None,
            x,
            y: 0.,
            width: 800.,
            height: 600.,
            maximized: false,
        }
    }

    /// Two windows that share a space with a pinned tab and a second
    /// space: the front one is on its own tab in the first, the other on
    /// a tab of its own in the second.
    fn two_windows() -> (Session, Session, TabIds) {
        let ids = TabIds::new();
        let mut front = Session::drawing_from(ids.clone());
        let pinned = front.open("https://pinned.example/", Placement::End, true);
        front.pin(pinned);
        front
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        front.open("https://front.example/", Placement::End, true);
        let mut back = Session::sharing(&front.shared().expect("shared"), ids.clone());
        let work = back.spaces()[1].id();
        back.show_space(work);
        back.open("https://back.example/", Placement::End, true);
        (front, back, ids)
    }

    fn saved(front: &Session, back: &Session) -> SessionSnapshot {
        let mut windows = [front.window_snapshot(), back.window_snapshot()];
        windows[0].window = Some(placement(0.));
        windows[1].window = Some(placement(100.));
        SessionSnapshot::of_windows(&front.shared().expect("shared"), &windows, Vec::new())
    }

    fn urls(session: &Session) -> Vec<&str> {
        session
            .spaces()
            .iter()
            .flat_map(|space| space.tabs())
            .map(|tab| tab.url())
            .collect()
    }

    #[test]
    fn a_file_of_one_window_reads_as_one_window() {
        let json = r#"{"spaces":[{"name":"Home","tabs":[{"url":"https://a.example/"}],"active":0}],"shown":0}"#;
        let snapshot: SessionSnapshot = serde_json::from_str(json).expect("read");
        let windows = snapshot.windows(&TabIds::new(), true);
        assert_eq!(windows.len(), 1);
        assert_eq!(urls(&windows[0].0), ["https://a.example/"]);
    }

    #[test]
    fn the_front_window_is_written_as_before_and_the_others_beside() {
        let (front, back, _) = two_windows();
        let snapshot = saved(&front, &back);
        // The front window whole, the pinned tab with its own tabs.
        let home: Vec<&str> = snapshot.spaces[0]
            .tabs
            .iter()
            .map(|tab| tab.url.as_str())
            .collect();
        assert_eq!(home, ["https://pinned.example/", "https://front.example/"]);
        assert_eq!(snapshot.window, Some(placement(0.)));
        // The other with its own tabs alone.
        assert_eq!(snapshot.other_windows.len(), 1);
        let other = &snapshot.other_windows[0];
        assert_eq!(other.window, Some(placement(100.)));
        assert!(other.spaces[0].tabs.is_empty());
        assert_eq!(other.spaces[1].tabs[0].url, "https://back.example/");
    }

    #[test]
    fn an_older_reader_finds_the_front_window_whole() {
        /// A session as a browser before several windows reads it.
        #[derive(Deserialize)]
        struct Older {
            spaces: Vec<super::super::SpaceSnapshot>,
            shown: usize,
        }
        let (front, back, _) = two_windows();
        let json = serde_json::to_string(&saved(&front, &back)).expect("written");
        let older: Older = serde_json::from_str(&json).expect("read");
        let tabs: usize = older.spaces.iter().map(|space| space.tabs.len()).sum();
        assert_eq!(tabs, 2);
        assert_eq!(older.shown, 0);
    }

    #[test]
    fn each_window_comes_back_on_its_space_and_its_active_tab() {
        let (front, back, _) = two_windows();
        let json = serde_json::to_string(&saved(&front, &back)).expect("written");
        let snapshot: SessionSnapshot = serde_json::from_str(&json).expect("read");
        let windows = snapshot.windows(&TabIds::new(), true);
        assert_eq!(windows.len(), 2);
        let (front, at) = &windows[0];
        assert_eq!(*at, Some(placement(0.)));
        assert_eq!(front.shown_space().name(), "Space 1");
        assert_eq!(front.active().map(Tab::url), Some("https://front.example/"));
        let (back, at) = &windows[1];
        assert_eq!(*at, Some(placement(100.)));
        assert_eq!(back.shown_space().name(), "Work");
        assert_eq!(back.active().map(Tab::url), Some("https://back.example/"));
        // The pinned tab is one tab of both, and the front window's own
        // tab is not the other's.
        assert_eq!(
            urls(back),
            ["https://pinned.example/", "https://back.example/"]
        );
        assert_eq!(
            front.tabs()[0].id(),
            back.spaces()[0].tabs()[0].id(),
            "one id for the pinned tab"
        );
    }

    #[test]
    fn with_tabs_not_brought_back_every_window_comes_back_on_its_space() {
        let (front, back, _) = two_windows();
        let snapshot = saved(&front, &back);
        let windows = snapshot.windows(&TabIds::new(), false);
        assert_eq!(windows.len(), 2);
        for (session, _) in &windows {
            assert_eq!(urls(session), ["https://pinned.example/"]);
            assert_eq!(session.active_id(), None);
        }
        assert_eq!(windows[1].0.shown_space().name(), "Work");
    }

    #[test]
    fn an_active_pinned_tab_is_saved_by_its_position() {
        let (front, mut back, ids) = two_windows();
        let home = back.spaces()[0].id();
        back.show_space(home);
        let pinned = back.tabs()[0].id();
        back.activate(pinned);
        let window = back.window_snapshot();
        assert_eq!(window.spaces[0].active_pinned, Some(0));
        assert_eq!(window.spaces[0].active, None);
        let shared = front.shared().expect("shared");
        let back = Session::restore_window(&shared, window.clone(), ids.clone(), true, &[]);
        assert_eq!(back.active().map(Tab::url), Some("https://pinned.example/"));
        // Held by another window, it is not taken from there.
        let reopened = Session::restore_window(&shared, window, ids.clone(), true, &[pinned]);
        assert_eq!(reopened.active_id(), None);
    }

    #[test]
    fn a_closed_window_keeps_its_own_tabs_and_not_the_pinned_ones() {
        let (front, back, ids) = two_windows();
        let closed = ClosedWindow::of(&back, Some(placement(100.)), 1_000).expect("kept");
        assert_eq!(closed.tab_count(), 1);
        assert_eq!(closed.label(), "Window · 1 tab");
        assert_eq!(closed.spaces(), "Work");
        let shared = front.shared().expect("shared");
        let reopened = closed.reopened(&shared, ids.clone(), &[]);
        assert_eq!(
            urls(&reopened),
            ["https://pinned.example/", "https://back.example/"]
        );
        assert_eq!(reopened.shown_space().name(), "Work");
    }
}
