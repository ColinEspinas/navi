//! Dragging a tab to another position among the tabs.
//!
//! The sidebar and the tab strip both list the tabs along one axis, and both
//! get the same behaviour from here. A list has its tabs in groups, the
//! pinned ones and then the others: the tabs of a group are each as long as
//! the others of it, and a tab is carried only among them, but for the rows
//! a list says cross from one group to the other, to be pinned or unpinned
//! where they are let go ([`Slots::crossing`]). A tab that is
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
//! A list may say where the rows of its splits are ([`Slots::splits`]).
//! A tab carried between two of them then goes in that split, and its
//! place is drawn among them; at either end of them it goes in when it
//! leans towards them, and beside them otherwise. A split that is full is
//! no place for another tab: its place stays at the end of the split's
//! rows it is nearer. A tab of a split let go out of its rows leaves the
//! split, and the others close up as it is carried away; with Alt held, the
//! whole split goes where it is let go instead.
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
//! A folder of the list is carried by its row as a tab is, with what it
//! holds: its list draws it closed meanwhile ([`carried_folder`]). It goes
//! between rows, and onto a folder when the list says so; the rows of a
//! split, and those [`Slots::closed_to_folders`], stay together.
//!
//! The drag itself is GPUI's. It tells a press from a pull, draws what is
//! carried at the pointer, and ends when the button is let go, wherever that
//! is. While it lasts it shows no tooltip, and nothing is under the pointer.
//! Tabs are all that is carried in the window.
//!
//! A tab carried past the edge of its window ([`past_edge`]) is for another
//! window to take, or for a new one: the window it was taken in follows the
//! pointer out ([`taken`]), and its list lets the tab be when it is let go
//! there ([`carried_elsewhere`]).

use crate::{
    favorites_grid::FavoriteAsk,
    shell::{Intent, IntentHandler},
    tab_face::SplitEnd,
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
    Window, WindowId, div, px,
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

/// The rows of the tabs of a split, which follow each other in a list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SplitRows {
    /// The position among the rows of the first of them.
    pub first: usize,
    /// How many there are.
    pub count: usize,
    /// The split has room for another tab.
    pub room: bool,
}

impl SplitRows {
    /// Whether the row at `position` is one of them.
    fn holds(self, position: usize) -> bool {
        (self.first..self.first + self.count).contains(&position)
    }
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
    /// Where links that land at each gap among the rows of the last group
    /// open, the gap before its first row first, when its rows are not its
    /// tabs, one each: some are a group's, or a closed group hides tabs.
    /// Empty when they are: links open at `others_from` and the gap's
    /// place after it.
    pub link_positions: Vec<usize>,
    /// The groups whose rows take a tab let go onto them, and not only
    /// between them.
    pub onto: Vec<usize>,
    /// The rows of the splits, which take a tab let go among them into the
    /// split there: see [`split_landing`]. A list that leaves this empty
    /// moves the tabs of a split together.
    pub splits: Vec<SplitRows>,
    /// The rows a carried folder does not go among, nor onto: those of each
    /// group, for a group is in no other.
    pub closed_to_folders: Vec<SplitRows>,
    /// The rows that are carried among those of the other group too, or
    /// onto them, of the two there are: the pinned ones, then the others.
    /// They are pinned there, or unpinned.
    pub crossing: Vec<Row>,
}

impl Slots {
    /// How far a tab carried with its corner at `corner` starts from the
    /// start of what is scrolled.
    fn along(&self, corner: Point<Pixels>) -> f32 {
        let list = self.scroll.bounds();
        let scrolled = self.scroll.offset();
        f32::from(match self.axis {
            Axis::Vertical => corner.y - list.top() - scrolled.y,
            Axis::Horizontal => corner.x - list.left() - scrolled.x,
        })
    }

    /// The position among the tabs at which the tab at `from` would land
    /// when it is carried with its corner at `corner` by a pointer at
    /// `pointer`. None when the pointer is too far to the side of the list.
    fn landing(
        &self,
        corner: Point<Pixels>,
        pointer: Point<Pixels>,
        from: usize,
        last: usize,
        takes: &dyn Fn(usize) -> bool,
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
        // Where a tab can be let go onto a row, it lands where the pointer
        // is, and not the middle of the tab carried: the pointer on a row is
        // what the user aims, wherever on the tab they took it.
        let pointed = match self.axis {
            Axis::Vertical => pointer.y - list.top() - scrolled.y,
            Axis::Horizontal => pointer.x - list.left() - scrolled.x,
        };
        within_reach(f32::from(aside), f32::from(breadth)).then(|| {
            let onto = group_of(&self.groups, from)
                .filter(|(group, _)| self.onto.contains(group))
                .map(|(group, _)| self.groups[group].pitch);
            if let Some(pitch) = onto {
                // As far as its start would be, the pointer at its middle.
                let along = f32::from(pointed) - pitch / 2.;
                landing_or_onto(&self.groups, from, along, last, takes)
            } else {
                (landing_in(&self.groups, from, along), None)
            }
        })
    }

    /// Where the row at `from`, carried by a pointer at `pointer`, would
    /// land among those of the other group, by its position among all the
    /// rows: see [`pinned_landing`] and [`unpinned_landing`].
    fn crossing_landing(
        &self,
        pointer: Point<Pixels>,
        from: usize,
        last: Option<usize>,
        takes: &dyn Fn(usize) -> bool,
    ) -> Option<(usize, Option<usize>)> {
        let list = self.scroll.bounds();
        let (aside, breadth) = match self.axis {
            Axis::Vertical => (pointer.x - list.left(), list.size.width),
            Axis::Horizontal => (pointer.y - list.top(), list.size.height),
        };
        if !within_reach(f32::from(aside), f32::from(breadth)) {
            return None;
        }
        let &[pinned, others] = self.groups.as_slice() else {
            return None;
        };
        let pointed = self.along(pointer);
        match from < pinned.count {
            true => unpinned_landing(pinned, others, pointed, last, takes),
            false => pinned_landing(pinned, pointed, last, takes),
        }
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
        let landing = link_landing_in(&self.groups, self.others_from, f32::from(along));
        let gap = landing.position - self.others_from;
        Some(LinkLanding {
            position: self
                .link_positions
                .get(gap)
                .copied()
                .unwrap_or(landing.position),
            ..landing
        })
    }

    /// Whether the tab at `from`, carried with its corner at `corner`, is
    /// away from its own place.
    fn away(&self, corner: Point<Pixels>, from: usize) -> bool {
        away_in(&self.groups, from, self.along(corner))
    }

