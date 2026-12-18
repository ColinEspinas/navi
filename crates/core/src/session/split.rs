//! Tabs shown together: a split.
//!
//! A split is made of tabs of one space, shown together in the page area,
//! each in a share of it, whenever one of them is the active tab. The
//! active tab is then the one the user works in: it has the keyboard, the
//! address field is its own, and so are the commands about the page in
//! view. Going to another tab of the split moves the work there; going to a
//! tab outside it leaves the split as it is, to be found again when one of
//! its tabs is gone back to.
//!
//! A split has two tabs to four, as Arc's has. They stand in a row, side
//! by side, or in a column, one over the other, each with its share of the
//! line; four may stand in a grid of two rows of two, which shares the
//! width between its two columns and the height between its two rows. A
//! tab joins a split at one of its ends (see [`Session::join_split`]); one
//! that leaves it leaves the others together, the line taking back what it
//! had, and a grid left with three becomes a row.
//!
//! The tabs of a split follow each other in the list, in their order (from
//! left to right, from top to bottom, and in a grid row by row), and are of
//! one kind, pinned or not: they move, are pinned and are unpinned together,
//! and no other tab lands between them. Closing one of them, or moving it
//! to another space, takes it out of the split, which ends when one tab is
//! left; the tab before it in the split takes the place of the active tab
//! when it was the one closed.
//!
//! A split is kept with the session when all its tabs are.

use super::{Session, Space, SpaceId, Tab, TabId};
use serde::{Deserialize, Serialize};

/// The least share of the page area a tab of a split takes along its line,
/// or a column or a row of a grid.
const LEAST_SHARE: f32 = 0.05;
/// The most tabs a split has.
pub const MOST_TABS: usize = 4;

/// Tabs of one space shown together: see [`Session::split`].
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    /// In their order: see [`Arrangement`]. The shares add up to 1.
    panes: Vec<Pane>,
    arrangement: Arrangement,
    /// In a grid: the share of the width its first column takes, and of
    /// the height its first row takes.
    grid: GridShares,
}

/// How the tabs of a split stand in the page area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Arrangement {
    /// Side by side, from left to right.
    #[default]
    Row,
    /// One over the other, from top to bottom.
    Column,
    /// Four, in two rows of two: the first row from left to right, then the
    /// second.
    Grid,
}

impl Arrangement {
    /// The line a tab let go at `edge` makes with one tab: a row from the
    /// sides, a column from the top or the bottom.
    fn of(edge: Edge) -> Self {
        match edge {
            Edge::Left | Edge::Right => Arrangement::Row,
            Edge::Top | Edge::Bottom => Arrangement::Column,
        }
    }
}

/// An edge of the page area, where a tab joins a split.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

impl Edge {
    /// Whether a tab let go there goes first: at the left or the top.
    fn first(self) -> bool {
        matches!(self, Edge::Left | Edge::Top)
    }
}

/// The share of the width the first column of a grid takes, and of the
/// height its first row takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridShares {
    pub column: f32,
    pub row: f32,
}

impl Default for GridShares {
    fn default() -> Self {
        Self {
            column: 0.5,
            row: 0.5,
        }
    }
}

/// Where a tab stood in its split: the tabs just before and after it
/// there, and how the split stood. See [`Session::rejoin_split`].
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SplitPlace {
    before: Option<TabId>,
    after: Option<TabId>,
    arrangement: Arrangement,
}

/// One tab of a split, and the share of its line it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pane {
    tab: TabId,
    share: f32,
}

impl Split {
    /// A split of `tabs`, each taking an equal share, arranged so.
    fn even(tabs: &[TabId], arrangement: Arrangement) -> Self {
        let share = 1. / tabs.len() as f32;
        Self {
            panes: tabs.iter().map(|tab| Pane { tab: *tab, share }).collect(),
            arrangement,
            grid: GridShares::default(),
        }
    }

    /// The tabs, in their order.
    pub fn tabs(&self) -> impl Iterator<Item = TabId> + '_ {
        self.panes.iter().map(|pane| pane.tab)
    }

    /// The share of its line each tab takes, in their order. They add up to
    /// 1. A grid has its own: see [`Split::grid`].
    pub fn shares(&self) -> impl Iterator<Item = f32> + '_ {
        self.panes.iter().map(|pane| pane.share)
    }

    pub fn arrangement(&self) -> Arrangement {
        self.arrangement
    }

    /// The shares of a grid's first column and first row. `None` for a
    /// line.
    pub fn grid(&self) -> Option<GridShares> {
        (self.arrangement == Arrangement::Grid).then_some(self.grid)
    }

    pub fn contains(&self, tab: TabId) -> bool {
        self.panes.iter().any(|pane| pane.tab == tab)
    }

    /// Whether another tab may join it.
    pub fn has_room(&self) -> bool {
        self.panes.len() < MOST_TABS
    }

    /// Takes in `tab` at `edge`: see [`Session::join_split`].
    fn take_in(&mut self, tab: TabId, edge: Edge) {
        let count = self.panes.len() + 1;
        let along = self.arrangement == Arrangement::of(edge);
        let at = if edge.first() { 0 } else { self.panes.len() };
        if along {
            return self.insert_along(at, tab);
        }
        // Across the line: four make a grid, fewer a line the other way.
        let mut tabs: Vec<TabId> = self.tabs().collect();
        tabs.insert(at, tab);
        let arrangement = if count == MOST_TABS {
            Arrangement::Grid
        } else {
            Arrangement::of(edge)
        };
        *self = Split::even(&tabs, arrangement);
    }

    /// Takes in `tab` at `edge` of the pane of `beside`: see
    /// [`Session::drop_into_split`]. Along the line it goes next to that
    /// pane, on that side; across it, it goes at that end of the split, as
    /// [`Split::take_in`] has it.
    fn take_in_beside(&mut self, tab: TabId, beside: TabId, edge: Edge) {
        let at = self.panes.iter().position(|pane| pane.tab == beside);
        match at {
            Some(at) if self.arrangement == Arrangement::of(edge) => {
                self.insert_along(at + usize::from(!edge.first()), tab);
            }
            _ => self.take_in(tab, edge),
        }
    }

    /// Puts `tab` at `at` along the line: the line keeps its shares, each
    /// giving the new tab its part.
    fn insert_along(&mut self, at: usize, tab: TabId) {
        let count = self.panes.len() + 1;
        let kept = (count - 1) as f32 / count as f32;
        for pane in &mut self.panes {
            pane.share *= kept;
        }
        self.panes.insert(
            at.min(self.panes.len()),
            Pane {
                tab,
                share: 1. / count as f32,
            },
        );
    }

    /// The split once `tab`, one of its tabs, is let go at `edge` of the
    /// pane of `onto`, another of them: in a grid the two change places;
    /// in a line `tab` leaves its place for that one, as
    /// [`Split::take_in_beside`] has it.
    fn rearranged(&self, tab: TabId, onto: TabId, edge: Edge) -> Split {
        let mut split = self.clone();
        if split.arrangement == Arrangement::Grid {
            for pane in &mut split.panes {
                if pane.tab == tab {
                    pane.tab = onto;
                } else if pane.tab == onto {
                    pane.tab = tab;
                }
            }
            return split;
        }
        split.let_go(tab);
        split.take_in_beside(tab, onto, edge);
        split
    }

    /// The split once `tab`, one of its tabs, is put just before `beside`,
    /// another of them, or `after` it: its pane goes there with its share.
    /// A grid keeps its shape, its tabs read row by row.
    fn moved_beside(&self, tab: TabId, beside: TabId, after: bool) -> Split {
        let mut split = self.clone();
        if let Some(from) = split.panes.iter().position(|pane| pane.tab == tab) {
            let pane = split.panes.remove(from);
            let at = split
                .panes
                .iter()
                .position(|pane| pane.tab == beside)
                .map_or(split.panes.len(), |at| at + usize::from(after));
            split.panes.insert(at, pane);
        }
        split
    }

    /// Lets `tab` go. Says whether the split still has two tabs or more.
    /// The tabs left share what it took, even when one is left.
    pub(super) fn let_go(&mut self, tab: TabId) -> bool {
        self.panes.retain(|pane| pane.tab != tab);
        if self.arrangement == Arrangement::Grid {
            // Three in a grid would leave a hole: they stand in a row.
            let tabs: Vec<TabId> = self.tabs().collect();
            *self = Split::even(&tabs, Arrangement::Row);
        } else {
            let total: f32 = self.shares().sum();
            for pane in &mut self.panes {
                pane.share /= total;
            }
        }
        self.panes.len() >= 2
    }
}

