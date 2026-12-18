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
//! A list with more tabs than it has room for scrolls under a tab that is
//! carried near an end of that room, or past it: the faster the nearer, until
//! that end of the tabs is in sight. The tab then lands among the tabs that
//! came into sight. A tab taken near an end scrolls nothing until it is
//! carried nearer still.
//!
//! A list asks for its [`TabDrag`] each time it is drawn and learns from it
//! all it has to draw. Nothing is changed here: what the user let go is
//! reported as an [`Intent`].
//!
//! Links dragged onto a list from a page or another program land between
//! its tabs: the list draws a line where they would open ([`link_line`]),
//! and they open there as tabs that are not pinned ([`Slots::link_landing`]).
//!
//! Something other than a list may take a carried tab too: the mark of a
//! space takes it to that space ([`taking`]), and the favorites make it
//! one of them. A favorite is carried from the favorites ([`carry`]) and
//! let go in a list, it leaves them for the tabs of the space shown, where
//! links let go there would open. The list, let go beside, puts
//! the tab back in its place, and the tab then goes. The tab carried is
//! drawn over what would take it, so it turns faint there, showing what is
//! under it lit.
//!
//! The drag itself is GPUI's. It tells a press from a pull, draws what is
//! carried at the pointer, and ends when the button is let go, wherever that
//! is. While it lasts it shows no tooltip, and nothing is under the pointer.
//! Tabs are all that is carried in the window.

use crate::{
    favorites_grid::FavoriteAsk,
    shell::{Intent, IntentHandler},
};
use browser_core::{FolderId, TabId};
use fndn::{
    ActiveTheme as _,
    motion::{self, Timing},
};
use gpui::{
    AnyElement, App, AppContext as _, Axis, Context, Div, ElementId, Entity, Global,
    InteractiveElement, IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render,
    ScrollHandle, Size, Stateful, StatefulInteractiveElement as _, StyleRefinement, Styled as _,
    Window, div, px,
};
use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How far to the side of its list a tab can be carried and still land in it:
/// a hand does not keep to a line.
const REACH: f32 = 24.;

/// How far from an end of its room a list starts to scroll under a carried
/// tab: a little more than a row of the sidebar, or a narrow tab of the
/// strip.
const EDGE: f32 = 40.;
/// How fast a list scrolls under a carried tab at most, in pixels a second:
/// some twenty rows of the sidebar, or narrow tabs of the strip.
const FASTEST: f32 = 720.;
/// The longest time one frame scrolls for: after a frame that was long in
/// coming, the list does not leap.
const LONGEST_STEP: Duration = Duration::from_millis(50);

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
#[derive(Clone, Debug)]
pub struct Slots {
    /// The way the tabs run.
    pub axis: Axis,
    /// What scrolls the tabs: where it is in the window, and how far it is
    /// scrolled.
    pub scroll: ScrollHandle,
    /// The groups the rows are in, in the order of the rows. A group may
    /// have no row.
    pub groups: Vec<Group>,
    /// The position among the tabs of the first row of the last group:
    /// where links that land first among its rows open.
    pub others_from: usize,
    /// The group whose rows take a tab let go onto them, and not only
    /// between them, if one does.
    pub onto: Option<usize>,
}

impl Slots {
    /// The position among the tabs at which the tab at `from` would land
    /// when it is carried with its corner at `corner` by a pointer at
    /// `pointer`. None when the pointer is too far to the side of the list.
    fn landing(
        &self,
        corner: Point<Pixels>,
        pointer: Point<Pixels>,
        from: usize,
        last: usize,
    ) -> Option<(usize, Option<usize>)> {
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
        let along = f32::from(along);
        within_reach(f32::from(aside), f32::from(breadth)).then(|| {
            let onto =
                group_of(&self.groups, from).is_some_and(|(group, _)| self.onto == Some(group));
            if onto {
                landing_or_onto(&self.groups, from, along, last)
            } else {
                (landing_in(&self.groups, from, along), None)
            }
        })
    }

