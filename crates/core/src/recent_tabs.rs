//! The tabs in the order the user was last on them, and going through them
//! with the keys, as Ctrl+Tab does.
//!
//! [`RecentTabs`] keeps the order: a tab moves to the front each time it
//! becomes the active one. It knows nothing of the session: it is asked
//! for the order of the tabs it is given, those of the space shown, and
//! forgets the ones that are gone.
//!
//! [`Cycle`] is one going through them: Ctrl is held, each Tab moves one
//! further and Shift+Tab one back, and letting go of Ctrl goes to the tab
//! reached. A quick press goes to the tab the user was on before.

use crate::session::TabId;
use serde::{Deserialize, Serialize};

/// The most tabs remembered: far more than a window holds in practice. A
/// tab past it is as one never been to.
const MOST: usize = 500;

/// The tabs of a window, the one the user was last on first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecentTabs {
    order: Vec<TabId>,
}

impl RecentTabs {
    /// The user is on `tab`: it comes first.
    pub fn saw(&mut self, tab: TabId) {
        if self.order.first() == Some(&tab) {
            return;
        }
        self.order.retain(|had| *had != tab);
        self.order.insert(0, tab);
        self.order.truncate(MOST);
    }

    /// Forgets the tabs that are not among `open`.
    pub fn keep_only(&mut self, open: impl IntoIterator<Item = TabId>) {
        let open: std::collections::HashSet<TabId> = open.into_iter().collect();
        self.order.retain(|tab| open.contains(tab));
    }

    /// `tabs`, given in the order of their list, in the order the user was
    /// last on them: those never been to come last, in the order of the
    /// list.
    pub fn order(&self, tabs: &[TabId]) -> Vec<TabId> {
        let mut ordered: Vec<TabId> = self
            .order
            .iter()
            .filter(|tab| tabs.contains(tab))
            .copied()
            .collect();
        ordered.extend(tabs.iter().filter(|tab| !self.order.contains(tab)));
        ordered
    }
}

/// Where Ctrl+Tab goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CtrlTab {
    /// To the tab the user was on before, and further back while Ctrl is
    /// held, with the list of them shown.
    #[default]
    LastUsed,
    /// To the next tab of the list, as Ctrl+PageDown does.
    NextInList,
}

impl CtrlTab {
    pub const ALL: [CtrlTab; 2] = [CtrlTab::LastUsed, CtrlTab::NextInList];

    pub fn label(self) -> &'static str {
        match self {
            CtrlTab::LastUsed => "Last used tab",
            CtrlTab::NextInList => "Next tab in the list",
        }
    }
}

/// One going through the tabs in the order they were last used, from the
/// first Tab to the moment Ctrl is let go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycle {
    /// The tabs, the one the user was on first, when the cycle began.
    order: Vec<TabId>,
    /// The one reached.
    at: usize,
}

impl Cycle {
    /// Starts going through `order`, the tabs as [`RecentTabs::order`] gives
    /// them, from `active`: one step forward, or back to the tab used
    /// longest ago. `None` when there is nowhere to go.
    pub fn start(order: Vec<TabId>, active: Option<TabId>, back: bool) -> Option<Self> {
        if order.is_empty() {
            return None;
        }
        match active {
            // The active tab is the first: the user is on it, and steps
            // from it.
            Some(active) if order.first() == Some(&active) => {
                if order.len() < 2 {
                    return None;
                }
                let mut cycle = Cycle { order, at: 0 };
                cycle.step(!back);
                Some(cycle)
            }
            // The user is on none of them: a step lands on the first, or
            // back on the last.
            _ => {
                let at = if back { order.len() - 1 } else { 0 };
                Some(Cycle { order, at })
            }
        }
    }

    /// One further, or one back, going around at either end.
    pub fn step(&mut self, forward: bool) {
        let count = self.order.len();
        self.at = if forward {
            (self.at + 1) % count
        } else {
            (self.at + count - 1) % count
        };
    }

    /// Puts the cycle on `tab`, if it is one of its tabs.
    pub fn point_at(&mut self, tab: TabId) {
        if let Some(at) = self.order.iter().position(|had| *had == tab) {
            self.at = at;
        }
    }

    /// The tab reached: the one gone to when Ctrl is let go.
    pub fn reached(&self) -> TabId {
        self.order[self.at]
    }

    /// The tabs, the one the user was on first, and where among them the
    /// cycle is.
    pub fn tabs(&self) -> (&[TabId], usize) {
        (&self.order, self.at)
    }

    /// Takes out the tabs that are no longer open. The cycle stays on the
    /// tab reached, or the one after it when that one went; `None` when no
    /// tab is left.
    pub fn keep_only(mut self, open: &[TabId]) -> Option<Self> {
        let reached = self.reached();
        let before = self.order[..self.at]
            .iter()
            .filter(|tab| !open.contains(tab))
            .count();
        self.order.retain(|tab| open.contains(tab));
        if self.order.is_empty() {
            return None;
        }
        self.at = match self.order.iter().position(|tab| *tab == reached) {
            Some(at) => at,
            None => (self.at - before).min(self.order.len() - 1),
        };
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64) -> TabId {
        TabId::from_u64(id)
    }

