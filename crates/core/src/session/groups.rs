//! The groups of a space's tabs that are not pinned.
//!
//! A group is a folder among the other tabs (see [`super::folders`]): it
//! has a name, is open or closed, and a closed group hides its tabs from
//! the lists, save the one in view. It holds tabs only, no group, and is
//! never empty: a group whose last tab leaves goes, and one with one tab
//! left stays. Its tabs are tabs like the others: they sleep, close and are
//! archived as the others do, and a group closed whole closes them each as
//! a tab is closed.
//!
//! The tabs that are not pinned have an outline as the pinned tabs do, in
//! which each stands at the top or in a group, and the list of tabs
//! follows it. What changes that list by the place of a tab, a tab opened,
//! moved or reopened, has the outline follow ([`Session::tidy_grouped`]):
//! a tab that comes in the middle of a group is in it, one that comes
//! beside a group is in it when it was before or when the tab that opened
//! it is, and in none otherwise.
//!
//! Pinning a group makes it a folder of the pinned tabs, with its name,
//! its tabs pinned in their order; a private tab of it, which is never
//! pinned, stays among the others.

use super::{
    EntrySnapshot, Session, Space, Tab, TabId,
    folders::{
        Entry, FolderId, OutlinePlace, OutlineRow, drop_repeats, entries_at, find_folder,
        folder_holding, follow_outline, put, retain_tabs, rows_of, saved, splits_together, tabs_in,
        take,
    },
};
use std::collections::HashSet;

/// What a group is called until the user names it.
pub const NEW_GROUP: &str = "New group";

impl Space {
    /// The rows of the tabs that are not pinned as a list shows them: each
    /// group, and under it, when it is open, the tabs it holds. A closed
    /// group still lists the tab of it that is in view, or shown beside it
    /// in a split.
    pub fn group_rows(&self, shown: &[TabId]) -> Vec<OutlineRow> {
        let mut rows = Vec::new();
        rows_of(&self.grouped, 0, false, shown, &mut rows);
        rows
    }

    /// The group `tab` is in, when it is one of the other tabs in one.
    pub fn group_of(&self, tab: TabId) -> Option<FolderId> {
        folder_holding(&self.grouped, tab, None).flatten()
    }

    /// Whether the space has a group.
    pub fn has_groups(&self) -> bool {
        self.grouped
            .iter()
            .any(|entry| matches!(entry, Entry::Folder(..)))
    }

    /// Whether `id` is a group of the space.
    pub(super) fn has_group(&self, id: FolderId) -> bool {
        find_folder(&self.grouped, id).is_some()
    }

    /// What is saved of the groups, the tabs by their place in `kept`: none
    /// when there is no group, as before there were groups, and no group
    /// that holds no tab that is kept.
    pub(super) fn groups_snapshot(&self, kept: &[&Tab]) -> Vec<EntrySnapshot> {
        if !self.has_groups() {
            return Vec::new();
        }
        saved(&self.grouped, kept)
            .into_iter()
            .filter(|entry| !matches!(entry, EntrySnapshot::Folder { entries, .. } if entries.is_empty()))
            .collect()
    }
}

impl Session {
    /// The rows of the tabs of the space shown that are not pinned: see
    /// [`Space::group_rows`].
    pub fn group_rows(&self) -> Vec<OutlineRow> {
        let mut shown = self.shown_tabs();
        shown.extend(self.active_id());
        self.shown_space().group_rows(&shown)
    }

    /// The group a tab is in, when it is in one.
    pub fn group_of(&self, tab: TabId) -> Option<FolderId> {
        let (space, _) = self.locate(tab)?;
        self.spaces[space].group_of(tab)
    }

    /// Whether `id` is a group, and not a folder of pinned tabs.
    pub fn is_group(&self, id: FolderId) -> bool {
        self.spaces.iter().any(|space| space.has_group(id))
    }

    /// Puts `tabs`, tabs of one space that are not pinned, in a new group,
    /// open, in their order, where the first of them stands, and tells its
    /// id. The first is taken out of a group it is in, and the new group
    /// stands after that one. The tabs of a split go together. A pinned
    /// tab, or one of another space than the first, stays where it is:
    /// `None` when none is left.
    pub fn group_tabs(&mut self, tabs: &[TabId]) -> Option<FolderId> {
        let (space, _) = self.locate(*tabs.first()?)?;
        let groupable = |session: &Self, id: TabId| {
            session.tab(id).is_some_and(|tab| !tab.is_pinned())
                && session.locate(id).map(|(at, _)| at) == Some(space)
        };
        let mut members: Vec<TabId> = Vec::new();
        for tab in tabs.iter().filter(|tab| groupable(self, **tab)) {
            for id in self.split_tabs_of(*tab) {
                if !members.contains(&id) {
                    members.push(id);
                }
            }
        }
        let lead = *members.first()?;
        let group = self.new_folder(NEW_GROUP, NEW_GROUP, true);
        let id = group.id;
        let outline = &mut self.spaces[space].grouped;
        // The group goes where the first tab stands at the top: in its
        // place, or after the group it is in.
        let index = top_index(outline, lead).map_or(outline.len(), |(index, in_group)| {
            index + usize::from(in_group)
        });
        put(outline, index, Entry::Folder(group, Vec::new()));
        for member in &members {
            take(outline, None, &|entry| *entry == Entry::Tab(*member));
        }
        entries_at(outline, Some(id)).extend(members.into_iter().map(Entry::Tab));
        self.tidy_outlines(space);
        Some(id)
    }

