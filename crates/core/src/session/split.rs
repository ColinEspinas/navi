//! Tabs shown side by side: a split.
//!
//! A split is made of tabs of one space, shown together in the page area,
//! each in a share of its width, whenever one of them is the active tab.
//! The active tab is then the one the user works in: it has the keyboard,
//! the address field is its own, and so are the commands about the page in
//! view. Going to another tab of the split moves the work there; going to a
//! tab outside it leaves the split as it is, to be found again when one of
//! its tabs is gone back to.
//!
//! A split has two tabs. Nothing here counts on that but [`Session::split`],
//! which makes one of two: the rest holds for more.
//!
//! The tabs of a split follow each other in the list, in their order from
//! left to right, and are of one kind, pinned or not: they move, are pinned
//! and are unpinned together, and no other tab lands between them. Closing
//! one of them, or moving it to another space, ends the split; the one that
//! stays takes the place of the active tab when it was the one closed.
//!
//! A split is kept with the session when all its tabs are.

use super::{Session, Space, Tab, TabId};
use serde::{Deserialize, Serialize};

/// The least share of the page area's width a tab of a split takes.
const LEAST_SHARE: f32 = 0.05;

/// Tabs of one space shown side by side: see [`Session::split`].
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// From left to right. The shares add up to 1.
    panes: Vec<Pane>,
}

/// One tab of a split, and the share of the page area's width it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pane {
    tab: TabId,
    share: f32,
}

impl Split {
    /// A split of `tabs`, each taking an equal share.
    fn even(tabs: &[TabId]) -> Self {
        let share = 1. / tabs.len() as f32;
        Self {
            panes: tabs.iter().map(|tab| Pane { tab: *tab, share }).collect(),
        }
    }

    /// The tabs, from left to right.
    pub fn tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.panes.iter().map(|pane| pane.tab)
    }

    /// The share of the page area's width each tab takes, from left to
    /// right. They add up to 1.
    pub fn shares(&self) -> impl Iterator<Item = f32> + '_ {
        self.panes.iter().map(|pane| pane.share)
    }

    pub fn contains(&self, tab: TabId) -> bool {
        self.panes.iter().any(|pane| pane.tab == tab)
    }
}

/// What is saved of a split: its tabs, by their positions among the tabs of
/// their space, from left to right, and the share each takes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitSnapshot {
    pub tabs: Vec<usize>,
    /// A split saved without them is shared evenly.
    #[serde(default)]
    pub shares: Vec<f32>,
}

/// `shares` made to add up to 1, each no less than the least a tab takes.
/// `None` when they cannot be the shares of `count` tabs.
fn normalized(shares: &[f32], count: usize) -> Option<Vec<f32>> {
    if shares.len() != count
        || shares
            .iter()
            .any(|share| !share.is_finite() || *share <= 0.)
    {
        return None;
    }
    let total: f32 = shares.iter().sum();
    let floored: Vec<f32> = shares
        .iter()
        .map(|share| (share / total).max(LEAST_SHARE))
        .collect();
    let total: f32 = floored.iter().sum();
    Some(floored.iter().map(|share| share / total).collect())
}

/// What is saved of `splits`, among the tabs of their space that are
/// saved: a split with a tab that is not saved is not either.
pub(super) fn saved(splits: &[Split], kept: &[&Tab]) -> Vec<SplitSnapshot> {
    splits
        .iter()
        .filter_map(|split| {
            let tabs = split
                .tabs()
                .map(|tab| kept.iter().position(|kept| kept.id == tab))
                .collect::<Option<Vec<usize>>>()?;
            Some(SplitSnapshot {
                tabs,
                shares: split.shares().collect(),
            })
        })
        .collect()
}

/// The splits of a session.
impl Session {
    /// Shows `beside` on the right of `tab` whenever either is the active
    /// tab: the two make a split, each in half the page area. `beside`
    /// moves to follow `tab` in the list. Which of them is active stays as
    /// it was.
    ///
    /// `false`, and nothing done, unless the two may be split: see
    /// [`Session::can_split`].
    pub fn split(&mut self, tab: TabId, beside: TabId) -> bool {
        if !self.can_split(tab, beside) {
            return false;
        }
        let Some((space, _)) = self.locate(tab) else {
            return false;
        };
        let held = &mut self.spaces[space];
        if let Some(from) = held.position(beside) {
            let moved = held.tabs.remove(from);
            let after = held.position(tab).map_or(held.tabs.len(), |at| at + 1);
            held.tabs.insert(after, moved);
        }
        held.splits.push(Split::even(&[tab, beside]));
        // Split pinned tabs stand together in the outline too.
        self.tidy_pinned(space);
        true
    }

