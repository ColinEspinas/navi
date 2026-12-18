//! The tabs the user picked out together, to act on at once: see
//! [`TabSelection`].
//!
//! A click with `Ctrl` held (`Cmd` on a Mac) adds a tab to the selection or
//! takes it out, and one with `Shift` held picks the tabs from the last one
//! clicked to that one, in the order the list shows them. A plain click
//! leaves the selection, as Escape does. A selection starts with the active
//! tab, as in Arc: the first tab picked with `Ctrl` is picked beside it.
//!
//! It is the window's, of the space it shows: not kept, it drops the tabs
//! that are no longer listed (closed, gone to another space, made a
//! favorite, hidden in a closed folder), and it is left when another space
//! is shown. It is never of the active tab alone: one tab is no selection.

use crate::{SpaceId, TabId};

/// How a tab was clicked, as the keys held say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// With no key held: the tab is gone to, and the selection left.
    Only,
    /// With `Ctrl` (`Cmd` on a Mac): the tab joins the selection, or
    /// leaves it.
    Toggle,
    /// With `Shift`: the tabs from the anchor to this one are the
    /// selection.
    Range,
    /// With both: the tabs from the anchor to this one join it.
    AddRange,
}

impl Pick {
    /// The pick of a click with `secondary` (`Ctrl`, or `Cmd` on a Mac)
    /// and `shift` held or not.
    pub fn held(secondary: bool, shift: bool) -> Self {
        match (secondary, shift) {
            (false, false) => Pick::Only,
            (true, false) => Pick::Toggle,
            (false, true) => Pick::Range,
            (true, true) => Pick::AddRange,
        }
    }
}

/// The tabs picked out together in a window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabSelection {
    /// The tabs picked, in the order they were.
    tabs: Vec<TabId>,
    /// The tab a range starts from: the last one clicked plainly or with
    /// `Ctrl`.
    anchor: Option<TabId>,
    /// The space the tabs are of.
    space: Option<SpaceId>,
}

impl TabSelection {
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn contains(&self, tab: TabId) -> bool {
        self.tabs.contains(&tab)
    }

    /// Leaves the selection: no tab is picked. The anchor stays.
    pub fn clear(&mut self) {
        self.tabs.clear();
        self.space = None;
    }

    /// The tab `tab` was clicked as `pick` says, among the tabs listed in
    /// `order` of the space `space`, whose active tab is `active`. A tab
    /// that is not listed picks nothing; a plain click leaves the
    /// selection and anchors the next range at that tab.
    pub fn pick(
        &mut self,
        tab: TabId,
        pick: Pick,
        order: &[TabId],
        active: Option<TabId>,
        space: SpaceId,
    ) {
        if self.space != Some(space) {
            self.clear();
        }
        if !order.contains(&tab) {
            return;
        }
        match pick {
            Pick::Only => {
                self.clear();
                self.anchor = Some(tab);
                return;
            }
            Pick::Toggle => {
                // The first tab picked is picked beside the active one.
                if self.tabs.is_empty()
                    && let Some(active) = active.filter(|active| order.contains(active))
                {
                    self.tabs.push(active);
                }
                match self.tabs.iter().position(|picked| *picked == tab) {
                    Some(at) => {
                        self.tabs.remove(at);
                    }
                    None => self.tabs.push(tab),
                }
                self.anchor = Some(tab);
            }
            Pick::Range | Pick::AddRange => {
                // From the anchor, or the active tab when the anchor is not
                // listed (closed, or hidden in a closed folder).
                let from = [self.anchor, active]
                    .into_iter()
                    .flatten()
                    .find_map(|from| order.iter().position(|listed| *listed == from));
                let to = order.iter().position(|listed| *listed == tab);
                let (Some(from), Some(to)) = (from.or(to), to) else {
                    return;
                };
                let range = &order[from.min(to)..=from.max(to)];
                if pick == Pick::Range {
                    self.tabs.clear();
                }
                for tab in range {
                    if !self.tabs.contains(tab) {
                        self.tabs.push(*tab);
                    }
                }
                // The anchor stays, for the next range to start there.
                self.anchor = Some(order[from]);
            }
        }
        self.space = Some(space);
        self.settle(active);
    }