    fn tabs(ids: &[u64]) -> Vec<TabId> {
        ids.iter().copied().map(tab).collect()
    }

    #[test]
    fn the_tab_last_seen_comes_first() {
        let mut recent = RecentTabs::default();
        for id in [1, 2, 3, 2] {
            recent.saw(tab(id));
        }
        assert_eq!(recent.order(&tabs(&[1, 2, 3])), tabs(&[2, 3, 1]));
    }

    #[test]
    fn tabs_never_seen_come_last_in_the_order_of_the_list() {
        let mut recent = RecentTabs::default();
        recent.saw(tab(3));
        assert_eq!(recent.order(&tabs(&[1, 2, 3, 4])), tabs(&[3, 1, 2, 4]));
    }

    #[test]
    fn only_the_tabs_asked_about_are_ordered() {
        // Those of another space are not among them.
        let mut recent = RecentTabs::default();
        for id in [1, 7, 2] {
            recent.saw(tab(id));
        }
        assert_eq!(recent.order(&tabs(&[1, 2])), tabs(&[2, 1]));
    }

    #[test]
    fn closed_tabs_are_forgotten() {
        let mut recent = RecentTabs::default();
        for id in [1, 2, 3] {
            recent.saw(tab(id));
        }
        recent.keep_only(tabs(&[1, 3]));
        assert_eq!(recent.order, tabs(&[3, 1]));
    }

    #[test]
    fn a_quick_press_goes_to_the_tab_used_before() {
        let order = tabs(&[4, 2, 9]);
        let cycle = Cycle::start(order, Some(tab(4)), false).expect("a cycle");
        assert_eq!(cycle.reached(), tab(2));
        // Twice in a row goes back and forth between the two.
        let mut recent = RecentTabs::default();
        for id in [9, 2, 4] {
            recent.saw(tab(id));
        }
        recent.saw(cycle.reached());
        let again =
            Cycle::start(recent.order(&tabs(&[2, 4, 9])), Some(tab(2)), false).expect("a cycle");
        assert_eq!(again.reached(), tab(4));
    }

    #[test]
    fn each_tab_goes_further_and_shift_tab_comes_back() {
        let mut cycle = Cycle::start(tabs(&[1, 2, 3]), Some(tab(1)), false).expect("a cycle");
        cycle.step(true);
        assert_eq!(cycle.reached(), tab(3));
        // Around the end, to the tab the user is on.
        cycle.step(true);
        assert_eq!(cycle.reached(), tab(1));
        cycle.step(false);
        assert_eq!(cycle.reached(), tab(3));
    }

    #[test]
    fn shift_first_starts_from_the_tab_used_longest_ago() {
        let cycle = Cycle::start(tabs(&[1, 2, 3]), Some(tab(1)), true).expect("a cycle");
        assert_eq!(cycle.reached(), tab(3));
    }

    #[test]
    fn one_tab_has_nowhere_to_go() {
        assert_eq!(Cycle::start(tabs(&[1]), Some(tab(1)), false), None);
        assert_eq!(Cycle::start(Vec::new(), None, false), None);
    }

    #[test]
    fn with_no_tab_active_the_first_step_lands_on_the_last_used() {
        let cycle = Cycle::start(tabs(&[5, 6]), None, false).expect("a cycle");
        assert_eq!(cycle.reached(), tab(5));
        let back = Cycle::start(tabs(&[5, 6]), None, true).expect("a cycle");
        assert_eq!(back.reached(), tab(6));
        let alone = Cycle::start(tabs(&[5]), None, false).expect("a cycle");
        assert_eq!(alone.reached(), tab(5));
    }

    #[test]
    fn the_pointer_puts_the_cycle_on_a_row() {
        let mut cycle = Cycle::start(tabs(&[1, 2, 3]), Some(tab(1)), false).expect("a cycle");
        cycle.point_at(tab(3));
        assert_eq!(cycle.tabs(), (tabs(&[1, 2, 3]).as_slice(), 2));
        cycle.point_at(tab(8));
        assert_eq!(cycle.reached(), tab(3));
    }

    #[test]
    fn a_tab_closed_during_a_cycle_leaves_it() {
        let mut cycle = Cycle::start(tabs(&[1, 2, 3, 4]), Some(tab(1)), false).expect("a cycle");
        cycle.step(true);
        assert_eq!(cycle.reached(), tab(3));
        // One before it goes: the cycle stays on the same tab.
        let cycle = cycle.keep_only(&tabs(&[1, 3, 4])).expect("a cycle");
        assert_eq!(cycle.reached(), tab(3));
        // The one reached goes: the next takes its place.
        let cycle = cycle.keep_only(&tabs(&[1, 4])).expect("a cycle");
        assert_eq!(cycle.reached(), tab(4));
        // The last one goes: the one before it.
        let cycle = cycle.keep_only(&tabs(&[1])).expect("a cycle");
        assert_eq!(cycle.reached(), tab(1));
        assert_eq!(cycle.keep_only(&[]), None);
    }
}