    /// Whether `tab` and `beside` may make a split: they are tabs of one
    /// space, two and not one, neither in a split already, and both pinned
    /// or neither.
    pub fn can_split(&self, tab: TabId, beside: TabId) -> bool {
        let (Some((space, _)), Some((other_space, _))) = (self.locate(tab), self.locate(beside))
        else {
            return false;
        };
        let kind = |id: TabId| self.tab(id).map(Tab::is_pinned);
        tab != beside
            && space == other_space
            && kind(tab) == kind(beside)
            && self.split_of(tab).is_none()
            && self.split_of(beside).is_none()
    }

    /// Ends the split `tab` is in: its tabs are shown one at a time again,
    /// and stay where they are in the list. `false` when it is in none.
    pub fn unsplit(&mut self, tab: TabId) -> bool {
        let Some((space, at)) = self.locate_split(tab) else {
            return false;
        };
        self.spaces[space].splits.remove(at);
        true
    }

    /// The split `tab` is in, if it is in one.
    pub fn split_of(&self, tab: TabId) -> Option<&Split> {
        let (space, at) = self.locate_split(tab)?;
        Some(&self.spaces[space].splits[at])
    }

    /// The tabs in the page area, from left to right: those of the split
    /// of the active tab, or the active tab alone. None while no tab is
    /// active.
    pub fn shown_tabs(&self) -> Vec<TabId> {
        let Some(active) = self.active_id() else {
            return Vec::new();
        };
        match self.split_of(active) {
            Some(split) => split.tabs().collect(),
            None => vec![active],
        }
    }

    /// Gives the tabs of the split `tab` is in these shares of the page
    /// area's width, from left to right: made to add up to 1, and none
    /// less than a sliver. Shares that are not one for each tab, or not
    /// all more than nothing, change nothing.
    pub fn resize_split(&mut self, tab: TabId, shares: &[f32]) {
        let Some((space, at)) = self.locate_split(tab) else {
            return;
        };
        let split = &mut self.spaces[space].splits[at];
        if let Some(shares) = normalized(shares, split.panes.len()) {
            for (pane, share) in split.panes.iter_mut().zip(shares) {
                pane.share = share;
            }
        }
    }

    /// Brings back the splits saved of the space at `space`, whose tabs
    /// were brought back as `brought` says, by their position in the file.
    /// A split some of whose tabs are not there, are in another split, or
    /// are not all of one kind, is not brought back.
    pub(super) fn bring_back_splits(
        &mut self,
        space: usize,
        saved: &[SplitSnapshot],
        brought: &[Option<TabId>],
    ) {
        for split in saved {
            let Some(tabs) = split
                .tabs
                .iter()
                .map(|at| brought.get(*at).copied().flatten())
                .collect::<Option<Vec<TabId>>>()
            else {
                continue;
            };
            let kinds: Vec<Option<bool>> = tabs
                .iter()
                .map(|tab| self.tab(*tab).map(Tab::is_pinned))
                .collect();
            let one_kind = kinds.windows(2).all(|pair| pair[0] == pair[1]);
            let distinct = tabs
                .iter()
                .enumerate()
                .all(|(at, tab)| !tabs[..at].contains(tab));
            let free = tabs.iter().all(|tab| self.split_of(*tab).is_none());
            if tabs.len() < 2 || !one_kind || !distinct || !free {
                continue;
            }
            let mut made = Split::even(&tabs);
            if let Some(shares) = normalized(&split.shares, tabs.len()) {
                for (pane, share) in made.panes.iter_mut().zip(shares) {
                    pane.share = share;
                }
            }
            self.spaces[space].splits.push(made);
        }
        self.keep_splits_together(space);
    }

    /// The tabs that go together with `tab`: those of its split, in their
    /// order, or `tab` alone.
    pub(super) fn split_tabs_of(&self, tab: TabId) -> Vec<TabId> {
        match self.split_of(tab) {
            Some(split) => split.tabs().collect(),
            None => vec![tab],
        }
    }

    /// The tab that becomes the active one when `tab`, which is, leaves its
    /// split: the one before it in the split, or the one after when it is
    /// the first. `None` when `tab` is not the active tab of its space, or
    /// is in no split.
    pub(super) fn taking_over_from(&self, tab: TabId) -> Option<TabId> {
        let (space, _) = self.locate(tab)?;
        if self.spaces[space].active != Some(tab) {
            return None;
        }
        let tabs: Vec<TabId> = self.split_of(tab)?.tabs().collect();
        let at = tabs.iter().position(|other| *other == tab)?;
        at.checked_sub(1)
            .and_then(|before| tabs.get(before))
            .or_else(|| tabs.get(at + 1))
            .copied()
    }