/// Why a tab let go over a pane does not join the split there: see
/// [`Session::split_if_dropped`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JoinRefusal {
    /// Nothing would change: it was let go over its own pane, or it or the
    /// tab of the pane is gone, or is a peek.
    Nothing,
    /// One of them is a favorite, which is no space's tab.
    Favorite,
    /// They are tabs of two spaces.
    OtherSpace,
    /// One is pinned and the other is not.
    OtherKind,
    /// The split has as many tabs as a split has.
    Full,
}

/// What is saved of a split: its tabs, by their positions among the tabs of
/// their space, in their order, the share each takes, and how they stand.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplitSnapshot {
    pub tabs: Vec<usize>,
    /// A split saved without them is shared evenly. A grid's are even, for
    /// a version that knows no grid to show a row of its four.
    #[serde(default)]
    pub shares: Vec<f32>,
    /// The tabs stand in a column. A split saved before there were columns
    /// is a row.
    #[serde(default, skip_serializing_if = "is_false")]
    pub column: bool,
    /// The tabs stand in a grid: the share of the width its first column
    /// takes, and of the height its first row takes. A split saved before
    /// there were grids is a line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grid: Option<[f32; 2]>,
}

fn is_false(value: &bool) -> bool {
    !value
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

/// The share of a grid's first column or row, kept from its ends. `None`
/// for what is no share.
fn grid_share(share: f32) -> Option<f32> {
    (share.is_finite() && share > 0. && share < 1.)
        .then(|| share.clamp(LEAST_SHARE, 1. - LEAST_SHARE))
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
            let grid = split.grid();
            let shares = match grid {
                Some(_) => vec![1. / tabs.len() as f32; tabs.len()],
                None => split.shares().collect(),
            };
            Some(SplitSnapshot {
                tabs,
                shares,
                column: split.arrangement == Arrangement::Column,
                grid: grid.map(|grid| [grid.column, grid.row]),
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
        self.join_split(tab, beside, Edge::Right)
    }

    /// Whether `tab` and `beside` may make a split: they are tabs of one
    /// space, two and not one, neither in a split already, and both pinned
    /// or neither.
    pub fn can_split(&self, tab: TabId, beside: TabId) -> bool {
        self.can_join(tab, beside) && self.split_of(tab).is_none()
    }

    /// Whether `tab` may join `with` in a split: they are tabs of one
    /// space, two and not one, `tab` in no split and `with` in none or
    /// in one that has room, and both pinned or neither: a tab is not
    /// pinned or unpinned on the way, which would lose it its place.
    pub fn can_join(&self, with: TabId, tab: TabId) -> bool {
        let (Some((space, _)), Some((other_space, _))) = (self.locate(with), self.locate(tab))
        else {
            return false;
        };
        let kind = |id: TabId| self.tab(id).map(Tab::is_pinned);
        with != tab
            && space == other_space
            && kind(with) == kind(tab)
            && self.split_of(tab).is_none()
            && self.split_of(with).is_none_or(Split::has_room)
    }

    /// The split `tab` would make with `with` once let go at `edge`: see
    /// [`Session::join_split`]. `None` unless it may join.
    pub fn split_if_joined(&self, with: TabId, tab: TabId, edge: Edge) -> Option<Split> {
        if !self.can_join(with, tab) {
            return None;
        }
        Some(match self.split_of(with) {
            Some(split) => {
                let mut joined = split.clone();
                joined.take_in(tab, edge);
                joined
            }
            None => {
                let tabs = if edge.first() {
                    [tab, with]
                } else {
                    [with, tab]
                };
                Split::even(&tabs, Arrangement::of(edge))
            }
        })
    }

    /// Shows `tab` at `edge` of the page area with `with` and the tabs of
    /// its split, whenever one of them is the active tab. With `with`
    /// alone, the two make a row from the sides, a column from the top or
    /// the bottom. A split takes it at that end of its line: a fourth tab
    /// let go across the line makes a grid of the four, and a third one a
    /// line of the three the other way. `tab` moves to stand with the
    /// others in the list. Which tab is active stays as it was.
    ///
    /// `false`, and nothing done, unless `tab` may join: see
    /// [`Session::can_join`].
    pub fn join_split(&mut self, with: TabId, tab: TabId, edge: Edge) -> bool {
        let Some(joined) = self.split_if_joined(with, tab, edge) else {
            return false;
        };
        self.put_in_split(with, tab, joined)
    }

    /// The split a tab makes once let go at `edge` of the pane of `onto`, a
    /// tab in view: see [`Session::drop_into_split`]. Why it does not join
    /// there when it does not.
    pub fn split_if_dropped(
        &self,
        onto: TabId,
        tab: TabId,
        edge: Edge,
    ) -> Result<Split, JoinRefusal> {
        self.may_stand_with(onto, tab)?;
        match self.split_of(onto) {
            Some(split) if split.contains(tab) => Ok(split.rearranged(tab, onto, edge)),
            Some(split) if !split.has_room() => Err(JoinRefusal::Full),
            Some(split) => {
                let mut joined = split.clone();
                joined.take_in_beside(tab, onto, edge);
                Ok(joined)
            }
            None => {
                let tabs = if edge.first() {
                    [tab, onto]
                } else {
                    [onto, tab]
                };
                Ok(Split::even(&tabs, Arrangement::of(edge)))
            }
        }
    }

    /// Puts `tab`, let go at `edge` of the pane of `onto`, in the split of
    /// `onto`, as Arc and Zen do. Along the split's line it goes next to
    /// that pane, on that side; across the line it goes at that end of the
    /// split, a fourth tab making a grid and a third a line the other way;
    /// with `onto` alone the two make a row from the sides, a column from
    /// the top or the bottom. A tab of another split leaves it for this
    /// one. One of this split moves there; in a grid it changes places with
    /// `onto`. `tab` moves to stand with the others in the list. Which tab
    /// is active stays as it was.
    ///
    /// Nothing done, and why, when it does not join: see
    /// [`Session::split_if_dropped`].
    pub fn drop_into_split(
        &mut self,
        onto: TabId,
        tab: TabId,
        edge: Edge,
    ) -> Result<(), JoinRefusal> {
        let joined = self.split_if_dropped(onto, tab, edge)?;
        if self
            .split_of(tab)
            .is_some_and(|split| !split.contains(onto))
        {
            self.leave_split(tab);
        }
        if self.put_in_split(onto, tab, joined) {
            Ok(())
        } else {
            Err(JoinRefusal::Nothing)
        }
    }

    /// Puts `tab` in the split of `beside`, just before it in the split's
    /// order, which is the list's, or `after` it: what a tab let go among
    /// the rows of a split in a list asks for. A tab of that split moves
    /// there, its pane with its share, a grid keeping its shape; a tab of
    /// another split leaves it for this one; another tab joins the line
    /// there, each pane giving it its part. The split stays where it is in
    /// the list, and which tab is active stays as it was.
    ///
    /// Nothing done, and why, when `tab` may not stand there (see
    /// [`Session::split_if_dropped`]), when the split has no room for it,
    /// when `beside` is in no split, or when nothing would change.
    pub fn join_split_beside(
        &mut self,
        tab: TabId,
        beside: TabId,
        after: bool,
    ) -> Result<(), JoinRefusal> {
        self.may_stand_with(beside, tab)?;
        let split = self.split_of(beside).ok_or(JoinRefusal::Nothing)?;
        let joined = if split.contains(tab) {
            let moved = split.moved_beside(tab, beside, after);
            if moved == *split {
                return Err(JoinRefusal::Nothing);
            }
            moved
        } else if split.has_room() {
            let at = split
                .tabs()
                .position(|other| other == beside)
                .map_or(0, |at| at + usize::from(after));
            let mut joined = split.clone();
            joined.insert_along(at, tab);
            joined
        } else {
            return Err(JoinRefusal::Full);
        };
        if self
            .split_of(tab)
            .is_some_and(|split| !split.contains(beside))
        {
            self.leave_split(tab);
        }
        if self.put_in_split(beside, tab, joined) {
            Ok(())
        } else {
            Err(JoinRefusal::Nothing)
        }
    }

    /// Puts `tab` in the pane of `blank`, a tab of a split opened for the
    /// user to say what goes there (see [`Session::tabs_for_pane`]): it
    /// takes the place of `blank` in the split and in the list, and is the
    /// active tab where `blank` was. A tab of another split leaves it.
    /// `blank` goes, and nothing of it is kept to reopen: it was never
    /// anything.
    ///
    /// Nothing done, and why, unless `tab` may stand there: a tab of the
    /// space of `blank`, of its kind, not a favorite, and not in its split.
    pub fn fill_pane(&mut self, blank: TabId, tab: TabId) -> Result<(), JoinRefusal> {
        self.may_fill(blank, tab)?;
        if self.split_of(tab).is_some() {
            self.leave_split(tab);
        }
        let Some((space, at)) = self.locate_split(blank) else {
            return Err(JoinRefusal::Nothing);
        };
        let held = &mut self.spaces[space];
        for pane in &mut held.splits[at].panes {
            if pane.tab == blank {
                pane.tab = tab;
            }
        }
        if let Some(from) = held.position(tab) {
            let moved = held.tabs.remove(from);
            let to = held.position(blank).unwrap_or(held.tabs.len());
            held.tabs.insert(to, moved);
        }
        if let Some(gone) = held.position(blank) {
            held.tabs.remove(gone);
        }
        let was_active = held.active == Some(blank);
        self.peeks
            .retain(|peek| peek.tab.id != blank && peek.over != blank);
        self.keep_splits_together(space);
        if was_active {
            if self.spaces[space].id == self.shown {
                self.activate(tab);
            } else {
                self.spaces[space].active = Some(tab);
            }
        }
        Ok(())
    }

    /// The tabs that may be put in the pane of `blank`, a tab of a split:
    /// see [`Session::fill_pane`]. In the order of the list; a new tab page
    /// is not one.
    pub fn tabs_for_pane(&self, blank: TabId) -> Vec<TabId> {
        let Some((space, _)) = self.locate(blank) else {
            return Vec::new();
        };
        self.spaces[space]
            .tabs
            .iter()
            .filter(|tab| tab.built_in() != Some(crate::BuiltIn::NewTab))
            .map(|tab| tab.id)
            .filter(|tab| self.may_fill(blank, *tab).is_ok())
            .collect()
    }

    /// Whether `tab` may be put in the pane of `blank`: see
    /// [`Session::fill_pane`].
    fn may_fill(&self, blank: TabId, tab: TabId) -> Result<(), JoinRefusal> {
        self.may_stand_with(blank, tab)?;
        match self.split_of(blank) {
            Some(split) if !split.contains(tab) => Ok(()),
            _ => Err(JoinRefusal::Nothing),
        }
    }

    /// Whether `tab` may be in a split with `with`, room aside: two tabs of
    /// one space, of one kind, neither a favorite.
    fn may_stand_with(&self, with: TabId, tab: TabId) -> Result<(), JoinRefusal> {
        if with == tab {
            return Err(JoinRefusal::Nothing);
        }
        if self.is_favorite(with) || self.is_favorite(tab) {
            return Err(JoinRefusal::Favorite);
        }
        let (Some((space, _)), Some((other_space, _))) = (self.locate(with), self.locate(tab))
        else {
            return Err(JoinRefusal::Nothing);
        };
        if space != other_space {
            return Err(JoinRefusal::OtherSpace);
        }
        let kind = |id: TabId| self.tab(id).map(Tab::is_pinned);
        if kind(with) != kind(tab) {
            return Err(JoinRefusal::OtherKind);
        }
        Ok(())
    }

    /// Makes `joined`, which `tab` has joined, the split of `with`, and
    /// moves `tab` to stand with its other tabs in the list.
    fn put_in_split(&mut self, with: TabId, tab: TabId, joined: Split) -> bool {
        let Some((space, _)) = self.locate(with) else {
            return false;
        };
        match self.locate_split(with) {
            Some((_, at)) => self.spaces[space].splits[at] = joined,
            None => self.spaces[space].splits.push(joined),
        }
        // `tab` moves to stand by the others in the list, which stay
        // where they are; the pinned ones stand together in the outline too,
        // where the others are.
        let together: Vec<TabId> = self.split_tabs_of(tab);
        if let Some(other) = together.iter().find(|other| **other != tab) {
            self.outline_beside(space, tab, *other);
        }
        let held = &mut self.spaces[space];
        if let Some(from) = held.position(tab) {
            let moved = held.tabs.remove(from);
            let others = together.iter().filter(|other| **other != tab);
            let positions: Vec<usize> = others.filter_map(|other| held.position(*other)).collect();
            let at = if together.first() == Some(&tab) {
                positions.iter().copied().min()
            } else {
                positions.iter().copied().max().map(|last| last + 1)
            };
            held.tabs
                .insert(at.unwrap_or(held.tabs.len()).min(held.tabs.len()), moved);
        }
        self.keep_splits_together(space);
        true
    }

    /// Makes a split of `tabs`, two to four, in a row in their order, as
    /// tabs picked together are opened in split view: the others stand
    /// after the first in the list. A tab of another split leaves it, the
    /// others of that split staying together. Which tab is active stays as
    /// it was.
    ///
    /// Nothing done, and why, unless they may stand together: tabs of one
    /// space and one kind, none a favorite, and no more than a split holds.
    pub fn split_together(&mut self, tabs: &[TabId]) -> Result<(), JoinRefusal> {
        let Some((first, rest)) = tabs.split_first() else {
            return Err(JoinRefusal::Nothing);
        };
        if rest.is_empty() {
            return Err(JoinRefusal::Nothing);
        }
        if tabs.len() > MOST_TABS {
            return Err(JoinRefusal::Full);
        }
        for tab in rest {
            self.may_stand_with(*first, *tab)?;
        }
        let already = self
            .split_of(*first)
            .is_some_and(|split| split.tabs().eq(tabs.iter().copied()));
        if already {
            return Ok(());
        }
        for tab in tabs {
            self.leave_split(*tab);
        }
        for tab in rest {
            if !self.join_split(*first, *tab, Edge::Right) {
                return Err(JoinRefusal::Nothing);
            }
        }
        Ok(())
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

    /// Takes `tab` out of its split, which the others stay in while they
    /// are two or more; it stays where it is in the list, after them. The
    /// tab before it in the split becomes the active tab when it was.
    /// `false` when it is in none.
    pub fn leave_split_alone(&mut self, tab: TabId) -> bool {
        let beside = self.taking_over_from(tab);
        if !self.take_out_of_split(tab) {
            return false;
        }
        if let Some(beside) = beside {
            self.activate(beside);
        }
        true
    }

    /// Takes `tab` out of its split, as letting it go out of the split's
    /// rows in a list does: the others stay together while they are two or
    /// more, and it stays where it is in the list, after them. Which tab is
    /// active stays as it was. `false` when it is in none.
    pub fn take_out_of_split(&mut self, tab: TabId) -> bool {
        let Some((space, _)) = self.locate_split(tab) else {
            return false;
        };
        let others: Vec<TabId> = self
            .split_tabs_of(tab)
            .into_iter()
            .filter(|other| *other != tab)
            .collect();
        self.leave_split(tab);
        // It goes after the others, out of their way, in their group.
        let loosened = self.loosen(space, &[tab], self.group_of(tab));
        let held = &mut self.spaces[space];
        if let (Some(from), Some(last)) = (
            held.position(tab),
            others
                .iter()
                .filter_map(|other| held.position(*other))
                .max(),
        ) && from < last
        {
            let moved = held.tabs.remove(from);
            held.tabs.insert(last, moved);
        }
        self.settle_loosened(space, &loosened);
        self.keep_splits_together(space);
        true
    }

    /// Moves the split `tab` is in to the space `to`, whole: its tabs go
    /// there in their order, after the tabs of their kind, and stand there
    /// in the same split, laid out as it was. The tab of it that was active
    /// is the one that is when the split is gone to. `false`, and nothing
    /// done, when `tab` is in no split or the split is in that space already.
    pub fn move_split_to_space(&mut self, tab: TabId, to: SpaceId) -> bool {
        let (Some((from, at)), Some(into)) = (self.locate_split(tab), self.space_index(to)) else {
            return false;
        };
        if from == into {
            return false;
        }
        let split = self.spaces[from].splits.remove(at);
        let was_active = self.spaces[from]
            .active
            .filter(|active| split.contains(*active));
        let tabs: Vec<TabId> = split.tabs().collect();
        for moved in &tabs {
            self.move_to_space(*moved, to);
        }
        let active_there = self.spaces[into].active;
        self.spaces[into].splits.push(split);
        self.keep_splits_together(into);
        // The split is the one shown there when one of its tabs is, through
        // the tab of it that was active.
        if let (Some(was), Some(there)) = (was_active, active_there)
            && tabs.contains(&there)
            && was != there
        {
            if self.spaces[into].id == self.shown {
                self.activate(was);
            } else {
                self.spaces[into].active = Some(was);
            }
        }
        true
    }

    /// The split `tab` is in, if it is in one.
    pub fn split_of(&self, tab: TabId) -> Option<&Split> {
        let (space, at) = self.locate_split(tab)?;
        Some(&self.spaces[space].splits[at])
    }

    /// The tabs in the page area, in their order: those of the split of
    /// the active tab, or the active tab alone. None while no tab is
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

    /// Gives the tabs of the split `tab` is in these shares of their line,
    /// in their order: made to add up to 1, and none less than a sliver.
    /// Shares that are not one for each tab, or not all more than nothing,
    /// change nothing; nor do they change a grid.
    pub fn resize_split(&mut self, tab: TabId, shares: &[f32]) {
        let Some((space, at)) = self.locate_split(tab) else {
            return;
        };
        let split = &mut self.spaces[space].splits[at];
        if split.arrangement == Arrangement::Grid {
            return;
        }
        if let Some(shares) = normalized(shares, split.panes.len()) {
            for (pane, share) in split.panes.iter_mut().zip(shares) {
                pane.share = share;
            }
        }
    }

    /// Gives the first column of the grid `tab` is in this share of the
    /// width, and its first row this share of the height, each kept from
    /// the ends. What is no share leaves its own as it was.
    pub fn resize_grid(&mut self, tab: TabId, column: f32, row: f32) {
        let Some((space, at)) = self.locate_split(tab) else {
            return;
        };
        let split = &mut self.spaces[space].splits[at];
        if split.arrangement != Arrangement::Grid {
            return;
        }
        if let Some(column) = grid_share(column) {
            split.grid.column = column;
        }
        if let Some(row) = grid_share(row) {
            split.grid.row = row;
        }
    }

    /// Brings back the splits saved of the space at `space`, whose tabs
    /// were brought back as `brought` says, by their position in the file.
    /// A split some of whose tabs are not there, are in another split, or
    /// are not all of one kind, is not brought back; nor one of more tabs
    /// than a split has. A grid of other than four is a row.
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
            if !(2..=MOST_TABS).contains(&tabs.len()) || !one_kind || !distinct || !free {
                continue;
            }
            let grid = split.grid.filter(|_| tabs.len() == MOST_TABS);
            let arrangement = match (grid, split.column) {
                (Some(_), _) => Arrangement::Grid,
                (None, true) => Arrangement::Column,
                (None, false) => Arrangement::Row,
            };
            let mut made = Split::even(&tabs, arrangement);
            if let Some([column, row]) = grid {
                made.grid = GridShares {
                    column: grid_share(column).unwrap_or(0.5),
                    row: grid_share(row).unwrap_or(0.5),
                };
            } else if let Some(shares) = normalized(&split.shares, tabs.len()) {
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

    /// Where `tab` stands in its split, if it is in one.
    pub(super) fn split_place(&self, tab: TabId) -> Option<SplitPlace> {
        let split = self.split_of(tab)?;
        let tabs: Vec<TabId> = split.tabs().collect();
        let at = tabs.iter().position(|other| *other == tab)?;
        Some(SplitPlace {
            before: at.checked_sub(1).map(|before| tabs[before]),
            after: tabs.get(at + 1).copied(),
            arrangement: split.arrangement,
        })
    }

    /// Puts `tab`, reopened, back at `place` in a split: beside the tab it
    /// stood after, or else before the one it stood before, in that tab's
    /// split, or in a new one of the two when that split ended. Says
    /// whether it did: not when neither tab is still open, nor when `tab`
    /// may not join them (see [`Session::can_join`]).
    pub(super) fn rejoin_split(&mut self, tab: TabId, place: &SplitPlace) -> bool {
        let open = |id: &TabId| self.tab(*id).is_some();
        let (with, after) = match (place.before.filter(open), place.after.filter(open)) {
            (Some(before), _) => (before, true),
            (None, Some(after)) => (after, false),
            (None, None) => return false,
        };
        if !self.can_join(with, tab) {
            return false;
        }
        let joined = match self.split_of(with) {
            Some(split) => {
                let mut tabs: Vec<TabId> = split.tabs().collect();
                let at = tabs
                    .iter()
                    .position(|other| *other == with)
                    .map_or(tabs.len(), |at| at + usize::from(after));
                if split.arrangement == place.arrangement {
                    let mut joined = split.clone();
                    joined.insert_along(at, tab);
                    joined
                } else {
                    // A grid that lost a tab stood in a row: with it back, it
                    // is a grid again.
                    tabs.insert(at, tab);
                    let arrangement =
                        if place.arrangement == Arrangement::Grid && tabs.len() == MOST_TABS {
                            Arrangement::Grid
                        } else {
                            split.arrangement
                        };
                    Split::even(&tabs, arrangement)
                }
            }
            None => {
                let tabs = if after { [with, tab] } else { [tab, with] };
                let arrangement = match place.arrangement {
                    Arrangement::Grid => Arrangement::Row,
                    line => line,
                };
                Split::even(&tabs, arrangement)
            }
        };
        self.put_in_split(with, tab, joined)
    }

    /// Takes `tab` out of its split. A split left with one tab ends; the
    /// others share what it took.
    pub(super) fn leave_split(&mut self, tab: TabId) {
        let Some((space, at)) = self.locate_split(tab) else {
            return;
        };
        let splits = &mut self.spaces[space].splits;
        if !splits[at].let_go(tab) {
            splits.remove(at);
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
        self.tidy_outlines(space);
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
    use super::{Arrangement, Edge, GridShares, JoinRefusal};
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

    #[test]
    fn tabs_picked_together_make_a_split_of_their_own_in_their_order() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        assert_eq!(session.split_together(&[tabs[1], tabs[3], tabs[4]]), Ok(()));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[1], tabs[3], tabs[4]]);
        assert_eq!(urls(&session), ["a", "b", "d", "e", "c"]);
        // `a` left its split, which was of two: it is alone.
        assert_eq!(tabs_of(&session, tabs[0]), []);
        // The active tab stays.
        assert_eq!(session.active_id(), Some(tabs[4]));
    }

    #[test]
    fn tabs_picked_together_are_split_two_to_four_of_one_kind() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        assert_eq!(session.split_together(&tabs), Err(JoinRefusal::Full));
        assert_eq!(
            session.split_together(&tabs[..1]),
            Err(JoinRefusal::Nothing)
        );
        session.pin(tabs[0]);
        assert_eq!(
            session.split_together(&tabs[..2]),
            Err(JoinRefusal::OtherKind)
        );
        assert_eq!(tabs_of(&session, tabs[1]), []);
        assert_eq!(session.split_together(&tabs[1..]), Ok(()));
        assert_eq!(tabs_of(&session, tabs[2]), &tabs[1..]);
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
    fn a_split_moved_to_another_space_stays_a_split_there_as_it_was() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        session.split(tabs[1], tabs[2]);
        session.resize_split(tabs[1], &[3., 1.]);
        session.activate(tabs[2]);
        assert!(session.move_split_to_space(tabs[1], work));
        // The tabs left behind are shown one at a time.
        assert_eq!(urls(&session), ["a", "d"]);
        assert_eq!(session.split_of(tabs[0]), None);
        session.show_space(work);
        assert_eq!(urls(&session), ["b", "c"]);
        assert_eq!(
            session
                .split_of(tabs[1])
                .map(|split| split.tabs().collect::<Vec<_>>()),
            Some(vec![tabs[1], tabs[2]])
        );
        assert_eq!(shares_of(&session, tabs[1]), [0.75, 0.25]);
        assert_eq!(session.active_id(), Some(tabs[2]));
        // Not again, nor for a tab in no split.
        assert!(!session.move_split_to_space(tabs[1], work));
        assert!(!session.move_split_to_space(tabs[0], work));
    }

    #[test]
    fn a_split_tab_reopened_goes_back_in_its_split_where_it_stood() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session
            .split_together(&[tabs[0], tabs[1], tabs[2]])
            .expect("three tabs of one space may stand together");
        session.close(tabs[1]);
        let back = session.reopen_closed().expect("a tab was closed");
        assert_eq!(urls(&session), ["a", "b", "c", "d"]);
        assert_eq!(
            session
                .split_of(back)
                .map(|split| split.tabs().collect::<Vec<_>>()),
            Some(vec![tabs[0], back, tabs[2]])
        );
    }

    #[test]
    fn a_split_tab_reopened_after_its_split_ended_makes_it_again() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[1], tabs[2]);
        session.close(tabs[1]);
        assert_eq!(session.split_of(tabs[2]), None);
        let back = session.reopen_closed().expect("a tab was closed");
        assert_eq!(urls(&session), ["a", "b", "c"]);
        assert_eq!(
            session
                .split_of(back)
                .map(|split| split.tabs().collect::<Vec<_>>()),
            Some(vec![back, tabs[2]])
        );
        assert_eq!(session.shown_tabs(), [back, tabs[2]]);
    }

    #[test]
    fn a_split_tab_reopened_once_the_others_are_gone_stands_alone() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[1], tabs[2]);
        session.close(tabs[1]);
        session.close(tabs[2]);
        session.reopen_closed_at(1).expect("b was closed");
        let back = session.active_id().expect("the tab reopened is active");
        assert_eq!(session.split_of(back), None);
    }

    #[test]
    fn a_grid_tab_reopened_makes_the_grid_again() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session
            .split_together(&tabs)
            .expect("four tabs of one space may stand together");
        session.join_split(tabs[0], tabs[3], Edge::Bottom);
        let grid = session.split_of(tabs[0]).map(super::Split::arrangement);
        session.close(tabs[3]);
        let back = session.reopen_closed().expect("a tab was closed");
        let split = session.split_of(back).expect("it is back in the split");
        assert_eq!(Some(split.arrangement()), grid);
        assert_eq!(split.tabs().count(), 4);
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

    fn arrangement_of(session: &Session, tab: TabId) -> Option<Arrangement> {
        session.split_of(tab).map(|split| split.arrangement())
    }

    #[test]
    fn a_tab_let_go_at_an_edge_makes_a_row_from_the_sides_and_a_column_from_the_top() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        assert!(session.join_split(tabs[0], tabs[3], Edge::Left));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[3], tabs[0]]);
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Row));
        // The tab let go moves to stand by the other in the list.
        assert_eq!(urls(&session), ["d", "a", "b", "c"]);

        assert!(session.join_split(tabs[1], tabs[2], Edge::Bottom));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[1], tabs[2]]);
        assert_eq!(arrangement_of(&session, tabs[1]), Some(Arrangement::Column));
    }

    #[test]
    fn a_split_takes_up_to_four_tabs_along_its_line_each_giving_a_share() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        session.resize_split(tabs[0], &[0.25, 0.75]);
        assert!(session.join_split(tabs[0], tabs[2], Edge::Right));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[1], tabs[2]]);
        let shares = shares_of(&session, tabs[0]);
        // The two keep their proportions and the third takes a third.
        assert!((shares[0] - 0.25 * 2. / 3.).abs() < 1e-5, "{shares:?}");
        assert!((shares[1] - 0.75 * 2. / 3.).abs() < 1e-5, "{shares:?}");
        assert!((shares[2] - 1. / 3.).abs() < 1e-5, "{shares:?}");
        assert!(session.join_split(tabs[1], tabs[3], Edge::Left));
        assert_eq!(
            tabs_of(&session, tabs[0]),
            [tabs[3], tabs[0], tabs[1], tabs[2]]
        );
        assert_eq!(urls(&session), ["d", "a", "b", "c", "e"]);
        // Four are as many as a split has.
        assert!(!session.can_join(tabs[0], tabs[4]));
        assert!(!session.join_split(tabs[0], tabs[4], Edge::Right));
        assert_eq!(session.shown_tabs().len(), 1);
        session.activate(tabs[2]);
        assert_eq!(session.shown_tabs(), [tabs[3], tabs[0], tabs[1], tabs[2]]);
    }

    #[test]
    fn a_fourth_tab_let_go_across_the_line_makes_a_grid_and_a_third_a_line_the_other_way() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.split(tabs[0], tabs[1]);
        assert!(session.join_split(tabs[0], tabs[2], Edge::Bottom));
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Column));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[1], tabs[2]]);
        assert!(session.join_split(tabs[0], tabs[3], Edge::Right));
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Grid));
        assert_eq!(
            tabs_of(&session, tabs[0]),
            [tabs[0], tabs[1], tabs[2], tabs[3]]
        );
        let split = session.split_of(tabs[0]).expect("a grid");
        assert_eq!(
            split.grid(),
            Some(GridShares {
                column: 0.5,
                row: 0.5
            })
        );
        assert_eq!(split.shares().collect::<Vec<_>>(), [0.25; 4]);
    }

    #[test]
    fn a_grid_is_resized_by_its_column_and_its_row_within_bounds() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], Edge::Right);
        session.join_split(tabs[0], tabs[3], Edge::Bottom);
        session.resize_grid(tabs[0], 0.3, 0.999);
        let grid = session.split_of(tabs[0]).and_then(|split| split.grid());
        assert_eq!(
            grid,
            Some(GridShares {
                column: 0.3,
                row: 0.95
            })
        );
        // What is no share leaves its own as it was; a line is not resized
        // as a grid, nor a grid as a line.
        session.resize_grid(tabs[0], f32::NAN, 0.4);
        let grid = session.split_of(tabs[0]).and_then(|split| split.grid());
        assert_eq!(
            grid,
            Some(GridShares {
                column: 0.3,
                row: 0.4
            })
        );
        session.resize_split(tabs[0], &[0.1, 0.2, 0.3, 0.4]);
        assert_eq!(shares_of(&session, tabs[0]), [0.25; 4]);
    }

    #[test]
    fn a_tab_that_leaves_a_split_of_three_or_more_leaves_the_others_together() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], Edge::Right);
        session.join_split(tabs[0], tabs[3], Edge::Bottom);
        session.activate(tabs[1]);
        // Out of a grid, the three left stand in a row, shared evenly.
        assert!(session.leave_split_alone(tabs[1]));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[2], tabs[3]]);
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Row));
        // The tab before it takes its place, and it goes after the others.
        assert_eq!(session.active_id(), Some(tabs[0]));
        assert_eq!(urls(&session), ["a", "c", "d", "b", "e"]);
        // Closing one keeps the two others in a split, which takes back
        // what it had.
        session.close(tabs[2]);
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[3]]);
        assert_eq!(shares_of(&session, tabs[0]), [0.5, 0.5]);
        assert!(session.leave_split_alone(tabs[3]));
        assert!(session.split_of(tabs[0]).is_none());
        assert!(!session.leave_split_alone(tabs[3]));
    }

    #[test]
    fn a_column_and_a_grid_are_saved_and_come_back_as_they_were() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e", "f"]);
        session.join_split(tabs[0], tabs[1], Edge::Bottom);
        session.resize_split(tabs[0], &[0.4, 0.6]);
        session.split(tabs[2], tabs[3]);
        session.join_split(tabs[2], tabs[4], Edge::Right);
        session.join_split(tabs[2], tabs[5], Edge::Top);
        session.resize_grid(tabs[2], 0.7, 0.2);

        let snapshot = session.snapshot();
        let written = serde_json::to_value(&snapshot).expect("written");
        let splits = &written["spaces"][0]["splits"];
        assert_eq!(splits[0]["column"], true);
        assert!(splits[0].get("grid").is_none());
        assert!(splits[1].get("column").is_none());
        // A version that knows no grid shows a row of the four.
        assert_eq!(
            splits[1]["shares"],
            serde_json::json!([0.25, 0.25, 0.25, 0.25])
        );

        let restored = Session::restore(snapshot);
        let column = restored.spaces()[0].splits()[0].clone();
        assert_eq!(column.arrangement(), Arrangement::Column);
        assert_eq!(column.shares().collect::<Vec<_>>(), [0.4, 0.6]);
        let grid = restored.spaces()[0].splits()[1].clone();
        assert_eq!(grid.arrangement(), Arrangement::Grid);
        assert_eq!(
            grid.grid(),
            Some(GridShares {
                column: 0.7,
                row: 0.2
            })
        );
        let urls: Vec<&str> = grid
            .tabs()
            .filter_map(|tab| restored.tab(tab))
            .map(|tab| tab.url())
            .collect();
        assert_eq!(urls, ["f", "c", "d", "e"]);
    }

    #[test]
    fn a_split_saved_before_there_were_columns_and_grids_is_a_row() {
        let saved = r#"{
            "spaces": [
                { "name": "Home", "icon": "house",
                  "tabs": [{ "url": "a" }, { "url": "b" }, { "url": "c" },
                           { "url": "d" }, { "url": "e" }, { "url": "f" }],
                  "active": 0,
                  "splits": [
                      { "tabs": [0, 1], "shares": [0.3, 0.7] },
                      { "tabs": [2, 3, 4], "grid": [0.5, 0.5] },
                      { "tabs": [5, 0, 1, 2, 3] }
                  ] }
            ],
            "shown": 0
        }"#;
        let snapshot: SessionSnapshot =
            serde_json::from_str(saved).expect("the file of an older version");
        let restored = Session::restore(snapshot);
        let splits = restored.spaces()[0].splits();
        // The first is a row as it was; a grid of three is a row; five tabs
        // are more than a split has.
        assert_eq!(splits.len(), 2);
        assert_eq!(splits[0].arrangement(), Arrangement::Row);
        assert_eq!(splits[0].shares().collect::<Vec<_>>(), [0.3, 0.7]);
        assert_eq!(splits[1].arrangement(), Arrangement::Row);
        assert_eq!(splits[1].tabs().count(), 3);
    }

    #[test]
    fn a_tab_joins_a_split_of_its_kind_alone_and_what_it_would_make_is_told() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.pin(tabs[0]);
        assert!(!session.can_join(tabs[0], tabs[1]));
        assert!(!session.join_split(tabs[0], tabs[1], Edge::Right));
        assert!(session.split_of(tabs[0]).is_none());
        let joined = session
            .split_if_joined(tabs[1], tabs[2], Edge::Top)
            .expect("two tabs that are not pinned");
        assert_eq!(joined.tabs().collect::<Vec<_>>(), [tabs[2], tabs[1]]);
        assert_eq!(joined.arrangement(), Arrangement::Column);
        // Only told: nothing changed.
        assert!(session.split_of(tabs[1]).is_none());
    }

    #[test]
    fn a_tab_let_go_on_a_pane_goes_beside_it_on_that_side() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        // On the left half of the second pane: between the two.
        assert_eq!(
            session.drop_into_split(tabs[1], tabs[2], Edge::Left),
            Ok(())
        );
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[2], tabs[1]]);
        assert_eq!(urls(&session), ["a", "c", "b", "d", "e"]);
        // Each gives the new one its part.
        let shares = shares_of(&session, tabs[0]);
        assert!(shares.iter().all(|share| (share - 1. / 3.).abs() < 1e-5));
        // On the right half of the first pane: after it.
        assert_eq!(
            session.drop_into_split(tabs[0], tabs[3], Edge::Right),
            Ok(())
        );
        assert_eq!(
            tabs_of(&session, tabs[0]),
            [tabs[0], tabs[3], tabs[2], tabs[1]]
        );
        // Which tab is active is left as it was.
        assert_eq!(session.active_id(), Some(tabs[4]));
    }

    #[test]
    fn a_tab_let_go_on_a_page_alone_makes_a_split_with_it() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        assert_eq!(session.drop_into_split(tabs[1], tabs[0], Edge::Top), Ok(()));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[0], tabs[1]]);
        assert_eq!(arrangement_of(&session, tabs[1]), Some(Arrangement::Column));
    }

    #[test]
    fn a_tab_let_go_across_a_line_goes_at_that_end_of_the_split() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.split(tabs[0], tabs[1]);
        // At the bottom of the first pane of a row: a column of three.
        assert_eq!(
            session.drop_into_split(tabs[0], tabs[2], Edge::Bottom),
            Ok(())
        );
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Column));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[1], tabs[2]]);
        // A fourth across the column: the grid.
        assert_eq!(
            session.drop_into_split(tabs[1], tabs[3], Edge::Left),
            Ok(())
        );
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Grid));
    }

    #[test]
    fn a_tab_of_the_split_let_go_on_another_pane_moves_there() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], Edge::Right);
        assert_eq!(
            session.drop_into_split(tabs[0], tabs[2], Edge::Left),
            Ok(())
        );
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[2], tabs[0], tabs[1]]);
        assert_eq!(urls(&session), ["c", "a", "b", "d"]);
        let total: f32 = shares_of(&session, tabs[0]).iter().sum();
        assert!((total - 1.).abs() < 1e-5);
        // Of two, over the top of the other: a column.
        session.unsplit(tabs[0]);
        session.split(tabs[0], tabs[1]);
        assert_eq!(session.drop_into_split(tabs[0], tabs[1], Edge::Top), Ok(()));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[1], tabs[0]]);
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Column));
        assert_eq!(shares_of(&session, tabs[0]), [0.5, 0.5]);
        // In a full grid, two of its tabs change places.
        session.join_split(tabs[0], tabs[2], Edge::Right);
        session.join_split(tabs[0], tabs[3], Edge::Bottom);
        assert_eq!(arrangement_of(&session, tabs[0]), Some(Arrangement::Grid));
        let before = tabs_of(&session, tabs[0]);
        assert_eq!(
            session.drop_into_split(before[3], before[0], Edge::Left),
            Ok(())
        );
        assert_eq!(
            tabs_of(&session, tabs[0]),
            [before[3], before[1], before[2], before[0]]
        );
        // On its own pane, nothing changes.
        assert_eq!(
            session.drop_into_split(tabs[0], tabs[0], Edge::Left),
            Err(JoinRefusal::Nothing)
        );
    }

    #[test]
    fn a_tab_of_another_split_leaves_it_for_the_one_it_is_let_go_on() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        session.split(tabs[2], tabs[3]);
        session.join_split(tabs[2], tabs[4], Edge::Right);
        assert_eq!(
            session.drop_into_split(tabs[1], tabs[3], Edge::Right),
            Ok(())
        );
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[1], tabs[3]]);
        assert_eq!(tabs_of(&session, tabs[2]), [tabs[2], tabs[4]]);
        assert_eq!(urls(&session), ["a", "b", "d", "c", "e"]);
    }

    #[test]
    fn a_tab_put_in_the_pane_of_a_new_tab_takes_its_place_and_the_new_tab_goes() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[3], tabs[4]);
        session.activate(tabs[0]);
        let blank = session.open(BuiltIn::NewTab.url(), Placement::OpenedBy(tabs[0]), false);
        session.join_split(tabs[0], blank, Edge::Right);
        session.activate(blank);
        let pinned = session.open("f", Placement::End, false);
        session.pin(pinned);
        let elsewhere = session.open("g", Placement::End, false);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        session.move_to_space(elsewhere, work);
        session.add_favorite(tabs[2], None);
        // Not the tabs of the split, of the other kind, of another space,
        // nor a favorite: those of another split may.
        assert_eq!(session.tabs_for_pane(blank), [tabs[1], tabs[3], tabs[4]]);
        assert_eq!(
            session.fill_pane(blank, pinned),
            Err(JoinRefusal::OtherKind)
        );
        assert_eq!(
            session.fill_pane(blank, tabs[2]),
            Err(JoinRefusal::Favorite)
        );

        assert_eq!(session.fill_pane(blank, tabs[3]), Ok(()));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[0], tabs[3]]);
        assert_eq!(session.split_of(tabs[4]), None);
        assert_eq!(session.active_id(), Some(tabs[3]));
        assert!(session.tab(blank).is_none());
        // The new tab was never anything: nothing of it is kept to reopen.
        assert!(!session.can_reopen());
        assert_eq!(urls(&session), ["f", "a", "d", "b", "e"]);
    }

    #[test]
    fn a_tab_let_go_among_the_rows_of_its_split_moves_there_with_its_share() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[1], tabs[2]);
        session.join_split(tabs[1], tabs[3], Edge::Right);
        session.resize_split(tabs[1], &[0.5, 0.3, 0.2]);
        // The last, let go before the first.
        assert_eq!(session.join_split_beside(tabs[3], tabs[1], false), Ok(()));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[3], tabs[1], tabs[2]]);
        assert_eq!(urls(&session), ["a", "d", "b", "c", "e"]);
        let shares = shares_of(&session, tabs[1]);
        for (share, was) in shares.iter().zip([0.2, 0.5, 0.3]) {
            assert!((share - was).abs() < 1e-5, "{shares:?}");
        }
        // The first, let go after the second.
        assert_eq!(session.join_split_beside(tabs[3], tabs[1], true), Ok(()));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[1], tabs[3], tabs[2]]);
        assert_eq!(urls(&session), ["a", "b", "d", "c", "e"]);
        // Where it is already, nothing changes.
        assert_eq!(
            session.join_split_beside(tabs[3], tabs[2], false),
            Err(JoinRefusal::Nothing)
        );
        // A grid keeps its shape, its tabs read row by row.
        session.join_split(tabs[1], tabs[4], Edge::Bottom);
        assert_eq!(arrangement_of(&session, tabs[1]), Some(Arrangement::Grid));
        let before = tabs_of(&session, tabs[1]);
        assert_eq!(
            session.join_split_beside(before[0], before[3], true),
            Ok(())
        );
        assert_eq!(
            tabs_of(&session, tabs[1]),
            [before[1], before[2], before[3], before[0]]
        );
        assert_eq!(arrangement_of(&session, tabs[1]), Some(Arrangement::Grid));
        // Which tab is active is left as it was.
        assert_eq!(session.active_id(), Some(tabs[4]));
    }

    #[test]
    fn a_tab_let_go_among_the_rows_of_a_split_joins_it_there() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[1], tabs[2]);
        // From above, between the two: the split stays where it is.
        assert_eq!(session.join_split_beside(tabs[0], tabs[1], true), Ok(()));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[1], tabs[0], tabs[2]]);
        assert_eq!(urls(&session), ["b", "a", "c", "d", "e"]);
        let shares = shares_of(&session, tabs[1]);
        assert!(shares.iter().all(|share| (share - 1. / 3.).abs() < 1e-5));
        // From below, before the first.
        assert_eq!(session.join_split_beside(tabs[4], tabs[1], false), Ok(()));
        assert_eq!(
            tabs_of(&session, tabs[1]),
            [tabs[4], tabs[1], tabs[0], tabs[2]]
        );
        assert_eq!(urls(&session), ["e", "b", "a", "c", "d"]);
        // A line of four stays a line.
        assert_eq!(arrangement_of(&session, tabs[1]), Some(Arrangement::Row));
        // A tab of another split leaves it: a split of two ends.
        session.unsplit(tabs[1]);
        session.split(tabs[0], tabs[1]);
        session.split(tabs[2], tabs[3]);
        assert_eq!(session.join_split_beside(tabs[3], tabs[0], false), Ok(()));
        assert_eq!(tabs_of(&session, tabs[0]), [tabs[3], tabs[0], tabs[1]]);
        assert!(session.split_of(tabs[2]).is_none());
    }

    #[test]
    fn a_split_that_is_full_or_of_the_other_kind_takes_no_tab_among_its_rows() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e", "f"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], Edge::Right);
        session.join_split(tabs[0], tabs[3], Edge::Right);
        assert_eq!(
            session.join_split_beside(tabs[4], tabs[1], true),
            Err(JoinRefusal::Full)
        );
        session.pin(tabs[5]);
        assert_eq!(
            session.join_split_beside(tabs[5], tabs[1], true),
            Err(JoinRefusal::OtherKind)
        );
        // Beside a tab in no split, there is no split to join.
        assert_eq!(
            session.join_split_beside(tabs[4], tabs[5], true),
            Err(JoinRefusal::OtherKind)
        );
        session.unpin(tabs[5]);
        assert_eq!(
            session.join_split_beside(tabs[4], tabs[5], true),
            Err(JoinRefusal::Nothing)
        );
        assert_eq!(tabs_of(&session, tabs[0]), tabs[..4]);
        assert!(session.split_of(tabs[4]).is_none());
    }

    #[test]
    fn a_tab_taken_out_of_its_split_stays_in_the_list_and_in_view() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], Edge::Right);
        session.activate(tabs[0]);
        // The first: the others stay together, it goes after them, and it
        // is still the active tab, alone in view.
        assert!(session.take_out_of_split(tabs[0]));
        assert_eq!(tabs_of(&session, tabs[1]), [tabs[1], tabs[2]]);
        assert_eq!(urls(&session), ["b", "c", "a", "d"]);
        assert_eq!(session.shown_tabs(), [tabs[0]]);
        // Of two, the split ends.
        assert!(session.take_out_of_split(tabs[2]));
        assert!(session.split_of(tabs[1]).is_none());
        assert!(!session.take_out_of_split(tabs[2]));
    }

    #[test]
    fn a_tab_let_go_on_a_split_it_cannot_join_is_told_why() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e", "f"]);
        // A full split.
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], Edge::Right);
        session.join_split(tabs[0], tabs[3], Edge::Right);
        assert_eq!(
            session.drop_into_split(tabs[0], tabs[4], Edge::Right),
            Err(JoinRefusal::Full)
        );
        // A pinned tab and one that is not.
        session.pin(tabs[5]);
        assert_eq!(
            session.drop_into_split(tabs[4], tabs[5], Edge::Right),
            Err(JoinRefusal::OtherKind)
        );
        session.unpin(tabs[5]);
        // A favorite, either way.
        session.add_favorite(tabs[5], None);
        assert_eq!(
            session.split_if_dropped(tabs[4], tabs[5], Edge::Right),
            Err(JoinRefusal::Favorite)
        );
        assert_eq!(
            session.split_if_dropped(tabs[5], tabs[4], Edge::Right),
            Err(JoinRefusal::Favorite)
        );
        // A tab of another space.
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        session.move_to_space(tabs[4], work);
        assert_eq!(
            session.drop_into_split(tabs[0], tabs[4], Edge::Right),
            Err(JoinRefusal::OtherSpace)
        );
        // Nothing changed.
        assert_eq!(tabs_of(&session, tabs[0]), tabs[..4]);
        assert!(session.split_of(tabs[4]).is_none());
    }
}