    /// How far the tab at `from`, carried with its corner at `corner`, is
    /// past the start of the place it would land at, `to`: see
    /// [`lean_in`].
    fn lean(&self, corner: Point<Pixels>, from: usize, to: usize) -> f32 {
        lean_in(&self.groups, from, to, self.along(corner))
    }
}

/// How far a tab at `from`, carried with its start `along` from the start
/// of what is scrolled, is past the start of the place it would land at,
/// `to`, as a share of a row: 0.5 over it, less when it leans towards the
/// row before, more towards the row after; 0 or 1 past them.
fn lean_in(groups: &[Group], from: usize, to: usize, along: f32) -> f32 {
    let Some((index, first)) = group_of(groups, from) else {
        return 0.5;
    };
    let group = groups[index];
    if group.pitch <= 0. {
        return 0.5;
    }
    let place = group.first + to.saturating_sub(first) as f32 * group.pitch;
    ((along + group.pitch / 2. - place) / group.pitch).clamp(0., 1.)
}

/// The rows of a split while a tab of the list is carried, by their
/// positions with the carried tab's own row left out: from `start` to
/// before `end`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Band {
    start: usize,
    end: usize,
    /// The carried tab may go in among them: it is one of the split's
    /// tabs, or the split has room, and the whole split is not carried.
    joins: bool,
}

/// The rows of `splits` while the tab at `from` is carried, the whole of
/// its split if `whole`.
fn bands(splits: &[SplitRows], from: usize, whole: bool) -> Vec<Band> {
    splits
        .iter()
        .map(|split| {
            let end = split.first + split.count;
            Band {
                start: split.first - usize::from(split.first > from),
                end: end - usize::from(end > from),
                joins: !whole && (split.room || split.holds(from)),
            }
        })
        .collect()
}

/// How far past the middle of where it lands a carried tab is to be
/// before the place it is drawn at changes: what keeps a hand that shakes
/// from changing it to and fro.
const STICK: f32 = 1. / 6.;

/// Where a tab carried to the place `to` among the others lands, as to the
/// splits there, `bands`: at that place, or another, and in which split,
/// if one. `lean` is how far past the start of that place it is (see
/// [`lean_in`]), and `was` where it was drawn on the frame before, with its
/// split.
///
/// Between two rows of a split, it goes in that split when it may, and
/// is kept out at the end of them it is nearer when it may not. At an end
/// of a split's rows it goes in when it leans towards them: over the half
/// of its place next to them, or the third with a split at each end. A
/// place it was drawn at changes only once it is carried [`STICK`] past
/// where that changes it.
fn split_landing(
    bands: &[Band],
    to: usize,
    lean: f32,
    was: (usize, Option<usize>),
) -> (usize, Option<usize>) {
    let (was_to, was_into) = was;
    let within = bands
        .iter()
        .enumerate()
        .find(|(_, band)| band.start < to && to < band.end);
    if let Some((index, band)) = within {
        if band.joins {
            return (to, Some(index));
        }
        let middle = (band.end - band.start + 1) as f32 / 2.;
        let along = (to - band.start) as f32 + lean;
        let ends = [band.start, band.end];
        let snapped = if (along - middle).abs() < STICK && ends.contains(&was_to) {
            was_to
        } else if along < middle {
            band.start
        } else {
            band.end
        };
        return (snapped, None);
    }
    let above = bands.iter().position(|band| band.joins && band.end == to);
    let below = bands.iter().position(|band| band.joins && band.start == to);
    let zone = |lean: f32| match (above, below) {
        (Some(above), Some(_)) if lean < 1. / 3. => Some(above),
        (Some(_), Some(below)) => (lean >= 2. / 3.).then_some(below),
        (Some(above), None) => (lean < 0.5).then_some(above),
        (None, below) => below.filter(|_| lean >= 0.5),
    };
    let (low, high) = (zone(lean - STICK), zone(lean + STICK));
    let into = if low == high {
        low
    } else if was_to == to && (was_into == low || was_into == high) {
        was_into
    } else {
        zone(lean)
    };
    (to, into)
}

/// Where each row stands in the split it is drawn in while the tab at
/// `from` among `rows` is carried to `to`, in the split of `into`: the
/// carried tab's place stands in that split, and a split left with one
/// row is drawn as none.
fn drawn_ends(
    bands: &[Band],
    rows: &[Row],
    from: usize,
    to: usize,
    into: Option<usize>,
) -> HashMap<Row, SplitEnd> {
    let Some(carried) = rows.get(from).copied() else {
        return HashMap::new();
    };
    let others: Vec<Row> = rows
        .iter()
        .enumerate()
        .filter(|(at, _)| *at != from)
        .map(|(_, row)| *row)
        .collect();
    let mut ends = HashMap::new();
    for (index, band) in bands.iter().enumerate() {
        let Some(rows) = others.get(band.start..band.end) else {
            continue;
        };
        let mut members = rows.to_vec();
        if into == Some(index) && (band.start..=band.end).contains(&to) {
            members.insert(to - band.start, carried);
        }
        let last = members.len().saturating_sub(1);
        if last == 0 {
            continue;
        }
        for (at, row) in members.into_iter().enumerate() {
            let end = match at {
                0 => SplitEnd::First,
                at if at == last => SplitEnd::Last,
                _ => SplitEnd::Middle,
            };
            ends.insert(row, end);
        }
    }
    ends
}

