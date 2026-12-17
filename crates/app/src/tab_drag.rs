//! Dragging a tab to another position among the tabs.
//!
//! The sidebar and the tab strip both list the tabs along one axis, and both
//! get the same behaviour from here. A list has its tabs in groups, the
//! pinned ones and then the others: the tabs of a group are each as long as
//! the others of it, and a tab is carried only among them. A tab that is
//! pressed and pulled is carried under the pointer, drawn by its list as it
//! looks there. Its place among the others stays, empty, and goes where the
//! tab would land, while the others travel to make that room. Let go, the
//! tab is there. Let go to the side of the list, it is where it was, and so
//! it is when Escape ends the drag ([`cancel`]). A press that pulled the tab
//! nowhere is still a click on it.
//!
//! A list asks for its [`TabDrag`] each time it is drawn and learns from it
//! all it has to draw. Nothing is changed here: what the user let go is
//! reported as an [`Intent`].
//!
//! The drag itself is GPUI's. It tells a press from a pull, draws what is
//! carried at the pointer, and ends when the button is let go, wherever that
//! is. While it lasts it shows no tooltip, and nothing is under the pointer.
//! Tabs are all that is carried in the window.

use crate::shell::{Intent, IntentHandler};
use browser_core::TabId;
use fndn::motion::{self, Timing};
use gpui::{
    AnyElement, App, AppContext as _, Axis, Context, Div, ElementId, Entity, InteractiveElement,
    IntoElement, MouseButton, Pixels, Point, Render, ScrollHandle, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use std::{collections::HashMap, rc::Rc};

/// How far to the side of its list a tab can be carried and still land in it:
/// a hand does not keep to a line.
const REACH: f32 = 24.;

/// Where the tabs of one group are: they follow each other, each as long as
/// the others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Group {
    /// How many tabs the group has.
    pub count: usize,
    /// How far from the start of what is scrolled its first tab starts.
    pub first: f32,
    /// From the start of one tab to the start of the next.
    pub pitch: f32,
}

/// Where the tabs of a list are.
pub struct Slots {
    /// The way the tabs run.
    pub axis: Axis,
    /// What scrolls the tabs: where it is in the window, and how far it is
    /// scrolled.
    pub scroll: ScrollHandle,
    /// The groups the tabs are in, in the order of the tabs. A group may
    /// have no tab.
    pub groups: Vec<Group>,
}

impl Slots {
    /// The position among the tabs at which the tab at `from` would land
    /// when it is carried with its corner at `corner` by a pointer at
    /// `pointer`. None when the pointer is too far to the side of the list.
    fn landing(&self, corner: Point<Pixels>, pointer: Point<Pixels>, from: usize) -> Option<usize> {
        let list = self.scroll.bounds();
        let scrolled = self.scroll.offset();
        let (along, aside, breadth) = match self.axis {
            Axis::Vertical => (
                corner.y - list.top() - scrolled.y,
                pointer.x - list.left(),
                list.size.width,
            ),
            Axis::Horizontal => (
                corner.x - list.left() - scrolled.x,
                pointer.y - list.top(),
                list.size.height,
            ),
        };
        within_reach(f32::from(aside), f32::from(breadth))
            .then(|| landing_in(&self.groups, from, f32::from(along)))
    }

    /// Whether the tab at `from`, carried with its corner at `corner`, is
    /// away from its own place.
    fn away(&self, corner: Point<Pixels>, from: usize) -> bool {
        let list = self.scroll.bounds();
        let scrolled = self.scroll.offset();
        let along = match self.axis {
            Axis::Vertical => corner.y - list.top() - scrolled.y,
            Axis::Horizontal => corner.x - list.left() - scrolled.x,
        };
        away_in(&self.groups, from, f32::from(along))
    }
}

/// Whether a tab carried `along` its list is away from its own place at
/// `from`: its middle is no longer over it. A tab at the end of its group
/// lands where it was however far past the end it is carried, and was
/// carried all the same.
fn away_in(groups: &[Group], from: usize, along: f32) -> bool {
    let Some((index, first)) = group_of(groups, from) else {
        return false;
    };
    let group = groups[index];
    let own = group.first + (from - first) as f32 * group.pitch;
    (along - own).abs() > group.pitch / 2.
}

