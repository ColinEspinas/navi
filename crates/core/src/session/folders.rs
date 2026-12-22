//! The folders of a space's pinned tabs.
//!
//! The pinned tabs of a space are an outline: each stands at the top of it
//! or in a folder, and a folder can hold folders too. A folder has a name,
//! and is open or closed: closed, the tabs in it are not listed, save the
//! one in view. Bookmarks are nothing else: a link the user keeps is a
//! pinned tab, asleep until it is gone to, and the folders keep them in
//! order.
//!
//! The outline is the truth of the pinned tabs' order: the pinned tabs of a
//! space's list follow it, each folder's tabs one after the other, those of
//! the folders in it where those folders stand. What changes the list of
//! tabs, pinning, closing, moving, then has the outline follow
//! ([`Session::tidy_outlines`]): a tab pinned there goes at the end of its
//! top, and one that left it leaves the outline.
//!
//! The other tabs of a space have an outline too, whose folders are its
//! groups: see [`super::groups`]. A group is a folder of one level, among
//! the tabs that are not pinned, and what is said here of a folder's name,
//! of opening and closing it, is said of a group: both are [`Folder`]s,
//! told apart by the outline they stand in ([`Session::is_group`]).

use super::{ClosedTab, PinnedAddress, Session, Space, Split, Tab, TabId};
use crate::{SpaceColor, SpaceIcon};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// What a folder is called until the user names it.
pub const NEW_FOLDER: &str = "New folder";

/// Which folder of a session a folder is, while the browser runs. It is not
/// saved: a folder is saved where it stands in its outline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FolderId(u64);

impl FolderId {
    pub fn as_u64(self) -> u64 {
        self.0
    }

    pub fn from_u64(id: u64) -> Self {
        Self(id)
    }
}

/// A folder of pinned tabs: its name, whether it is open, and the mark the
/// user gave it, if any: an icon and a colour, as a space has. A group is
/// one too.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub(super) id: FolderId,
    pub(super) name: String,
    pub(super) open: bool,
    pub(super) icon: Option<SpaceIcon>,
    pub(super) color: Option<SpaceColor>,
}

impl Folder {
    pub fn id(&self) -> FolderId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether the tabs in it are listed.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The icon the user gave it, which stands for the folder's own.
    pub fn icon(&self) -> Option<SpaceIcon> {
        self.icon
    }

    /// The colour the user gave it, which tints its glyph.
    pub fn color(&self) -> Option<SpaceColor> {
        self.color
    }
}

/// What stands in the outline of the pinned tabs: a pinned tab, or a folder
/// and what it holds, in order.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Entry {
    Tab(TabId),
    Folder(Folder, Vec<Entry>),
}

/// One row of an outline as a list shows them, the pinned tabs' or the
/// others', at its depth in the outline: 0 at the top, 1 in a folder or a
/// group there, and so on.
#[derive(Clone, Debug, PartialEq)]
pub enum OutlineRow {
    Tab {
        id: TabId,
        depth: usize,
    },
    Folder {
        folder: Folder,
        depth: usize,
        /// How many pinned tabs it holds, in the folders in it too.
        tabs: usize,
    },
}

impl OutlineRow {
    pub fn depth(&self) -> usize {
        match self {
            OutlineRow::Tab { depth, .. } | OutlineRow::Folder { depth, .. } => *depth,
        }
    }
}

/// Where in an outline something stands: in a folder or a group, or at the
/// top, and its place among what is there, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutlinePlace {
    pub folder: Option<FolderId>,
    pub index: usize,
}

impl OutlinePlace {
    /// The end of the top of the outline.
    pub const END: OutlinePlace = OutlinePlace {
        folder: None,
        index: usize::MAX,
    };
}

/// Where a tab let go between two rows of a list goes, in the outline of
/// those rows. `rows` are the rows the list shows, the tab's own left out,
/// and it was let go before the row at `at`, or after the last past it. It
/// goes after the row above it: into an open folder, first; after a closed
/// folder or a tab, beside it, in its folder. Let go before the first, it
/// is first; after the last, it is last of the top, out of any folder: one
/// is let into a folder at its end by being let go onto it.
pub fn place_between(rows: &[OutlineRow], at: usize) -> OutlinePlace {
    if at >= rows.len() && !rows.is_empty() {
        return OutlinePlace::END;
    }
    let Some(above) = at.checked_sub(1).map(|above| &rows[above]) else {
        return OutlinePlace {
            folder: None,
            index: 0,
        };
    };
    if let OutlineRow::Folder { folder, .. } = above
        && folder.open
    {
        return OutlinePlace {
            folder: Some(folder.id),
            index: 0,
        };
    }
    // The folder each row is in, and its place there.
    let mut path: Vec<FolderId> = Vec::new();
    let mut counts: Vec<usize> = vec![0];
    let mut placed = OutlinePlace::END;
    for row in &rows[..at] {
        let depth = row.depth().min(path.len());
        path.truncate(depth);
        counts.truncate(depth + 1);
        let index = counts[depth];
        counts[depth] += 1;
        placed = OutlinePlace {
            folder: path.last().copied(),
            index,
        };
        if let OutlineRow::Folder { folder, .. } = row {
            path.push(folder.id);
            counts.push(0);
        }
    }
    OutlinePlace {
        index: placed.index + 1,
        ..placed
    }
}

/// Where a group let go before the row at `at` of `rows`, its own left out,
/// goes in their outline: always at the top, for a group is in no other.
/// Among the rows of another, it goes after that one.
pub fn place_at_top(rows: &[OutlineRow], at: usize) -> OutlinePlace {
    let above = &rows[..at.min(rows.len())];
    OutlinePlace {
        folder: None,
        index: above.iter().filter(|row| row.depth() == 0).count(),
    }
}

/// `rows` as they are while the folder or the group `id` is carried: closed,
/// a row alone, whatever it holds.
pub fn rows_carrying(rows: &[OutlineRow], id: FolderId) -> Vec<OutlineRow> {
    let mut within: Option<usize> = None;
    let mut carried = Vec::with_capacity(rows.len());
    for row in rows {
        if within.is_some_and(|depth| row.depth() > depth) {
            continue;
        }
        within = None;
        let mut row = row.clone();
        if let OutlineRow::Folder { folder, depth, .. } = &mut row
            && folder.id == id
        {
            folder.open = false;
            within = Some(*depth);
        }
        carried.push(row);
    }
    carried
}

/// Pinned tabs and folders to add to a space, as an import brings them.
#[derive(Clone, Debug, PartialEq)]
pub enum PinnedTree {
    Tab {
        url: String,
        title: String,
    },
    Folder {
        name: String,
        entries: Vec<PinnedTree>,
    },
}

impl PinnedTree {
    /// How many tabs it holds, itself included.
    pub fn tab_count(&self) -> usize {
        match self {
            PinnedTree::Tab { .. } => 1,
            PinnedTree::Folder { entries, .. } => entries.iter().map(PinnedTree::tab_count).sum(),
        }
    }

