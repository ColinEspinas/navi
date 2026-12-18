//! The favorites: tabs of no space, which every space of the window shows
//! the same, at the top of its list, as Arc has its favorites and Zen its
//! essentials.
//!
//! A favorite is a tab like another: it has its page, awake or asleep by
//! the usual rules, and going to one makes it the active tab of the space
//! shown. Going to another space leaves its page as it is: the favorite is
//! found there as it was left. It keeps a pinned address as a pinned tab
//! does: closed, it goes back there and to sleep, and stays a favorite.
//!
//! A tab becomes a favorite from wherever it is, pinned or not, and keeps
//! its page; one taken out of the favorites becomes a tab of the space
//! shown, after its other tabs. A private tab is never one, and a private
//! session has none.

use super::{PinnedAddress, Session, Tab, TabId, TabSnapshot};

impl Session {
    /// The favorites, in their order.
    pub fn favorites(&self) -> &[Tab] {
        &self.favorites
    }

    /// The tabs the user goes between in the space shown, as Ctrl+Tab
    /// does: the favorites, which are in every space, then the space's own
    /// tabs, in their order.
    pub fn tabs_at_hand(&self) -> Vec<TabId> {
        self.favorites
            .iter()
            .chain(self.tabs())
            .map(|tab| tab.id)
            .collect()
    }

    /// Whether `id` names a favorite.
    pub fn is_favorite(&self, id: TabId) -> bool {
        self.favorites.iter().any(|tab| tab.id == id)
    }

    /// Makes the tab `id` a favorite, at `at` among them, or after them
    /// for none or past the end. It leaves its space, its split and its
    /// folder, and keeps its page; when it was the active tab of its space
    /// it stays that. A pinned tab keeps its pinned address, another takes
    /// the address it is on. A private tab, a peek and a tab of a private
    /// session do not become favorites: `false`, as for a favorite already.
    pub fn add_favorite(&mut self, id: TabId, at: Option<usize>) -> bool {
        if self.private || self.peeked_from(id).is_some() {
            return false;
        }
        let Some((space, position)) = self.locate(id) else {
            return false;
        };
        if self.spaces[space].tabs[position].private {
            return false;
        }
        self.leave_split(id);
        let Some(position) = self.spaces[space].position(id) else {
            return false;
        };
        let mut tab = self.spaces[space].tabs.remove(position);
        self.tidy_outlines(space);
        tab.opener = None;
        tab.favorite = true;
        if tab.pinned.is_none() {
            tab.pinned = Some(PinnedAddress {
                url: tab.url.clone(),
                title: tab.title.clone(),
            });
        }
        let at = at.unwrap_or(usize::MAX).min(self.favorites.len());
        self.favorites.insert(at, tab);
        true
    }

    /// Adds favorites on these addresses, each with its title, after the
    /// others, asleep: as an import brings them. An address a favorite is
    /// pinned at already is left out. Tells how many were added.
    pub fn add_favorite_addresses(&mut self, addresses: Vec<(String, String)>) -> usize {
        if self.private {
            return 0;
        }
        let mut added = 0;
        for (url, title) in addresses {
            let known = self
                .favorites
                .iter()
                .any(|tab| tab.pinned.as_ref().is_some_and(|pin| pin.url == url));
            if known || url.trim().is_empty() {
                continue;
            }
            let mut tab = Tab::new(self.ids.next(), url.clone(), None, false);
            tab.title = title.clone();
            tab.favorite = true;
            tab.pinned = Some(PinnedAddress { url, title });
            self.favorites.push(tab);
            added += 1;
        }
        added
    }

    /// Takes the favorite `id` out of the favorites: it becomes a tab of
    /// the space shown, with its page, and is not pinned: at `position`
    /// among its tabs, never among the pinned ones, or after the others for
    /// none. It stays the active tab there when it was; another space that
    /// had it active has another tab in view in its place, as when it is
    /// closed.
    pub fn remove_favorite(&mut self, id: TabId, position: Option<usize>) {
        let Some(at) = self.favorites.iter().position(|tab| tab.id == id) else {
            return;
        };
        self.let_go_of_favorite(id, true);
        let mut tab = self.favorites.remove(at);
        tab.favorite = false;
        tab.pinned = None;
        let shown = self.shown_index();
        let space = &mut self.spaces[shown];
        let position = position
            .unwrap_or(usize::MAX)
            .clamp(space.pinned_count(), space.tabs.len());
        space.tabs.insert(position, tab);
        self.keep_splits_together(shown);
    }

