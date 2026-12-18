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
//! ([`Session::tidy_pinned`]): a tab pinned there goes at the end of its
//! top, and one that left it leaves the outline.

use super::{ClosedTab, PinnedAddress, Session, Space, Tab, TabId};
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
}

/// A folder of pinned tabs: its name, and whether it is open.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    id: FolderId,
    name: String,
    open: bool,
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
}

/// What stands in the outline of the pinned tabs: a pinned tab, or a folder
/// and what it holds, in order.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Entry {
    Tab(TabId),
    Folder(Folder, Vec<Entry>),
}

/// One row of the pinned tabs as a list shows them, at its depth in the
/// outline: 0 at the top, 1 in a folder there, and so on.
#[derive(Clone, Debug, PartialEq)]
pub enum PinnedRow {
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

impl PinnedRow {
    pub fn depth(&self) -> usize {
        match self {
            PinnedRow::Tab { depth, .. } | PinnedRow::Folder { depth, .. } => *depth,
        }
    }
}

/// Where in the outline something stands: in a folder, or at the top, and
/// its place among what is there, counted from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinnedPlace {
    pub folder: Option<FolderId>,
    pub index: usize,
}

impl PinnedPlace {
    /// The end of the top of the outline.
    pub const END: PinnedPlace = PinnedPlace {
        folder: None,
        index: usize::MAX,
    };
}

/// Where a pinned tab let go between two rows of a list goes. `rows` are
/// the rows the list shows, the tab's own left out, and it was let go
/// before the row at `at`, or after the last past it. It goes after the
/// row above it: into an open folder, first; after a closed folder or a
/// tab, beside it, in its folder. Let go before the first, it is first;
/// after the last, it is last of the top, out of any folder: one is let
/// into a folder at its end by being let go onto it.
pub fn place_between(rows: &[PinnedRow], at: usize) -> PinnedPlace {
    if at >= rows.len() && !rows.is_empty() {
        return PinnedPlace::END;
    }
    let Some(above) = at.checked_sub(1).map(|above| &rows[above]) else {
        return PinnedPlace {
            folder: None,
            index: 0,
        };
    };
    if let PinnedRow::Folder { folder, .. } = above
        && folder.open
    {
        return PinnedPlace {
            folder: Some(folder.id),
            index: 0,
        };
    }
    // The folder each row is in, and its place there.
    let mut path: Vec<FolderId> = Vec::new();
    let mut counts: Vec<usize> = vec![0];
    let mut placed = PinnedPlace::END;
    for row in &rows[..at] {
        let depth = row.depth().min(path.len());
        path.truncate(depth);
        counts.truncate(depth + 1);
        let index = counts[depth];
        counts[depth] += 1;
        placed = PinnedPlace {
            folder: path.last().copied(),
            index,
        };
        if let PinnedRow::Folder { folder, .. } = row {
            path.push(folder.id);
            counts.push(0);
        }
    }
    PinnedPlace {
        index: placed.index + 1,
        ..placed
    }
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
    },
}