/// The row among `rows` a tab at `from`, landing at `to` among the others
/// in the split of `band`, goes beside, and whether after it: the row
/// before its place, or the one after at the start of the split's rows.
fn beside_in(rows: &[Row], from: usize, to: usize, band: Band) -> Option<(TabId, bool)> {
    let (other, after) = if to > band.start {
        (to - 1, true)
    } else {
        (to, false)
    };
    // A position among the others, as one among the rows.
    let row = other + usize::from(other >= from);
    match rows.get(row)? {
        Row::Tab(tab) => Some((*tab, after)),
        Row::Folder(_) => None,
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

/// Where the share of a row the pointer is over starts having the carried
/// tab let go onto that row, and where it ends: its middle 60%, the most of
/// the row that still leaves room to aim between two; over the row's first
/// or last fifth, the tab is between it and its neighbour.
const ONTO: std::ops::Range<f32> = 0.2..0.8;

/// Where the tab at `from` would land when its start is `along` from the
/// start of what is scrolled, in a group whose rows take a tab let go onto
/// them: between two rows, at a position, as [`landing_in`] has it, or onto
/// the row its middle is over the middle of. `last` is the position it was
/// drawn at the frame before, which the others made room at: the rows are
/// where that leaves them. Onto a row, it stays drawn where it was, or next
/// to that row when it was further, and the position it lands at is that,
/// with the row's: the second of the pair, counted as the rows were before
/// the tab was taken. A row `takes` says no to is only gone past, at its
/// middle.
fn landing_or_onto(
    groups: &[Group],
    from: usize,
    along: f32,
    last: usize,
    takes: &dyn Fn(usize) -> bool,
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
        if takes(first + row) {
            return (first + before, Some(first + row));
        }
    }
    let lands = match (slot > last, share < 0.5) {
        (true, true) => slot - 1,
        (true, false) => slot,
        (false, true) => slot,
        (false, false) => after,
    };
    (first + lands, None)
}

/// Where a row that is none of `pinned`, the first group, would land among
/// its rows with the pointer `pointed` from the start of what is scrolled:
/// at a position among them, up to after the last, or onto one, as
/// [`landing_or_onto`] has it. `last` is the position it was drawn at among
/// them the frame before, when it was. None past the end of them, as they
/// are drawn: with its place among them it stays there until the pointer is
/// past that too, so that a hand at the edge does not have it come and go.
/// None too when nothing is pinned: there is nowhere to aim at.
fn pinned_landing(
    pinned: Group,
    pointed: f32,
    last: Option<usize>,
    takes: &dyn Fn(usize) -> bool,
) -> Option<(usize, Option<usize>)> {
    let drawn = pinned.count + usize::from(last.is_some());
    if pinned.count == 0 || pointed >= pinned.first + pinned.pitch * drawn as f32 {
        return None;
    }
    // As if it came from after the last of them.
    let with_it = Group {
        count: pinned.count + 1,
        ..pinned
    };
    let along = pointed - pinned.pitch / 2.;
    let last = last.unwrap_or(pinned.count);
    Some(landing_or_onto(
        &[with_it],
        pinned.count,
        along,
        last,
        takes,
    ))
}

/// Where a pinned row would land among `others`, as [`pinned_landing`] has
/// one of them land among the `pinned`: past the end of the pinned rows,
/// from before the first of the others on, there being some or not. The
/// position is counted among all the rows, as they are with it there.
fn unpinned_landing(
    pinned: Group,
    others: Group,
    pointed: f32,
    last: Option<usize>,
    takes: &dyn Fn(usize) -> bool,
) -> Option<(usize, Option<usize>)> {
    // The pinned rows left, and where those after them start, its own place
    // being among these.
    let left = pinned.count.checked_sub(1)?;
    let first = match left {
        0 => 0.,
        _ => others.first - pinned.pitch,
    };
    let edge = if last.is_some() { first } else { others.first };
    if pointed < edge {
        return None;
    }
    // As if it came from before the first of them.
    let with_it = Group {
        count: others.count + 1,
        first,
        ..others
    };
    let along = pointed - others.pitch / 2.;
    let last = last.map_or(0, |last| last.saturating_sub(left));
    // Its own place comes first there: the others are one further on, which
    // is where they are among all the rows, past the pinned ones left.
    let (to, onto) = landing_or_onto(&[with_it], 0, along, last, &|row| takes(left + row));
    Some((left + to, onto.map(|row| left + row)))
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
/// They do on the frame after it was `held`, or let go, to go where letting
/// it go leaves them (the others of a split it moved whole, or left) or to
/// where Escape puts it back, and when one of them was `regrouped`, pinned
/// or unpinned, by the pointer or by a key.
fn travels(held: bool, regrouped: bool) -> bool {
    held || regrouped
}

/// Whether a tab is carried, in a list of `window`: GPUI's drag, which it
/// keeps for the whole application, was not taken in another window.
pub fn in_progress(window: &Window, cx: &App) -> bool {
    let here = window.window_handle().window_id();
    cx.has_active_drag()
        && cx
            .try_global::<Taken>()
            .is_none_or(|taken| taken.window == here)
}

/// Forgets the tab the drag that ended took, which `window` was carrying:
/// the next drag, of a tab or of anything else, is no other window's.
pub fn forget_taken(window: &Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    if !cx.has_active_drag()
        && cx
            .try_global::<Taken>()
            .is_some_and(|taken| taken.window == here)
    {
        cx.remove_global::<Taken>();
    }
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

/// The folder a drag carries: only its list takes one.
struct DraggedFolder;

/// Which of the elements that take a tab the pointer carries one over, by
/// the key each was given: see [`taking`]. [`ELSEWHERE`] while another
/// window would take it.
#[derive(Default)]
struct OverTaker(Option<u64>);

impl Global for OverTaker {}

/// The key of [`OverTaker`] while the tab is carried out of its window: the
/// list it was taken from lets it be when it is let go, as it does a tab
/// let go over a space's mark.
const ELSEWHERE: u64 = u64::MAX;

/// The tab the drag in progress took, in which window, and where the
/// pointer was in it then. GPUI keeps one drag for the whole application:
/// each window learns from this whether the drag is its own.
#[derive(Clone, Copy, Debug)]
pub struct Taken {
    pub row: Row,
    pub window: WindowId,
    pub at: Point<Pixels>,
}

impl Taken {
    /// The tab taken, when it is one.
    pub fn tab(self) -> Option<TabId> {
        match self.row {
            Row::Tab(tab) => Some(tab),
            Row::Folder(_) => None,
        }
    }
}

impl Global for Taken {}

/// Whether a tab is carried, in a list of `window`: see [`in_progress`],
/// which a folder carried is too.
pub fn carrying_tab(window: &Window, cx: &App) -> bool {
    in_progress(window, cx) && carried_folder(window, cx).is_none()
}

/// The folder carried in a list of `window`, while one is.
pub fn carried_folder(window: &Window, cx: &App) -> Option<FolderId> {
    let here = window.window_handle().window_id();
    match taken(cx).filter(|taken| taken.window == here)?.row {
        Row::Folder(folder) => Some(folder),
        Row::Tab(_) => None,
    }
}

/// Notes that the drag starting now in `window` takes `row`.
fn note_taken(row: Row, window: &Window, cx: &mut App) {
    cx.set_global(OverTaker(None));
    cx.set_global(Taken {
        row,
        window: window.window_handle().window_id(),
        at: window.mouse_position(),
    });
}

/// The tab carried, while one is: see [`Taken`].
pub fn taken(cx: &App) -> Option<Taken> {
    cx.has_active_drag()
        .then(|| cx.try_global::<Taken>().copied())
        .flatten()
}

/// Tells the window the tab was taken in whether another window, or none,
/// takes it where it is carried now: its list then lets it be when it is
/// let go.
pub fn carried_elsewhere(elsewhere: bool, cx: &mut App) {
    let was = cx.default_global::<OverTaker>().0;
    if elsewhere && was != Some(ELSEWHERE) {
        cx.set_global(OverTaker(Some(ELSEWHERE)));
    } else if !elsewhere && was == Some(ELSEWHERE) {
        cx.set_global(OverTaker(None));
    }
}

/// Whether a pointer at `position` in a window of `viewport`, carrying a
/// tab, has taken it out of the window: past its edge by more than
/// [`REACH`], as far as a list lets a tab stray and still take it.
pub fn past_edge(position: Point<Pixels>, viewport: Size<Pixels>) -> bool {
    let (x, y) = (f32::from(position.x), f32::from(position.y));
    let (width, height) = (f32::from(viewport.width), f32::from(viewport.height));
    x < -REACH || y < -REACH || x > width + REACH || y > height + REACH
}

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
    element.on_drag(DraggedTab(tab), move |_, _, window, cx| {
        note_taken(Row::Tab(tab), window, cx);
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
        // GPUI draws its drag in every window drawn while it lasts, each at
        // where the pointer was last in it: only the window it was taken in
        // knows where the pointer is.
        let here = window.window_handle().window_id();
        if taken(cx).is_some_and(|taken| taken.window != here) {
            return div();
        }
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
    /// A tab was let go in the list since it was last drawn: the rows that
    /// letting it go moves travel to their places, the others of a split
    /// that moved whole, or that it left.
    let_go: bool,
}

/// A tab, or a folder, the pointer holds.
struct Held {
    row: Row,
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
    /// The split it was drawn in on the last frame, by its place among
    /// [`Slots::splits`].
    drawn_into: Option<usize>,
    /// It was drawn among the rows of the other group on the last frame:
    /// see [`Slots::crossing`].
    drawn_across: bool,
}

/// The tab a drag carries, as its list is to draw it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Carried {
    row: Row,
    /// Its position among the rows, and the one it would land at.
    from: usize,
    to: usize,
    /// The row it would be let go onto, by its position among the rows as
    /// they were before the tab was taken.
    onto: Option<usize>,
    strayed: bool,
    /// The split it is in, by its place among [`Slots::splits`].
    own: Option<usize>,
    /// The split it would land in, and beside which of its tabs.
    into: Option<InSplit>,
    /// The whole of its split is carried with it: Alt is held.
    whole: bool,
    /// It would land among the rows of the other group.
    across: bool,
}

/// Where in a split a carried tab would land.
#[derive(Clone, Copy, Debug, PartialEq)]
struct InSplit {
    /// The split, by its place among [`Slots::splits`].
    split: usize,
    /// The tab of the split it goes beside, and whether after it.
    beside: TabId,
    after: bool,
}

/// What a tab let go in its list landed as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Landed {
    /// At another position among the rows.
    Moved { tab: TabId, to: usize },
    /// A tab, at this position among the rows, with those of the other
    /// group: pinned, or no longer. `out` of the split it was in, when it
    /// leaves one.
    Across { tab: TabId, to: usize, out: bool },
    /// Onto the row at this position among the rows, as they were.
    Onto { tab: TabId, row: usize },
    /// Among the rows of a split, beside its tab `beside`: before it, or
    /// `after` it.
    IntoSplit {
        tab: TabId,
        beside: TabId,
        after: bool,
    },
    /// Out of the rows of its split, at this position among the rows,
    /// which may be where it was.
    OutOfSplit { tab: TabId, to: usize },
    /// Pulled nowhere: a click on it.
    Clicked(TabId),
    /// A folder, at another position among the rows.
    FolderMoved { folder: FolderId, to: usize },
    /// A folder or a group, at this position among the rows, with those of
    /// the other group.
    FolderAcross { folder: FolderId, to: usize },
    /// A folder, onto the row at this position among the rows.
    FolderOnto { folder: FolderId, row: usize },
    /// A folder pulled nowhere: a click on it.
    FolderClicked(FolderId),
}

impl Landed {
    /// What a list whose rows are its tabs, one each, asks for.
    pub fn as_tabs(self) -> Option<Intent> {
        match self {
            Landed::Moved { tab, to } => Some(Intent::MoveTab(tab, to)),
            Landed::Clicked(tab) => Some(Intent::Activate(tab)),
            Landed::IntoSplit { tab, beside, after } => {
                Some(Intent::SplitBeside(tab, beside, after))
            }
            Landed::OutOfSplit { tab, to } => Some(Intent::OutOfSplit(
                tab,
                Some(Box::new(Intent::MoveTab(tab, to))),
            )),
            // Such a list has no folder to carry, and no row that crosses.
            Landed::Onto { .. }
            | Landed::Across { .. }
            | Landed::FolderAcross { .. }
            | Landed::FolderMoved { .. }
            | Landed::FolderOnto { .. }
            | Landed::FolderClicked(_) => None,
        }
    }
}

impl Carried {
    /// What letting the tab go landed it as.
    fn release(self) -> Option<Landed> {
        let tab = match self.row {
            Row::Tab(tab) => tab,
            Row::Folder(folder) => {
                return match self.onto {
                    Some(row) => Some(Landed::FolderOnto { folder, row }),
                    None if self.across => Some(Landed::FolderAcross {
                        folder,
                        to: self.to,
                    }),
                    None if self.to != self.from => Some(Landed::FolderMoved {
                        folder,
                        to: self.to,
                    }),
                    None if !self.strayed => Some(Landed::FolderClicked(folder)),
                    None => None,
                };
            }
        };
        if let Some(row) = self.onto {
            return Some(Landed::Onto { tab, row });
        }
        if self.across {
            return Some(Landed::Across {
                tab,
                to: self.to,
                out: self.own.is_some() && !self.whole,
            });
        }
        if !self.strayed && self.to == self.from {
            // A hand that shook on the press pulled the tab nowhere: it
            // clicked.
            return Some(Landed::Clicked(tab));
        }
        match self.into {
            // Back where it was in its split.
            Some(into) if Some(into.split) == self.own && self.to == self.from => None,
            Some(InSplit { beside, after, .. }) => Some(Landed::IntoSplit { tab, beside, after }),
            None if self.own.is_some() && !self.whole => {
                Some(Landed::OutOfSplit { tab, to: self.to })
            }
            None if self.to != self.from => Some(Landed::Moved { tab, to: self.to }),
            None => None,
        }
    }
}

/// A row of a list a tab is carried in: a tab, or a folder or a group,
/// which takes a tab let go onto it and is carried too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    Tab(TabId),
    Folder(FolderId),
}

/// The part of a row it is dragged by, all of it but `spared` at its end.
fn grip_over(key: impl Into<ElementId>, spared: f32) -> Stateful<Div> {
    div()
        .id(key)
        .absolute()
        .top_0()
        .bottom_0()
        .left_0()
        .right(px(spared))
        // The pointer keeps this shape while it carries the row.
        .cursor_pointer()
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
    /// While a tab is carried, where each row stands in the split it is
    /// drawn in: see [`drawn_ends`].
    ends: HashMap<Row, SplitEnd>,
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
        let dragging = in_progress(window, cx);
        let pointer = window.mouse_position();
        let groups: HashMap<Row, usize> = rows
            .iter()
            .enumerate()
            .filter_map(|(position, row)| Some((*row, group_of(&slots.groups, position)?.0)))
            .collect();
        let now = Instant::now();
        // Alt carries the whole of a split by one of its tabs.
        let whole = window.modifiers().alt;
        let (carried, travelling, scrolling, ends) = kept.update(cx, |kept, _| {
            let travelling = travels(
                kept.held.is_some() || kept.let_go,
                regrouped(&kept.groups, &groups),
            );
            kept.let_go = false;
            kept.groups = groups;
            // GPUI ended the drag: the tab was let go away from the list, or
            // Escape put it back.
            if !dragging {
                kept.held = None;
            }
            let mut scrolling = false;
            let mut ends = HashMap::new();
            let carried = kept.held.as_mut().and_then(|held| {
                // A tab that closed while it was carried lands nowhere.
                let from = rows.iter().position(|row| *row == held.row)?;
                let folder = matches!(held.row, Row::Folder(_));
                // The list scrolls under the tab first: the tab lands where
                // that leaves the others.
                let elapsed = held.scrolled_at.map_or(Duration::ZERO, |at| {
                    now.saturating_duration_since(at).min(LONGEST_STEP)
                });
                scrolling = slots.scroll_under(pointer, &mut held.held_off, elapsed.as_secs_f32());
                held.scrolled_at = scrolling.then_some(now);
                let corner = pointer - held.grip;
                let last = held.drawn_at.unwrap_or(from);
                // A tab goes onto any row; a folder onto another folder, and
                // a group onto none.
                let takes = |at: usize| {
                    !folder
                        || matches!(rows.get(at), Some(Row::Folder(_)))
                            && !slots.closed_to_folders.iter().any(|rows| rows.holds(at))
                };
                let across = slots
                    .crossing
                    .contains(&held.row)
                    .then(|| {
                        let last = held.drawn_across.then_some(last);
                        slots.crossing_landing(pointer, from, last, &takes)
                    })
                    .flatten();
                held.drawn_across = across.is_some();
                let landing = across.or_else(|| slots.landing(corner, pointer, from, last, &takes));
                let across = across.is_some();
                let own = slots.splits.iter().position(|split| split.holds(from));
                let mut bands = bands(&slots.splits, from, whole || folder);
                if folder {
                    bands.extend(self::bands(&slots.closed_to_folders, from, true));
                }
                // Between rows, and not onto one, it may land in a split.
                let (to, onto, into) = match landing {
                    // A folder goes past the rows that stay together.
                    Some((to, None)) if across && folder => {
                        let (to, _) = split_landing(&bands, to, 0.5, (last, None));
                        (Some(to), None, None)
                    }
                    Some((to, onto)) if across => (Some(to), onto, None),
                    Some((to, None)) => {
                        let lean = slots.lean(corner, from, to);
                        let was = (last, held.drawn_at.map_or(own, |_| held.drawn_into));
                        let (to, into) = split_landing(&bands, to, lean, was);
                        (Some(to), None, into)
                    }
                    Some((to, onto)) => (Some(to), onto, None),
                    // Too far to the side, it is where it was.
                    None => (None, None, own),
                };
                held.strayed |= across || to != Some(from) || slots.away(corner, from);
                let to = to.unwrap_or(from);
                held.drawn_at = Some(to);
                held.drawn_into = into;
                // The rows of a group stay together, and are drawn as no split.
                let split_bands = &bands[..slots.splits.len()];
                ends = drawn_ends(split_bands, rows, from, to, into);
                let into = into.and_then(|split| {
                    let (beside, after) = beside_in(rows, from, to, *bands.get(split)?)?;
                    Some(InSplit {
                        split,
                        beside,
                        after,
                    })
                });
                Some(Carried {
                    row: held.row,
                    from,
                    to,
                    onto,
                    strayed: held.strayed,
                    own,
                    into,
                    whole,
                    across,
                })
            });
            (carried, travelling, scrolling, ends)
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
            ends,
        }
    }

    /// Whether the tabs travel to their places on this frame: see
    /// [`TabDrag::offset`].
    pub fn is_travelling(&self) -> bool {
        self.travelling
    }

    /// Whether a tab of the list is carried.
    pub fn is_on(&self) -> bool {
        self.carried.is_some()
    }

    /// Where `row` is drawn among the rows of a split, `own` being where it
    /// stands in its own: while a tab is carried, the place it would land
    /// at stands in the split it would join, and a split it leaves closes
    /// up without it.
    pub fn split_end(&self, row: Row, own: Option<SplitEnd>) -> Option<SplitEnd> {
        match self.carried {
            Some(_) => self.ends.get(&row).copied(),
            None => own,
        }
    }

    /// Whether `tab` is the one carried: it is under the pointer, and its
    /// place in the list is drawn empty.
    pub fn carries(&self, tab: TabId) -> bool {
        self.carried
            .is_some_and(|carried| carried.row == Row::Tab(tab))
    }

    /// Whether the folder `folder` is the one carried, with what it holds.
    pub fn carries_folder(&self, folder: FolderId) -> bool {
        self.carried
            .is_some_and(|carried| carried.row == Row::Folder(folder))
    }

    /// The row carried, when it would be pinned or unpinned let go where it
    /// is: it is drawn among the rows of the other group.
    pub fn crosses(&self) -> Option<Row> {
        self.carried
            .filter(|carried| carried.across)
            .map(|carried| carried.row)
    }

    /// The tab carried with the whole of its split, Alt held, if one is.
    pub fn carries_whole_split(&self) -> Option<TabId> {
        self.carried
            .filter(|carried| carried.whole)
            .and_then(|carried| match carried.row {
                Row::Tab(tab) => Some(tab),
                Row::Folder(_) => None,
            })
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
        let taking = self.takes(Row::Tab(tab), draw);
        grip_over(key, spared).on_drag(DraggedTab(tab), move |_, grip, window, cx| {
            taking(grip, window, cx)
        })
    }

    /// What the folder `folder` is dragged by, as [`TabDrag::grip`] has a
    /// tab: all of its row.
    pub fn folder_grip(
        &self,
        key: impl Into<ElementId>,
        folder: FolderId,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Stateful<Div> {
        let taking = self.takes(Row::Folder(folder), draw);
        grip_over(key, 0.).on_drag(DraggedFolder, move |_, grip, window, cx| {
            taking(grip, window, cx)
        })
    }

    /// Has the pointer hold `row`, taken at a point of it, once a press on
    /// it becomes a pull, and gives what is drawn under the pointer.
    fn takes(
        &self,
        row: Row,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> impl Fn(Point<Pixels>, &mut Window, &mut App) -> Entity<CarriedTab> + 'static {
        let kept = self.kept.clone();
        let draw: Draw = Rc::new(draw);
        move |grip, window, cx| {
            let held = Held {
                row,
                grip,
                strayed: false,
                // Wherever the pointer is when the list is drawn next, it
                // has been no nearer an end.
                held_off: [1.; 2],
                scrolled_at: None,
                drawn_at: None,
                drawn_into: None,
                drawn_across: false,
            };
            kept.update(cx, |kept, cx| {
                kept.held = Some(held);
                cx.notify();
            });
            note_taken(row, window, cx);
            let draw = draw.clone();
            cx.new(|_| CarriedTab { draw })
        }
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
            let Some(held) = kept.update(cx, |kept, _| {
                let held = kept.held.take();
                kept.let_go = held.is_some();
                held
            }) else {
                return;
            };
            let landed = match carried.filter(|carried| carried.row == held.row) {
                Some(carried) => carried.release(),
                // Let go before a frame was drawn with the tab carried: the
                // press hardly moved.
                None => Some(match held.row {
                    Row::Tab(tab) => Landed::Clicked(tab),
                    Row::Folder(folder) => Landed::FolderClicked(folder),
                }),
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
        .on_drop::<DraggedFolder>({
            let let_go = let_go.clone();
            move |_, window, cx| let_go(window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, {
            let kept = self.kept.clone();
            move |_, window, cx| {
                // Let go over another place that takes tabs, a space's mark
                // or a pane, it is that place's: the list lets it be, and
                // does not first take it out of its split, as it would a tab
                // let go beside the list.
                let taken_elsewhere = cx
                    .try_global::<OverTaker>()
                    .is_some_and(|over| over.0.is_some());
                if in_progress(window, cx) && !taken_elsewhere {
                    let_go(window, cx);
                } else {
                    // The drag was ended before the button was let go, by
                    // Escape, or the tab is taken elsewhere: letting go asks
                    // for nothing more here.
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
    fn a_tab_carried_past_the_edge_of_the_window_leaves_its_list() {
        let viewport = Size {
            width: px(1000.),
            height: px(700.),
        };
        let at = |x: f32, y: f32| past_edge(Point::new(px(x), px(y)), viewport);
        // In the window, and as far beside it as a list takes a tab.
        assert!(!at(500., 300.));
        assert!(!at(-REACH, 300.));
        assert!(!at(1000. + REACH, 700. + REACH));
        // Further, on any side.
        assert!(at(-REACH - 1., 300.));
        assert!(at(500., -REACH - 1.));
        assert!(at(1000. + REACH + 1., 300.));
        assert!(at(500., 700. + REACH + 1.));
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
            row: Row::Tab(TabId::from_u64(7)),
            from,
            to,
            onto: None,
            strayed,
            own: None,
            into: None,
            whole: false,
            across: false,
        }
    }

    #[test]
    fn a_row_let_go_with_the_other_group_crosses_to_it() {
        let tab = TabId::from_u64(7);
        let across = |carried| Carried {
            across: true,
            ..carried
        };
        // At its own position too: the first of the others, let go after
        // the last pinned row.
        for to in [1, 3] {
            assert_eq!(
                across(carried(3, to, true)).release(),
                Some(Landed::Across {
                    tab,
                    to,
                    out: false
                })
            );
        }
        // Out of its split, unless the whole of it is carried.
        for (whole, out) in [(false, true), (true, false)] {
            let of_split = Carried {
                own: Some(0),
                whole,
                ..across(carried(3, 1, true))
            };
            assert_eq!(of_split.release(), Some(Landed::Across { tab, to: 1, out }));
        }
        let folder = FolderId::from_u64(4);
        let carried = Carried {
            row: Row::Folder(folder),
            ..across(carried(3, 1, true))
        };
        assert_eq!(
            carried.release(),
            Some(Landed::FolderAcross { folder, to: 1 })
        );
    }

    #[test]
    fn a_pinned_row_lands_between_the_others_or_onto_one() {
        // Two pinned rows, the hairline's room, then three others.
        let group = |count, first| Group {
            count,
            first,
            pitch: 30.,
        };
        let (pinned, others) = (group(2, 0.), group(3, 70.));
        let at = |pointed, last| unpinned_landing(pinned, others, pointed, last, &|_| true);
        // Up to the first of the others, it is among the pinned ones.
        assert_eq!(at(69., None), None);
        // Before the first, onto it, and after it.
        assert_eq!(at(72., None), Some((1, None)));
        assert_eq!(at(85., None), Some((1, Some(2))));
        assert_eq!(at(98., None), Some((2, None)));
        // Past them all, last.
        assert_eq!(at(400., None), Some((4, None)));
        // Its place is then first there, from where the last pinned row
        // was: it stays until carried up past that.
        assert_eq!(at(45., Some(1)), Some((1, None)));
        assert_eq!(at(39., Some(1)), None);
        // After the first, that one is where its place was.
        assert_eq!(at(55., Some(2)), Some((2, Some(2))));
        // With no other tab, and with no other pinned one.
        let alone =
            |pinned, others, pointed| unpinned_landing(pinned, others, pointed, None, &|_| true);
        assert_eq!(alone(group(2, 0.), group(0, 60.), 65.), Some((1, None)));
        assert_eq!(alone(group(1, 0.), group(2, 40.), 200.), Some((2, None)));
        // None is pinned: nothing is unpinned.
        assert_eq!(alone(group(0, 0.), group(2, 0.), 20.), None);
    }

    #[test]
    fn a_row_of_the_others_lands_between_the_pinned_ones_or_onto_one() {
        let pinned = Group {
            count: 3,
            first: 0.,
            pitch: 30.,
        };
        let at = |pointed, last| pinned_landing(pinned, pointed, last, &|_| true);
        // Past the pinned rows it is not among them.
        assert_eq!(at(95., None), None);
        // Over the middle of the last, onto it; at its end, after it.
        assert_eq!(at(75., None), Some((3, Some(2))));
        assert_eq!(at(88., None), Some((3, None)));
        // Its place is then among them: it stays until past that.
        assert_eq!(at(95., Some(3)), Some((3, None)));
        assert_eq!(at(121., Some(3)), None);
        // Onto the first, and before it.
        assert_eq!(at(15., None), Some((1, Some(0))));
        assert_eq!(at(2., None), Some((0, None)));
        // The rows after its place are one further down.
        assert_eq!(at(45., Some(0)), Some((0, Some(0))));
        // A row that takes none is gone past at its middle.
        assert_eq!(
            pinned_landing(pinned, 40., None, &|_| false),
            Some((1, None))
        );
        // With nothing pinned there is nowhere to go.
        let none = Group { count: 0, ..pinned };
        assert_eq!(pinned_landing(none, 0., None, &|_| true), None);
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
        landing_or_onto(&FOLDERS, 1, along, last, &|_| true)
    }

    #[test]
    fn a_tab_over_the_middle_of_a_row_below_is_let_go_onto_it() {
        // Where it was, it is where it was.
        assert_eq!(from_second(29., 1), (1, None));
        // Its middle over the first fifth of the row below: still above it.
        assert_eq!(from_second(29. + 5., 1), (1, None));
        // Over that row's middle: onto it, the third row as they were.
        assert_eq!(from_second(58., 1), (1, Some(2)));
        // Past its last fifth: below it.
        assert_eq!(from_second(70., 1), (2, None));
        // Over the second fifth of the row below, it is onto it already:
        // the middle 60% of a row takes it.
        assert_eq!(from_second(29. + 21., 1), (1, Some(2)));
        // Further down, over the middle of the fourth row, drawn where the
        // others made room for it: onto that row, the fourth as they were.
        assert_eq!(from_second(87., 2), (2, Some(3)));
    }

    #[test]
    fn a_row_that_takes_none_is_gone_past_at_its_middle() {
        let landing = |along, last| landing_or_onto(&FOLDERS, 1, along, last, &|_| false);
        assert_eq!(landing(57., 1), (1, None));
        assert_eq!(landing(59., 1), (2, None));
        // And back up over it.
        assert_eq!(landing(1., 1), (1, None));
        assert_eq!(landing(-1., 1), (0, None));
    }

    #[test]
    fn a_folder_lands_as_a_folder() {
        let folder = FolderId::from_u64(4);
        let carried = |from, to, strayed| Carried {
            row: Row::Folder(folder),
            ..carried(from, to, strayed)
        };
        assert_eq!(
            carried(2, 4, true).release(),
            Some(Landed::FolderMoved { folder, to: 4 })
        );
        assert_eq!(carried(2, 2, true).release(), None);
        assert_eq!(
            carried(2, 2, false).release(),
            Some(Landed::FolderClicked(folder))
        );
        let onto = Carried {
            onto: Some(5),
            ..carried(2, 4, true)
        };
        assert_eq!(onto.release(), Some(Landed::FolderOnto { folder, row: 5 }));
    }

    #[test]
    fn a_tab_over_the_middle_of_a_row_above_is_let_go_onto_it() {
        // The fourth row carried up over the middle of the second.
        let landing = |along, last| landing_or_onto(&FOLDERS, 3, along, last, &|_| true);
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

    /// The splits of seven rows: a tab, a split of three with room, a tab,
    /// and a split of two taken as full.
    const SPLITS: [SplitRows; 2] = [
        SplitRows {
            first: 1,
            count: 3,
            room: true,
        },
        SplitRows {
            first: 5,
            count: 2,
            room: false,
        },
    ];

    #[test]
    fn the_rows_of_a_split_close_up_on_the_place_of_the_tab_carried() {
        // The first row carried: every split is one row nearer.
        assert_eq!(
            bands(&SPLITS, 0, false),
            [
                Band {
                    start: 0,
                    end: 3,
                    joins: true
                },
                Band {
                    start: 4,
                    end: 6,
                    joins: false
                }
            ]
        );
        // A row of the full split: it goes back among its own.
        let carried = bands(&SPLITS, 6, false);
        assert_eq!(
            carried[0],
            Band {
                start: 1,
                end: 4,
                joins: true
            }
        );
        assert_eq!(
            carried[1],
            Band {
                start: 5,
                end: 6,
                joins: true
            }
        );
        // With Alt, a split moves whole: none takes a tab.
        assert!(bands(&SPLITS, 2, true).iter().all(|band| !band.joins));
    }

    #[test]
    fn a_tab_carried_between_rows_of_a_split_lands_in_it() {
        let bands = bands(&SPLITS, 0, false);
        // Between the first and second rows of the split with room.
        assert_eq!(split_landing(&bands, 1, 0.5, (1, None)), (1, Some(0)));
        assert_eq!(split_landing(&bands, 2, 0.1, (2, Some(0))), (2, Some(0)));
    }

    #[test]
    fn a_tab_kept_out_of_a_full_split_lands_at_its_nearer_end() {
        // The full split is the rows from 4 to 6, with the carried tab's
        // place: 5 is between its two rows.
        let bands = bands(&SPLITS, 0, false);
        assert_eq!(split_landing(&bands, 5, 0.2, (5, None)), (4, None));
        assert_eq!(split_landing(&bands, 5, 0.8, (5, None)), (6, None));
        // Near the middle, it stays at the end it was drawn at.
        assert_eq!(split_landing(&bands, 5, 0.45, (6, None)), (6, None));
        assert_eq!(split_landing(&bands, 5, 0.55, (4, None)), (4, None));
    }

    #[test]
    fn a_tab_at_an_end_of_a_split_goes_in_when_it_leans_towards_its_rows() {
        let bands = bands(&SPLITS, 0, false);
        // After the last row of the split with room: in while it leans up.
        assert_eq!(split_landing(&bands, 3, 0.1, (2, Some(0))), (3, Some(0)));
        assert_eq!(split_landing(&bands, 3, 0.9, (4, None)), (3, None));
        // Before its first row: in while it leans down.
        assert_eq!(split_landing(&bands, 0, 0.9, (0, None)), (0, Some(0)));
        assert_eq!(split_landing(&bands, 0, 0.1, (0, None)), (0, None));
        // Next to a full split, never in it.
        assert_eq!(split_landing(&bands, 4, 0.9, (4, None)), (4, None));
        assert_eq!(split_landing(&bands, 6, 0.1, (6, None)), (6, None));
    }

    #[test]
    fn a_tab_at_its_place_at_the_end_of_its_split_stays_in_it_until_pulled_away() {
        // The last of the split with room, at its place.
        let bands = bands(&SPLITS, 3, false);
        let own = (3, Some(0));
        assert_eq!(split_landing(&bands, 3, 0.5, own), (3, Some(0)));
        // A little lower, still in it.
        assert_eq!(split_landing(&bands, 3, 0.6, own), (3, Some(0)));
        // Pulled past where it changes by more than the stick, out of it.
        assert_eq!(split_landing(&bands, 3, 0.7, own), (3, None));
        // Back, it stays out until it leans in as far.
        assert_eq!(split_landing(&bands, 3, 0.4, (3, None)), (3, None));
        assert_eq!(split_landing(&bands, 3, 0.3, (3, None)), (3, Some(0)));
    }

    #[test]
    fn between_two_splits_a_tab_goes_in_the_one_it_leans_towards() {
        let splits = [
            SplitRows {
                first: 0,
                count: 2,
                room: true,
            },
            SplitRows {
                first: 2,
                count: 2,
                room: true,
            },
        ];
        // The last row carried, to the place between the two splits.
        let bands = bands(&splits, 4, false);
        assert_eq!(split_landing(&bands, 2, 0.1, (1, Some(0))), (2, Some(0)));
        assert_eq!(split_landing(&bands, 2, 0.5, (3, None)), (2, None));
        assert_eq!(split_landing(&bands, 2, 0.9, (3, Some(1))), (2, Some(1)));
    }

    fn tab(id: u64) -> Row {
        Row::Tab(TabId::from_u64(id))
    }

    #[test]
    fn the_place_of_a_tab_carried_into_a_split_is_drawn_in_its_rows() {
        let rows: Vec<Row> = (0..7).map(tab).collect();
        let bands = bands(&SPLITS, 0, false);
        // The first row carried between the second and third of the split.
        let ends = drawn_ends(&bands, &rows, 0, 2, Some(0));
        assert_eq!(ends.get(&tab(1)), Some(&SplitEnd::First));
        assert_eq!(ends.get(&tab(0)), Some(&SplitEnd::Middle));
        assert_eq!(ends.get(&tab(2)), Some(&SplitEnd::Middle));
        assert_eq!(ends.get(&tab(3)), Some(&SplitEnd::Last));
        assert_eq!(ends.get(&tab(5)), Some(&SplitEnd::First));
        assert_eq!(ends.get(&tab(4)), None);
        // Beside it: its place is drawn out of the split.
        let ends = drawn_ends(&bands, &rows, 0, 3, None);
        assert_eq!(ends.get(&tab(0)), None);
        assert_eq!(ends.get(&tab(3)), Some(&SplitEnd::Last));
    }

    #[test]
    fn a_split_left_with_one_row_is_drawn_as_none() {
        let rows: Vec<Row> = (0..7).map(tab).collect();
        // The last of the full split carried away from it.
        let bands = bands(&SPLITS, 6, false);
        let ends = drawn_ends(&bands, &rows, 6, 4, None);
        assert_eq!(ends.get(&tab(5)), None);
        assert_eq!(ends.get(&tab(6)), None);
        // Put back before the other, the two are drawn as one.
        let ends = drawn_ends(&bands, &rows, 6, 5, Some(1));
        assert_eq!(ends.get(&tab(6)), Some(&SplitEnd::First));
        assert_eq!(ends.get(&tab(5)), Some(&SplitEnd::Last));
    }

    #[test]
    fn a_tab_landing_in_a_split_goes_beside_the_row_before_its_place() {
        let rows: Vec<Row> = (0..7).map(tab).collect();
        let bands = bands(&SPLITS, 0, false);
        let id = TabId::from_u64;
        // Between the first two of the split: after the first; after the
        // last of them, after it.
        assert_eq!(beside_in(&rows, 0, 1, bands[0]), Some((id(1), true)));
        assert_eq!(beside_in(&rows, 0, 3, bands[0]), Some((id(3), true)));
        // Before them all: before the first.
        assert_eq!(beside_in(&rows, 0, 0, bands[0]), Some((id(1), false)));
        // A row of the split carried to its start, from below.
        let own = super::bands(&SPLITS, 3, false);
        assert_eq!(beside_in(&rows, 3, 1, own[0]), Some((id(1), false)));
    }

    #[test]
    fn a_tab_leans_by_how_far_past_its_place_it_is() {
        assert_eq!(lean_in(&COLUMN, 2, 3, 140.), 0.5);
        assert_eq!(lean_in(&COLUMN, 2, 3, 140. - 16.5), 0.);
        assert_eq!(lean_in(&COLUMN, 2, 3, 140. + 8.25), 0.75);
        assert_eq!(lean_in(&COLUMN, 2, 4, 400.), 1.);
    }

    fn in_split(own: Option<usize>, into: Option<usize>, to: usize, whole: bool) -> Carried {
        Carried {
            own,
            into: into.map(|split| InSplit {
                split,
                beside: TabId::from_u64(3),
                after: true,
            }),
            whole,
            ..carried(2, to, true)
        }
    }

    #[test]
    fn a_tab_let_go_in_a_split_joins_it_and_one_let_go_out_of_its_own_leaves() {
        let tab = TabId::from_u64(7);
        let beside = TabId::from_u64(3);
        assert_eq!(
            in_split(None, Some(1), 4, false).release(),
            Some(Landed::IntoSplit {
                tab,
                beside,
                after: true
            })
        );
        // Of its own split, at another place in it.
        assert_eq!(
            in_split(Some(1), Some(1), 3, false).release(),
            Some(Landed::IntoSplit {
                tab,
                beside,
                after: true
            })
        );
        // Back at its place in it: nothing.
        assert_eq!(in_split(Some(1), Some(1), 2, false).release(), None);
        // Out of it, even at its place.
        assert_eq!(
            in_split(Some(1), None, 2, false).release(),
            Some(Landed::OutOfSplit { tab, to: 2 })
        );
        // With Alt, the split moves whole.
        assert_eq!(
            in_split(Some(1), None, 5, true).release(),
            Some(Landed::Moved { tab, to: 5 })
        );
        assert_eq!(in_split(Some(1), None, 2, true).release(), None);
    }
}