    /// Takes `tab` out of its split. A split left with one tab ends; the
    /// others share what it took.
    pub(super) fn leave_split(&mut self, tab: TabId) {
        let Some((space, at)) = self.locate_split(tab) else {
            return;
        };
        let splits = &mut self.spaces[space].splits;
        let split = &mut splits[at];
        split.panes.retain(|pane| pane.tab != tab);
        if split.panes.len() < 2 {
            splits.remove(at);
            return;
        }
        let total: f32 = split.shares().sum();
        for pane in &mut split.panes {
            pane.share /= total;
        }
    }

    /// Puts the tabs of each split of the space at `space` next to each
    /// other, in their order, where the first of them in the list is: what
    /// came between them goes after them.
    pub(super) fn keep_splits_together(&mut self, space: usize) {
        let Space { splits, tabs, .. } = &mut self.spaces[space];
        let position = |tabs: &[Tab], id: TabId| tabs.iter().position(|tab| tab.id == id);
        for split in splits.iter() {
            let Some(start) = split.tabs().filter_map(|tab| position(tabs, tab)).min() else {
                continue;
            };
            let together: Vec<Tab> = split
                .tabs()
                .filter_map(|tab| Some(tabs.remove(position(tabs, tab)?)))
                .collect();
            let start = start.min(tabs.len());
            tabs.splice(start..start, together);
        }
        self.tidy_pinned(space);
    }

