//! What the windows of the browser share: the spaces, with their pinned
//! tabs, their folders, their live folders and the splits of their pinned
//! tabs, and the favorites.
//!
//! Each window keeps a whole session, with a copy of the shared part in
//! it, and the browser keeps that part as it is in force ([`Shared`]). A
//! window that changed its copy gives it to the browser, and each other
//! window follows it ([`Session::follow`]): its copy says what the
//! browser's says, and its own tabs stay as they are.
//!
//! A pinned tab or a favorite is in every window, but its page is in one:
//! in the others it is asleep. A window that goes to one another window
//! holds has it given up there ([`Session::give_up`]), and takes its page.
//! Where it is awake its page says where it is and what it is called: a
//! window that holds a tab keeps its address and its title as it follows.
//!
//! When the user last saw a pinned tab or a favorite is each window's own,
//! as what a tab is doing now is: it is not shared.

use super::{
    PinnedAddress, Session, Space, SpaceId, Split, Tab, TabId, TabIds, folders::Entry,
    live_folders::LiveFolder,
};
use crate::space::{SpaceColor, SpaceIcon, StorageId};
use std::collections::{HashMap, HashSet};

/// The part of a session every window shares, as a value: see the module.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    spaces: Vec<SharedSpace>,
    favorites: Vec<Kept>,
    /// The ids the last space and the last folder made were given, in any
    /// window: no window gives one of them again.
    last_space: u64,
    last_folder: u64,
}

/// What is shared of a space.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct SharedSpace {
    pub(super) id: SpaceId,
    pub(super) name: String,
    pub(super) icon: SpaceIcon,
    pub(super) color: Option<SpaceColor>,
    pub(super) storage: Option<StorageId>,
    pub(super) claimed: Vec<String>,
    pub(super) live: Vec<LiveFolder>,
    /// Its pinned tabs, in their order.
    pub(super) pinned: Vec<Kept>,
    pub(super) outline: Vec<Entry>,
    /// The splits of its pinned tabs.
    pub(super) splits: Vec<Split>,
}

/// What is shared of a pinned tab or a favorite: what the user made of it,
/// and where it is.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Kept {
    pub(super) id: TabId,
    pub(super) url: String,
    pub(super) title: String,
    pub(super) name: Option<String>,
    pub(super) tidied: bool,
    pub(super) pinned: Option<PinnedAddress>,
}

impl Kept {
    fn of(tab: &Tab) -> Self {
        Self {
            id: tab.id,
            url: tab.url.clone(),
            title: tab.title.clone(),
            name: tab.name.clone(),
            tidied: tab.tidied,
            pinned: tab.pinned.clone(),
        }
    }

    /// The tab this says, as a window has it: `local`, what the window had
    /// of it, keeps what it is doing now, and its address and title while
    /// it is awake there; a window that had none has it asleep.
    fn tab(&self, local: Option<Tab>, favorite: bool) -> Tab {
        let mut tab = local.unwrap_or_else(|| Tab::new(self.id, self.url.clone(), None, false));
        if !tab.awake {
            tab.url = self.url.clone();
            tab.title = self.title.clone();
        }
        tab.name = self.name.clone();
        tab.tidied = self.tidied;
        tab.pinned = self.pinned.clone();
        tab.favorite = favorite;
        tab.private = false;
        tab.opener = None;
        tab
    }
}

impl Shared {
    /// The ids of every pinned tab and favorite.
    fn tab_ids(&self) -> HashSet<TabId> {
        self.favorites
            .iter()
            .chain(self.spaces.iter().flat_map(|space| &space.pinned))
            .map(|kept| kept.id)
            .collect()
    }

    /// Where to name tabs from beside the shared part's, for a session
    /// made only to be saved: none of them is named again.
    pub(super) fn ids_past(&self) -> TabIds {
        let last = self.tab_ids().into_iter().max();
        TabIds::past(last.unwrap_or(TabId(0)))
    }
}