    /// How many folders it holds, itself included.
    pub fn folder_count(&self) -> usize {
        match self {
            PinnedTree::Tab { .. } => 0,
            PinnedTree::Folder { entries, .. } => {
                1 + entries.iter().map(PinnedTree::folder_count).sum::<usize>()
            }
        }
    }
}

/// What is saved of the outline: each entry in order, a tab by its
/// position among the tabs saved of its space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EntrySnapshot {
    Tab(usize),
    Folder {
        name: String,
        #[serde(default)]
        open: bool,
        #[serde(default)]
        entries: Vec<EntrySnapshot>,
        /// The mark the user gave it: by name, as a space's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<SpaceIcon>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "crate::space::read_color"
        )]
        color: Option<SpaceColor>,
    },
}

/// The entries of `entries` and of the folders in them, depth first.
pub(super) fn tabs_in(entries: &[Entry], into: &mut Vec<TabId>) {
    for entry in entries {
        match entry {
            Entry::Tab(id) => into.push(*id),
            Entry::Folder(_, inside) => tabs_in(inside, into),
        }
    }
}

/// The entries of the folder `id`, or of the top for none.
fn entries_of(entries: &mut Vec<Entry>, id: Option<FolderId>) -> Option<&mut Vec<Entry>> {
    let Some(id) = id else {
        return Some(entries);
    };
    entries.iter_mut().find_map(|entry| match entry {
        Entry::Folder(folder, inside) => {
            if folder.id == id {
                Some(inside)
            } else {
                entries_of(inside, Some(id))
            }
        }
        Entry::Tab(_) => None,
    })
}

/// The entries of the folder `folder`, or of the top when it is none or is
/// not in `outline`.
pub(super) fn entries_at(outline: &mut Vec<Entry>, folder: Option<FolderId>) -> &mut Vec<Entry> {
    let found = folder.is_some_and(|id| find_folder(outline, id).is_some());
    match folder {
        Some(_) if found => entries_of(outline, folder).expect("the folder was found"),
        _ => outline,
    }
}

/// Takes the entry `is` names out of `entries`, wherever it is, and says
/// where it was.
pub(super) fn take(
    entries: &mut Vec<Entry>,
    folder: Option<FolderId>,
    is: &dyn Fn(&Entry) -> bool,
) -> Option<(Entry, OutlinePlace)> {
    if let Some(index) = entries.iter().position(is) {
        return Some((entries.remove(index), OutlinePlace { folder, index }));
    }
    entries.iter_mut().find_map(|entry| match entry {
        Entry::Folder(held, inside) => take(inside, Some(held.id), is),
        Entry::Tab(_) => None,
    })
}

pub(super) fn find_folder(entries: &[Entry], id: FolderId) -> Option<(&Folder, &[Entry])> {
    entries.iter().find_map(|entry| match entry {
        Entry::Folder(folder, inside) if folder.id == id => Some((folder, inside.as_slice())),
        Entry::Folder(_, inside) => find_folder(inside, id),
        Entry::Tab(_) => None,
    })
}

fn find_folder_mut(entries: &mut [Entry], id: FolderId) -> Option<&mut Folder> {
    entries.iter_mut().find_map(|entry| match entry {
        Entry::Folder(folder, _) if folder.id == id => Some(folder),
        Entry::Folder(_, inside) => find_folder_mut(inside, id),
        Entry::Tab(_) => None,
    })
}

/// The folder `tab` is in, when it is in one.
pub(super) fn folder_holding(
    entries: &[Entry],
    tab: TabId,
    folder: Option<FolderId>,
) -> Option<Option<FolderId>> {
    entries.iter().find_map(|entry| match entry {
        Entry::Tab(id) if *id == tab => Some(folder),
        Entry::Tab(_) => None,
        Entry::Folder(held, inside) => folder_holding(inside, tab, Some(held.id)),
    })
}

/// Keeps the tabs `keep` says to, wherever they are.
pub(super) fn retain_tabs(entries: &mut Vec<Entry>, keep: &dyn Fn(TabId) -> bool) {
    entries.retain(|entry| !matches!(entry, Entry::Tab(id) if !keep(*id)));
    for entry in entries {
        if let Entry::Folder(_, inside) = entry {
            retain_tabs(inside, keep);
        }
    }
}

/// Keeps the first place of a tab the outline names more than once, as a
/// file written wrong may.
pub(super) fn drop_repeats(entries: &mut Vec<Entry>, seen: &mut HashSet<TabId>) {
    let mut kept = Vec::with_capacity(entries.len());
    for mut entry in entries.drain(..) {
        match &mut entry {
            Entry::Tab(id) if !seen.insert(*id) => continue,
            Entry::Tab(_) => {}
            Entry::Folder(_, inside) => drop_repeats(inside, seen),
        }
        kept.push(entry);
    }
    *entries = kept;
}

/// Puts `entry` at `index` of `entries`, or at their end past it.
pub(super) fn put(entries: &mut Vec<Entry>, index: usize, entry: Entry) {
    let index = index.min(entries.len());
    entries.insert(index, entry);
}

/// The rows of `entries`, at `depth`. `hidden` is whether a closed folder
/// holds them: of those, only the tabs in `shown` are listed, under the
/// folder that holds them.
pub(super) fn rows_of(
    entries: &[Entry],
    depth: usize,
    hidden: bool,
    shown: &[TabId],
    into: &mut Vec<OutlineRow>,
) {
    for entry in entries {
        match entry {
            Entry::Tab(id) if !hidden || shown.contains(id) => {
                into.push(OutlineRow::Tab { id: *id, depth })
            }
            Entry::Tab(_) => {}
            Entry::Folder(folder, inside) => {
                if !hidden {
                    let mut tabs = Vec::new();
                    tabs_in(inside, &mut tabs);
                    into.push(OutlineRow::Folder {
                        folder: folder.clone(),
                        depth,
                        tabs: tabs.len(),
                    });
                }
                let (depth, hidden) = match hidden {
                    // A tab in view in a closed folder in a closed folder
                    // is listed under the one that is listed.
                    true => (depth, true),
                    false => (depth + 1, !folder.open),
                };
                rows_of(inside, depth, hidden, shown, into);
            }
        }
    }
}

/// What is saved of `entries`, the tabs by their place in `kept`.
pub(super) fn saved(entries: &[Entry], kept: &[&Tab]) -> Vec<EntrySnapshot> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            Entry::Tab(id) => kept
                .iter()
                .position(|tab| tab.id == *id)
                .map(EntrySnapshot::Tab),
            Entry::Folder(folder, inside) => Some(EntrySnapshot::Folder {
                name: folder.name.clone(),
                open: folder.open,
                entries: saved(inside, kept),
                icon: folder.icon,
                color: folder.color,
            }),
        })
        .collect()
}