    /// Moves the favorite `id` to `at` among the favorites, or to their end
    /// past it.
    pub fn move_favorite(&mut self, id: TabId, at: usize) {
        let Some(from) = self.favorites.iter().position(|tab| tab.id == id) else {
            return;
        };
        let tab = self.favorites.remove(from);
        let at = at.min(self.favorites.len());
        self.favorites.insert(at, tab);
    }

    /// Sends a favorite back to its pinned address and puts it to sleep, as
    /// a pinned tab that is closed. Each space it was the active tab of has
    /// another in its place: the last of its tabs that is awake, or none.
    pub(super) fn reset_favorite(&mut self, id: TabId) {
        self.peeks
            .retain(|peek| peek.tab.id != id && peek.over != id);
        self.put_to_sleep(id);
        if let Some(tab) = self.tab_mut(id)
            && let Some(pin) = tab.pinned.clone()
        {
            // What was unread when it was made a favorite says nothing of
            // now.
            tab.title = crate::unread::unmarked(&pin.title, crate::address::site_of(&pin.url));
            tab.url = pin.url;
        }
        self.let_go_of_favorite(id, false);
    }

    /// Has every space whose active tab is the favorite `id` take another,
    /// the space shown too unless `keep_shown`: the last of its tabs that
    /// is awake, or none.
    fn let_go_of_favorite(&mut self, id: TabId, keep_shown: bool) {
        let shown = self.shown;
        for space in &mut self.spaces {
            if space.active != Some(id) || (keep_shown && space.id == shown) {
                continue;
            }
            space.active = space
                .tabs
                .iter()
                .rev()
                .find(|tab| tab.awake)
                .map(|tab| tab.id);
        }
        if !keep_shown && let Some(active) = self.active_id() {
            self.activate(active);
        }
    }