    /// Where the split `tab` is in is: the place of its space among the
    /// spaces, and its own among the splits of that space.
    fn locate_split(&self, tab: TabId) -> Option<(usize, usize)> {
        self.spaces.iter().enumerate().find_map(|(space, held)| {
            let at = held.splits.iter().position(|split| split.contains(tab))?;
            Some((space, at))
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        BuiltIn, Placement, Session, SpaceIcon, TabIds,
        session::{SessionSnapshot, TabId},
    };

    /// A session with a tab on each of `urls`, the last one active.
    fn session_of(urls: &[&str]) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let tabs = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        (session, tabs)
    }

    fn urls(session: &Session) -> Vec<&str> {
        session.tabs().iter().map(|tab| tab.url()).collect()
    }

    fn tabs_of(session: &Session, tab: TabId) -> Vec<TabId> {
        session
            .split_of(tab)
            .map(|split| split.tabs().collect())
            .unwrap_or_default()
    }

    fn shares_of(session: &Session, tab: TabId) -> Vec<f32> {
        session
            .split_of(tab)
            .map(|split| split.shares().collect())
            .unwrap_or_default()
    }

    #[test]
    fn two_tabs_split_show_side_by_side_each_in_half_the_page_area() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        assert!(session.split(tabs[2], tabs[0]));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[2], tabs[0]]);
        assert_eq!(shares_of(&session, tabs[2]), [0.5, 0.5]);
        // The tab put beside the other follows it in the list.
        assert_eq!(urls(&session), ["b", "c", "a"]);
        // The active tab is the one the user works in, and both are shown.
        assert_eq!(session.active_id(), Some(tabs[2]));
        assert_eq!(session.shown_tabs(), [tabs[2], tabs[0]]);
    }

    #[test]
    fn a_split_is_made_of_two_tabs_of_one_kind_that_are_in_none() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        assert!(!session.split(tabs[0], tabs[0]));
        session.pin(tabs[3]);
        assert!(!session.split(tabs[0], tabs[3]));
        assert!(session.split(tabs[0], tabs[1]));
        assert!(!session.split(tabs[2], tabs[1]));
        assert!(!session.split(tabs[0], tabs[2]));
        // Peeks are no tabs.
        let peek = session.peek(tabs[2], "https://e.example");
        assert!(!session.split(tabs[2], peek.unwrap_or(tabs[2])));
    }

    #[test]
    fn going_to_a_tab_of_the_split_moves_the_focus_and_going_away_leaves_it() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[0], tabs[1]);
        session.activate(tabs[1]);
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert_eq!(session.shown_tabs(), [tabs[0], tabs[1]]);

        session.activate(tabs[2]);
        assert_eq!(session.shown_tabs(), [tabs[2]]);
        // The split stays, and is shown again with either of its tabs.
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[1]]);
        session.activate(tabs[0]);
        assert_eq!(session.shown_tabs(), [tabs[0], tabs[1]]);
    }

    #[test]
    fn a_tab_of_a_split_wakes_the_others_as_it_is_gone_to() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[0], tabs[1]);
        session.activate(tabs[2]);
        session.put_to_sleep(tabs[0]);
        session.put_to_sleep(tabs[1]);
        session.activate(tabs[1]);
        for tab in &tabs[..2] {
            assert!(session.tab(*tab).is_some_and(|tab| tab.is_awake()));
        }
    }

    #[test]
    fn closing_a_tab_of_a_split_ends_it_and_the_other_takes_its_place() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[0], tabs[1]);
        session.activate(tabs[1]);
        session.close(tabs[1]);
        assert_eq!(session.split_of(tabs[0]), None);
        // Not the tab after it in the list: the one beside it.
        assert_eq!(session.active_id(), Some(tabs[0]));
        assert_eq!(session.shown_tabs(), [tabs[0]]);
    }

    #[test]
    fn closing_a_tab_of_a_split_out_of_view_changes_what_is_in_view_in_nothing() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[0], tabs[1]);
        session.activate(tabs[2]);
        session.close(tabs[0]);
        assert_eq!(session.split_of(tabs[1]), None);
        assert_eq!(session.active_id(), Some(tabs[2]));
    }

    #[test]
    fn unsplitting_leaves_the_tabs_where_they_are_and_the_active_one_in_view() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        session.split(tabs[0], tabs[1]);
        session.activate(tabs[1]);
        assert!(session.unsplit(tabs[0]));
        assert!(!session.unsplit(tabs[0]));
        assert_eq!(urls(&session), ["a", "b"]);
        assert_eq!(session.shown_tabs(), [tabs[1]]);
    }

    #[test]
    fn the_tabs_of_a_split_move_together_and_nothing_lands_between_them() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.split(tabs[1], tabs[2]);
        // Moved by the second of them, past the last tab.
        session.move_to(tabs[2], 3);
        assert_eq!(urls(&session), ["a", "d", "b", "c"]);
        // Moved by the first, to the start.
        session.move_to(tabs[1], 0);
        assert_eq!(urls(&session), ["b", "c", "a", "d"]);
        // Another tab sent between them goes after them.
        session.move_to(tabs[3], 1);
        assert_eq!(urls(&session), ["b", "c", "d", "a"]);
        // So does a tab the first of them opens.
        session.open("e", Placement::OpenedBy(tabs[1]), false);
        assert_eq!(urls(&session), ["b", "c", "e", "d", "a"]);
    }

    #[test]
    fn the_tabs_of_a_split_are_pinned_and_unpinned_together() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[1], tabs[2]);
        session.pin(tabs[2]);
        assert_eq!(urls(&session), ["b", "c", "a"]);
        assert!(
            tabs[1..]
                .iter()
                .all(|tab| session.tab(*tab).is_some_and(|tab| tab.is_pinned()))
        );
        session.unpin(tabs[1]);
        assert_eq!(urls(&session), ["b", "c", "a"]);
        assert!(
            tabs.iter()
                .all(|tab| !session.tab(*tab).is_some_and(|tab| tab.is_pinned()))
        );
        // A split with a private tab is not pinned, as a private tab is not.
        let private = session.open_private("d", Placement::End, true);
        session.unsplit(tabs[1]);
        session.split(tabs[0], private);
        session.pin(tabs[0]);
        assert!(!session.tab(tabs[0]).is_some_and(|tab| tab.is_pinned()));
    }

    #[test]
    fn a_tab_moved_to_another_space_leaves_its_split() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        session.split(tabs[0], tabs[1]);
        session.move_to_space(tabs[1], work);
        assert_eq!(session.split_of(tabs[0]), None);
        assert_eq!(session.shown_tabs(), [tabs[0]]);
    }

    #[test]
    fn a_split_is_resized_within_bounds_and_shared_evenly_when_asked() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        session.split(tabs[0], tabs[1]);
        session.resize_split(tabs[1], &[3., 1.]);
        assert_eq!(shares_of(&session, tabs[0]), [0.75, 0.25]);
        // Not to nothing.
        session.resize_split(tabs[1], &[1., 0.001]);
        let shares = shares_of(&session, tabs[0]);
        assert!(shares[1] > 0.04 && (shares[0] + shares[1] - 1.).abs() < 1e-6);
        // Nor with what is not a share for each.
        session.resize_split(tabs[1], &[1., 0., 1.]);
        session.resize_split(tabs[1], &[1., -1.]);
        assert_eq!(shares_of(&session, tabs[0]), shares);
        session.resize_split(tabs[1], &[1., 1.]);
        assert_eq!(shares_of(&session, tabs[0]), [0.5, 0.5]);
    }

    #[test]
    fn a_split_is_saved_and_comes_back_with_its_shares_and_both_tabs_awake() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[2], tabs[0]);
        session.resize_split(tabs[0], &[0.25, 0.75]);
        session.activate(tabs[0]);

        let snapshot = session.snapshot();
        assert_eq!(snapshot.spaces[0].splits[0].tabs, [1, 2]);
        let restored = Session::restore(snapshot);
        let shown = restored.shown_tabs();
        assert_eq!(
            shown
                .iter()
                .filter_map(|tab| restored.tab(*tab))
                .map(|tab| tab.url())
                .collect::<Vec<_>>(),
            ["c", "a"]
        );
        assert_eq!(restored.active().map(|tab| tab.url()), Some("a"));
        assert_eq!(shares_of(&restored, shown[0]), [0.25, 0.75]);
        // Both are in view, and so both are awake; the other tab is not.
        let awake: Vec<&str> = restored
            .tabs()
            .iter()
            .filter(|tab| tab.is_awake())
            .map(|tab| tab.url())
            .collect();
        assert_eq!(awake, ["c", "a"]);
    }

    #[test]
    fn a_split_with_a_private_tab_is_not_saved() {
        let (mut session, tabs) = session_of(&["a"]);
        let private = session.open_private("b", Placement::End, true);
        assert!(session.split(tabs[0], private));
        assert!(session.snapshot().spaces[0].splits.is_empty());
    }

    #[test]
    fn a_private_window_splits_its_tabs_too() {
        let mut session = Session::private(TabIds::new());
        let first = session.open("a", Placement::End, true);
        let second = session.open(BuiltIn::NewTab.url(), Placement::End, true);
        assert!(session.split(first, second));
        assert_eq!(session.shown_tabs(), [first, second]);
        assert!(session.tab(second).is_some_and(|tab| tab.is_private()));
    }

    #[test]
    fn a_session_saved_before_there_were_splits_has_none() {
        let saved = r#"{
            "spaces": [
                { "name": "Home", "icon": "house",
                  "tabs": [{ "url": "a" }, { "url": "b" }], "active": 1 }
            ],
            "shown": 0
        }"#;
        let snapshot: SessionSnapshot =
            serde_json::from_str(saved).expect("the file of an older version");
        let restored = Session::restore(snapshot);
        assert!(restored.spaces()[0].splits().is_empty());
        assert_eq!(restored.shown_tabs().len(), 1);
        // And none is written.
        let written = serde_json::to_value(restored.snapshot()).expect("written");
        assert!(written["spaces"][0].get("splits").is_none());
    }

    #[test]
    fn a_split_the_file_has_wrong_is_left_out() {
        let saved = r#"{
            "spaces": [
                { "name": "Home", "icon": "house",
                  "tabs": [{ "url": "a", "pinned": true }, { "url": "b" }, { "url": "c" }, { "url": "d" }],
                  "active": 2,
                  "splits": [
                      { "tabs": [0, 1] },
                      { "tabs": [2, 9] },
                      { "tabs": [2] },
                      { "tabs": [2, 2] },
                      { "tabs": [2, 3], "shares": [1, 2, 3], "layout": "rows" },
                      { "tabs": [3, 1] }
                  ] }
            ],
            "shown": 0
        }"#;
        let snapshot: SessionSnapshot =
            serde_json::from_str(saved).expect("the file of another version");
        let restored = Session::restore(snapshot);
        let splits = restored.spaces()[0].splits();
        // Of one kind, there, two and in no other split: one.
        assert_eq!(splits.len(), 1);
        let tabs: Vec<&str> = splits[0]
            .tabs()
            .filter_map(|tab| restored.tab(tab))
            .map(|tab| tab.url())
            .collect();
        assert_eq!(tabs, ["c", "d"]);
        // Shares that are not one for each tab are even.
        assert_eq!(splits[0].shares().collect::<Vec<_>>(), [0.5, 0.5]);
    }

    #[test]
    fn only_the_pinned_tabs_come_back_and_a_split_of_them_with_them() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[0], tabs[1]);
        session.pin(tabs[0]);
        let restored = Session::restore_pinned(session.snapshot());
        assert_eq!(urls(&restored), ["a", "b"]);
        assert_eq!(restored.spaces()[0].splits().len(), 1);
    }
}