impl Space {
    /// A folder of the space's pinned tabs, or a group of its others,
    /// wherever it is.
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.holding(id).map(|(folder, _)| folder)
    }

    /// The folder or group `id`, and what it holds.
    fn holding(&self, id: FolderId) -> Option<(&Folder, &[Entry])> {
        find_folder(&self.outline, id).or_else(|| find_folder(&self.grouped, id))
    }

    /// The rows of the pinned tabs as a list shows them: each folder, and
    /// under it, when it is open, what it holds. A closed folder still
    /// lists the tab of it that is in view, or shown beside it in a split.
    pub fn pinned_rows(&self, shown: &[TabId]) -> Vec<OutlineRow> {
        let mut rows = Vec::new();
        rows_of(&self.outline, 0, false, shown, &mut rows);
        rows
    }

    /// The folder `tab` is in, when it is a pinned tab in one.
    pub fn folder_of(&self, tab: TabId) -> Option<FolderId> {
        folder_holding(&self.outline, tab, None).flatten()
    }

    /// Where a pinned tab stands in the outline, or a tab that is not in its
    /// group. `None` for a tab that is in neither.
    fn place_of(&self, tab: TabId) -> Option<OutlinePlace> {
        let found = |outline: &Vec<Entry>| {
            let mut outline = outline.clone();
            take(&mut outline, None, &|entry| *entry == Entry::Tab(tab)).map(|(_, place)| place)
        };
        found(&self.outline).or_else(|| found(&self.grouped).filter(|place| place.folder.is_some()))
    }

    /// The tabs in the folder or group `id`, and in the folders in it.
    pub fn tabs_in_folder(&self, id: FolderId) -> Vec<TabId> {
        let mut tabs = Vec::new();
        if let Some((_, inside)) = self.holding(id) {
            tabs_in(inside, &mut tabs);
        }
        tabs
    }

    /// What is saved of the outline, the tabs by their place in `kept`.
    pub(super) fn outline_snapshot(&self, kept: &[&Tab]) -> Vec<EntrySnapshot> {
        // An outline of pinned tabs alone says nothing the order of the
        // tabs does not: none is saved, as before there were folders.
        if self
            .outline
            .iter()
            .all(|entry| matches!(entry, Entry::Tab(_)))
        {
            return Vec::new();
        }
        saved(&self.outline, kept)
    }
}