/// Whether a pointer `aside` from the near side of a list `breadth` wide is
/// over the list or within reach of it.
fn within_reach(aside: f32, breadth: f32) -> bool {
    (-REACH..=breadth + REACH).contains(&aside)
}

/// The group the tab at `position` is in: which of `groups`, and the
/// position of its first tab. None when there is no tab at that position.
fn group_of(groups: &[Group], position: usize) -> Option<(usize, usize)> {
    let mut first = 0;
    for (index, group) in groups.iter().enumerate() {
        if position < first + group.count {
            return Some((index, first));
        }
        first += group.count;
    }
    None
}

/// The position among the tabs at which the tab at `from` would land when
/// its start is `along` from the start of what is scrolled: that of the tab
/// of its own group its middle is over. Carried past an end of its group, it
/// lands at that end, however far into the next group it is.
fn landing_in(groups: &[Group], from: usize, along: f32) -> usize {
    let Some((index, first)) = group_of(groups, from) else {
        return from;
    };
    let group = groups[index];
    let middle = along - group.first + group.pitch / 2.;
    first + position_at(middle, group.pitch, group.count)
}

/// The position, among `count` tabs `pitch` apart, of the one whose middle
/// is `middle` from the start of the first: that of the tab its middle is
/// over. Before the first tab it is the first position, past the last the
/// last.
fn position_at(middle: f32, pitch: f32, count: usize) -> usize {
    if pitch <= 0. {
        return 0;
    }
    // The cast keeps to the positions there are: none is before the first.
    ((middle / pitch).floor() as usize).min(count.saturating_sub(1))
}

/// Moves the tab at position `from` to position `to` among `items`.
/// Positions count the items that are tabs: one that is none, a tab on its
/// way out for instance, keeps its neighbours.
fn rearrange<T>(items: &mut Vec<T>, is_tab: impl Fn(&T) -> bool, from: usize, to: usize) {
    let tabs: Vec<usize> = (0..items.len())
        .filter(|index| is_tab(&items[*index]))
        .collect();
    if let (Some(from), Some(to)) = (tabs.get(from), tabs.get(to)) {
        // The tab takes the place of the one that was there, which comes
        // after it when the tab moved earlier and before it otherwise.
        let item = items.remove(*from);
        items.insert(*to, item);
    }
}

/// Whether a tab is in another group than it was: one that was in `before`
/// and still is in `after`. A tab that came or went changed no group.
fn regrouped(before: &HashMap<TabId, usize>, after: &HashMap<TabId, usize>) -> bool {
    after
        .iter()
        .any(|(tab, group)| before.get(tab).is_some_and(|was| was != group))
}

/// Whether the tabs travel to their places on a frame, and are not there at
/// once. They do while a tab is carried, to make room where it would land.
/// They do on the frame after it was `held`, to go where letting it go
/// leaves them, and when the pointer had one of them `regrouped`, pinned or
/// unpinned. What a key did is there at once: that is `instant`, which says
/// nothing of a drag under way, a key pressed before it having been the
/// last the shell heard of.
fn travels(held: bool, dragging: bool, regrouped: bool, instant: bool) -> bool {
    (held && dragging) || ((held || regrouped) && !instant)
}

/// Whether a tab is carried, in a list of the window.
pub fn in_progress(cx: &App) -> bool {
    cx.has_active_drag()
}

/// Ends the drag in progress with nothing asked for: the tab that was
/// carried is where it was, and the others go back to their places. Says
/// whether there was a drag to end. The button that is still held does
/// nothing more: neither a click when it is let go, nor another drag.
pub fn cancel(window: &mut Window, cx: &mut App) -> bool {
    cx.stop_active_drag(window)
}

/// The tab a drag carries: what GPUI's drag holds.
struct DraggedTab(TabId);

/// Draws a tab as it is carried: its list knows how it looks there.
type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The tab under the pointer while it is carried, as its list draws it.
struct CarriedTab {
    draw: Draw,
}

impl Render for CarriedTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.draw)(window, cx)
    }
}

/// What a list keeps of a drag from one frame to the next.
#[derive(Default)]
struct Kept {
    held: Option<Held>,
    /// The group each tab was in when the list was last drawn.
    groups: HashMap<TabId, usize>,
}

/// A tab the pointer holds.
struct Held {
    tab: TabId,
    /// Where on the tab the pointer took it, from the tab's corner.
    grip: Point<Pixels>,
    /// It was carried away from its place, even if it is back there: letting
    /// it go is no longer a click.
    strayed: bool,
}