impl Session {
    /// What this window's copy of the shared part says. `None` for a
    /// private session, which shares nothing.
    pub fn shared(&self) -> Option<Shared> {
        if self.private {
            return None;
        }
        let spaces = self.spaces.iter().map(|space| {
            let pinned: Vec<&Tab> = space
                .tabs
                .iter()
                .take_while(|tab| tab.is_pinned())
                .collect();
            SharedSpace {
                id: space.id,
                name: space.name.clone(),
                icon: space.icon,
                color: space.color,
                storage: space.storage,
                claimed: space.claimed.clone(),
                live: space.live.clone(),
                pinned: pinned.iter().map(|tab| Kept::of(tab)).collect(),
                outline: space.outline.clone(),
                splits: space
                    .splits
                    .iter()
                    .filter(|split| {
                        split
                            .tabs()
                            .all(|tab| pinned.iter().any(|pinned| pinned.id == tab))
                    })
                    .cloned()
                    .collect(),
            }
        });
        Some(Shared {
            spaces: spaces.collect(),
            favorites: self.favorites.iter().map(Kept::of).collect(),
            last_space: self.last_space,
            last_folder: self.last_folder,
        })
    }

    /// A session with the shared part `shared` and no tab of its own, its
    /// tabs named from `ids`: a window that opens beside the others. It
    /// shows the first space.
    pub fn sharing(shared: &Shared, ids: TabIds) -> Self {
        let mut session = Self::drawing_from(ids);
        session.follow(shared);
        if let Some(first) = session.spaces.first() {
            session.shown = first.id;
        }
        session
    }

    /// Makes this window's copy of the shared part say what `shared` says,
    /// tab by tab. Its own tabs stay as they are, but for what a change of
    /// the shared part means for them: those of a space deleted elsewhere
    /// are closed, as a delete here closes them, and another space is
    /// shown when it was the one shown. A pinned tab or a favorite it does
    /// not have comes asleep; one it has keeps what it is doing now. One
    /// that went from the shared part goes, its peek with it, and a space
    /// it was the active tab of has the last of its tabs that is awake in
    /// its place, or none. A private session shares nothing, and follows
    /// nothing.
    pub fn follow(&mut self, shared: &Shared) {
        if self.private || shared.spaces.is_empty() {
            return;
        }
        self.last_space = self.last_space.max(shared.last_space);
        self.last_folder = self.last_folder.max(shared.last_folder);
        let shown_at = self.shown_index();
        let actives: HashMap<SpaceId, TabId> = self
            .spaces
            .iter()
            .filter_map(|space| Some((space.id, space.active?)))
            .collect();
        // Every pinned tab and favorite of the window, and any tab the
        // shared part names, as the window has them now.
        let named = shared.tab_ids();
        let mut had: HashMap<TabId, Tab> = HashMap::new();
        for space in &mut self.spaces {
            let (taken, kept): (Vec<Tab>, Vec<Tab>) = std::mem::take(&mut space.tabs)
                .into_iter()
                .partition(|tab| tab.is_pinned() || named.contains(&tab.id));
            space.tabs = kept;
            had.extend(taken.into_iter().map(|tab| (tab.id, tab)));
        }
        had.extend(self.favorites.drain(..).map(|tab| (tab.id, tab)));
        // The spaces deleted elsewhere close their tabs here.
        let mut left: Vec<Space> = std::mem::take(&mut self.spaces);
        let wanted: HashSet<SpaceId> = shared.spaces.iter().map(|space| space.id).collect();
        let (kept, deleted): (Vec<Space>, Vec<Space>) =
            left.drain(..).partition(|space| wanted.contains(&space.id));
        for space in deleted {
            let (id, name) = (space.id, space.name.clone());
            for (position, tab) in space.tabs.into_iter().enumerate() {
                let at = super::Closing {
                    position,
                    place: None,
                    split: None,
                };
                self.keep_closed(tab, at, id, &name);
            }
        }
        let mut kept: HashMap<SpaceId, Space> =
            kept.into_iter().map(|space| (space.id, space)).collect();
        for from in &shared.spaces {
            let mut space = kept
                .remove(&from.id)
                .unwrap_or_else(|| Space::new(from.id, from.name.clone(), from.icon, from.color));
            space.name = from.name.clone();
            space.icon = from.icon;
            space.color = from.color;
            space.storage = from.storage;
            space.claimed = from.claimed.clone();
            space.live = from.live.clone();
            space.outline = from.outline.clone();
            let pinned: Vec<Tab> = from
                .pinned
                .iter()
                .map(|kept| kept.tab(had.remove(&kept.id), false))
                .collect();
            let own: Vec<TabId> = space.tabs.iter().map(|tab| tab.id).collect();
            space.tabs.splice(0..0, pinned);
            // The window's own splits keep their tabs that are still here;
            // those of the pinned tabs are the shared part's.
            let mut splits: Vec<Split> = from.splits.clone();
            for mut split in std::mem::take(&mut space.splits) {
                let gone: Vec<TabId> = split.tabs().filter(|tab| !own.contains(tab)).collect();
                if gone.len() == split.tabs().count() {
                    continue;
                }
                if gone.into_iter().all(|tab| split.let_go(tab)) {
                    splits.push(split);
                }
            }
            space.splits = splits;
            self.spaces.push(space);
        }
        self.favorites = shared
            .favorites
            .iter()
            .map(|kept| kept.tab(had.remove(&kept.id), true))
            .collect();
        // What went takes its peeks with it.
        let present: HashSet<TabId> = self.all_tabs().map(|tab| tab.id).collect();
        self.peeks
            .retain(|peek| present.contains(&peek.over) && present.contains(&peek.tab.id));
        for at in 0..self.spaces.len() {
            self.keep_splits_together(at);
        }
        // A space whose active tab went has another in its place.
        for space in &mut self.spaces {
            let Some(active) = actives.get(&space.id).copied() else {
                continue;
            };
            if present.contains(&active) {
                continue;
            }
            space.active = space
                .tabs
                .iter()
                .rev()
                .find(|tab| tab.awake)
                .map(|tab| tab.id);
        }
        if self.space(self.shown).is_none() {
            let next = self.spaces[shown_at.min(self.spaces.len() - 1)].id;
            self.show_space(next);
        } else if let Some(active) = self.active_id() {
            self.activate(active);
        }
    }