    /// Brings back the favorites a session saved, asleep, and tells their
    /// ids in the order they were saved.
    pub(super) fn bring_back_favorites(&mut self, saved: Vec<TabSnapshot>) -> Vec<TabId> {
        saved
            .into_iter()
            .map(|saved| {
                let id = self.ids.next();
                let mut tab = Tab::new(id, saved.url, None, false);
                tab.favorite = true;
                tab.pinned = Some(saved.pinned_at.unwrap_or_else(|| PinnedAddress {
                    url: tab.url.clone(),
                    title: saved.title.clone(),
                }));
                tab.title = saved.title;
                tab.name = saved.name.as_deref().and_then(super::tab_name);
                tab.tidied = saved.tidied;
                tab.seen_at = saved.seen_at;
                self.favorites.push(tab);
                id
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        Placement, Session, SpaceIcon, TabId, TabIds,
        session::{SessionSnapshot, Tab},
    };

    fn session_of(urls: &[&str]) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let ids = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        (session, ids)
    }

    fn favorite_urls(session: &Session) -> Vec<&str> {
        session.favorites().iter().map(Tab::url).collect()
    }

    #[test]
    fn a_tab_made_a_favorite_leaves_its_space_and_keeps_its_page() {
        let (mut session, tabs) = session_of(&["https://a.example/", "https://b.example/"]);
        assert!(session.add_favorite(tabs[1], None));
        assert_eq!(favorite_urls(&session), ["https://b.example/"]);
        assert_eq!(session.tabs().len(), 1);
        let favorite = session.tab(tabs[1]).expect("still a tab");
        assert!(favorite.is_favorite() && !favorite.is_pinned());
        assert!(favorite.has_page());
        assert_eq!(
            favorite.pinned_address().map(|pin| pin.url.as_str()),
            Some("https://b.example/")
        );
        // It was the active tab, and stays it.
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert_eq!(session.space_of(tabs[1]), None);
        // Asked again, nothing changes.
        assert!(!session.add_favorite(tabs[1], None));
    }

    #[test]
    fn a_favorite_stays_in_view_with_its_page_from_one_space_to_another() {
        let (mut session, tabs) = session_of(&["https://a.example/", "https://fav.example/"]);
        session.add_favorite(tabs[1], None);
        let home = session.shown_space_id();
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        session.show_space(work);
        // Work has no tab: none is active there.
        assert_eq!(session.active_id(), None);
        assert_eq!(favorite_urls(&session), ["https://fav.example/"]);
        session.activate(tabs[1]);
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert_eq!(session.shown_space_id(), work);
        // Home kept it active as well: the same page shows there.
        session.show_space(home);
        assert_eq!(session.shown_space_id(), home);
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert!(session.tab(tabs[1]).is_some_and(Tab::has_page));
        // Work, shown again, has it in view, and its other tab gone to
        // there is its own.
        let other = session.open("https://work.example/", Placement::End, false);
        assert_eq!(session.space_of(other), Some(home));
        session.show_space(work);
        assert_eq!(session.shown_space_id(), work);
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert_eq!(session.tabs().len(), 0);
        session.show_space(home);
        assert_eq!(session.shown_space_id(), home);
        assert_eq!(session.tabs().len(), 2);
    }

    #[test]
    fn closing_a_favorite_sends_it_back_to_its_address_asleep() {
        let (mut session, tabs) = session_of(&["https://a.example/", "https://fav.example/"]);
        session.add_favorite(tabs[1], None);
        session.navigate(tabs[1], "https://fav.example/elsewhere");
        assert!(session.tab(tabs[1]).is_some_and(Tab::is_away_from_pin));
        session.close(tabs[1]);
        let favorite = session.tab(tabs[1]).expect("still a favorite");
        assert_eq!(favorite.url(), "https://fav.example/");
        assert!(!favorite.is_awake());
        assert!(favorite.is_favorite());
        // The space has its other tab in view in its place.
        assert_eq!(session.active_id(), Some(tabs[0]));
        assert!(!session.can_reopen());
        assert!(session.take_left().is_empty());
    }

    #[test]
    fn a_favorite_taken_out_becomes_a_tab_of_the_space_shown() {
        let (mut session, tabs) = session_of(&["https://a.example/", "https://fav.example/"]);
        session.pin(tabs[1]);
        session.add_favorite(tabs[1], None);
        // It was pinned: it keeps that address, and is pinned no more.
        assert_eq!(session.pinned_rows(), []);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        session.show_space(work);
        session.activate(tabs[1]);
        session.remove_favorite(tabs[1], None);
        assert!(session.favorites().is_empty());
        assert_eq!(session.space_of(tabs[1]), Some(work));
        assert_eq!(session.active_id(), Some(tabs[1]));
        let tab = session.tab(tabs[1]).expect("a tab");
        assert!(!tab.is_pinned() && !tab.is_favorite());
        // Home, which had it active too, has its own tab back in view.
        let home = session.spaces()[0].id();
        assert_eq!(
            session.space(home).and_then(|space| space.active_id()),
            Some(tabs[0])
        );
    }

    #[test]
    fn a_favorite_taken_out_goes_where_it_was_let_go_after_the_pinned_tabs() {
        let (mut session, tabs) = session_of(&["pinned", "a", "b", "fav"]);
        session.pin(tabs[0]);
        session.add_favorite(tabs[3], None);
        session.remove_favorite(tabs[3], Some(1));
        let urls: Vec<&str> = session.tabs().iter().map(Tab::url).collect();
        assert_eq!(urls, ["pinned", "fav", "a", "b"]);
        session.add_favorite(tabs[3], None);
        // Never among the pinned tabs.
        session.remove_favorite(tabs[3], Some(0));
        let urls: Vec<&str> = session.tabs().iter().map(Tab::url).collect();
        assert_eq!(urls, ["pinned", "fav", "a", "b"]);
    }

    #[test]
    fn favorites_are_put_in_the_order_asked() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.add_favorite(tabs[0], None);
        session.add_favorite(tabs[1], None);
        session.add_favorite(tabs[2], Some(0));
        assert_eq!(favorite_urls(&session), ["c", "a", "b"]);
        session.move_favorite(tabs[2], 5);
        assert_eq!(favorite_urls(&session), ["a", "b", "c"]);
        session.move_favorite(tabs[1], 0);
        assert_eq!(favorite_urls(&session), ["b", "a", "c"]);
        // They are listed first, and gone to by their place.
        assert_eq!(&session.listed_tabs()[..3], [tabs[1], tabs[0], tabs[2]]);
    }