impl Session {
    /// The folder `id`, in whichever space it is.
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.spaces.iter().find_map(|space| space.folder(id))
    }

    /// The rows of the pinned tabs of the space shown: see
    /// [`Space::pinned_rows`].
    pub fn pinned_rows(&self) -> Vec<OutlineRow> {
        let mut shown = self.shown_tabs();
        shown.extend(self.active_id());
        self.shown_space().pinned_rows(&shown)
    }

    /// The folder a pinned tab is in, when it is in one.
    pub fn folder_of(&self, tab: TabId) -> Option<FolderId> {
        let (space, _) = self.locate(tab)?;
        self.spaces[space].folder_of(tab)
    }

    /// Makes a folder at the end of the pinned tabs of the space shown,
    /// open and empty, and tells its id. A private session pins nothing,
    /// and has no folder: `None`.
    pub fn add_folder(&mut self, name: &str) -> Option<FolderId> {
        if self.private {
            return None;
        }
        let space = self.shown_index();
        Some(self.make_folder(space, name, OutlinePlace::END, Vec::new()))
    }

    /// A folder, or a group, of an id no other had, called `name`, or
    /// `unnamed` for a name of nothing but spaces.
    pub(super) fn new_folder(&mut self, name: &str, unnamed: &str, open: bool) -> Folder {
        self.last_folder += 1;
        let name = match name.trim() {
            "" => unnamed,
            name => name,
        };
        Folder {
            id: FolderId(self.last_folder),
            name: name.to_string(),
            open,
            icon: None,
            color: None,
        }
    }

    /// Makes a folder that holds `entries` at `place` of the outline of the
    /// space at `space`.
    pub(super) fn make_folder(
        &mut self,
        space: usize,
        name: &str,
        place: OutlinePlace,
        entries: Vec<Entry>,
    ) -> FolderId {
        let folder = self.new_folder(name, NEW_FOLDER, true);
        let id = folder.id;
        let at = entries_at(&mut self.spaces[space].outline, place.folder);
        put(at, place.index, Entry::Folder(folder, entries));
        self.tidy_outlines(space);
        id
    }

    /// Gives a folder or a group a mark of the user's: an icon, which stands
    /// for its own, and a colour; none of either is its own again.
    pub fn mark_folder(
        &mut self,
        id: FolderId,
        icon: Option<SpaceIcon>,
        color: Option<SpaceColor>,
    ) {
        fn find(entries: &mut [Entry], id: FolderId) -> Option<&mut Folder> {
            entries.iter_mut().find_map(|entry| match entry {
                Entry::Folder(folder, _) if folder.id == id => Some(folder),
                Entry::Folder(_, inside) => find(inside, id),
                Entry::Tab(_) => None,
            })
        }
        for space in &mut self.spaces {
            let found = find(&mut space.outline, id);
            let found = match found {
                Some(folder) => Some(folder),
                None => find(&mut space.grouped, id),
            };
            if let Some(folder) = found {
                (folder.icon, folder.color) = (icon, color);
                return;
            }
        }
    }

    /// Names a folder anew. A name of nothing but spaces leaves it as it
    /// was.
    pub fn rename_folder(&mut self, id: FolderId, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(folder) = self.folder_mut(id) {
            folder.name = name.to_string();
        }
    }

    /// Opens a folder, its tabs listed under it, or closes it.
    pub fn open_folder(&mut self, id: FolderId, open: bool) {
        if let Some(folder) = self.folder_mut(id) {
            folder.open = open;
        }
    }

    /// Deletes a folder and what it holds: its tabs are closed, each to be
    /// reopened as any closed tab, and the folders in it go with it. A
    /// group is closed so, whole.
    pub fn delete_folder(&mut self, id: FolderId) {
        let Some(space) = self
            .spaces
            .iter()
            .position(|space| space.folder(id).is_some())
        else {
            return;
        };
        let tabs = self.spaces[space].tabs_in_folder(id);
        let Space {
            outline, grouped, ..
        } = &mut self.spaces[space];
        let is_it = |entry: &Entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id);
        if take(outline, None, &is_it).is_none() {
            take(grouped, None, &is_it);
        }
        for tab in tabs {
            // Not as a pinned tab is closed: it goes.
            self.remove(tab);
        }
        self.tidy_outlines(space);
    }

    /// Moves a pinned tab to `place` of the outline of its space: into a
    /// folder, out of one, or to another place where it is. A tab that is
    /// not pinned is pinned there. A folder that is not in the tab's space
    /// leaves it at the end of the top.
    pub fn place_pinned(&mut self, tab: TabId, place: OutlinePlace) {
        let Some((space, _)) = self.locate(tab) else {
            return;
        };
        if !self.tab(tab).is_some_and(Tab::is_pinned) {
            self.pin(tab);
        }
        if !self.tab(tab).is_some_and(Tab::is_pinned) {
            return;
        }
        // The tabs of a split go together, the one named first.
        let together = self.split_tabs_of(tab);
        let outline = &mut self.spaces[space].outline;
        for moved in &together {
            take(outline, None, &|entry| *entry == Entry::Tab(*moved));
        }
        let found = place
            .folder
            .is_none_or(|id| find_folder(outline, id).is_some());
        let place = if found { place } else { OutlinePlace::END };
        let at = entries_at(outline, place.folder);
        let index = place.index.min(at.len());
        for (offset, moved) in together.into_iter().enumerate() {
            at.insert(index + offset, Entry::Tab(moved));
        }
        self.tidy_outlines(space);
    }

    /// Moves `tab` next to `anchor`, a pinned tab of its space: just after
    /// it or just before, in its folder. A tab that is not pinned is pinned
    /// there; a private tab, which is never pinned, stays where it is. The
    /// tabs of a split go together.
    pub(super) fn place_pinned_beside(&mut self, tab: TabId, anchor: TabId, after: bool) {
        let (Some((space, _)), Some((anchor_space, _))) = (self.locate(tab), self.locate(anchor))
        else {
            return;
        };
        let pinned = |session: &Self, id: TabId| session.tab(id).is_some_and(Tab::is_pinned);
        if space != anchor_space
            || !pinned(self, anchor)
            || self.split_tabs_of(tab).contains(&anchor)
        {
            return;
        }
        if !pinned(self, tab) {
            self.pin(tab);
        }
        if !pinned(self, tab) {
            return;
        }
        let together = self.split_tabs_of(tab);
        let outline = &mut self.spaces[space].outline;
        for moved in &together {
            take(outline, None, &|entry| *entry == Entry::Tab(*moved));
        }
        let Some((_, place)) = take(outline, None, &|entry| *entry == Entry::Tab(anchor)) else {
            return self.tidy_outlines(space);
        };
        let at = entries_at(outline, place.folder);
        at.insert(place.index.min(at.len()), Entry::Tab(anchor));
        let index = (place.index + usize::from(after)).min(at.len());
        for (offset, moved) in together.into_iter().enumerate() {
            at.insert(index + offset, Entry::Tab(moved));
        }
        self.tidy_outlines(space);
    }

    /// Moves a folder, with what it holds, to `place` of the outline of its
    /// space. A folder is not put in itself, nor in a folder it holds. A
    /// group goes among the others of its space, at the top: it is in no
    /// other.
    pub fn place_folder(&mut self, id: FolderId, place: OutlinePlace) {
        let Some(space) = self
            .spaces
            .iter()
            .position(|space| space.folder(id).is_some())
        else {
            return;
        };
        let is_it = |entry: &Entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id);
        if self.spaces[space].has_group(id) {
            let grouped = &mut self.spaces[space].grouped;
            if place.folder.is_none()
                && let Some((entry, _)) = take(grouped, None, &is_it)
            {
                put(grouped, place.index, entry);
                self.tidy_outlines(space);
            }
            return;
        }
        let outline = &mut self.spaces[space].outline;
        if let Some(into) = place.folder {
            let within = into == id
                || find_folder(outline, id)
                    .is_some_and(|(_, inside)| find_folder(inside, into).is_some());
            if within {
                return;
            }
        }
        let Some((entry, _)) = take(outline, None, &is_it) else {
            return;
        };
        put(entries_at(outline, place.folder), place.index, entry);
        self.tidy_outlines(space);
    }

    /// Puts the pinned tab `tab` and the pinned tab `onto` together in a new
    /// folder, where `onto` stands, `tab` first: it is let go where it was
    /// held, and `onto` goes under it. Tells its id. Two tabs that are not
    /// pinned are put in a new group so, or `tab` joins the group of `onto`
    /// after it: see [`Session::group_onto`]. `tab` is pinned to go with a
    /// pinned tab, and unpinned to go with another. The two are tabs of one
    /// space, or nothing happens: `None`.
    pub fn fold_together(&mut self, tab: TabId, onto: TabId) -> Option<FolderId> {
        if tab == onto {
            return None;
        }
        let (space, _) = self.locate(onto)?;
        if self.locate(tab)?.0 != space {
            return None;
        }
        if self.tab(onto).is_some_and(Tab::is_pinned) {
            // A private tab stays as it is, and goes with none.
            self.pin(tab);
        } else {
            self.unpin(tab);
        }
        let pinned = |id| self.tab(id).is_some_and(Tab::is_pinned);
        let first = OutlinePlace {
            folder: None,
            index: 0,
        };
        if !pinned(tab) && !pinned(onto) {
            let joins = self.group_of(onto).is_some();
            let group = self.group_onto(tab, onto)?;
            if !joins {
                self.place_unpinned(
                    tab,
                    OutlinePlace {
                        folder: Some(group),
                        ..first
                    },
                );
            }
            return Some(group);
        }
        if !pinned(tab) || !pinned(onto) {
            return None;
        }
        let folder = self.fold_tabs(&[onto, tab])?;
        self.place_pinned(
            tab,
            OutlinePlace {
                folder: Some(folder),
                ..first
            },
        );
        Some(folder)
    }

    /// Puts `tabs`, pinned tabs of one space, in a new folder, in their
    /// order, where the first of them stands, in its folder; and tells its
    /// id. The tabs of a split go together. Those that are not pinned, or
    /// are of another space than the first, stay where they are: `None`
    /// when none is left.
    pub fn fold_tabs(&mut self, tabs: &[TabId]) -> Option<FolderId> {
        let (space, _) = self.locate(*tabs.first()?)?;
        let foldable = |session: &Self, id: TabId| {
            session.tab(id).is_some_and(Tab::is_pinned)
                && session.locate(id).map(|(at, _)| at) == Some(space)
        };
        let mut members: Vec<TabId> = Vec::new();
        for tab in tabs.iter().filter(|tab| foldable(self, **tab)) {
            for id in self.split_tabs_of(*tab) {
                if !members.contains(&id) {
                    members.push(id);
                }
            }
        }
        let lead = *members.first()?;
        let outline = &mut self.spaces[space].outline;
        // The others leave first: where the first is is then where the
        // folder goes.
        for id in members.iter().filter(|id| **id != lead) {
            take(outline, None, &|entry| *entry == Entry::Tab(*id));
        }
        let place =
            take(outline, None, &|entry| *entry == Entry::Tab(lead)).map(|(_, place)| place);
        let place = place.unwrap_or(OutlinePlace::END);
        let entries = members.into_iter().map(Entry::Tab).collect();
        Some(self.make_folder(space, NEW_FOLDER, place, entries))
    }

    /// Adds `trees` to the pinned tabs of the space `space`, at the end of
    /// its top: each tab asleep, at its address, each folder closed. Tells
    /// how many tabs were added.
    pub fn pin_trees(&mut self, space: super::SpaceId, trees: Vec<PinnedTree>) -> usize {
        let Some(space) = self.space_index(space) else {
            return 0;
        };
        if self.private {
            return 0;
        }
        let mut added = 0;
        let entries: Vec<Entry> = trees
            .into_iter()
            .filter_map(|tree| self.entry_of(space, tree, &mut added))
            .collect();
        self.spaces[space].outline.extend(entries);
        self.tidy_outlines(space);
        added
    }

    /// The entry of `tree`, its tabs added asleep to the space at `space`.
    /// A folder that holds no tab is left out.
    fn entry_of(&mut self, space: usize, tree: PinnedTree, added: &mut usize) -> Option<Entry> {
        match tree {
            PinnedTree::Tab { url, title } => {
                // Put in the list directly: tidied now, the outline would
                // take it at its top before its folder is made.
                let id = self.ids.next();
                let mut tab = Tab::new(id, url.clone(), None, false);
                tab.title = title.clone();
                tab.pinned = Some(PinnedAddress { url, title });
                let held = &mut self.spaces[space];
                let position = held.pinned_count();
                held.tabs.insert(position, tab);
                *added += 1;
                Some(Entry::Tab(id))
            }
            PinnedTree::Folder { name, entries } => {
                let inside: Vec<Entry> = entries
                    .into_iter()
                    .filter_map(|tree| self.entry_of(space, tree, added))
                    .collect();
                if inside.is_empty() {
                    return None;
                }
                self.last_folder += 1;
                let name = match name.trim() {
                    "" => NEW_FOLDER.to_string(),
                    name => name.to_string(),
                };
                Some(Entry::Folder(
                    Folder {
                        id: FolderId(self.last_folder),
                        name,
                        open: false,
                        icon: None,
                        color: None,
                    },
                    inside,
                ))
            }
        }
    }

    /// Brings back the outline saved of the space at `space`, whose tabs
    /// were brought back as `brought`, by their place in the file.
    pub(super) fn bring_back_outline(
        &mut self,
        space: usize,
        saved: &[EntrySnapshot],
        brought: &[Option<TabId>],
    ) {
        fn entries(
            session: &mut Session,
            saved: &[EntrySnapshot],
            brought: &[Option<TabId>],
        ) -> Vec<Entry> {
            saved
                .iter()
                .filter_map(|entry| match entry {
                    EntrySnapshot::Tab(at) => brought.get(*at).copied().flatten().map(Entry::Tab),
                    EntrySnapshot::Folder {
                        name,
                        open,
                        entries: inside,
                        icon,
                        color,
                    } => {
                        let inside = entries(session, inside, brought);
                        session.last_folder += 1;
                        Some(Entry::Folder(
                            Folder {
                                id: FolderId(session.last_folder),
                                name: name.clone(),
                                open: *open,
                                icon: *icon,
                                color: *color,
                            },
                            inside,
                        ))
                    }
                })
                .collect()
        }
        let outline = entries(self, saved, brought);
        self.spaces[space].outline = outline;
        self.tidy_outlines(space);
    }

    /// Has the outlines of the space at `space` follow its tabs, and its
    /// tabs the outlines: the pinned tabs' outline (see
    /// [`Session::tidy_pinned`]) and the others' (see
    /// [`Session::tidy_grouped`]). Whatever changes the tabs of a space has
    /// it done.
    pub(super) fn tidy_outlines(&mut self, space: usize) {
        self.tidy_pinned(space);
        self.tidy_grouped(space);
    }

    /// Has the outline of the space at `space` follow its pinned tabs, and
    /// the pinned tabs the outline: a tab that is no longer pinned there
    /// leaves the outline, one pinned there that is not in it goes at the
    /// end of its top, the tabs of a split stand together where the first
    /// of them is, and the pinned tabs of the list are put in the order of
    /// the outline.
    fn tidy_pinned(&mut self, space: usize) {
        let Space {
            tabs,
            outline,
            splits,
            ..
        } = &mut self.spaces[space];
        let pinned: Vec<TabId> = tabs
            .iter()
            .take_while(|tab| tab.is_pinned())
            .map(|tab| tab.id)
            .collect();
        let pinned_set: HashSet<TabId> = pinned.iter().copied().collect();
        retain_tabs(outline, &|id| pinned_set.contains(&id));
        drop_repeats(outline, &mut HashSet::new());
        let mut listed = Vec::new();
        tabs_in(outline, &mut listed);
        let listed: HashSet<TabId> = listed.into_iter().collect();
        for id in &pinned {
            if !listed.contains(id) {
                outline.push(Entry::Tab(*id));
            }
        }
        splits_together(outline, splits, &pinned_set);
        follow_outline(&mut tabs[..pinned.len()], outline);
    }

    /// Where a tab stands in its outline, to bring it back there once
    /// closed: a pinned tab, or one in a group. `None` for another.
    pub(super) fn outline_place_of(&self, tab: TabId) -> Option<OutlinePlace> {
        let (space, _) = self.locate(tab)?;
        self.spaces[space].place_of(tab)
    }

    /// Puts a tab brought back with `closed` where it stood in its outline:
    /// a pinned tab among the pinned ones, or at the end of their top when
    /// its folder is gone; another in its group, while that group is there.
    pub(super) fn bring_back_place(&mut self, tab: TabId, closed: &ClosedTab) {
        let Some(place) = closed.place else {
            return;
        };
        if closed.pinned.is_some() {
            return self.place_pinned(tab, place);
        }
        let space = self.locate(tab).map(|(space, _)| space);
        let group = place
            .folder
            .filter(|group| space.is_some_and(|space| self.spaces[space].has_group(*group)));
        if group.is_some() {
            self.place_unpinned(tab, place);
        }
    }

    /// Has the pinned tabs of a space follow the order a move gave the list
    /// of its tabs: the tab `id`, moved there, goes before the pinned tab
    /// now after it, in that one's folder, or at the end of the top when
    /// none is.
    pub(super) fn follow_pinned_move(&mut self, space: usize, id: TabId) {
        let space_ref = &self.spaces[space];
        let together = self.split_tabs_of(id);
        let pinned = space_ref.pinned_count();
        let last = together
            .iter()
            .filter_map(|tab| space_ref.position(*tab))
            .max();
        let next = last
            .map(|last| last + 1)
            .filter(|next| *next < pinned)
            .map(|next| space_ref.tabs[next].id);
        let place = next
            .and_then(|next| {
                let mut outline = space_ref.outline.clone();
                for moved in &together {
                    take(&mut outline, None, &|entry| *entry == Entry::Tab(*moved));
                }
                take(&mut outline, None, &|entry| *entry == Entry::Tab(next))
                    .map(|(_, place)| place)
            })
            .unwrap_or(OutlinePlace::END);
        self.place_pinned(id, place);
    }

    /// Puts the tab `tab` just before the tab `beside` in the outline of
    /// the space at `space` that holds them, in its folder or its group: a
    /// tab that joins the split of `beside` stands with it there, and the
    /// split does not move to where the tab was. Nothing done unless both
    /// are in one outline.
    pub(super) fn outline_beside(&mut self, space: usize, tab: TabId, beside: TabId) {
        let Space {
            outline, grouped, ..
        } = &mut self.spaces[space];
        let holds = |outline: &Vec<Entry>, id: TabId| folder_holding(outline, id, None).is_some();
        let outline = if holds(outline, beside) {
            outline
        } else {
            grouped
        };
        let mut moved = outline.clone();
        if take(&mut moved, None, &|entry| *entry == Entry::Tab(tab)).is_none() {
            return;
        }
        let Some((_, place)) = take(&mut moved.clone(), None, &|entry| {
            *entry == Entry::Tab(beside)
        }) else {
            return;
        };
        put(
            entries_at(&mut moved, place.folder),
            place.index,
            Entry::Tab(tab),
        );
        *outline = moved;
    }

    fn folder_mut(&mut self, id: FolderId) -> Option<&mut Folder> {
        self.spaces.iter_mut().find_map(|space| {
            let Space {
                outline, grouped, ..
            } = space;
            find_folder_mut(outline, id).or_else(|| find_folder_mut(grouped, id))
        })
    }
}