    /// Gives up the pinned tabs and favorites `tabs` that this window holds,
    /// for another window to take their pages: they go to sleep here, with
    /// their peeks closed, and stay in the lists. A space that had one of
    /// them active goes to the tab of its own it was on before, the first
    /// of `before` that is awake there, or to none. Tells the tabs given
    /// up: not a tab that is neither pinned nor a favorite, which goes with
    /// [`Session::take_out`].
    pub fn give_up(&mut self, tabs: &[TabId], before: &[TabId]) -> Vec<TabId> {
        let given: Vec<TabId> = tabs
            .iter()
            .copied()
            .filter(|id| {
                self.tab(*id)
                    .is_some_and(|tab| tab.pinned.is_some() && self.peeked_from(*id).is_none())
            })
            .collect();
        for id in &given {
            self.peeks.retain(|peek| peek.over != *id);
            self.put_to_sleep(*id);
        }
        let shown = self.shown;
        let mut wake = None;
        for at in 0..self.spaces.len() {
            let Some(active) = self.spaces[at].active.filter(|id| given.contains(id)) else {
                continue;
            };
            let space = &self.spaces[at];
            let in_space = |id: &TabId| {
                space.tabs.iter().any(|tab| tab.id == *id && tab.awake)
                    || self.favorites.iter().any(|tab| tab.id == *id && tab.awake)
            };
            let before = before
                .iter()
                .copied()
                .find(|id| *id != active && !given.contains(id) && in_space(id));
            self.spaces[at].active = before;
            if self.spaces[at].id == shown {
                wake = before;
            }
        }
        if let Some(tab) = wake {
            self.activate(tab);
        }
        given
    }

    /// The pinned tab or favorite `from` of another window gave up its page
    /// to this one: the tab here takes what the page is doing, where it is,
    /// whether it loads and how far, whether it can go back or forward,
    /// and how it stopped working, as that window had it. The page goes on
    /// as it was and tells nothing of it again.
    pub fn carry_on(&mut self, from: &Tab) {
        let Some(tab) = self.tab_mut(from.id) else {
            return;
        };
        tab.url.clone_from(&from.url);
        tab.title.clone_from(&from.title);
        tab.loading = from.loading;
        tab.progress = from.progress;
        tab.can_go_back = from.can_go_back;
        tab.can_go_forward = from.can_go_forward;
        tab.stopped = from.stopped;
        tab.failed = from.failed;
    }