    /// Puts `tab` with `onto`, two tabs of one space that are not pinned,
    /// as a tab let go onto another's row is: in a new group of the two,
    /// where `onto` stands, `onto` first; or, when `onto` is in a group, in
    /// that group after it. Tells the group they are in.
    pub(super) fn group_onto(&mut self, tab: TabId, onto: TabId) -> Option<FolderId> {
        let Some(group) = self.group_of(onto) else {
            return self.group_tabs(&[onto, tab]);
        };
        let (space, _) = self.locate(onto)?;
        let mut outline = self.spaces[space].grouped.clone();
        for moved in self.split_tabs_of(tab) {
            take(&mut outline, None, &|entry| *entry == Entry::Tab(moved));
        }
        let after = self.split_tabs_of(onto).last().copied().unwrap_or(onto);
        let index = take(&mut outline.clone(), None, &|entry| {
            *entry == Entry::Tab(after)
        })
        .map_or(usize::MAX, |(_, place)| place.index + 1);
        self.place_unpinned(
            tab,
            OutlinePlace {
                folder: Some(group),
                index,
            },
        );
        Some(group)
    }

    /// Takes the tabs of a group out of it, where it stood, and the group
    /// goes.
    pub fn ungroup(&mut self, id: FolderId) {
        let Some(space) = self.spaces.iter().position(|space| space.has_group(id)) else {
            return;
        };
        let outline = &mut self.spaces[space].grouped;
        let is_it = |entry: &Entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id);
        let Some(index) = outline.iter().position(is_it) else {
            return;
        };
        if let Entry::Folder(_, inside) = outline.remove(index) {
            outline.splice(index..index, inside);
        }
        self.tidy_outlines(space);
    }

    /// Takes `tab` out of its group, with the tabs of its split, to stand
    /// right after the group. A group it leaves empty goes.
    pub fn remove_from_group(&mut self, tab: TabId) {
        let Some(group) = self.group_of(tab) else {
            return;
        };
        let Some((space, _)) = self.locate(tab) else {
            return;
        };
        let outline = &self.spaces[space].grouped;
        let is_it = |entry: &Entry| matches!(entry, Entry::Folder(folder, _) if folder.id == group);
        let Some(index) = outline.iter().position(is_it) else {
            return;
        };
        self.place_unpinned(
            tab,
            OutlinePlace {
                folder: None,
                index: index + 1,
            },
        );
    }

    /// Pins a group's tabs and makes it a folder of the pinned tabs, after
    /// those of its space, with its name and as open as it was. A private
    /// tab of it stays among the others, where the group was. A private
    /// session pins nothing, and leaves the group as it is: `false`.
    pub fn pin_group(&mut self, id: FolderId) -> bool {
        if self.private {
            return false;
        }
        let Some(space) = self.spaces.iter().position(|space| space.has_group(id)) else {
            return false;
        };
        let tabs = self.spaces[space].tabs_in_folder(id);
        // The group leaves the others first: its tabs, pinned, leave it.
        let is_it = |entry: &Entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id);
        let Some((Entry::Folder(folder, inside), place)) =
            take(&mut self.spaces[space].grouped, None, &is_it)
        else {
            return false;
        };
        for tab in &tabs {
            self.pin(*tab);
        }
        let pinned: Vec<TabId> = tabs
            .into_iter()
            .filter(|tab| self.tab(*tab).is_some_and(Tab::is_pinned))
            .collect();
        let Space {
            outline, grouped, ..
        } = &mut self.spaces[space];
        if pinned.is_empty() {
            // None could be pinned: the group stays as it was.
            put(grouped, place.index, Entry::Folder(folder, inside));
            self.tidy_outlines(space);
            return false;
        }
        for tab in &pinned {
            take(outline, None, &|entry| *entry == Entry::Tab(*tab));
        }
        outline.push(Entry::Folder(
            folder,
            pinned.into_iter().map(Entry::Tab).collect(),
        ));
        self.tidy_outlines(space);
        true
    }

    /// Pins a group as [`Session::pin_group`] does, and puts the folder it
    /// becomes at `place` of the outline of the pinned tabs: among them, or
    /// in a folder.
    pub fn pin_group_at(&mut self, id: FolderId, place: OutlinePlace) -> bool {
        let pinned = self.pin_group(id);
        if pinned {
            self.place_folder(id, place);
        }
        pinned
    }

    /// Unpins the tabs of a folder and makes it a group of the others,
    /// before those of its space, with its name and as open as it was. The
    /// folders in it go, their tabs in the group in their order: a group
    /// holds no other. An empty folder is no group, and stays: `false`.
    pub fn unpin_folder(&mut self, id: FolderId) -> bool {
        self.unpin_folder_at(
            id,
            OutlinePlace {
                folder: None,
                index: 0,
            },
        )
    }

    /// [`Session::unpin_folder`], the group at `place` of the top of the
    /// outline of the others.
    pub fn unpin_folder_at(&mut self, id: FolderId, place: OutlinePlace) -> bool {
        let holds = |space: &Space| find_folder(&space.outline, id).is_some();
        let Some(space) = self.spaces.iter().position(holds) else {
            return false;
        };
        let tabs = self.spaces[space].tabs_in_folder(id);
        if tabs.is_empty() {
            return false;
        }
        // The folder leaves the pinned tabs first: its tabs, unpinned,
        // leave it.
        let is_it = |entry: &Entry| matches!(entry, Entry::Folder(folder, _) if folder.id == id);
        let Some((Entry::Folder(folder, _), _)) =
            take(&mut self.spaces[space].outline, None, &is_it)
        else {
            return false;
        };
        for tab in tabs.iter().rev() {
            self.unpin(*tab);
        }
        let grouped = &mut self.spaces[space].grouped;
        for tab in &tabs {
            take(grouped, None, &|entry| *entry == Entry::Tab(*tab));
        }
        let entries = tabs.into_iter().map(Entry::Tab).collect();
        put(grouped, place.index, Entry::Folder(folder, entries));
        self.tidy_outlines(space);
        true
    }

    /// Moves a tab that is not pinned to `place` of the outline of the
    /// others of its space: into a group, out of one, or to another place
    /// where it is. A pinned tab is unpinned there; a group that is not in
    /// the tab's space leaves it at the end of the top. The tabs of a split
    /// go together.
    pub fn place_unpinned(&mut self, tab: TabId, place: OutlinePlace) {
        let Some((space, _)) = self.locate(tab) else {
            return;
        };
        if self.tab(tab).is_some_and(Tab::is_pinned) {
            self.unpin(tab);
        }
        let together = self.split_tabs_of(tab);
        let outline = &mut self.spaces[space].grouped;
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

    /// Takes `tabs`, those of them that are not pinned, out of the outline
    /// of the others of the space at `space`, before their place in its
    /// list changes, and tells each with `group`: the group to keep them in
    /// when they land beside it, which [`Session::settle_loosened`] puts
    /// them in once the list has them where they go.
    pub(super) fn loosen(
        &mut self,
        space: usize,
        tabs: &[TabId],
        group: Option<FolderId>,
    ) -> Vec<(TabId, Option<FolderId>)> {
        let outline = &mut self.spaces[space].grouped;
        tabs.iter()
            .filter(|tab| take(outline, None, &|entry| *entry == Entry::Tab(**tab)).is_some())
            .map(|tab| (*tab, group))
            .collect()
    }

    /// Puts the tabs [`Session::loosen`] took out back in the outline of
    /// the others of the space at `space`, where the list now has them:
    /// see [`place_by_list`].
    pub(super) fn settle_loosened(&mut self, space: usize, loosened: &[(TabId, Option<FolderId>)]) {
        let Space { tabs, grouped, .. } = &mut self.spaces[space];
        let order: Vec<TabId> = tabs
            .iter()
            .filter(|tab| !tab.is_pinned())
            .map(|tab| tab.id)
            .collect();
        let mut placed = held(grouped);
        for id in &order {
            if let Some((_, group)) = loosened.iter().find(|(tab, _)| tab == id) {
                place_by_list(grouped, &order, &mut placed, *id, *group);
            }
        }
    }

    /// Has the outline of the tabs of the space at `space` that are not
    /// pinned follow them, and them the outline: a tab that is pinned or
    /// gone leaves it, one that is not in it goes where its place in the
    /// list has it (see [`place_by_list`]), in the group of the tab that
    /// opened it when it lands beside that one, the tabs of a split stand
    /// together where the first of them is, a group that holds no tab goes,
    /// and the tabs of the list are put in the order of the outline.
    pub(super) fn tidy_grouped(&mut self, space: usize) {
        let Space {
            tabs,
            grouped,
            splits,
            ..
        } = &mut self.spaces[space];
        let pinned = tabs.iter().take_while(|tab| tab.is_pinned()).count();
        let order: Vec<TabId> = tabs[pinned..].iter().map(|tab| tab.id).collect();
        let others: HashSet<TabId> = order.iter().copied().collect();
        retain_tabs(grouped, &|id| others.contains(&id));
        drop_repeats(grouped, &mut HashSet::new());
        let mut placed = held(grouped);
        for (at, id) in order.iter().enumerate() {
            if placed.contains(id) {
                continue;
            }
            let opened_in = tabs[pinned + at]
                .opener
                .and_then(|opener| folder_holding(grouped, opener, None).flatten());
            place_by_list(grouped, &order, &mut placed, *id, opened_in);
        }
        splits_together(grouped, splits, &others);
        grouped.retain(|entry| !matches!(entry, Entry::Folder(_, inside) if inside.is_empty()));
        follow_outline(&mut tabs[pinned..], grouped);
    }

    /// Brings back the groups saved of the space at `space`, whose tabs
    /// were brought back as `brought`, by their place in the file. A group
    /// in a group, as a file written by hand may have, gives its tabs to
    /// the group it is in.
    pub(super) fn bring_back_groups(
        &mut self,
        space: usize,
        saved: &[EntrySnapshot],
        brought: &[Option<TabId>],
    ) {
        fn tabs(saved: &[EntrySnapshot], brought: &[Option<TabId>], into: &mut Vec<Entry>) {
            for entry in saved {
                match entry {
                    EntrySnapshot::Tab(at) => {
                        into.extend(brought.get(*at).copied().flatten().map(Entry::Tab))
                    }
                    EntrySnapshot::Folder { entries, .. } => tabs(entries, brought, into),
                }
            }
        }
        if saved.is_empty() {
            return;
        }
        let mut outline = Vec::new();
        for entry in saved {
            match entry {
                EntrySnapshot::Tab(_) => tabs(std::slice::from_ref(entry), brought, &mut outline),
                EntrySnapshot::Folder {
                    name,
                    open,
                    entries,
                    color,
                    icon,
                } => {
                    let mut group = self.new_folder(name, NEW_GROUP, *open);
                    (group.color, group.icon) = (*color, *icon);
                    let mut inside = Vec::new();
                    tabs(entries, brought, &mut inside);
                    outline.push(Entry::Folder(group, inside));
                }
            }
        }
        self.spaces[space].grouped = outline;
        self.tidy_outlines(space);
    }
}