/// Has the tabs of each split of `splits` that `held` names stand together
/// in `outline`, in their order, where the first of them is.
pub(super) fn splits_together(outline: &mut Vec<Entry>, splits: &[Split], held: &HashSet<TabId>) {
    for split in splits {
        let members: Vec<TabId> = split.tabs().filter(|id| held.contains(id)).collect();
        let Some((first, rest)) = members.split_first() else {
            continue;
        };
        for id in rest {
            take(outline, None, &|entry| *entry == Entry::Tab(*id));
        }
        let Some((_, place)) = take(outline, None, &|entry| *entry == Entry::Tab(*first)) else {
            continue;
        };
        let at = entries_at(outline, place.folder);
        for (offset, id) in members.iter().enumerate() {
            at.insert((place.index + offset).min(at.len()), Entry::Tab(*id));
        }
    }
}

/// Puts `tabs` in the order `outline` has them in. A tab it does not hold
/// goes last.
pub(super) fn follow_outline(tabs: &mut [Tab], outline: &[Entry]) {
    let mut order = Vec::new();
    tabs_in(outline, &mut order);
    let order: HashMap<TabId, usize> = order
        .into_iter()
        .enumerate()
        .map(|(at, id)| (id, at))
        .collect();
    tabs.sort_by_key(|tab| order.get(&tab.id).copied().unwrap_or(usize::MAX));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Placement,
        session::{SessionSnapshot, SpaceSnapshot, TabSnapshot},
    };

    /// A session with a pinned tab on each of `urls`, the last one active.
    fn pinned_session(urls: &[&str]) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let ids: Vec<TabId> = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        for id in &ids {
            session.pin(*id);
        }
        (session, ids)
    }

    fn urls(session: &Session) -> Vec<&str> {
        session.tabs().iter().map(Tab::url).collect()
    }

    /// The rows listed, a tab by its address and a folder by its name, each
    /// after its depth in dots.
    fn rows(session: &Session) -> Vec<String> {
        session
            .pinned_rows()
            .iter()
            .map(|row| match row {
                OutlineRow::Tab { id, depth } => format!(
                    "{}{}",
                    ".".repeat(*depth),
                    session.tab(*id).map_or("?", Tab::url)
                ),
                OutlineRow::Folder {
                    folder,
                    depth,
                    tabs,
                } => {
                    format!("{}[{} {tabs}]", ".".repeat(*depth), folder.name())
                }
            })
            .collect()
    }

    fn inside(folder: FolderId, index: usize) -> OutlinePlace {
        OutlinePlace {
            folder: Some(folder),
            index,
        }
    }

    #[test]
    fn folders_hold_pinned_tabs_and_the_list_follows_them() {
        let (mut session, ids) = pinned_session(&["a", "b", "c", "d"]);
        let work = session.add_folder("Work").expect("a folder");
        session.place_pinned(ids[0], inside(work, 0));
        session.place_pinned(ids[3], inside(work, 0));
        assert_eq!(rows(&session), ["b", "c", "[Work 2]", ".d", ".a"]);
        // The list of tabs has the pinned ones in the outline's order.
        assert_eq!(urls(&session), ["b", "c", "d", "a"]);
        assert_eq!(session.folder_of(ids[3]), Some(work));
        assert_eq!(session.folder_of(ids[1]), None);
    }

    #[test]
    fn a_tab_that_is_not_pinned_is_pinned_in_the_folder_it_is_let_go_in() {
        let mut session = Session::new();
        let [a, b, c] = ["a", "b", "c"].map(|url| session.open(url, Placement::End, true));
        session.pin(a);
        let folder = session.fold_tabs(&[a]).expect("a folder");
        session.place_pinned(b, inside(folder, usize::MAX));
        assert!(session.tab(b).is_some_and(Tab::is_pinned));
        assert_eq!(session.shown_space().tabs_in_folder(folder), [a, b]);
        // Out of its group, and onto a pinned tab: a folder of the two.
        let group = session.group_tabs(&[c]).expect("a group");
        session.place_pinned(a, OutlinePlace::END);
        let made = session.fold_together(c, a).expect("a folder of the two");
        assert_eq!(session.shown_space().tabs_in_folder(made), [c, a]);
        assert!(!session.is_group(group));
        // A private tab is not pinned, and goes with no pinned tab.
        let private = session.open_private("p", Placement::End, true);
        assert_eq!(session.fold_together(private, b), None);
        assert!(session.tab(private).is_some_and(|tab| !tab.is_pinned()));
    }

    #[test]
    fn folders_nest_and_a_folder_is_not_put_in_itself() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        let outer = session.add_folder("Outer").expect("a folder");
        let inner = session.add_folder("Inner").expect("a folder");
        session.place_folder(inner, inside(outer, 0));
        session.place_pinned(ids[0], inside(inner, 0));
        session.place_pinned(ids[1], inside(outer, 9));
        assert_eq!(
            rows(&session),
            ["c", "[Outer 2]", ".[Inner 1]", "..a", ".b"]
        );
        session.place_folder(outer, inside(inner, 0));
        session.place_folder(outer, inside(outer, 0));
        assert_eq!(rows(&session)[1], "[Outer 2]");
        // Taken out of its folders, a tab is at the top again.
        session.place_pinned(ids[0], OutlinePlace::END);
        assert_eq!(rows(&session), ["c", "[Outer 1]", ".[Inner 0]", ".b", "a"]);
    }

    #[test]
    fn a_closed_folder_lists_only_the_tab_of_it_in_view() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        let folder = session.add_folder("F").expect("a folder");
        session.place_pinned(ids[0], inside(folder, 0));
        session.place_pinned(ids[1], inside(folder, 1));
        session.open_folder(folder, false);
        session.activate(ids[2]);
        assert_eq!(rows(&session), ["c", "[F 2]"]);
        session.activate(ids[1]);
        assert_eq!(rows(&session), ["c", "[F 2]", ".b"]);
        // Going from tab to tab passes over what a closed folder holds.
        session.activate(ids[2]);
        session.activate_next();
        assert_eq!(session.active_id(), Some(ids[2]));
        session.open_folder(folder, true);
        session.activate_next();
        assert_eq!(session.active_id(), Some(ids[0]));
    }

    #[test]
    fn a_tab_let_go_between_rows_goes_after_the_row_above_it() {
        let (mut session, ids) = pinned_session(&["a", "b", "c", "d"]);
        let open = session.add_folder("Open").expect("a folder");
        let closed = session.add_folder("Closed").expect("a folder");
        session.place_pinned(ids[1], inside(open, 0));
        session.place_pinned(ids[2], inside(closed, 0));
        session.open_folder(closed, false);
        // a, [Open: b], [Closed], d; `d` is carried.
        let listed: Vec<OutlineRow> = session
            .pinned_rows()
            .into_iter()
            .filter(|row| {
                *row != OutlineRow::Tab {
                    id: ids[3],
                    depth: 0,
                }
            })
            .collect();
        assert_eq!(listed.len(), 4);
        let top = |index| OutlinePlace {
            folder: None,
            index,
        };
        assert_eq!(place_between(&listed, 0), top(0));
        assert_eq!(place_between(&listed, 1), top(1));
        // Under an open folder: first in it.
        assert_eq!(place_between(&listed, 2), inside(open, 0));
        // Under the last of an open folder: last in it.
        assert_eq!(place_between(&listed, 3), inside(open, 1));
        // After the last row: last of the top.
        assert_eq!(place_between(&listed, 4), OutlinePlace::END);
        assert_eq!(place_between(&listed, 9), OutlinePlace::END);
        session.place_pinned(ids[3], place_between(&listed, 3));
        assert_eq!(rows(&session), ["a", "[Open 2]", ".b", ".d", "[Closed 1]"]);
    }

    #[test]
    fn a_pinned_tab_dropped_on_another_makes_a_folder_of_the_two_where_that_one_is() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        let folder = session.fold_together(ids[0], ids[1]).expect("a folder");
        // Where `b` stood, `a` first: let go where it was held.
        assert_eq!(rows(&session), ["[New folder 2]", ".a", ".b", "c"]);
        assert_eq!(session.folder(folder).map(Folder::name), Some(NEW_FOLDER));
        // Not with itself; onto a tab that is not pinned, it is unpinned.
        let other = session.open("d", Placement::End, true);
        assert_eq!(session.fold_together(ids[2], ids[2]), None);
        let group = session.fold_together(ids[2], other).expect("a group");
        assert!(session.is_group(group));
        assert!(session.tab(ids[2]).is_some_and(|tab| !tab.is_pinned()));
    }

    #[test]
    fn a_folder_is_renamed_opened_and_closed() {
        let (mut session, _) = pinned_session(&["a"]);
        let folder = session.add_folder("  ").expect("a folder");
        assert_eq!(session.folder(folder).map(Folder::name), Some(NEW_FOLDER));
        session.rename_folder(folder, " Reading ");
        session.rename_folder(folder, "   ");
        session.open_folder(folder, false);
        let held = session.folder(folder).expect("the folder");
        assert_eq!(held.name(), "Reading");
        assert!(!held.is_open());
        // A private window pins nothing.
        assert_eq!(Session::private(crate::TabIds::new()).add_folder("F"), None);
    }

    #[test]
    fn deleting_a_folder_closes_its_tabs_which_come_back_pinned() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        let outer = session.add_folder("Outer").expect("a folder");
        let inner = session.add_folder("Inner").expect("a folder");
        session.place_folder(inner, inside(outer, 0));
        session.place_pinned(ids[0], inside(outer, 1));
        session.place_pinned(ids[1], inside(inner, 0));
        session.delete_folder(outer);
        assert_eq!(rows(&session), ["c"]);
        assert_eq!(urls(&session), ["c"]);
        session.reopen_closed();
        session.reopen_closed();
        assert_eq!(rows(&session), ["c", "b", "a"]);
    }

    #[test]
    fn a_carried_folder_is_one_closed_row_and_goes_where_it_is_let_go() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        let first = session.add_folder("First").expect("a folder");
        let second = session.add_folder("Second").expect("a folder");
        session.place_pinned(ids[0], inside(first, 0));
        session.place_pinned(ids[1], inside(second, 0));
        assert_eq!(urls(&session), ["c", "a", "b"]);
        let carrying = rows_carrying(&session.pinned_rows(), second);
        let left: Vec<OutlineRow> = carrying
            .into_iter()
            .filter(|row| match row {
                OutlineRow::Folder { folder, .. } => folder.id() != second,
                OutlineRow::Tab { id, .. } => *id != ids[1],
            })
            .collect();
        assert_eq!(left.len(), 3, "what it holds is carried with it");
        // Before every row, with what it holds.
        session.place_folder(second, place_between(&left, 0));
        assert_eq!(urls(&session), ["b", "c", "a"]);
        // After the row of an open folder: into it.
        session.place_folder(second, place_between(&left, 2));
        assert_eq!(urls(&session), ["c", "b", "a"]);
        // Not into itself, nor into a folder it holds.
        session.place_folder(first, inside(second, 0));
        assert_eq!(urls(&session), ["c", "b", "a"]);
    }

    #[test]
    fn unpinning_a_tab_takes_it_out_of_its_folder() {
        let (mut session, ids) = pinned_session(&["a", "b"]);
        let folder = session.fold_together(ids[1], ids[0]).expect("a folder");
        session.unpin(ids[0]);
        assert_eq!(rows(&session), ["[New folder 1]", ".b"]);
        assert_eq!(urls(&session), ["b", "a"]);
        assert_eq!(session.folder_of(ids[0]), None);
        assert_eq!(session.folder_of(ids[1]), Some(folder));
    }

    #[test]
    fn a_pinned_tab_moved_by_its_place_goes_into_the_folder_it_lands_in() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        session.fold_together(ids[2], ids[1]);
        // a, [c, b]: a moved one place later lands before b, in the folder.
        session.move_to(ids[0], 1);
        assert_eq!(rows(&session), ["[New folder 3]", ".c", ".a", ".b"]);
        // Moved to the last place, it is at the end of the top.
        session.move_to(ids[0], 2);
        assert_eq!(rows(&session), ["[New folder 2]", ".c", ".b", "a"]);
    }

    #[test]
    fn the_pinned_tabs_of_a_split_stay_together_in_one_folder() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        assert!(session.split(ids[0], ids[1]));
        let folder = session.add_folder("F").expect("a folder");
        session.place_pinned(ids[1], inside(folder, 0));
        // In the order of the split, the one named first or not.
        assert_eq!(rows(&session), ["c", "[F 2]", ".a", ".b"]);
        assert_eq!(urls(&session), ["c", "a", "b"]);
    }

    #[test]
    fn a_pinned_tab_that_joins_a_split_first_joins_it_where_the_split_is() {
        let (mut session, ids) = pinned_session(&["a", "b", "c", "d"]);
        assert!(session.split(ids[1], ids[2]));
        let folder = session.add_folder("F").expect("a folder");
        session.place_pinned(ids[1], inside(folder, 0));
        assert_eq!(rows(&session), ["a", "d", "[F 2]", ".b", ".c"]);
        // Let go before the first of the split, from the top: the split
        // stays in its folder, and the tab goes in with it.
        assert_eq!(session.join_split_beside(ids[0], ids[1], false), Ok(()));
        assert_eq!(rows(&session), ["d", "[F 3]", ".a", ".b", ".c"]);
        assert_eq!(urls(&session), ["d", "a", "b", "c"]);
        // So it does when let go on the left of the first pane.
        assert_eq!(
            session.drop_into_split(ids[0], ids[3], crate::Edge::Left),
            Ok(())
        );
        assert_eq!(rows(&session), ["[F 4]", ".d", ".a", ".b", ".c"]);
    }

    #[test]
    fn imported_trees_are_pinned_asleep_in_closed_folders() {
        let mut session = Session::new();
        let space = session.shown_space_id();
        let tab = |url: &str| PinnedTree::Tab {
            url: url.into(),
            title: url.to_uppercase(),
        };
        let trees = vec![
            tab("x"),
            PinnedTree::Folder {
                name: "Bar".into(),
                entries: vec![
                    tab("y"),
                    PinnedTree::Folder {
                        name: "Empty".into(),
                        entries: vec![],
                    },
                    PinnedTree::Folder {
                        name: "Deep".into(),
                        entries: vec![tab("z")],
                    },
                ],
            },
        ];
        assert_eq!(trees.iter().map(PinnedTree::tab_count).sum::<usize>(), 3);
        assert_eq!(session.pin_trees(space, trees), 3);
        assert_eq!(rows(&session), ["x", "[Bar 2]"]);
        assert_eq!(urls(&session), ["x", "y", "z"]);
        assert!(
            session
                .tabs()
                .iter()
                .all(|tab| !tab.is_awake() && tab.is_pinned())
        );
        assert_eq!(session.tabs()[1].title(), "Y");
        // Added to a space that has tabs of its own, they come after its
        // pinned ones and before its others.
        let other = session.open("w", Placement::End, true);
        session.pin_trees(space, vec![tab("v")]);
        assert_eq!(urls(&session), ["x", "y", "z", "v", "w"]);
        assert_eq!(session.active_id(), Some(other));
    }

    #[test]
    fn folders_are_saved_and_come_back_as_they_were() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        session.open("d", Placement::End, true);
        let outer = session.add_folder("Outer").expect("a folder");
        let inner = session.add_folder("Inner").expect("a folder");
        session.place_folder(inner, inside(outer, 0));
        session.place_pinned(ids[1], inside(inner, 0));
        session.place_pinned(ids[0], inside(outer, 1));
        session.open_folder(inner, false);
        let before = rows(&session);
        let snapshot = session.snapshot();
        let file = serde_json::to_string(&snapshot).expect("a session is written");
        let read: SessionSnapshot = serde_json::from_str(&file).expect("and read back");
        assert_eq!(read, snapshot);
        let restored = Session::restore(read.clone());
        assert_eq!(rows(&restored), before);
        assert_eq!(urls(&restored), ["c", "b", "a", "d"]);
        // A user who starts without their tabs has their folders still.
        assert_eq!(rows(&Session::restore_pinned(read)), before);
    }

    #[test]
    fn a_session_saved_before_there_were_folders_has_its_pinned_tabs_at_the_top() {
        let file = r#"{
            "spaces": [{
                "name": "Home",
                "icon": "house",
                "tabs": [
                    { "url": "https://pinned.example/", "title": "Pinned", "pinned": true },
                    { "url": "https://other.example/", "title": "Other", "pinned": false }
                ],
                "active": 1
            }],
            "shown": 0
        }"#;
        let read: SessionSnapshot = serde_json::from_str(file).expect("an old session reads");
        assert!(read.spaces[0].outline.is_empty());
        let session = Session::restore(read);
        assert_eq!(rows(&session), ["https://pinned.example/"]);
        // The address it was at is its pinned address.
        let pinned = &session.tabs()[0];
        let pin = pinned.pinned_address().expect("a pinned address");
        assert_eq!(pin.url, "https://pinned.example/");
        assert_eq!(pin.title, "Pinned");
        // Saved again without folders, it is written as it was, with the
        // pinned address now.
        let space = &session.snapshot().spaces[0];
        assert!(space.outline.is_empty());
        assert_eq!(
            space.tabs[0].pinned_at.as_ref().map(|pin| pin.url.as_str()),
            Some("https://pinned.example/")
        );
    }

    #[test]
    fn an_outline_that_names_tabs_the_file_has_not_still_restores() {
        let snapshot = SessionSnapshot {
            spaces: vec![SpaceSnapshot {
                outline: vec![
                    EntrySnapshot::Tab(7),
                    EntrySnapshot::Folder {
                        name: "F".into(),
                        open: true,
                        entries: vec![EntrySnapshot::Tab(0), EntrySnapshot::Tab(0)],
                        icon: None,
                        color: None,
                    },
                ],
                ..SpaceSnapshot::first(
                    vec![
                        TabSnapshot {
                            url: "a".into(),
                            title: String::new(),
                            name: None,
                            tidied: false,
                            pinned: true,
                            pinned_at: None,
                            seen_at: None,
                        },
                        TabSnapshot {
                            url: "b".into(),
                            title: String::new(),
                            name: None,
                            tidied: false,
                            pinned: true,
                            pinned_at: None,
                            seen_at: None,
                        },
                    ],
                    None,
                )
            }],
            shown: 0,
            favorites: Vec::new(),
            window: None,
            ..Default::default()
        };
        let session = Session::restore(snapshot);
        // The tab named twice is listed once, and the one not named at the
        // end of the top.
        assert_eq!(rows(&session), ["[F 1]", ".a", "b"]);
    }
}