    #[test]
    fn the_tabs_at_hand_are_the_favorites_and_those_of_the_space_shown() {
        let (mut session, tabs) = session_of(&["a", "fav", "b"]);
        session.add_favorite(tabs[1], None);
        assert_eq!(session.tabs_at_hand(), [tabs[1], tabs[0], tabs[2]]);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        session.show_space(work);
        let other = session.open("c", Placement::End, true);
        // The favorite is at hand in every space; the tabs of Home are not.
        assert_eq!(session.tabs_at_hand(), [tabs[1], other]);
    }

    #[test]
    fn a_private_tab_is_never_a_favorite() {
        let (mut session, _) = session_of(&["a"]);
        let private = session.open_private("b", Placement::End, true);
        assert!(!session.add_favorite(private, None));
        let mut window = Session::private(TabIds::new());
        let tab = window.open("c", Placement::End, true);
        assert!(!window.add_favorite(tab, None));
        assert_eq!(
            window.add_favorite_addresses(vec![("d".into(), String::new())]),
            0
        );
    }

    #[test]
    fn favorites_are_saved_and_come_back_asleep_the_one_in_view_too() {
        let (mut session, tabs) = session_of(&["https://a.example/", "https://fav.example/"]);
        session.add_favorite(tabs[1], None);
        session.update(tabs[1], crate::session::PageUpdate::Title("Fav".into()));
        let saved = session.snapshot();
        assert_eq!(saved.favorites.len(), 1);
        assert_eq!(saved.spaces[0].active, None);
        assert_eq!(saved.spaces[0].active_favorite, Some(0));
        let json = serde_json::to_string(&saved).expect("written");
        let read: SessionSnapshot = serde_json::from_str(&json).expect("read");
        assert_eq!(read, saved);

        let back = Session::restore(read.clone());
        assert_eq!(favorite_urls(&back), ["https://fav.example/"]);
        let favorite = &back.favorites()[0];
        assert_eq!(favorite.title(), "Fav");
        // The favorite was in view: it is again, and awake.
        assert_eq!(back.active_id(), Some(favorite.id()));
        assert!(favorite.is_awake());
        // With the pinned tabs alone, it comes back asleep.
        let pinned = Session::restore_pinned(read);
        assert_eq!(favorite_urls(&pinned), ["https://fav.example/"]);
        assert!(!pinned.favorites()[0].is_awake());
        assert_eq!(pinned.active_id(), None);
    }

    #[test]
    fn a_session_saved_before_there_were_favorites_has_none() {
        let read: SessionSnapshot = serde_json::from_str(
            r#"{"spaces":[{"name":"Home","tabs":[{"url":"https://a.example/"}],"active":0}],"shown":0}"#,
        )
        .expect("read");
        assert!(read.favorites.is_empty());
        assert_eq!(read.spaces[0].active_favorite, None);
        assert_eq!(read.spaces[0].tabs[0].seen_at, None);
        let session = Session::restore(read);
        assert!(session.favorites().is_empty());
        // And a session with none writes nothing of them.
        let json = serde_json::to_string(&session.snapshot()).expect("written");
        assert!(!json.contains("favorites"), "{json}");
        assert!(!json.contains("active_favorite"), "{json}");
    }

    #[test]
    fn imported_addresses_become_favorites_asleep_once_each() {
        let mut session = Session::new();
        let added = session.add_favorite_addresses(vec![
            ("https://a.example/".into(), "A".into()),
            ("https://b.example/".into(), String::new()),
            ("https://a.example/".into(), "A again".into()),
        ]);
        assert_eq!(added, 2);
        assert_eq!(
            favorite_urls(&session),
            ["https://a.example/", "https://b.example/"]
        );
        assert!(session.favorites().iter().all(|tab| !tab.is_awake()));
        assert_eq!(session.favorites()[0].title(), "A");
    }

    #[test]
    fn a_peek_over_a_favorite_is_its_own() {
        let (mut session, tabs) = session_of(&["https://a.example/", "https://fav.example/"]);
        session.add_favorite(tabs[1], None);
        let peek = session
            .peek(tabs[1], "https://peek.example/")
            .expect("a peek over a favorite with a page");
        assert_eq!(session.peeked_from(peek), Some(tabs[1]));
        // Kept, it becomes a tab of the space shown.
        session.keep(peek);
        assert_eq!(session.active_id(), Some(peek));
        assert!(session.tabs().iter().any(|tab| tab.id() == peek));
    }
}