/// The tab a drag carries, as its list is to draw it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Carried {
    tab: TabId,
    /// Its position among the tabs, and the one it would land at.
    from: usize,
    to: usize,
    strayed: bool,
}

impl Carried {
    /// What letting the tab go asks for.
    fn release(self) -> Option<Intent> {
        if self.to != self.from {
            Some(Intent::MoveTab(self.tab, self.to))
        } else if self.strayed {
            None
        } else {
            // A hand that shook on the press pulled the tab nowhere: it
            // clicked.
            Some(Intent::Activate(self.tab))
        }
    }
}

/// The drag of one list of tabs, as it stands on this frame.
pub struct TabDrag {
    kept: Entity<Kept>,
    carried: Option<Carried>,
    /// The tabs travel to their places: see [`travels`].
    travelling: bool,
}

impl TabDrag {
    /// The drag of the list named `key`, which lists `tabs` in this order
    /// and has them at `slots`. `instant` says that the user last pressed a
    /// key: what it did to the tabs is there at once.
    pub fn of(
        key: impl Into<ElementId>,
        tabs: &[TabId],
        slots: &Slots,
        instant: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let kept = window.use_keyed_state(key, cx, |_, _| Kept::default());
        let dragging = in_progress(cx);
        let pointer = window.mouse_position();
        let groups: HashMap<TabId, usize> = tabs
            .iter()
            .enumerate()
            .filter_map(|(position, tab)| Some((*tab, group_of(&slots.groups, position)?.0)))
            .collect();
        let (carried, travelling) = kept.update(cx, |kept, _| {
            let travelling = travels(
                kept.held.is_some(),
                dragging,
                regrouped(&kept.groups, &groups),
                instant,
            );
            kept.groups = groups;
            // GPUI ended the drag: the tab was let go away from the list, or
            // Escape put it back.
            if !dragging {
                kept.held = None;
            }
            let carried = kept.held.as_mut().and_then(|held| {
                // A tab that closed while it was carried lands nowhere.
                let from = tabs.iter().position(|tab| *tab == held.tab)?;
                let corner = pointer - held.grip;
                let to = slots.landing(corner, pointer, from);
                held.strayed |= to != Some(from) || slots.away(corner, from);
                Some(Carried {
                    tab: held.tab,
                    from,
                    to: to.unwrap_or(from),
                    strayed: held.strayed,
                })
            });
            (carried, travelling)
        });
        Self {
            kept,
            carried,
            travelling,
        }
    }

    /// Whether a tab of the list is carried.
    pub fn is_on(&self) -> bool {
        self.carried.is_some()
    }

    /// Whether `tab` is the one carried: it is under the pointer, and its
    /// place in the list is drawn empty.
    pub fn carries(&self, tab: TabId) -> bool {
        self.carried.is_some_and(|carried| carried.tab == tab)
    }

    /// Puts the carried tab where it would land among `items`, which are in
    /// the order of the tabs. `id` names the tab of an item, and gives none
    /// for an item that is no tab of the list any more: one on its way out.
    pub fn arrange<T>(&self, items: &mut Vec<T>, id: impl Fn(&T) -> Option<TabId>) {
        if let Some(carried) = self.carried {
            rearrange(items, |item| id(item).is_some(), carried.from, carried.to);
        }
    }