    /// Scrolls the list under a tab carried by a pointer at `pointer`, as far
    /// as `elapsed` seconds take it, and says whether it has further to go:
    /// the pointer is near an end of the list's room and that end of the tabs
    /// is not in sight. `held_off` is how deep into the zone of each end the
    /// pointer has been at the least since the tab was taken, which this
    /// keeps: see [`pace`]. A pointer too far to the side of the list scrolls
    /// nothing: the tab would not land.
    fn scroll_under(&self, pointer: Point<Pixels>, held_off: &mut [f32; 2], elapsed: f32) -> bool {
        let list = self.scroll.bounds();
        let offset = self.scroll.offset();
        let most = self.scroll.max_offset();
        let (along, room, aside, breadth, scrolled, most) = match self.axis {
            Axis::Vertical => (
                pointer.y - list.top(),
                list.size.height,
                pointer.x - list.left(),
                list.size.width,
                -offset.y,
                most.y,
            ),
            Axis::Horizontal => (
                pointer.x - list.left(),
                list.size.width,
                pointer.y - list.top(),
                list.size.height,
                -offset.x,
                most.x,
            ),
        };
        let depths = if within_reach(f32::from(aside), f32::from(breadth)) {
            depths(f32::from(along), f32::from(room))
        } else {
            [0.; 2]
        };
        for (held_off, depth) in held_off.iter_mut().zip(depths) {
            *held_off = held_off.min(depth);
        }
        let speed = scroll_speed(depths, *held_off);
        let (scrolled, most) = (f32::from(scrolled), f32::from(most));
        let next = scrolled_after(scrolled, speed, elapsed, most);
        if next != scrolled {
            self.scroll.set_offset(match self.axis {
                Axis::Vertical => Point::new(offset.x, px(-next)),
                Axis::Horizontal => Point::new(px(-next), offset.y),
            });
        }
        scrolls_on(next, speed, most)
    }