    /// Takes in a tab another window's session gave up, as
    /// [`Session::take_in`] does, at `position` among the tabs of the space
    /// `space`, never among its pinned ones, or after them past the end. A
    /// space that is not there is the space shown.
    pub fn take_in_at(&mut self, mut tab: Tab, space: SpaceId, position: usize) -> TabId {
        let id = tab.id;
        tab.private |= self.private;
        tab.opener = None;
        tab.pinned = None;
        tab.favorite = false;
        let at = self
            .space_index(space)
            .unwrap_or_else(|| self.shown_index());
        let held = &mut self.spaces[at];
        let position = position.clamp(held.pinned_count(), held.tabs.len());
        held.tabs.insert(position, tab);
        self.keep_splits_together(at);
        self.activate(id);
        id
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        OutlinePlace, Placement, Session, SpaceIcon, TabId, TabIds,
        session::live_folders::Refreshed,
    };

    /// Two windows' sessions with the same shared part: the second follows
    /// the first, as a window opened beside it does.
    fn two_windows() -> (Session, Session) {
        let ids = TabIds::new();
        let first = Session::drawing_from(ids.clone());
        let second = Session::sharing(&first.shared().expect("shared"), ids);
        (first, second)
    }

    /// The second follows what the first changed.
    fn follow(from: &Session, to: &mut Session) {
        to.follow(&from.shared().expect("shared"));
        assert_eq!(to.shared(), from.shared(), "the copies are level");
    }

    fn pinned_urls(session: &Session) -> Vec<&str> {
        session
            .tabs()
            .iter()
            .filter(|tab| tab.is_pinned())
            .map(|tab| tab.url())
            .collect()
    }

    fn own_urls(session: &Session) -> Vec<&str> {
        session
            .tabs()
            .iter()
            .filter(|tab| !tab.is_pinned())
            .map(|tab| tab.url())
            .collect()
    }

    fn pin(session: &mut Session, url: &str) -> TabId {
        let tab = session.open(url, Placement::End, true);
        session.pin(tab);
        tab
    }

    #[test]
    fn a_tab_pinned_in_one_window_is_pinned_in_the_other() {
        let (mut a, mut b) = two_windows();
        b.open("https://own.example/", Placement::End, true);
        let tab = pin(&mut a, "https://pinned.example/");
        follow(&a, &mut b);
        assert_eq!(pinned_urls(&b), ["https://pinned.example/"]);
        assert_eq!(own_urls(&b), ["https://own.example/"]);
        // Asleep here, with the id it has there.
        let there = b.tab(tab).expect("the same tab");
        assert!(!there.is_awake());
        assert!(a.tab(tab).is_some_and(|tab| tab.is_awake()));
    }

    #[test]
    fn a_tab_unpinned_in_one_window_leaves_the_others() {
        let (mut a, mut b) = two_windows();
        let tab = pin(&mut a, "https://pinned.example/");
        follow(&a, &mut b);
        b.activate(tab);
        follow(&b, &mut a);
        a.unpin(tab);
        follow(&a, &mut b);
        assert!(b.tab(tab).is_none());
        assert_eq!(b.active_id(), None);
        assert_eq!(own_urls(&a), ["https://pinned.example/"]);
    }

    #[test]
    fn pinned_tabs_moved_or_renamed_follow() {
        let (mut a, mut b) = two_windows();
        let first = pin(&mut a, "https://first.example/");
        pin(&mut a, "https://second.example/");
        follow(&a, &mut b);
        a.move_to(first, 1);
        a.rename_tab(first, "Mine");
        follow(&a, &mut b);
        assert_eq!(
            pinned_urls(&b),
            ["https://second.example/", "https://first.example/"]
        );
        assert_eq!(b.tab(first).and_then(|tab| tab.name()), Some("Mine"));
    }

    #[test]
    fn a_folder_made_moved_or_deleted_follows() {
        let (mut a, mut b) = two_windows();
        let first = pin(&mut a, "https://first.example/");
        let second = pin(&mut a, "https://second.example/");
        let folder = a.fold_tabs(&[first, second]).expect("a folder");
        follow(&a, &mut b);
        assert_eq!(b.folder_of(first), Some(folder));
        a.rename_folder(folder, "Reading");
        a.place_pinned(first, OutlinePlace::END);
        follow(&a, &mut b);
        assert_eq!(
            b.folder(folder).map(|folder| folder.name()),
            Some("Reading")
        );
        assert_eq!(b.folder_of(first), None);
        a.delete_folder(folder);
        follow(&a, &mut b);
        assert!(b.folder(folder).is_none());
        assert!(b.tab(second).is_none());
    }