    /// How far from its place a tab is to be drawn, when its place is `place`
    /// along the list. A tab travels to its place while a drag moves the
    /// tabs about, and when the pointer had one pinned or unpinned. The rest
    /// of the time it is there at once: moved, pinned or unpinned from the
    /// keyboard, or following the tabs that come and go before it.
    pub fn offset(
        &self,
        key: impl Into<ElementId>,
        place: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> f32 {
        let timing = if self.travelling {
            Timing::MOVE
        } else {
            Timing::NONE
        };
        motion::follow(key, place, timing, window, cx) - place
    }

    /// What `tab` is dragged by, to lay over it as its last child: all of
    /// the tab but `spared` at its end, where a press is its close button's.
    /// `draw` draws the tab as it is carried under the pointer.
    pub fn grip(
        &self,
        key: impl Into<ElementId>,
        tab: TabId,
        spared: f32,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Stateful<Div> {
        let kept = self.kept.clone();
        let draw: Draw = Rc::new(draw);
        div()
            .id(key)
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(px(spared))
            // The pointer keeps this shape while it carries the tab.
            .cursor_pointer()
            // GPUI calls this once, when the press becomes a pull.
            .on_drag(DraggedTab(tab), move |dragged, grip, _, cx| {
                let held = Held {
                    tab: dragged.0,
                    grip,
                    strayed: false,
                };
                kept.update(cx, |kept, cx| {
                    kept.held = Some(held);
                    cx.notify();
                });
                let draw = draw.clone();
                cx.new(|_| CarriedTab { draw })
            })
    }

    /// Has `list`, which holds the tabs, take the tab that is let go over it
    /// or within reach of it, and report what that asks for.
    pub fn landing_on<E: InteractiveElement>(&self, list: E, on_intent: IntentHandler) -> E {
        let kept = self.kept.clone();
        let carried = self.carried;
        let let_go = Rc::new(move |window: &mut Window, cx: &mut App| {
            // A button let go with no tab of this list carried is not ours.
            let Some(held) = kept.update(cx, |kept, _| kept.held.take()) else {
                return;
            };
            let asked = match carried.filter(|carried| carried.tab == held.tab) {
                Some(carried) => carried.release(),
                // Let go before a frame was drawn with the tab carried: the
                // press hardly moved.
                None => Some(Intent::Activate(held.tab)),
            };
            if let Some(intent) = asked {
                on_intent(intent, window, cx);
            }
        });
        // Over the list GPUI reports a drop. Beside it the drag ends with
        // the button let go, which is all GPUI tells of it.
        list.on_drop::<DraggedTab>({
            let let_go = let_go.clone();
            move |_, window, cx| let_go(window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, {
            let kept = self.kept.clone();
            move |_, window, cx| {
                if in_progress(cx) {
                    let_go(window, cx);
                } else {
                    // The drag was ended before the button was let go, by
                    // Escape: letting go asks for nothing more.
                    kept.update(cx, |kept, _| kept.held = None);
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_lands_at_the_position_its_middle_is_over() {
        // Five rows of 32 a pixel apart.
        assert_eq!(position_at(16., 33., 5), 0);
        assert_eq!(position_at(32.9, 33., 5), 0);
        assert_eq!(position_at(33., 33., 5), 1);
        assert_eq!(position_at(100., 33., 5), 3);
        assert_eq!(position_at(164., 33., 5), 4);
    }

    #[test]
    fn a_tab_carried_past_an_end_of_the_tabs_lands_at_that_end() {
        assert_eq!(position_at(-40., 33., 5), 0);
        assert_eq!(position_at(165., 33., 5), 4);
        assert_eq!(position_at(4000., 33., 5), 4);
        // A tab alone has one position to be at.
        assert_eq!(position_at(90., 33., 1), 0);
        // Tabs with no room at all are all at the start.
        assert_eq!(position_at(90., 0., 5), 0);
    }

    #[test]
    fn a_tab_lands_in_its_list_from_within_reach_of_it() {
        // A strip 26 high: the pointer over it, and a little off it.
        assert!(within_reach(0., 26.));
        assert!(within_reach(13., 26.));
        assert!(within_reach(-REACH, 26.));
        assert!(within_reach(26. + REACH, 26.));
        assert!(!within_reach(-REACH - 1., 26.));
        assert!(!within_reach(27. + REACH, 26.));
    }

    /// A column of rows of 32 a pixel apart under one more row: two pinned
    /// ones, a rule that takes 8, then three others.
    const COLUMN: [Group; 2] = [
        Group {
            count: 2,
            first: 33.,
            pitch: 33.,
        },
        Group {
            count: 3,
            first: 107.,
            pitch: 33.,
        },
    ];

    /// A row of tabs two pixels apart: two pinned ones 36 wide, then three
    /// others 120 wide.
    const ROW: [Group; 2] = [
        Group {
            count: 2,
            first: 0.,
            pitch: 38.,
        },
        Group {
            count: 3,
            first: 76.,
            pitch: 122.,
        },
    ];

    #[test]
    fn a_tab_belongs_to_the_group_its_position_is_in() {
        assert_eq!(group_of(&COLUMN, 0), Some((0, 0)));
        assert_eq!(group_of(&COLUMN, 1), Some((0, 0)));
        assert_eq!(group_of(&COLUMN, 2), Some((1, 2)));
        assert_eq!(group_of(&COLUMN, 4), Some((1, 2)));
        assert_eq!(group_of(&COLUMN, 5), None);
        // A group without tabs has no position.
        let others_only = [Group { count: 0, ..ROW[0] }, ROW[1]];
        assert_eq!(group_of(&others_only, 0), Some((1, 0)));
    }

    #[test]
    fn a_tab_lands_where_it_is_when_it_is_carried_nowhere() {
        // Each tab at its own place lands at its own position.
        for (position, along) in [(0, 33.), (1, 66.), (2, 107.), (3, 140.), (4, 173.)] {
            assert_eq!(landing_in(&COLUMN, position, along), position);
        }
        for (position, along) in [(0, 0.), (1, 38.), (2, 76.), (3, 198.), (4, 320.)] {
            assert_eq!(landing_in(&ROW, position, along), position);
        }
    }

    #[test]
    fn a_tab_lands_among_the_tabs_of_its_group_past_what_stands_between_the_groups() {
        // The second of the others, in a column: over the first of them once
        // its middle is past that one's end.
        assert_eq!(landing_in(&COLUMN, 3, 124.), 3);
        assert_eq!(landing_in(&COLUMN, 3, 123.), 2);
        // And over the last once its middle is in it.
        assert_eq!(landing_in(&COLUMN, 3, 156.), 3);
        assert_eq!(landing_in(&COLUMN, 3, 157.), 4);
        // The first pinned row, over the second.
        assert_eq!(landing_in(&COLUMN, 0, 49.), 0);
        assert_eq!(landing_in(&COLUMN, 0, 50.), 1);
    }

    #[test]
    fn a_tab_carried_past_the_end_of_its_group_is_away_from_its_place() {
        // The last pinned row lands where it was, and was carried all the
        // same: letting it go there is no click.
        assert_eq!(landing_in(&COLUMN, 1, 173.), 1);
        assert!(away_in(&COLUMN, 1, 173.));
        assert!(away_in(&COLUMN, 1, 83.));
        assert!(away_in(&COLUMN, 2, 20.));
        // A hand that shook on the press carried it nowhere.
        assert!(!away_in(&COLUMN, 1, 66.));
        assert!(!away_in(&COLUMN, 1, 80.));
        assert!(!away_in(&COLUMN, 1, 52.));
    }

    #[test]
    fn a_tab_carried_into_the_other_group_lands_at_the_end_of_its_own() {
        // A pinned row carried down among the others, and past them all.
        assert_eq!(landing_in(&COLUMN, 0, 140.), 1);
        assert_eq!(landing_in(&COLUMN, 1, 4000.), 1);
        // One of the others carried up among the pinned rows, and over the
        // row above them all.
        assert_eq!(landing_in(&COLUMN, 4, 66.), 2);
        assert_eq!(landing_in(&COLUMN, 3, 0.), 2);
        assert_eq!(landing_in(&COLUMN, 2, -500.), 2);
        // The same along a row, where the groups differ in length.
        assert_eq!(landing_in(&ROW, 1, 320.), 1);
        assert_eq!(landing_in(&ROW, 4, 0.), 2);
    }

    #[test]
    fn narrow_tabs_and_wide_ones_each_land_by_their_own_length() {
        // A pinned tab 36 wide is over its neighbour after 19 pixels.
        assert_eq!(landing_in(&ROW, 0, 18.), 0);
        assert_eq!(landing_in(&ROW, 0, 19.), 1);
        // One of the others, 120 wide, after 61.
        assert_eq!(landing_in(&ROW, 2, 76. + 60.), 2);
        assert_eq!(landing_in(&ROW, 2, 76. + 61.), 3);
        // Carried back, its middle has to be in the tab before it.
        assert_eq!(landing_in(&ROW, 4, 320. - 61.), 4);
        assert_eq!(landing_in(&ROW, 4, 320. - 62.), 3);
    }

    #[test]
    fn the_only_tab_of_its_group_has_one_position_to_land_at() {
        let groups = [Group { count: 1, ..ROW[0] }, ROW[1]];
        assert_eq!(landing_in(&groups, 0, 400.), 0);
        assert_eq!(landing_in(&groups, 0, -400.), 0);
        // A position there is no tab at lands where it is.
        assert_eq!(landing_in(&groups, 9, 100.), 9);
    }

    fn rearranged(items: &[i32], from: usize, to: usize) -> Vec<i32> {
        let mut items = items.to_vec();
        // The negative ones are tabs on their way out.
        rearrange(&mut items, |item| *item >= 0, from, to);
        items
    }

    #[test]
    fn a_carried_tab_takes_the_position_it_would_land_at() {
        assert_eq!(rearranged(&[0, 1, 2, 3], 0, 2), [1, 2, 0, 3]);
        assert_eq!(rearranged(&[0, 1, 2, 3], 3, 0), [3, 0, 1, 2]);
        assert_eq!(rearranged(&[0, 1, 2, 3], 1, 1), [0, 1, 2, 3]);
        assert_eq!(rearranged(&[0, 1, 2, 3], 1, 3), [0, 2, 3, 1]);
        // A position there is no tab at changes nothing.
        assert_eq!(rearranged(&[0, 1, 2, 3], 1, 4), [0, 1, 2, 3]);
    }

    #[test]
    fn positions_do_not_count_the_tabs_on_their_way_out() {
        // The third tab goes first, the last goes second.
        assert_eq!(rearranged(&[0, -1, 1, 2], 2, 0), [2, 0, -1, 1]);
        assert_eq!(rearranged(&[0, -1, 1, 2], 2, 1), [0, -1, 2, 1]);
        // The first goes last, past the one that leaves.
        assert_eq!(rearranged(&[0, -1, 1, 2], 0, 2), [-1, 1, 2, 0]);
    }

    fn carried(from: usize, to: usize, strayed: bool) -> Carried {
        Carried {
            tab: TabId::from_u64(7),
            from,
            to,
            strayed,
        }
    }

    #[test]
    fn a_tab_let_go_at_another_position_is_moved_there() {
        let tab = TabId::from_u64(7);
        assert_eq!(carried(1, 3, true).release(), Some(Intent::MoveTab(tab, 3)));
        assert_eq!(carried(2, 0, true).release(), Some(Intent::MoveTab(tab, 0)));
    }

    #[test]
    fn a_press_that_pulled_the_tab_nowhere_is_a_click_on_it() {
        let tab = TabId::from_u64(7);
        assert_eq!(carried(2, 2, false).release(), Some(Intent::Activate(tab)));
    }

    #[test]
    fn a_tab_brought_back_to_its_place_stays_as_it_was() {
        assert_eq!(carried(2, 2, true).release(), None);
    }

    fn grouping(groups: &[(u64, usize)]) -> HashMap<TabId, usize> {
        groups
            .iter()
            .map(|(tab, group)| (TabId::from_u64(*tab), *group))
            .collect()
    }

    #[test]
    fn a_tab_that_is_pinned_or_unpinned_is_in_another_group() {
        let before = grouping(&[(1, 0), (2, 1), (3, 1)]);
        assert!(regrouped(&before, &grouping(&[(1, 0), (3, 0), (2, 1)])));
        assert!(regrouped(&before, &grouping(&[(1, 1), (2, 1), (3, 1)])));
        assert!(!regrouped(&before, &before));
    }

    #[test]
    fn tabs_that_come_and_go_change_no_group() {
        let before = grouping(&[(1, 0), (2, 1)]);
        // One opens, one closes, and the first time nothing was anywhere.
        assert!(!regrouped(&before, &grouping(&[(1, 0), (2, 1), (3, 1)])));
        assert!(!regrouped(&before, &grouping(&[(2, 1)])));
        assert!(!regrouped(&HashMap::new(), &before));
    }

    #[test]
    fn the_tabs_travel_while_one_is_carried_whatever_was_pressed_last() {
        assert!(travels(true, true, false, false));
        // A key pressed before the drag says nothing of it.
        assert!(travels(true, true, false, true));
    }

    #[test]
    fn the_tabs_travel_to_where_a_tab_let_go_leaves_them() {
        assert!(travels(true, false, false, false));
        // Nothing was carried, nothing changed: they are where they are.
        assert!(!travels(false, false, false, false));
        assert!(!travels(false, true, false, false));
    }

    #[test]
    fn a_tab_put_back_by_a_key_is_back_at_once() {
        assert!(!travels(true, false, false, true));
    }

    #[test]
    fn the_tabs_travel_when_the_pointer_had_one_pinned_and_not_when_a_key_did() {
        assert!(travels(false, false, true, false));
        assert!(!travels(false, false, true, true));
    }
}