    /// Keeps the selection to the tabs listed in `order`, of the space
    /// `space` shown, whose active tab is `active`: it is left when another
    /// space is shown.
    pub fn keep(&mut self, order: &[TabId], active: Option<TabId>, space: SpaceId) {
        if self.space.is_some_and(|picked| picked != space) {
            self.clear();
        }
        self.tabs.retain(|tab| order.contains(tab));
        if self.anchor.is_some_and(|anchor| !order.contains(&anchor)) {
            self.anchor = None;
        }
        self.settle(active);
    }

    /// A selection of the active tab alone, or of nothing, is none.
    fn settle(&mut self, active: Option<TabId>) {
        if self.tabs.iter().all(|tab| Some(*tab) == active) {
            self.clear();
        }
    }

    /// The tabs picked, in the order of `order`, the tabs as the list shows
    /// them.
    pub fn in_order(&self, order: &[TabId]) -> Vec<TabId> {
        order
            .iter()
            .filter(|tab| self.tabs.contains(tab))
            .copied()
            .collect()
    }

    /// The tabs something done to `tab` is done to: the selection, in the
    /// order of `order`, when `tab` is among two tabs picked or more; `None`
    /// when it is done to `tab` alone.
    pub fn covering(&self, tab: TabId, order: &[TabId]) -> Option<Vec<TabId>> {
        if !self.contains(tab) {
            return None;
        }
        let tabs = self.in_order(order);
        (tabs.len() >= 2).then_some(tabs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tabs(count: u64) -> Vec<TabId> {
        (1..=count).map(TabId::from_u64).collect()
    }

    /// The space shown, and another.
    fn spaces() -> (SpaceId, SpaceId) {
        let mut session = crate::Session::new();
        let other = session
            .add_space("Work", crate::SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        (session.shown_space_id(), other)
    }

    fn space() -> SpaceId {
        spaces().0
    }

    #[test]
    fn keys_held_say_how_a_tab_is_picked() {
        assert_eq!(Pick::held(false, false), Pick::Only);
        assert_eq!(Pick::held(true, false), Pick::Toggle);
        assert_eq!(Pick::held(false, true), Pick::Range);
        assert_eq!(Pick::held(true, true), Pick::AddRange);
    }

    #[test]
    fn the_first_tab_picked_is_picked_beside_the_active_one() {
        let order = tabs(5);
        let mut selection = TabSelection::default();
        selection.pick(order[3], Pick::Toggle, &order, Some(order[0]), space());
        assert_eq!(selection.in_order(&order), [order[0], order[3]]);
        // Another joins, and one picked again leaves.
        selection.pick(order[2], Pick::Toggle, &order, Some(order[0]), space());
        assert_eq!(selection.in_order(&order), [order[0], order[2], order[3]]);
        selection.pick(order[3], Pick::Toggle, &order, Some(order[0]), space());
        assert_eq!(selection.in_order(&order), [order[0], order[2]]);
        // The active tab leaves as any other.
        selection.pick(order[0], Pick::Toggle, &order, Some(order[0]), space());
        assert_eq!(selection.in_order(&order), [order[2]]);
    }

    #[test]
    fn the_active_tab_alone_is_no_selection() {
        let order = tabs(3);
        let mut selection = TabSelection::default();
        // Picking the active tab picks nothing more than it.
        selection.pick(order[0], Pick::Toggle, &order, Some(order[0]), space());
        assert!(selection.is_empty());
        // The second tab let go of, the active one is left alone.
        selection.pick(order[1], Pick::Toggle, &order, Some(order[0]), space());
        selection.pick(order[1], Pick::Toggle, &order, Some(order[0]), space());
        assert!(selection.is_empty());
        // With no active tab listed, one tab picked is a selection.
        selection.pick(order[1], Pick::Toggle, &order, None, space());
        assert_eq!(selection.in_order(&order), [order[1]]);
    }

    #[test]
    fn a_range_goes_from_the_last_tab_clicked_in_the_order_listed() {
        let order = tabs(6);
        let mut selection = TabSelection::default();
        selection.pick(order[1], Pick::Only, &order, Some(order[1]), space());
        selection.pick(order[4], Pick::Range, &order, Some(order[1]), space());
        assert_eq!(selection.in_order(&order), order[1..=4]);
        // Upwards from the same anchor, the range replaces the last.
        selection.pick(order[0], Pick::Range, &order, Some(order[1]), space());
        assert_eq!(selection.in_order(&order), order[0..=1]);
        // A tab picked with Ctrl anchors the next range.
        selection.pick(order[5], Pick::Toggle, &order, Some(order[1]), space());
        selection.pick(order[3], Pick::AddRange, &order, Some(order[1]), space());
        assert_eq!(
            selection.in_order(&order),
            [order[0], order[1], order[3], order[4], order[5]]
        );
    }

    #[test]
    fn a_range_with_no_anchor_starts_at_the_active_tab() {
        let order = tabs(5);
        let mut selection = TabSelection::default();
        selection.pick(order[4], Pick::Range, &order, Some(order[2]), space());
        assert_eq!(selection.in_order(&order), order[2..=4]);
        // An anchor no longer listed gives way to the active tab.
        let mut selection = TabSelection::default();
        selection.pick(order[0], Pick::Only, &order, Some(order[0]), space());
        let fewer = &order[1..];
        selection.pick(order[3], Pick::Range, fewer, Some(order[2]), space());
        assert_eq!(selection.in_order(&order), order[2..=3]);
    }

    #[test]
    fn a_plain_click_leaves_the_selection() {
        let order = tabs(4);
        let mut selection = TabSelection::default();
        selection.pick(order[2], Pick::Toggle, &order, Some(order[0]), space());
        selection.pick(order[3], Pick::Only, &order, Some(order[0]), space());
        assert!(selection.is_empty());
        // And anchors the next range there.
        selection.pick(order[1], Pick::Range, &order, Some(order[3]), space());
        assert_eq!(selection.in_order(&order), order[1..=3]);
    }

    #[test]
    fn tabs_that_are_no_longer_listed_leave_it_and_another_space_leaves_it_all() {
        let order = tabs(5);
        let mut selection = TabSelection::default();
        selection.pick(order[0], Pick::Only, &order, Some(order[0]), space());
        selection.pick(order[3], Pick::Range, &order, Some(order[0]), space());
        // The second tab closes.
        let fewer: Vec<TabId> = order
            .iter()
            .copied()
            .filter(|tab| *tab != order[1])
            .collect();
        selection.keep(&fewer, Some(order[0]), space());
        assert_eq!(selection.in_order(&order), [order[0], order[2], order[3]]);
        // All but the active one go: nothing is left.
        selection.keep(&[order[0], order[4]], Some(order[0]), space());
        assert!(selection.is_empty());
        // Another space shown leaves it.
        selection.pick(order[4], Pick::Toggle, &order, Some(order[0]), space());
        assert_eq!(selection.len(), 2);
        selection.keep(&order, Some(order[0]), spaces().1);
        assert!(selection.is_empty());
    }

    #[test]
    fn what_is_done_to_a_tab_picked_is_done_to_all_of_them() {
        let order = tabs(5);
        let mut selection = TabSelection::default();
        selection.pick(order[3], Pick::Toggle, &order, Some(order[1]), space());
        assert_eq!(
            selection.covering(order[3], &order),
            Some(vec![order[1], order[3]])
        );
        assert_eq!(
            selection.covering(order[1], &order),
            Some(vec![order[1], order[3]])
        );
        // A tab that is not picked is acted on alone.
        assert_eq!(selection.covering(order[0], &order), None);
        // One tab picked is acted on alone.
        let mut one = TabSelection::default();
        one.pick(order[2], Pick::Toggle, &order, None, space());
        assert_eq!(one.covering(order[2], &order), None);
    }

    #[test]
    fn a_tab_that_is_not_listed_is_not_picked() {
        let order = tabs(3);
        let mut selection = TabSelection::default();
        selection.pick(
            TabId::from_u64(40),
            Pick::Toggle,
            &order,
            Some(order[0]),
            space(),
        );
        assert!(selection.is_empty());
    }
}