/// The tabs `outline` holds.
fn held(outline: &[Entry]) -> HashSet<TabId> {
    let mut tabs = Vec::new();
    tabs_in(outline, &mut tabs);
    tabs.into_iter().collect()
}

/// Where the entry that holds `tab` stands at the top of `outline`, and
/// whether it is a group rather than the tab itself.
fn top_index(outline: &[Entry], tab: TabId) -> Option<(usize, bool)> {
    outline
        .iter()
        .enumerate()
        .find_map(|(index, entry)| match entry {
            Entry::Tab(id) => (*id == tab).then_some((index, false)),
            Entry::Folder(_, inside) => inside.contains(&Entry::Tab(tab)).then_some((index, true)),
        })
}

/// Puts `tab`, which `order`, the tabs that are not pinned in the order of
/// the list, has somewhere, in `outline` by the tabs around it there that
/// are `placed` already, and counts it placed. Between two tabs of a group
/// it is in that group. Beside a tab of `group`, the group it was in or the
/// one the tab that opened it is in, it is in that group too. Otherwise it
/// is at the top, after what holds the tab before it; and when `group`
/// holds no tab any more, the group comes there with it, as a group of one
/// moved by its tab.
fn place_by_list(
    outline: &mut Vec<Entry>,
    order: &[TabId],
    placed: &mut HashSet<TabId>,
    tab: TabId,
    group: Option<FolderId>,
) {
    let Some(at) = order.iter().position(|id| *id == tab) else {
        return;
    };
    let before = order[..at].iter().rev().find(|id| placed.contains(*id));
    let after = order[at + 1..].iter().find(|id| placed.contains(*id));
    let group_of =
        |id: Option<&TabId>| id.and_then(|id| folder_holding(outline, *id, None).flatten());
    let (group_before, group_after) = (group_of(before), group_of(after));
    placed.insert(tab);
    let beside = |outline: &mut Vec<Entry>, of: TabId, after: bool| {
        let (_, place) = take(outline, None, &|entry| *entry == Entry::Tab(of))
            .expect("a tab placed is in the outline");
        let at = entries_at(outline, place.folder);
        at.insert(place.index, Entry::Tab(of));
        at.insert(place.index + usize::from(after), Entry::Tab(tab));
    };
    match (before, after) {
        (Some(before), _) if group_before.is_some() && group_before == group_after => {
            return beside(outline, *before, true);
        }
        (Some(before), _) if group.is_some() && group == group_before => {
            return beside(outline, *before, true);
        }
        (_, Some(after)) if group.is_some() && group == group_after => {
            return beside(outline, *after, false);
        }
        _ => {}
    }
    let index = before
        .and_then(|before| top_index(outline, *before))
        .map_or(0, |(index, _)| index + 1);
    let emptied = group.and_then(|group| {
        let at = outline.iter().position(
            |entry| matches!(entry, Entry::Folder(folder, inside) if folder.id == group && inside.is_empty()),
        )?;
        Some(at)
    });
    match emptied {
        Some(was) => {
            let Entry::Folder(folder, _) = outline.remove(was) else {
                return;
            };
            let index = if was < index { index - 1 } else { index };
            put(outline, index, Entry::Folder(folder, vec![Entry::Tab(tab)]));
        }
        None => put(outline, index, Entry::Tab(tab)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Placement, SpaceColor, SpaceIcon,
        session::{SessionSnapshot, SpaceSnapshot},
    };

    /// A session with a tab on each of `urls`, none pinned, the last one
    /// active.
    fn session_of(urls: &[&str]) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let ids = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        (session, ids)
    }

    fn urls(session: &Session) -> Vec<&str> {
        session.tabs().iter().map(Tab::url).collect()
    }

    /// The rows of the other tabs, a tab by its address and a group by its
    /// name and how many tabs it holds, each after its depth in dots.
    fn rows(session: &Session) -> Vec<String> {
        session
            .group_rows()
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
                } => format!("{}[{} {tabs}]", ".".repeat(*depth), folder.name()),
            })
            .collect()
    }

    #[test]
    fn tabs_are_grouped_where_the_first_stands_in_their_order() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        let group = session.group_tabs(&[ids[1], ids[3]]).expect("a group");
        assert_eq!(rows(&session), ["a", "[New group 2]", ".b", ".d", "c"]);
        assert_eq!(urls(&session), ["a", "b", "d", "c"]);
        assert!(session.is_group(group));
        assert_eq!(session.group_of(ids[3]), Some(group));
        assert_eq!(session.group_of(ids[0]), None);
        // A group of one tab, from its menu.
        let alone = session.group_tabs(&[ids[0]]).expect("a group");
        assert_eq!(rows(&session)[..2], ["[New group 1]", ".a"]);
        // Grouped again, the first leaves its group: the new one is after.
        let again = session.group_tabs(&[ids[1]]).expect("a group");
        assert_eq!(
            rows(&session),
            [
                "[New group 1]",
                ".a",
                "[New group 1]",
                ".d",
                "[New group 1]",
                ".b",
                "c"
            ]
        );
        assert_ne!(again, group);
        assert_ne!(alone, group);
    }

    #[test]
    fn a_pinned_tab_is_not_grouped_and_a_folder_is_no_group() {
        let (mut session, ids) = session_of(&["a", "b"]);
        session.pin(ids[0]);
        assert_eq!(session.group_tabs(&[ids[0]]), None);
        let folder = session.add_folder("F").expect("a folder");
        assert!(!session.is_group(folder));
        assert_eq!(session.group_of(ids[0]), None);
    }

    #[test]
    fn a_group_is_renamed_closed_and_hides_its_tabs_but_the_one_in_view() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        let group = session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.rename_folder(group, " Reading ");
        session.open_folder(group, false);
        session.activate(ids[2]);
        assert_eq!(rows(&session), ["[Reading 2]", "c"]);
        assert_eq!(session.listed_tabs(), [ids[2]]);
        session.activate(ids[1]);
        assert_eq!(rows(&session), ["[Reading 2]", ".b", "c"]);
        assert_eq!(session.folder(group).map(|f| f.is_open()), Some(false));
    }

    #[test]
    fn a_group_moves_among_the_others_and_into_no_group() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        let first = session.group_tabs(&ids[..1]).expect("a group");
        let second = session.group_tabs(&ids[2..3]).expect("a group");
        let left: Vec<OutlineRow> = session
            .group_rows()
            .into_iter()
            .filter(|row| match row {
                OutlineRow::Folder { folder, .. } => folder.id() != second,
                OutlineRow::Tab { id, .. } => *id != ids[2],
            })
            .collect();
        // Before the first group, then among its rows: after it.
        session.place_folder(second, super::super::place_at_top(&left, 0));
        assert_eq!(urls(&session), ["c", "a", "b", "d"]);
        session.place_folder(second, super::super::place_at_top(&left, 1));
        assert_eq!(urls(&session), ["a", "c", "b", "d"]);
        let into = OutlinePlace {
            folder: Some(first),
            index: 0,
        };
        session.place_folder(second, into);
        assert_eq!(urls(&session), ["a", "c", "b", "d"]);
    }

    #[test]
    fn a_group_with_one_tab_left_stays_until_emptied() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        let group = session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.close(ids[0]);
        assert_eq!(rows(&session), ["[New group 1]", ".b", "c"]);
        session.close(ids[1]);
        assert_eq!(rows(&session), ["c"]);
        assert!(!session.is_group(group));
        assert_eq!(session.folder(group), None);
    }

    #[test]
    fn a_tab_closed_in_a_group_comes_back_in_it() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.group_tabs(&[ids[1], ids[2]]).expect("a group");
        session.close(ids[2]);
        session.reopen_closed();
        assert_eq!(rows(&session), ["a", "[New group 2]", ".b", ".c", "d"]);
    }

    #[test]
    fn closing_a_group_closes_its_tabs_each_to_reopen() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        let group = session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.delete_folder(group);
        assert_eq!(urls(&session), ["c"]);
        assert!(!session.is_group(group));
        session.reopen_closed();
        session.reopen_closed();
        assert_eq!(urls(&session), ["a", "b", "c"]);
    }

    #[test]
    fn a_tab_taken_out_of_its_group_stands_after_it() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        let group = session
            .group_tabs(&[ids[0], ids[1], ids[2]])
            .expect("a group");
        session.remove_from_group(ids[0]);
        assert_eq!(rows(&session), ["[New group 2]", ".b", ".c", "a", "d"]);
        assert_eq!(urls(&session), ["b", "c", "a", "d"]);
        // The last tab of it out, the group goes.
        session.remove_from_group(ids[1]);
        session.remove_from_group(ids[2]);
        assert!(!session.is_group(group));
        assert_eq!(rows(&session), ["c", "b", "a", "d"]);
    }

    #[test]
    fn ungrouping_leaves_the_tabs_where_they_were() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        let group = session.group_tabs(&[ids[1], ids[2]]).expect("a group");
        session.ungroup(group);
        assert_eq!(rows(&session), ["a", "b", "c", "d"]);
        assert!(!session.is_group(group));
    }

    #[test]
    fn a_tab_opened_from_a_grouped_tab_joins_its_group() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.open("x", Placement::OpenedBy(ids[1]), false);
        // A tab the user opens goes last, in no group.
        session.open("y", Placement::End, false);
        assert_eq!(
            rows(&session),
            ["[New group 3]", ".a", ".b", ".x", "c", "y"]
        );
    }

    #[test]
    fn a_tab_moved_into_the_middle_of_a_group_joins_it_and_out_of_it_leaves() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.group_tabs(&[ids[1], ids[2]]).expect("a group");
        // a, [b, c], d: d moved between b and c.
        session.move_to(ids[3], 2);
        assert_eq!(rows(&session), ["a", "[New group 3]", ".b", ".d", ".c"]);
        // The first of the group moved before a leaves it.
        session.move_to(ids[1], 0);
        assert_eq!(rows(&session), ["b", "a", "[New group 2]", ".d", ".c"]);
        // The last moved one place later stays at its end, by the group.
        session.move_to(ids[2], 4);
        assert_eq!(rows(&session), ["b", "a", "[New group 2]", ".d", ".c"]);
    }

    #[test]
    fn a_group_of_one_tab_moves_with_its_tab() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        let group = session.group_tabs(&[ids[0]]).expect("a group");
        session.move_to(ids[0], 2);
        assert_eq!(rows(&session), ["b", "c", "[New group 1]", ".a"]);
        assert!(session.is_group(group));
    }

    #[test]
    fn a_tab_let_go_onto_another_makes_a_group_or_joins_its_group() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        let group = session.fold_together(ids[0], ids[2]).expect("a group");
        // Where `c` stood, `a` first: let go where it was held.
        assert_eq!(rows(&session), ["b", "[New group 2]", ".a", ".c", "d"]);
        // Onto a tab of a group, it joins that group after it.
        assert_eq!(session.fold_together(ids[3], ids[2]), Some(group));
        assert_eq!(rows(&session), ["b", "[New group 3]", ".a", ".c", ".d"]);
        // So does a pinned tab, unpinned.
        session.pin(ids[1]);
        assert_eq!(session.fold_together(ids[1], ids[0]), Some(group));
        assert_eq!(rows(&session), ["[New group 4]", ".a", ".b", ".c", ".d"]);
    }

    #[test]
    fn a_tab_is_placed_in_and_out_of_a_group() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        let group = session.group_tabs(&[ids[1]]).expect("a group");
        session.place_unpinned(
            ids[0],
            OutlinePlace {
                folder: Some(group),
                index: usize::MAX,
            },
        );
        assert_eq!(rows(&session), ["[New group 2]", ".b", ".a", "c"]);
        session.place_unpinned(ids[1], OutlinePlace::END);
        assert_eq!(rows(&session), ["[New group 1]", ".a", "c", "b"]);
        assert_eq!(urls(&session), ["a", "c", "b"]);
    }

    #[test]
    fn tabs_picked_together_let_go_by_a_grouped_tab_join_its_group() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.gather(ids[1], &[ids[1], ids[3]]);
        assert_eq!(rows(&session), ["[New group 3]", ".a", ".b", ".d", "c"]);
    }

    #[test]
    fn the_tabs_of_a_split_stay_together_in_one_group() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        assert!(session.split(ids[0], ids[1]));
        session.group_tabs(&[ids[1]]).expect("a group");
        assert_eq!(rows(&session), ["[New group 2]", ".a", ".b", "c"]);
        // Taken out of the split, a tab stays in the group, after the
        // others.
        session.join_split(ids[0], ids[2], crate::Edge::Right);
        assert_eq!(rows(&session), ["[New group 3]", ".a", ".b", ".c"]);
        assert!(session.take_out_of_split(ids[0]));
        assert_eq!(rows(&session), ["[New group 3]", ".b", ".c", ".a"]);
    }

    #[test]
    fn pinning_a_group_makes_a_folder_of_it() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        let group = session.group_tabs(&[ids[1], ids[2]]).expect("a group");
        session.rename_folder(group, "Work");
        session.open_folder(group, false);
        assert!(session.pin_group(group));
        assert!(!session.is_group(group));
        let folder = session.folder(group).expect("a folder now");
        assert_eq!(folder.name(), "Work");
        assert!(!folder.is_open());
        assert_eq!(session.folder_of(ids[1]), Some(group));
        assert_eq!(urls(&session), ["b", "c", "a"]);
        assert_eq!(rows(&session), ["a"]);
    }

    #[test]
    fn a_group_is_pinned_where_it_is_let_go_among_the_pinned_tabs_or_in_a_folder() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d", "e"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        let group = session.group_tabs(&[ids[2], ids[3]]).expect("a group");
        // Between the two pinned tabs.
        let between = OutlinePlace {
            folder: None,
            index: 1,
        };
        assert!(session.pin_group_at(group, between));
        assert!(!session.is_group(group));
        assert_eq!(urls(&session), ["a", "c", "d", "b", "e"]);
        // Another, into the folder it became.
        let other = session.group_tabs(&[ids[4]]).expect("a group");
        let inside = OutlinePlace {
            folder: Some(group),
            index: usize::MAX,
        };
        assert!(session.pin_group_at(other, inside));
        assert_eq!(session.folder_of(ids[4]), Some(other));
        assert_eq!(
            session.shown_space().tabs_in_folder(group),
            [ids[2], ids[3], ids[4]]
        );
        assert!(rows(&session).is_empty());
    }

    #[test]
    fn a_folder_unpinned_is_a_group_of_all_its_tabs() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d", "e"]);
        let outer = session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.rename_folder(outer, "Work");
        assert!(session.pin_group(outer));
        let inner = session.group_tabs(&[ids[2]]).expect("a group");
        let inside = OutlinePlace {
            folder: Some(outer),
            index: 1,
        };
        assert!(session.pin_group_at(inner, inside));
        // Between the two tabs left: the folder in it goes, not its tab.
        let place = OutlinePlace {
            folder: None,
            index: 1,
        };
        assert!(session.unpin_folder_at(outer, place));
        assert_eq!(rows(&session), ["d", "[Work 3]", ".a", ".c", ".b", "e"]);
        assert!(session.is_group(outer) && session.folder(inner).is_none());
        assert!(session.pinned_rows().is_empty());
        // Pinned again, it is the folder it was, and unpinned, it is first.
        assert!(session.pin_group(outer) && session.unpin_folder(outer));
        assert_eq!(rows(&session), ["[Work 3]", ".a", ".c", ".b", "d", "e"]);
        // An empty folder makes no group.
        let empty = session.add_folder("Empty").expect("a folder");
        assert!(!session.unpin_folder(empty));
        assert!(session.folder(empty).is_some());
    }

    #[test]
    fn pinning_a_group_leaves_its_private_tab_among_the_others() {
        let (mut session, ids) = session_of(&["a"]);
        let private = session.open_private("p", Placement::End, true);
        let group = session.group_tabs(&[ids[0], private]).expect("a group");
        assert!(session.pin_group(group));
        assert_eq!(session.folder_of(ids[0]), Some(group));
        assert_eq!(rows(&session), ["p"]);
        // A private window pins nothing.
        let mut window = Session::private(crate::TabIds::new());
        let tab = window.open("x", Placement::End, true);
        let group = window.group_tabs(&[tab]).expect("a private window groups");
        assert!(!window.pin_group(group));
        assert!(window.is_group(group));
    }

    #[test]
    fn pinning_a_grouped_tab_takes_it_out_of_its_group() {
        let (mut session, ids) = session_of(&["a", "b"]);
        let group = session.group_tabs(&[ids[0], ids[1]]).expect("a group");
        session.pin(ids[0]);
        assert_eq!(rows(&session), ["[New group 1]", ".b"]);
        session.unpin(ids[0]);
        assert_eq!(rows(&session), ["a", "[New group 1]", ".b"]);
        assert_eq!(session.group_of(ids[1]), Some(group));
    }

    #[test]
    fn tabs_picked_into_a_new_folder_where_the_first_stands() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        for id in &ids {
            session.pin(*id);
        }
        let folder = session.fold_tabs(&[ids[1], ids[2]]).expect("a folder");
        assert!(!session.is_group(folder));
        assert_eq!(session.folder_of(ids[2]), Some(folder));
        assert_eq!(session.folder_of(ids[0]), None);
        // A tab that is not pinned is no folder's.
        let other = session.open("d", Placement::End, true);
        assert_eq!(session.fold_tabs(&[other]), None);
    }

    #[test]
    fn groups_are_saved_and_come_back_as_they_were() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.pin(ids[0]);
        let group = session.group_tabs(&[ids[2], ids[3]]).expect("a group");
        session.rename_folder(group, "Later");
        session.open_folder(group, false);
        session.activate(ids[1]);
        let before = rows(&session);
        let snapshot = session.snapshot();
        let file = serde_json::to_string(&snapshot).expect("a session is written");
        let read: SessionSnapshot = serde_json::from_str(&file).expect("and read back");
        assert_eq!(read, snapshot);
        let restored = Session::restore(read.clone());
        assert_eq!(rows(&restored), before);
        assert_eq!(before, ["b", "[Later 2]"]);
        // A user who starts without their tabs has no group left.
        assert!(Session::restore_pinned(read).group_rows().is_empty());
    }

    /// The colours of the groups of the space shown, in their order.
    fn colors(session: &Session) -> Vec<Option<SpaceColor>> {
        session
            .group_rows()
            .iter()
            .filter_map(|row| match row {
                OutlineRow::Folder { folder, .. } => Some(folder.color()),
                OutlineRow::Tab { .. } => None,
            })
            .collect()
    }

    #[test]
    fn a_new_group_has_no_colour_nor_icon_of_its_own() {
        let (mut session, ids) = session_of(&["a", "b"]);
        let group = session.group_tabs(&[ids[0]]).expect("a group");
        session.group_tabs(&[ids[1]]).expect("a group");
        assert_eq!(colors(&session), [None, None]);
        assert_eq!(session.folder(group).and_then(|group| group.icon()), None);
    }

    #[test]
    fn a_group_marked_keeps_its_mark_across_starts_and_once_pinned() {
        let (mut session, ids) = session_of(&["a", "b"]);
        let group = session.group_tabs(&[ids[0]]).expect("a group");
        session.mark_folder(group, Some(SpaceIcon::Star), Some(SpaceColor::Pink));
        assert_eq!(colors(&session), [Some(SpaceColor::Pink)]);
        let file = serde_json::to_string(&session.snapshot()).expect("written");
        let read: SessionSnapshot = serde_json::from_str(&file).expect("read back");
        let restored = Session::restore(read);
        assert_eq!(colors(&restored), [Some(SpaceColor::Pink)]);
        // Pinned, it is a folder with the same mark.
        assert!(session.pin_group(group));
        let folder = session.folder(group).expect("a folder");
        assert_eq!(
            (folder.icon(), folder.color()),
            (Some(SpaceIcon::Star), Some(SpaceColor::Pink))
        );
    }

    #[test]
    fn a_group_saved_without_a_mark_has_none() {
        let file = r#"{"spaces":[{"name":"Home","tabs":[{"url":"a"},{"url":"b"}],
            "groups":[{"folder":{"name":"G","open":true,"entries":[{"tab":0}]}},
                      {"folder":{"name":"H","open":true,"entries":[{"tab":1}],"color":"blue","icon":"star"}}]}]}"#;
        let read: SessionSnapshot = serde_json::from_str(file).expect("a session reads");
        assert_eq!(
            colors(&Session::restore(read)),
            [None, Some(SpaceColor::Blue)]
        );
    }

    #[test]
    fn a_session_saved_before_there_were_groups_has_none_and_saves_none() {
        let (session, _) = session_of(&["a", "b"]);
        let space = &session.snapshot().spaces[0];
        assert!(space.groups.is_empty());
        let file = serde_json::to_string(&session.snapshot()).expect("written");
        assert!(!file.contains("groups"));
        let file = r#"{"spaces":[{"name":"Home","tabs":[{"url":"a"},{"url":"b"}]}]}"#;
        let read: SessionSnapshot = serde_json::from_str(file).expect("an old session reads");
        assert_eq!(rows(&Session::restore(read)), ["a", "b"]);
    }

    #[test]
    fn groups_a_file_has_wrong_still_restore() {
        let snapshot = SessionSnapshot {
            spaces: vec![SpaceSnapshot {
                groups: vec![
                    EntrySnapshot::Tab(7),
                    EntrySnapshot::Folder {
                        name: "G".into(),
                        open: true,
                        entries: vec![
                            EntrySnapshot::Tab(1),
                            EntrySnapshot::Folder {
                                name: "Inner".into(),
                                open: true,
                                entries: vec![EntrySnapshot::Tab(0)],
                                color: None,
                                icon: None,
                            },
                            EntrySnapshot::Tab(1),
                        ],
                        color: None,
                        icon: None,
                    },
                    EntrySnapshot::Folder {
                        name: "Empty".into(),
                        open: true,
                        entries: vec![],
                        color: None,
                        icon: None,
                    },
                ],
                ..SpaceSnapshot::first(
                    ["a", "b", "c"]
                        .iter()
                        .map(|url| crate::session::TabSnapshot {
                            url: (*url).into(),
                            title: String::new(),
                            name: None,
                            tidied: false,
                            pinned: false,
                            pinned_at: None,
                            seen_at: None,
                        })
                        .collect(),
                    None,
                )
            }],
            shown: 0,
            favorites: Vec::new(),
            window: None,
            ..Default::default()
        };
        let session = Session::restore(snapshot);
        // The group in a group gives its tab to the group, the tab named
        // twice is listed once, the empty group goes, and the tab not
        // named goes where the list has it.
        assert_eq!(rows(&session), ["[G 2]", ".b", ".a", "c"]);
    }

    #[test]
    fn grouped_tabs_are_archived_as_the_others() {
        let (mut session, ids) = session_of(&["https://a.example/", "https://b.example/"]);
        session.group_tabs(&[ids[0]]).expect("a group");
        session.note_seen(0);
        session.activate(ids[1]);
        session.note_seen(10);
        let due = crate::archive::due(&session, 100_000, 1_000);
        assert_eq!(due, [ids[0]]);
    }
}