    #[test]
    fn a_live_folder_and_what_was_read_follow() {
        let (mut a, mut b) = two_windows();
        let fetched = Refreshed::Fetched {
            feed: crate::feeds::Feed {
                title: "The Blog".into(),
                site: Some("https://blog.example/".into()),
                icon: None,
                entries: vec![crate::feeds::Entry {
                    id: "first".into(),
                    title: "First".into(),
                    url: "https://blog.example/first".into(),
                    published: Some(1),
                }],
            },
            etag: None,
            modified: None,
        };
        let folder = a
            .add_live_folder("https://blog.example/feed", fetched, 1_000)
            .expect("a live folder");
        follow(&a, &mut b);
        assert_eq!(b.live_folder(folder).map(|folder| folder.unread()), Some(1));
        a.mark_live_item(folder, "first", true);
        follow(&a, &mut b);
        assert_eq!(b.live_folder(folder).map(|folder| folder.unread()), Some(0));
        a.delete_live_folder(folder);
        follow(&a, &mut b);
        assert!(b.live_folder(folder).is_none());
    }

    #[test]
    fn a_favorite_added_or_removed_follows() {
        let (mut a, mut b) = two_windows();
        let tab = a.open("https://favorite.example/", Placement::End, true);
        a.add_favorite(tab, None);
        follow(&a, &mut b);
        assert!(b.is_favorite(tab));
        assert!(!b.tab(tab).expect("there").is_awake());
        a.remove_favorite(tab, None);
        follow(&a, &mut b);
        assert!(b.tab(tab).is_none());
    }

    #[test]
    fn a_space_added_renamed_or_marked_follows() {
        let (mut a, mut b) = two_windows();
        let work = a.add_space("Work", SpaceIcon::Code, None).expect("a space");
        follow(&a, &mut b);
        assert_eq!(b.space(work).map(|space| space.name()), Some("Work"));
        a.rename_space(work, "Office");
        a.mark_space(work, SpaceIcon::House, None);
        follow(&a, &mut b);
        let there = b.space(work).expect("there");
        assert_eq!((there.name(), there.icon()), ("Office", SpaceIcon::House));
        // A space made in the other window after it has an id of its own.
        let other = b.add_space("Other", SpaceIcon::Code, None).expect("made");
        assert_ne!(other, work);
    }