/// The entries of `entries` and of the folders in them, depth first.
fn tabs_in(entries: &[Entry], into: &mut Vec<TabId>) {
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
fn entries_at(outline: &mut Vec<Entry>, folder: Option<FolderId>) -> &mut Vec<Entry> {
    let found = folder.is_some_and(|id| find_folder(outline, id).is_some());
    match folder {
        Some(_) if found => entries_of(outline, folder).expect("the folder was found"),
        _ => outline,
    }
}

/// Takes the entry `is` names out of `entries`, wherever it is, and says
/// where it was.
fn take(
    entries: &mut Vec<Entry>,
    folder: Option<FolderId>,
    is: &dyn Fn(&Entry) -> bool,
) -> Option<(Entry, PinnedPlace)> {
    if let Some(index) = entries.iter().position(is) {
        return Some((entries.remove(index), PinnedPlace { folder, index }));
    }
    entries.iter_mut().find_map(|entry| match entry {
        Entry::Folder(held, inside) => take(inside, Some(held.id), is),
        Entry::Tab(_) => None,
    })
}

fn find_folder(entries: &[Entry], id: FolderId) -> Option<(&Folder, &[Entry])> {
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
fn folder_holding(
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
fn retain_tabs(entries: &mut Vec<Entry>, keep: &dyn Fn(TabId) -> bool) {
    entries.retain(|entry| !matches!(entry, Entry::Tab(id) if !keep(*id)));
    for entry in entries {
        if let Entry::Folder(_, inside) = entry {
            retain_tabs(inside, keep);
        }
    }
}

/// Keeps the first place of a tab the outline names more than once, as a
/// file written wrong may.
fn drop_repeats(entries: &mut Vec<Entry>, seen: &mut HashSet<TabId>) {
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
fn put(entries: &mut Vec<Entry>, index: usize, entry: Entry) {
    let index = index.min(entries.len());
    entries.insert(index, entry);
}

/// The rows of `entries`, at `depth`. `hidden` is whether a closed folder
/// holds them: of those, only the tabs in `shown` are listed, under the
/// folder that holds them.
fn rows_of(
    entries: &[Entry],
    depth: usize,
    hidden: bool,
    shown: &[TabId],
    into: &mut Vec<PinnedRow>,
) {
    for entry in entries {
        match entry {
            Entry::Tab(id) if !hidden || shown.contains(id) => {
                into.push(PinnedRow::Tab { id: *id, depth })
            }
            Entry::Tab(_) => {}
            Entry::Folder(folder, inside) => {
                if !hidden {
                    let mut tabs = Vec::new();
                    tabs_in(inside, &mut tabs);
                    into.push(PinnedRow::Folder {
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

impl Space {
    /// The folders of the space's outline, wherever they are.
    pub fn folder(&self, id: FolderId) -> Option<&Folder> {
        find_folder(&self.outline, id).map(|(folder, _)| folder)
    }

    /// The rows of the pinned tabs as a list shows them: each folder, and
    /// under it, when it is open, what it holds. A closed folder still
    /// lists the tab of it that is in view, or shown beside it in a split.
    pub fn pinned_rows(&self, shown: &[TabId]) -> Vec<PinnedRow> {
        let mut rows = Vec::new();
        rows_of(&self.outline, 0, false, shown, &mut rows);
        rows
    }

    /// The folder `tab` is in, when it is a pinned tab in one.
    pub fn folder_of(&self, tab: TabId) -> Option<FolderId> {
        folder_holding(&self.outline, tab, None).flatten()
    }

    /// Where a pinned tab stands in the outline.
    fn place_of(&self, tab: TabId) -> Option<PinnedPlace> {
        let mut outline = self.outline.clone();
        take(&mut outline, None, &|entry| *entry == Entry::Tab(tab)).map(|(_, place)| place)
    }

    /// The tabs in the folder `id`, and in the folders in it.
    pub fn tabs_in_folder(&self, id: FolderId) -> Vec<TabId> {
        let mut tabs = Vec::new();
        if let Some((_, inside)) = find_folder(&self.outline, id) {
            tabs_in(inside, &mut tabs);
        }
        tabs
    }

    /// What is saved of the outline, the tabs by their place in `kept`.
    pub(super) fn outline_snapshot(&self, kept: &[&Tab]) -> Vec<EntrySnapshot> {
        fn saved(entries: &[Entry], kept: &[&Tab]) -> Vec<EntrySnapshot> {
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
                    }),
                })
                .collect()
        }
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
    pub fn pinned_rows(&self) -> Vec<PinnedRow> {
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
        Some(self.make_folder(space, name, PinnedPlace::END, Vec::new()))
    }

    /// Makes a folder that holds `entries` at `place` of the outline of the
    /// space at `space`.
    fn make_folder(
        &mut self,
        space: usize,
        name: &str,
        place: PinnedPlace,
        entries: Vec<Entry>,
    ) -> FolderId {
        self.last_folder += 1;
        let id = FolderId(self.last_folder);
        let name = match name.trim() {
            "" => NEW_FOLDER,
            name => name,
        };
        let folder = Folder {
            id,
            name: name.to_string(),
            open: true,
        };
        let at = entries_at(&mut self.spaces[space].outline, place.folder);
        put(at, place.index, Entry::Folder(folder, entries));
        self.tidy_pinned(space);
        id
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
    /// reopened as any closed tab, and the folders in it go with it.
    pub fn delete_folder(&mut self, id: FolderId) {
        let Some(space) = self
            .spaces
            .iter()
            .position(|space| space.folder(id).is_some())
        else {
            return;
        };
        let tabs = self.spaces[space].tabs_in_folder(id);
        let outline = &mut self.spaces[space].outline;
        take(
            outline,
            None,
            &|entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id),
        );
        for tab in tabs {
            // Not as a pinned tab is closed: it goes.
            self.remove(tab);
        }
        self.tidy_pinned(space);
    }

    /// Moves a pinned tab to `place` of the outline of its space: into a
    /// folder, out of one, or to another place where it is. A tab that is
    /// not pinned is pinned there. A folder that is not in the tab's space
    /// leaves it at the end of the top.
    pub fn place_pinned(&mut self, tab: TabId, place: PinnedPlace) {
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
        let place = if found { place } else { PinnedPlace::END };
        let at = entries_at(outline, place.folder);
        let index = place.index.min(at.len());
        for (offset, moved) in together.into_iter().enumerate() {
            at.insert(index + offset, Entry::Tab(moved));
        }
        self.tidy_pinned(space);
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
            return self.tidy_pinned(space);
        };
        let at = entries_at(outline, place.folder);
        at.insert(place.index.min(at.len()), Entry::Tab(anchor));
        let index = (place.index + usize::from(after)).min(at.len());
        for (offset, moved) in together.into_iter().enumerate() {
            at.insert(index + offset, Entry::Tab(moved));
        }
        self.tidy_pinned(space);
    }

    /// Moves a folder, with what it holds, to `place` of the outline of its
    /// space. A folder is not put in itself, nor in a folder it holds.
    pub fn place_folder(&mut self, id: FolderId, place: PinnedPlace) {
        let Some(space) = self
            .spaces
            .iter()
            .position(|space| space.folder(id).is_some())
        else {
            return;
        };
        let outline = &mut self.spaces[space].outline;
        if let Some(into) = place.folder {
            let within = into == id
                || find_folder(outline, id)
                    .is_some_and(|(_, inside)| find_folder(inside, into).is_some());
            if within {
                return;
            }
        }
        let Some((entry, _)) = take(
            outline,
            None,
            &|entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id),
        ) else {
            return;
        };
        put(entries_at(outline, place.folder), place.index, entry);
        self.tidy_pinned(space);
    }

    /// Puts the pinned tab `tab` and the pinned tab `onto` together in a new
    /// folder, where `onto` stands, `onto` first. The two are pinned tabs of
    /// one space, or nothing happens: `None`.
    pub fn fold_together(&mut self, tab: TabId, onto: TabId) -> Option<FolderId> {
        if tab == onto {
            return None;
        }
        let (space, _) = self.locate(onto)?;
        let pinned = |id| self.tab(id).is_some_and(Tab::is_pinned);
        if self.locate(tab)?.0 != space || !pinned(tab) || !pinned(onto) {
            return None;
        }
        let first = self.split_tabs_of(onto);
        let second: Vec<TabId> = self
            .split_tabs_of(tab)
            .into_iter()
            .filter(|id| !first.contains(id))
            .collect();
        let outline = &mut self.spaces[space].outline;
        // The tab dropped leaves first: where `onto` is is then where the
        // folder goes.
        for id in second.iter().chain(&first).filter(|id| **id != onto) {
            take(outline, None, &|entry| *entry == Entry::Tab(*id));
        }
        let place =
            take(outline, None, &|entry| *entry == Entry::Tab(onto)).map(|(_, place)| place);
        let place = place.unwrap_or(PinnedPlace::END);
        let entries = first.into_iter().chain(second).map(Entry::Tab).collect();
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
        self.tidy_pinned(space);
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
                    } => {
                        let inside = entries(session, inside, brought);
                        session.last_folder += 1;
                        Some(Entry::Folder(
                            Folder {
                                id: FolderId(session.last_folder),
                                name: name.clone(),
                                open: *open,
                            },
                            inside,
                        ))
                    }
                })
                .collect()
        }
        let outline = entries(self, saved, brought);
        self.spaces[space].outline = outline;
        self.tidy_pinned(space);
    }

    /// Has the outline of the space at `space` follow its pinned tabs, and
    /// the pinned tabs the outline: a tab that is no longer pinned there
    /// leaves the outline, one pinned there that is not in it goes at the
    /// end of its top, the tabs of a split stand together where the first
    /// of them is, and the pinned tabs of the list are put in the order of
    /// the outline.
    pub(super) fn tidy_pinned(&mut self, space: usize) {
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
        for split in splits.iter() {
            let members: Vec<TabId> = split.tabs().filter(|id| pinned_set.contains(id)).collect();
            let Some((first, rest)) = members.split_first() else {
                continue;
            };
            for id in rest {
                take(outline, None, &|entry| *entry == Entry::Tab(*id));
            }
            let Some((_, place)) = take(outline, None, &|entry| *entry == Entry::Tab(*first))
            else {
                continue;
            };
            let at = entries_at(outline, place.folder);
            for (offset, id) in members.iter().enumerate() {
                at.insert(place.index + offset, Entry::Tab(*id));
            }
        }
        let mut order = Vec::new();
        tabs_in(outline, &mut order);
        let order: HashMap<TabId, usize> = order
            .into_iter()
            .enumerate()
            .map(|(at, id)| (id, at))
            .collect();
        let count = pinned.len();
        tabs[..count].sort_by_key(|tab| order.get(&tab.id).copied());
    }

    /// Where a pinned tab stands in its outline, to bring it back there
    /// once closed.
    pub(super) fn pinned_place_of(&self, tab: TabId) -> Option<PinnedPlace> {
        let (space, _) = self.locate(tab)?;
        self.spaces[space].place_of(tab)
    }

    /// Puts a pinned tab brought back with `closed` where it stood in its
    /// outline, or at the end of the top when its folder is gone.
    pub(super) fn bring_back_place(&mut self, tab: TabId, closed: &ClosedTab) {
        if let Some(place) = closed.place {
            self.place_pinned(tab, place);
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
            .unwrap_or(PinnedPlace::END);
        self.place_pinned(id, place);
    }

    /// Puts the pinned tab `tab` just before the pinned tab `beside` in the
    /// outline of the space at `space`, in its folder: a tab that joins the
    /// split of `beside` stands with it there, and the split does not move
    /// to where the tab was. Nothing done unless both are in the outline.
    pub(super) fn outline_beside(&mut self, space: usize, tab: TabId, beside: TabId) {
        let outline = &mut self.spaces[space].outline;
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
        self.spaces
            .iter_mut()
            .find_map(|space| find_folder_mut(&mut space.outline, id))
    }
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
                PinnedRow::Tab { id, depth } => format!(
                    "{}{}",
                    ".".repeat(*depth),
                    session.tab(*id).map_or("?", Tab::url)
                ),
                PinnedRow::Folder {
                    folder,
                    depth,
                    tabs,
                } => {
                    format!("{}[{} {tabs}]", ".".repeat(*depth), folder.name())
                }
            })
            .collect()
    }

    fn inside(folder: FolderId, index: usize) -> PinnedPlace {
        PinnedPlace {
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
        session.place_pinned(ids[0], PinnedPlace::END);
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
        let listed: Vec<PinnedRow> = session
            .pinned_rows()
            .into_iter()
            .filter(|row| {
                *row != PinnedRow::Tab {
                    id: ids[3],
                    depth: 0,
                }
            })
            .collect();
        assert_eq!(listed.len(), 4);
        let top = |index| PinnedPlace {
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
        assert_eq!(place_between(&listed, 4), PinnedPlace::END);
        assert_eq!(place_between(&listed, 9), PinnedPlace::END);
        session.place_pinned(ids[3], place_between(&listed, 3));
        assert_eq!(rows(&session), ["a", "[Open 2]", ".b", ".d", "[Closed 1]"]);
    }

    #[test]
    fn a_pinned_tab_dropped_on_another_makes_a_folder_of_the_two_where_that_one_is() {
        let (mut session, ids) = pinned_session(&["a", "b", "c"]);
        let folder = session.fold_together(ids[0], ids[1]).expect("a folder");
        assert_eq!(rows(&session), ["[New folder 2]", ".b", ".a", "c"]);
        assert_eq!(session.folder(folder).map(Folder::name), Some(NEW_FOLDER));
        // Not with itself, nor with a tab that is not pinned.
        let other = session.open("d", Placement::End, true);
        assert_eq!(session.fold_together(ids[2], ids[2]), None);
        assert_eq!(session.fold_together(other, ids[2]), None);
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
        // a, [b, c]: a moved one place later lands before c, in the folder.
        session.move_to(ids[0], 1);
        assert_eq!(rows(&session), ["[New folder 3]", ".b", ".a", ".c"]);
        // Moved to the last place, it is at the end of the top.
        session.move_to(ids[0], 2);
        assert_eq!(rows(&session), ["[New folder 2]", ".b", ".c", "a"]);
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
        };
        let session = Session::restore(snapshot);
        // The tab named twice is listed once, and the one not named at the
        // end of the top.
        assert_eq!(rows(&session), ["[F 1]", ".a", "b"]);
    }
}