    /// Where links dropped with the pointer at `pointer` would open. None
    /// when the pointer is not over the list.
    pub fn link_landing(&self, pointer: Point<Pixels>) -> Option<LinkLanding> {
        let list = self.scroll.bounds();
        if !list.contains(&pointer) {
            return None;
        }
        let scrolled = self.scroll.offset();
        let along = match self.axis {
            Axis::Vertical => pointer.y - list.top() - scrolled.y,
            Axis::Horizontal => pointer.x - list.left() - scrolled.x,
        };
        Some(link_landing_in(
            &self.groups,
            self.others_from,
            f32::from(along),
        ))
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

/// Where links dropped on a list open: as tabs that are not pinned, the
/// first of them at `position` among the tabs, which leaves a gap before
/// the tab now there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkLanding {
    /// The position among the tabs the first link takes.
    pub position: usize,
    /// How far from the start of what is scrolled the tab now at that
    /// position starts: the gap is just before.
    pub along: f32,
}

/// Where links dropped `along` a list open: between the tabs of the last
/// group, those that are not pinned, at the gap nearest. Over the pinned
/// tabs, they open first among the others.
fn link_landing_in(groups: &[Group], others_from: usize, along: f32) -> LinkLanding {
    let Some((group, _)) = groups.split_last() else {
        return LinkLanding {
            position: others_from,
            along: 0.,
        };
    };
    let gaps = if group.pitch > 0. {
        ((along - group.first) / group.pitch).round()
    } else {
        0.
    };
    // The cast keeps to the gaps there are: none is before the first.
    let gap = (gaps.max(0.) as usize).min(group.count);
    LinkLanding {
        position: others_from + gap,
        along: group.first + gap as f32 * group.pitch,
    }
}

/// The line that shows where dropped links would open: across a list that
/// runs along `axis` and is `breadth` across, in the middle of the gap,
/// `gap` long, that ends `along` what is scrolled. `drag` tells one drag of
/// links from the next: in one, the line glides from gap to gap; in the
/// next, it starts where it is.
pub fn link_line(
    axis: Axis,
    along: f32,
    gap: f32,
    breadth: f32,
    drag: u64,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    const THICKNESS: f32 = 2.;
    // The line stops short of the list's sides, as a row's fill does.
    const INSET: f32 = 4.;
    let along = along - gap / 2. - THICKNESS / 2.;
    let along = motion::follow(
        ElementId::NamedInteger("link-line".into(), drag),
        along,
        Timing::GLIDE,
        window,
        cx,
    );
    let shown = motion::follow_from(
        ElementId::NamedInteger("link-line-shown".into(), drag),
        0.,
        1.,
        Timing::FAST,
        window,
        cx,
    );
    let line = div()
        .absolute()
        .rounded_full()
        .opacity(shown)
        .bg(cx.theme().colors().accent);
    match axis {
        Axis::Vertical => line
            .top(px(along))
            .left(px(INSET))
            .w(px((breadth - 2. * INSET).max(0.)))
            .h(px(THICKNESS)),
        Axis::Horizontal => line
            .left(px(along))
            .top(px(INSET))
            .h(px((breadth - 2. * INSET).max(0.)))
            .w(px(THICKNESS)),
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

/// How deep a pointer `along` a list's room, `room` long, is in the zone of
/// each end of it, the start first: 0 out of the zone, 1 at the end of the
/// room and past it. The zones are [`EDGE`] long, and no more than a third
/// of the room: the middle of a short list scrolls nothing.
fn depths(along: f32, room: f32) -> [f32; 2] {
    let zone = EDGE.min(room / 3.);
    if zone <= 0. {
        return [0.; 2];
    }
    let depth = |from_end: f32| (1. - from_end / zone).clamp(0., 1.);
    [depth(along), depth(room - along)]
}

/// How fast a list scrolls towards an end for a pointer `depth` into the
/// zone of that end, in pixels a second. It is slow where the zone starts,
/// for a tab to be put down near the end, and fastest at the end of the room.
///
/// The zone starts no earlier than `held_off`, the least deep the pointer has
/// been in it since the tab was taken: a tab taken near an end scrolls
/// nothing until it is carried nearer still, and all of the zone counts once
/// the pointer has been out of it.
fn pace(depth: f32, held_off: f32) -> f32 {
    if depth <= held_off {
        return 0.;
    }
    let share = (depth - held_off) / (1. - held_off);
    FASTEST * share * share
}

/// How fast a list scrolls under a carried tab, in pixels a second: towards
/// its end when positive, towards its start when negative. `depths` and
/// `held_off` are of the two ends, the start first.
fn scroll_speed(depths: [f32; 2], held_off: [f32; 2]) -> f32 {
    pace(depths[1], held_off[1]) - pace(depths[0], held_off[0])
}

/// How far a list scrolled by `scrolled` is scrolled after `elapsed` seconds
/// at `speed`, when it can be scrolled by `most`: it stops at either end.
fn scrolled_after(scrolled: f32, speed: f32, elapsed: f32, most: f32) -> f32 {
    (scrolled + speed * elapsed).clamp(0., most.max(0.))
}

/// Whether a list scrolled by `scrolled`, of `most`, has further to go at
/// `speed`: it is not at the end it scrolls towards.
fn scrolls_on(scrolled: f32, speed: f32, most: f32) -> bool {
    (speed < 0. && scrolled > 0.) || (speed > 0. && scrolled < most)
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

/// Where the share of a row a carried tab's middle is over starts having it
/// let go onto that row, and where it ends: over the row's first or last
/// quarter, the tab is between it and its neighbour.
const ONTO: std::ops::Range<f32> = 0.25..0.75;

/// Where the tab at `from` would land when its start is `along` from the
/// start of what is scrolled, in a group whose rows take a tab let go onto
/// them: between two rows, at a position, as [`landing_in`] has it, or onto
/// the row its middle is over the middle of. `last` is the position it was
/// drawn at the frame before, which the others made room at: the rows are
/// where that leaves them. Onto a row, it stays drawn where it was, or next
/// to that row when it was further, and the position it lands at is that,
/// with the row's: the second of the pair, counted as the rows were before
/// the tab was taken.
fn landing_or_onto(
    groups: &[Group],
    from: usize,
    along: f32,
    last: usize,
) -> (usize, Option<usize>) {
    let Some((index, first)) = group_of(groups, from) else {
        return (from, None);
    };
    let group = groups[index];
    if group.pitch <= 0. || group.count == 0 {
        return (from, None);
    }
    let last = last.clamp(first, first + group.count - 1) - first;
    let middle = (along - group.first + group.pitch / 2.) / group.pitch;
    let slot = (middle.floor().max(0.) as usize).min(group.count - 1);
    let share = middle - middle.floor();
    // Past either end of the group, it lands at that end.
    if middle < 0. || middle >= group.count as f32 || slot == last {
        return (first + slot, None);
    }
    let (before, after) = if slot > last {
        (slot - 1, slot)
    } else {
        (slot + 1, slot + 1)
    };
    if ONTO.contains(&share) {
        // The row drawn at `slot`, with the tab carried at `before`, as the
        // rows were before the tab was taken.
        let among_others = if slot > before { slot - 1 } else { slot };
        let row = if among_others >= from - first {
            among_others + 1
        } else {
            among_others
        };
        return (first + before, Some(first + row));
    }
    let lands = match (slot > last, share < ONTO.start) {
        (true, true) => slot - 1,
        (true, false) => slot,
        (false, true) => slot,
        (false, false) => after,
    };
    (first + lands, None)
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
fn regrouped(before: &HashMap<Row, usize>, after: &HashMap<Row, usize>) -> bool {
    after
        .iter()
        .any(|(tab, group)| before.get(tab).is_some_and(|was| was != group))
}

/// Whether the tabs travel to their places on a frame, and are not there at
/// once. They do while a tab is carried, to make room where it would land.
/// They do on the frame after it was `held`, to go where letting it go
/// leaves them or to where Escape puts it back, and when one of them was
/// `regrouped`, pinned or unpinned, by the pointer or by a key.
fn travels(held: bool, regrouped: bool) -> bool {
    held || regrouped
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

/// Which of the elements that take a tab the pointer carries one over, by
/// the key each was given: see [`taking`].
#[derive(Default)]
struct OverTaker(Option<u64>);

impl Global for OverTaker {}

/// How much of the tab carried shows over what would take it.
const FAINT: f32 = 0.4;

/// Has `element` take a tab let go over it, giving it to `take`, and look
/// `over` while one is carried above it. `key` tells it from the others
/// that take tabs.
pub fn taking<E: InteractiveElement>(
    element: E,
    key: u64,
    over: impl Fn(StyleRefinement) -> StyleRefinement + 'static,
    take: impl Fn(TabId, &mut Window, &mut App) + 'static,
) -> E {
    element
        .drag_over::<DraggedTab>(move |style, _, _, _| over(style))
        // Every element that takes tabs hears each move: the one under the
        // pointer says so, and the one that was gives way.
        .on_drag_move::<DraggedTab>(move |moved, _, cx| {
            let under = moved.bounds.contains(&moved.event.position);
            let was = cx.default_global::<OverTaker>().0;
            if under && was != Some(key) {
                cx.set_global(OverTaker(Some(key)));
            } else if !under && was == Some(key) {
                cx.set_global(OverTaker(None));
            }
        })
        .on_drop::<DraggedTab>(move |dragged, window, cx| {
            cx.set_global(OverTaker(None));
            take(dragged.0, window, cx);
        })
}

/// Has `element` hear a tab carried over it: `over` is told the tab and
/// where the pointer is in the element, from its corner, with the
/// element's size, or `None` once the pointer is away from it, and says
/// whether the element would take the tab there. `take` is given a tab
/// let go over it. `key` tells it from the others that take tabs.
pub fn carried_over<E: InteractiveElement>(
    element: E,
    key: u64,
    over: impl Fn(Option<(TabId, Point<Pixels>, Size<Pixels>)>, &mut Window, &mut App) -> bool + 'static,
    take: impl Fn(TabId, &mut Window, &mut App) + 'static,
) -> E {
    element
        .on_drag_move::<DraggedTab>(move |moved, window, cx| {
            let bounds = moved.bounds;
            let pointer = moved.event.position;
            let tab = moved.drag(cx).0;
            let at = bounds
                .contains(&pointer)
                .then(|| (tab, pointer - bounds.origin, bounds.size));
            let takes = over(at, window, cx);
            let was = cx.default_global::<OverTaker>().0;
            if takes && was != Some(key) {
                cx.set_global(OverTaker(Some(key)));
            } else if !takes && was == Some(key) {
                cx.set_global(OverTaker(None));
            }
        })
        .on_drop::<DraggedTab>(move |dragged, window, cx| {
            cx.set_global(OverTaker(None));
            take(dragged.0, window, cx);
        })
}

/// Has `element` carry `tab` when it is pressed and pulled, as a tab of a
/// list is, with no list to make room for it: a favorite. `draw` draws it
/// under the pointer.
pub fn carry(
    element: Stateful<Div>,
    tab: TabId,
    draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> Stateful<Div> {
    let draw: Draw = Rc::new(draw);
    element.on_drag(DraggedTab(tab), move |_, _, _, cx| {
        cx.set_global(OverTaker(None));
        let draw = draw.clone();
        cx.new(|_| CarriedTab { draw })
    })
}

/// Draws a tab as it is carried: its list knows how it looks there.
type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The tab under the pointer while it is carried, as its list draws it.
struct CarriedTab {
    draw: Draw,
}

impl Render for CarriedTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let over = cx
            .try_global::<OverTaker>()
            .is_some_and(|over| over.0.is_some());
        let shown = motion::follow(
            "carried-tab-over-taker",
            if over { FAINT } else { 1. },
            Timing::FAST,
            window,
            cx,
        );
        div().opacity(shown).child((self.draw)(window, cx))
    }
}

/// What a list keeps of a drag from one frame to the next.
#[derive(Default)]
struct Kept {
    held: Option<Held>,
    /// The group each row was in when the list was last drawn.
    groups: HashMap<Row, usize>,
}

/// A tab the pointer holds.
struct Held {
    tab: TabId,
    /// Where on the tab the pointer took it, from the tab's corner.
    grip: Point<Pixels>,
    /// It was carried away from its place, even if it is back there: letting
    /// it go is no longer a click.
    strayed: bool,
    /// How deep into the zone of each end of the list the pointer has been
    /// at the least since it took the tab: see [`pace`].
    held_off: [f32; 2],
    /// When the list last scrolled under the tab with further to go. None
    /// while it is still.
    scrolled_at: Option<Instant>,
    /// The position it was drawn at on the last frame. None until a frame
    /// was drawn with it carried.
    drawn_at: Option<usize>,
}

/// The tab a drag carries, as its list is to draw it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Carried {
    tab: TabId,
    /// Its position among the rows, and the one it would land at.
    from: usize,
    to: usize,
    /// The row it would be let go onto, by its position among the rows as
    /// they were before the tab was taken.
    onto: Option<usize>,
    strayed: bool,
}

/// What a tab let go in its list landed as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Landed {
    /// At another position among the rows.
    Moved { tab: TabId, to: usize },
    /// Onto the row at this position among the rows, as they were.
    Onto { tab: TabId, row: usize },
    /// Pulled nowhere: a click on it.
    Clicked(TabId),
}

impl Landed {
    /// What a list whose rows are its tabs, one each, asks for.
    pub fn as_tabs(self) -> Option<Intent> {
        match self {
            Landed::Moved { tab, to } => Some(Intent::MoveTab(tab, to)),
            Landed::Clicked(tab) => Some(Intent::Activate(tab)),
            Landed::Onto { .. } => None,
        }
    }
}

impl Carried {
    /// What letting the tab go landed it as.
    fn release(self) -> Option<Landed> {
        if let Some(row) = self.onto {
            Some(Landed::Onto { tab: self.tab, row })
        } else if self.to != self.from {
            Some(Landed::Moved {
                tab: self.tab,
                to: self.to,
            })
        } else if self.strayed {
            None
        } else {
            // A hand that shook on the press pulled the tab nowhere: it
            // clicked.
            Some(Landed::Clicked(self.tab))
        }
    }
}

/// A row of a list a tab is carried in: a tab, or a folder of the pinned
/// tabs, which is not carried but takes a tab let go onto it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    Tab(TabId),
    Folder(FolderId),
}

/// What a list asks for when a tab lands in it.
pub type Place = Rc<dyn Fn(Landed) -> Option<Intent>>;

/// The drag of one list of tabs, as it stands on this frame.
pub struct TabDrag {
    kept: Entity<Kept>,
    carried: Option<Carried>,
    /// The tabs travel to their places: see [`travels`].
    travelling: bool,
    /// Where the rows of the list are.
    slots: Slots,
}

impl TabDrag {
    /// The drag of the list named `key`, which lists `rows` in this order
    /// and has them at `slots`.
    pub fn of(
        key: impl Into<ElementId>,
        rows: &[Row],
        slots: &Slots,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let kept = window.use_keyed_state(key, cx, |_, _| Kept::default());
        let dragging = in_progress(cx);
        let pointer = window.mouse_position();
        let groups: HashMap<Row, usize> = rows
            .iter()
            .enumerate()
            .filter_map(|(position, row)| Some((*row, group_of(&slots.groups, position)?.0)))
            .collect();
        let now = Instant::now();
        let (carried, travelling, scrolling) = kept.update(cx, |kept, _| {
            let travelling = travels(kept.held.is_some(), regrouped(&kept.groups, &groups));
            kept.groups = groups;
            // GPUI ended the drag: the tab was let go away from the list, or
            // Escape put it back.
            if !dragging {
                kept.held = None;
            }
            let mut scrolling = false;
            let carried = kept.held.as_mut().and_then(|held| {
                // A tab that closed while it was carried lands nowhere.
                let from = rows.iter().position(|row| *row == Row::Tab(held.tab))?;
                // The list scrolls under the tab first: the tab lands where
                // that leaves the others.
                let elapsed = held.scrolled_at.map_or(Duration::ZERO, |at| {
                    now.saturating_duration_since(at).min(LONGEST_STEP)
                });
                scrolling = slots.scroll_under(pointer, &mut held.held_off, elapsed.as_secs_f32());
                held.scrolled_at = scrolling.then_some(now);
                let corner = pointer - held.grip;
                let last = held.drawn_at.unwrap_or(from);
                let landing = slots.landing(corner, pointer, from, last);
                let to = landing.map(|(to, _)| to);
                held.strayed |= to != Some(from) || slots.away(corner, from);
                let to = to.unwrap_or(from);
                held.drawn_at = Some(to);
                Some(Carried {
                    tab: held.tab,
                    from,
                    to,
                    onto: landing.and_then(|(_, onto)| onto),
                    strayed: held.strayed,
                })
            });
            (carried, travelling, scrolling)
        });
        // A pointer that rests near an end moves nothing that would have the
        // list drawn again: it asks for the frame that scrolls on.
        if scrolling {
            window.request_animation_frame();
        }
        Self {
            kept,
            carried,
            travelling,
            slots: slots.clone(),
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

    /// The row the carried tab would be let go onto, by its position among
    /// the rows as they were before the tab was taken.
    pub fn onto(&self) -> Option<usize> {
        self.carried.and_then(|carried| carried.onto)
    }

    /// Puts the carried tab where it would land among `items`, which are in
    /// the order of the rows. `is_row` says whether an item is a row of the
    /// list: one on its way out is not.
    pub fn arrange<T>(&self, items: &mut Vec<T>, is_row: impl Fn(&T) -> bool) {
        if let Some(carried) = self.carried {
            rearrange(items, is_row, carried.from, carried.to);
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
                    // Wherever the pointer is when the list is drawn next,
                    // it has been no nearer an end.
                    held_off: [1.; 2],
                    scrolled_at: None,
                    drawn_at: None,
                };
                kept.update(cx, |kept, cx| {
                    kept.held = Some(held);
                    cx.notify();
                });
                cx.set_global(OverTaker(None));
                let draw = draw.clone();
                cx.new(|_| CarriedTab { draw })
            })
    }

    /// Has `list`, which holds the tabs, take the tab that is let go over it
    /// or within reach of it, and report what that asks for, as `place`
    /// says it is.
    pub fn landing_on<E: InteractiveElement>(
        &self,
        list: E,
        on_intent: IntentHandler,
        place: Place,
    ) -> E {
        let (strangers, slots, asks) = (self.kept.clone(), self.slots.clone(), on_intent.clone());
        let kept = self.kept.clone();
        let carried = self.carried;
        let let_go = Rc::new(move |window: &mut Window, cx: &mut App| {
            // A button let go with no tab of this list carried is not ours.
            let Some(held) = kept.update(cx, |kept, _| kept.held.take()) else {
                return;
            };
            let landed = match carried.filter(|carried| carried.tab == held.tab) {
                Some(carried) => carried.release(),
                // Let go before a frame was drawn with the tab carried: the
                // press hardly moved.
                None => Some(Landed::Clicked(held.tab)),
            };
            let asked = landed.and_then(|landed| place(landed));
            if let Some(intent) = asked {
                on_intent(intent, window, cx);
            }
        });
        // Over the list GPUI reports a drop. Beside it the drag ends with
        // the button let go, which is all GPUI tells of it.
        list.on_drop::<DraggedTab>({
            let let_go = let_go.clone();
            move |dragged, window, cx| {
                // A tab this list did not hold is a favorite, carried from
                // the favorites: it joins the list where links would open.
                if strangers.read(cx).held.is_none() {
                    let at = slots.link_landing(window.mouse_position());
                    let ask = FavoriteAsk::Remove(dragged.0, at.map(|at| at.position));
                    return asks(Intent::Favorite(ask), window, cx);
                }
                let_go(window, cx)
            }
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
    fn links_land_at_the_gap_nearest_among_the_tabs_that_are_not_pinned() {
        // Two pinned tabs, then three others, rows 33 apart after a row of
        // its own.
        let groups = [
            Group {
                count: 2,
                first: 33.,
                pitch: 33.,
            },
            Group {
                count: 3,
                first: 110.,
                pitch: 33.,
            },
        ];
        let at = |along| link_landing_in(&groups, 2, along);
        // Over the first of the others' upper half: before it.
        assert_eq!(
            at(115.),
            LinkLanding {
                position: 2,
                along: 110.
            }
        );
        // Over its lower half: after it.
        assert_eq!(
            at(130.),
            LinkLanding {
                position: 3,
                along: 143.
            }
        );
        // Past the last: at the end.
        assert_eq!(
            at(400.),
            LinkLanding {
                position: 5,
                along: 209.
            }
        );
        // Over the pinned tabs: first among the others.
        assert_eq!(
            at(40.),
            LinkLanding {
                position: 2,
                along: 110.
            }
        );
        // No tab that is not pinned: after the pinned ones.
        let pinned_only = [
            groups[0],
            Group {
                count: 0,
                first: 110.,
                pitch: 33.,
            },
        ];
        assert_eq!(link_landing_in(&pinned_only, 2, 300.).position, 2);
    }

    #[test]
    fn a_tab_lands_at_the_position_its_middle_is_over() {
        // Five rows of the sidebar, 28 high and a pixel apart.
        assert_eq!(position_at(14., 29., 5), 0);
        assert_eq!(position_at(28.9, 29., 5), 0);
        assert_eq!(position_at(29., 29., 5), 1);
        assert_eq!(position_at(100., 29., 5), 3);
        assert_eq!(position_at(140., 29., 5), 4);
    }

    #[test]
    fn a_tab_carried_past_an_end_of_the_tabs_lands_at_that_end() {
        assert_eq!(position_at(-40., 29., 5), 0);
        assert_eq!(position_at(145., 29., 5), 4);
        assert_eq!(position_at(4000., 29., 5), 4);
        // A tab alone has one position to be at.
        assert_eq!(position_at(90., 29., 1), 0);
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

    #[test]
    fn a_pointer_is_in_the_zone_of_an_end_within_reach_of_that_end() {
        // A column with room for 400: the zones are the first and the last
        // 40 of it.
        assert_eq!(depths(200., 400.), [0., 0.]);
        assert_eq!(depths(40., 400.), [0., 0.]);
        assert_eq!(depths(360., 400.), [0., 0.]);
        assert_eq!(depths(30., 400.), [0.25, 0.]);
        assert_eq!(depths(370., 400.), [0., 0.25]);
        assert_eq!(depths(0., 400.), [1., 0.]);
        assert_eq!(depths(400., 400.), [0., 1.]);
        // Past an end it is as deep as it gets.
        assert_eq!(depths(-300., 400.), [1., 0.]);
        assert_eq!(depths(900., 400.), [0., 1.]);
    }

    #[test]
    fn the_middle_of_a_short_list_is_in_no_zone() {
        // Room for 60: a third of it at each end.
        assert_eq!(depths(30., 60.), [0., 0.]);
        assert_eq!(depths(20., 60.), [0., 0.]);
        assert_eq!(depths(10., 60.), [0.5, 0.]);
        assert_eq!(depths(50., 60.), [0., 0.5]);
        // A list with no room has no zone at all.
        assert_eq!(depths(0., 0.), [0., 0.]);
        assert_eq!(depths(10., -4.), [0., 0.]);
    }

    #[test]
    fn a_list_scrolls_faster_the_nearer_the_end_the_tab_is_carried() {
        // Out of the zones nothing scrolls.
        assert_eq!(scroll_speed([0., 0.], [0., 0.]), 0.);
        // Towards the end of the tabs, slowly where the zone starts.
        let speeds: Vec<f32> = [0.25, 0.5, 0.75, 1.]
            .iter()
            .map(|depth| scroll_speed([0., *depth], [0., 0.]))
            .collect();
        assert_eq!(speeds, [45., 180., 405., FASTEST]);
        // And as fast towards the start.
        assert_eq!(scroll_speed([0.5, 0.], [0., 0.]), -180.);
        assert_eq!(scroll_speed([1., 0.], [0., 0.]), -FASTEST);
    }

    #[test]
    fn a_tab_taken_near_an_end_scrolls_nothing_until_it_is_carried_nearer() {
        // Taken half way into the zone of the end, and held there.
        assert_eq!(pace(0.5, 0.5), 0.);
        // Carried away from the end, within the zone.
        assert_eq!(pace(0.3, 0.5), 0.);
        // Carried nearer: what is left of the zone is all of it.
        assert_eq!(pace(0.75, 0.5), FASTEST / 4.);
        assert_eq!(pace(1., 0.5), FASTEST);
        // Taken at the very end, it has no nearer to go.
        assert_eq!(pace(1., 1.), 0.);
        // The other end is not held off by it.
        assert_eq!(scroll_speed([1., 0.], [0., 0.5]), -FASTEST);
    }

    #[test]
    fn a_list_scrolls_as_far_as_the_time_passed_takes_it() {
        // A frame of a sixty-fourth of a second at the fastest, and at a
        // quarter of it.
        assert_eq!(scrolled_after(100., FASTEST, 1. / 64., 1000.), 111.25);
        assert_eq!(scrolled_after(100., -180., 1. / 64., 1000.), 97.1875);
        // No time passed on the frame the scrolling starts, and nothing
        // moves without a speed.
        assert_eq!(scrolled_after(100., FASTEST, 0., 1000.), 100.);
        assert_eq!(scrolled_after(100., 0., 1., 1000.), 100.);
    }

    #[test]
    fn a_list_stops_scrolling_at_its_ends() {
        assert_eq!(scrolled_after(995., FASTEST, 1. / 64., 1000.), 1000.);
        assert_eq!(scrolled_after(5., -FASTEST, 1. / 64., 1000.), 0.);
        // There it has no further to go, and asks for no frame.
        assert!(!scrolls_on(1000., FASTEST, 1000.));
        assert!(!scrolls_on(0., -FASTEST, 1000.));
        // Towards the other end it has.
        assert!(scrolls_on(1000., -FASTEST, 1000.));
        assert!(scrolls_on(0., FASTEST, 1000.));
        assert!(scrolls_on(400., 45., 1000.));
        // Nor without a speed.
        assert!(!scrolls_on(400., 0., 1000.));
    }

    #[test]
    fn a_list_with_room_for_its_tabs_does_not_scroll() {
        assert_eq!(scrolled_after(0., FASTEST, 1. / 64., 0.), 0.);
        assert_eq!(scrolled_after(0., -FASTEST, 1. / 64., 0.), 0.);
        assert!(!scrolls_on(0., FASTEST, 0.));
        assert!(!scrolls_on(0., -FASTEST, 0.));
    }

    #[test]
    fn a_tab_lands_among_the_tabs_the_list_scrolled_into_sight() {
        // The second of the others in a column of twelve, held with its
        // start 300 from the start of the list's room while the list
        // scrolls under it.
        let column = [
            COLUMN[0],
            Group {
                count: 12,
                ..COLUMN[1]
            },
        ];
        let landing = |scrolled: f32| landing_in(&column, 3, 300. + scrolled);
        assert_eq!(landing(0.), 2 + 6);
        // Each row that passes under it is one place further.
        assert_eq!(landing(33.), 2 + 7);
        assert_eq!(landing(99.), 2 + 9);
        // To the last of them, and no further.
        assert_eq!(landing(132.), 2 + 10);
        assert_eq!(landing(165.), 2 + 11);
        assert_eq!(landing(400.), 2 + 11);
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
            onto: None,
            strayed,
        }
    }

    #[test]
    fn a_tab_let_go_at_another_position_is_moved_there() {
        let tab = TabId::from_u64(7);
        assert_eq!(
            carried(1, 3, true).release(),
            Some(Landed::Moved { tab, to: 3 })
        );
        assert_eq!(
            carried(2, 0, true).release(),
            Some(Landed::Moved { tab, to: 0 })
        );
    }

    #[test]
    fn a_press_that_pulled_the_tab_nowhere_is_a_click_on_it() {
        let tab = TabId::from_u64(7);
        assert_eq!(carried(2, 2, false).release(), Some(Landed::Clicked(tab)));
    }

    #[test]
    fn a_tab_let_go_onto_a_row_lands_onto_it() {
        let tab = TabId::from_u64(7);
        let onto = Carried {
            onto: Some(4),
            ..carried(2, 3, true)
        };
        assert_eq!(onto.release(), Some(Landed::Onto { tab, row: 4 }));
    }

    /// Five rows of the sidebar that take a tab let go onto them, 29 apart.
    const FOLDERS: [Group; 1] = [Group {
        count: 5,
        first: 0.,
        pitch: 29.,
    }];

    /// Where the second row lands, its start carried to `along` while it was
    /// last drawn at `last`.
    fn from_second(along: f32, last: usize) -> (usize, Option<usize>) {
        landing_or_onto(&FOLDERS, 1, along, last)
    }

    #[test]
    fn a_tab_over_the_middle_of_a_row_below_is_let_go_onto_it() {
        // Where it was, it is where it was.
        assert_eq!(from_second(29., 1), (1, None));
        // Its middle over the first quarter of the row below: still above it.
        assert_eq!(from_second(29. + 5., 1), (1, None));
        // Over that row's middle: onto it, the third row as they were.
        assert_eq!(from_second(58., 1), (1, Some(2)));
        // Past its last quarter: below it.
        assert_eq!(from_second(70., 1), (2, None));
        // Further down, over the middle of the fourth row, drawn where the
        // others made room for it: onto that row, the fourth as they were.
        assert_eq!(from_second(87., 2), (2, Some(3)));
    }

    #[test]
    fn a_tab_over_the_middle_of_a_row_above_is_let_go_onto_it() {
        // The fourth row carried up over the middle of the second.
        let landing = |along, last| landing_or_onto(&FOLDERS, 3, along, last);
        assert_eq!(landing(29., 3), (2, Some(1)));
        assert_eq!(landing(18., 3), (1, None));
        assert_eq!(landing(40., 3), (2, None));
        // Over the first row's middle, it lands onto the first.
        assert_eq!(landing(0., 1), (1, Some(0)));
    }

    #[test]
    fn a_tab_past_an_end_of_its_group_lands_at_that_end_onto_nothing() {
        assert_eq!(from_second(-100., 1), (0, None));
        assert_eq!(from_second(900., 1), (4, None));
    }

    #[test]
    fn a_tab_brought_back_to_its_place_stays_as_it_was() {
        assert_eq!(carried(2, 2, true).release(), None);
    }

    fn grouping(groups: &[(u64, usize)]) -> HashMap<Row, usize> {
        groups
            .iter()
            .map(|(tab, group)| (Row::Tab(TabId::from_u64(*tab)), *group))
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
    fn the_tabs_travel_while_one_is_carried_and_to_where_letting_it_go_leaves_them() {
        assert!(travels(true, false));
        // Nothing was carried, nothing changed: they are where they are.
        assert!(!travels(false, false));
    }

    #[test]
    fn the_tabs_travel_when_one_was_pinned() {
        assert!(travels(false, true));
    }
}