    #[test]
    fn a_space_deleted_closes_its_tabs_in_the_others_and_shows_another() {
        let (mut a, mut b) = two_windows();
        let work = a.add_space("Work", SpaceIcon::Code, None).expect("a space");
        follow(&a, &mut b);
        b.show_space(work);
        b.open("https://own.example/", Placement::End, true);
        b.take_left();
        a.delete_space(work);
        follow(&a, &mut b);
        assert!(b.space(work).is_none());
        assert_ne!(b.shown_space_id(), work);
        let left = b.take_left();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].url, "https://own.example/");
    }

    #[test]
    fn a_separate_space_and_its_claimed_sites_follow() {
        let (mut a, mut b) = two_windows();
        let home = a.shown_space_id();
        a.set_storage(home, Some(crate::StorageId::from_u64(7)));
        a.claim_sites(home, ["mail.example"]);
        follow(&a, &mut b);
        let there = b.space(home).expect("there");
        assert_eq!(there.storage(), Some(crate::StorageId::from_u64(7)));
        assert_eq!(b.claimant("https://mail.example/inbox"), Some(home));
    }

    #[test]
    fn a_pinned_split_follows() {
        let (mut a, mut b) = two_windows();
        let left = pin(&mut a, "https://left.example/");
        let right = pin(&mut a, "https://right.example/");
        assert!(a.split(left, right));
        follow(&a, &mut b);
        let split: Vec<TabId> = b.split_of(left).expect("a split").tabs().collect();
        assert_eq!(split, [left, right]);
        a.unsplit(left);
        follow(&a, &mut b);
        assert!(b.split_of(left).is_none());
    }

    #[test]
    fn following_never_touches_the_windows_own_tabs() {
        let (mut a, mut b) = two_windows();
        let one = b.open("https://one.example/", Placement::End, true);
        let two = b.open("https://two.example/", Placement::End, true);
        assert!(b.split(one, two));
        b.group_tabs(&[one, two]);
        // The group's id, drawn where folders' are, is told first.
        follow(&b, &mut a);
        let before: Vec<(TabId, bool)> = b
            .tabs()
            .iter()
            .map(|tab| (tab.id(), tab.is_awake()))
            .collect();
        pin(&mut a, "https://pinned.example/");
        follow(&a, &mut b);
        let after: Vec<(TabId, bool)> = b
            .tabs()
            .iter()
            .filter(|tab| !tab.is_pinned())
            .map(|tab| (tab.id(), tab.is_awake()))
            .collect();
        assert_eq!(after, before);
        assert!(b.split_of(one).is_some());
        assert!(b.group_of(two).is_some());
        assert_eq!(b.active_id(), Some(two));
    }

    #[test]
    fn following_keeps_what_a_held_pinned_tab_is_doing() {
        let (mut a, mut b) = two_windows();
        let tab = pin(&mut b, "https://pinned.example/");
        b.navigate(tab, "https://pinned.example/page");
        follow(&b, &mut a);
        // Renamed in the window that does not hold it, the tab keeps its
        // page where it is in the window that does.
        a.rename_tab(tab, "Mine");
        follow(&a, &mut b);
        let held = b.tab(tab).expect("there");
        assert!(held.is_awake() && held.is_loading());
        assert_eq!(held.url(), "https://pinned.example/page");
        assert_eq!(held.name(), Some("Mine"));
    }

    #[test]
    fn a_pinned_tab_given_up_sleeps_and_the_tab_before_takes_its_place() {
        let (mut a, mut b) = two_windows();
        let own = a.open("https://own.example/", Placement::End, true);
        let tab = pin(&mut a, "https://pinned.example/");
        a.activate(tab);
        follow(&a, &mut b);
        b.activate(tab);
        assert_eq!(a.give_up(&[tab], &[tab, own]), [tab]);
        assert!(!a.tab(tab).expect("still pinned").is_awake());
        assert_eq!(a.active_id(), Some(own));
        // A tab of its own is not given up so.
        assert!(a.give_up(&[own], &[]).is_empty());
    }

    #[test]
    fn a_page_given_up_goes_on_as_it_was_in_the_window_that_takes_it() {
        let (mut a, mut b) = two_windows();
        let tab = pin(&mut a, "https://pinned.example/");
        a.activate(tab);
        a.update(
            tab,
            crate::session::PageUpdate::Url("https://pinned.example/b".into()),
        );
        a.update(
            tab,
            crate::session::PageUpdate::Load {
                loading: false,
                can_go_back: true,
                can_go_forward: false,
            },
        );
        follow(&a, &mut b);
        b.activate(tab);
        let state = a.tab(tab).expect("pinned").clone();
        a.give_up(&[tab], &[]);
        b.carry_on(&state);
        let moved = b.tab(tab).expect("pinned");
        assert!(!moved.is_loading());
        assert!(moved.can_go_back());
        assert_eq!(moved.url(), "https://pinned.example/b");
    }

    #[test]
    fn a_favorite_given_up_leaves_the_space_on_the_tab_before() {
        let (mut a, mut b) = two_windows();
        let favorite = a.open("https://favorite.example/", Placement::End, true);
        a.add_favorite(favorite, None);
        follow(&a, &mut b);
        b.activate(favorite);
        // With nothing it was on before, the space has no active tab.
        a.give_up(&[favorite], &[favorite]);
        assert_eq!(a.active_id(), None);
        assert!(a.is_favorite(favorite));
    }

    #[test]
    fn a_tab_taken_in_at_a_position_lands_there() {
        let (mut a, mut b) = two_windows();
        pin(&mut b, "https://pinned.example/");
        b.open("https://one.example/", Placement::End, true);
        b.open("https://two.example/", Placement::End, true);
        let moved = a.open("https://moved.example/", Placement::End, true);
        let tab = a.take_out(moved).expect("taken out");
        let space = b.shown_space_id();
        // Never among the pinned tabs.
        b.take_in_at(tab, space, 0);
        assert_eq!(
            own_urls(&b),
            [
                "https://moved.example/",
                "https://one.example/",
                "https://two.example/"
            ]
        );
        assert_eq!(b.active_id(), Some(moved));
    }

    #[test]
    fn a_private_session_has_nothing_to_share() {
        let mut private = Session::private(TabIds::new());
        private.open("https://a.example/", Placement::End, true);
        assert_eq!(private.shared(), None);
        let (a, _) = two_windows();
        let before = private.tabs().len();
        private.follow(&a.shared().expect("shared"));
        assert_eq!(private.tabs().len(), before);
    }
}
