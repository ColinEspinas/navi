//! The live folders of a space: folders that fill themselves from a feed.
//!
//! A live folder lists the newest items of a site's feed, each as a row
//! that looks like a tab asleep, with a dot while it is unread. It holds no
//! tab: opening an item opens a tab of the space on its address, as any
//! link would, and marks it read. The folder keeps what it last read of its
//! feed, and which items were read, so that it shows the same after a
//! restart and before its feed is fetched again.
//!
//! Fetching is the shell's. It asks [`Session::live_folders_due`] which
//! folders are due, fetches their feeds one after another, and tells each
//! what came back with [`Session::live_refreshed`]: items, nothing new, or
//! why it failed. A failure leaves the items as they were.
//!
//! Live folders belong to a space, and go with it. A private session has
//! none.

use super::{Session, Space};
use crate::{address, feeds};
use serde::{Deserialize, Serialize};

/// How many items a live folder lists unless the user chose another
/// number.
pub const SHOWN: usize = 10;
/// The numbers of items a live folder can list.
pub const COUNTS: [usize; 3] = [5, 10, 25];
/// How many items that left the list are remembered as read: an item that
/// comes back, as a feed reordered, is not unread again.
const READ_KEPT: usize = 200;

/// Which live folder of a session a live folder is, while the browser runs.
/// It is not saved: a live folder is saved at its place in its space.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LiveFolderId(u64);

impl LiveFolderId {
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// How often a live folder's feed is fetched again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RefreshEvery {
    #[serde(rename = "15m")]
    QuarterHour,
    #[default]
    #[serde(rename = "30m")]
    HalfHour,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    SixHours,
}

impl RefreshEvery {
    pub const ALL: [RefreshEvery; 4] = [
        RefreshEvery::QuarterHour,
        RefreshEvery::HalfHour,
        RefreshEvery::Hour,
        RefreshEvery::SixHours,
    ];

    pub fn seconds(self) -> u64 {
        match self {
            RefreshEvery::QuarterHour => 15 * 60,
            RefreshEvery::HalfHour => 30 * 60,
            RefreshEvery::Hour => 60 * 60,
            RefreshEvery::SixHours => 6 * 60 * 60,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RefreshEvery::QuarterHour => "15 min",
            RefreshEvery::HalfHour => "30 min",
            RefreshEvery::Hour => "1 h",
            RefreshEvery::SixHours => "6 h",
        }
    }
}

/// An item a live folder lists: a page of its feed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItem {
    /// What tells it from the other items of the feed: see
    /// [`feeds::Entry::id`].
    pub id: String,
    pub title: String,
    pub url: String,
    /// When it was published, in seconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<i64>,
    /// The user opened it, or marked it read.
    #[serde(default)]
    pub read: bool,
}

/// A folder of a space that lists the newest items of a feed.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveFolder {
    id: LiveFolderId,
    name: String,
    /// The address of the feed.
    feed: String,
    /// The address of the site it is the feed of.
    site: String,
    /// The address of the icon its feed names for the site, if it names
    /// one.
    icon: Option<String>,
    every: RefreshEvery,
    /// How many items it lists.
    count: usize,
    open: bool,
    /// The newest items of the feed, the newest first.
    items: Vec<FeedItem>,
    /// The items read that are no longer listed, the last one read last.
    read_before: Vec<String>,
    /// When its feed was last asked for, in seconds since the Unix epoch.
    checked_at: Option<u64>,
    /// What the feed's server said of what it answered last, to ask it
    /// whether it changed since.
    etag: Option<String>,
    modified: Option<String>,
    /// Why the last fetch failed, while it is the last.
    failure: Option<String>,
}

impl LiveFolder {
    pub fn id(&self) -> LiveFolderId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn feed(&self) -> &str {
        &self.feed
    }

    /// The address of the site the feed is of: its icon is the items'.
    pub fn site(&self) -> &str {
        &self.site
    }

    /// The address of the icon its feed names for its site: the one to
    /// fetch when the site has none of its own.
    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    pub fn every(&self) -> RefreshEvery {
        self.every
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn items(&self) -> &[FeedItem] {
        &self.items
    }

    pub fn unread(&self) -> usize {
        self.items.iter().filter(|item| !item.read).count()
    }

    pub fn checked_at(&self) -> Option<u64> {
        self.checked_at
    }

    /// What to send the feed's server to be answered only if the feed
    /// changed: its `ETag` and its `Last-Modified`, as it gave them.
    pub fn validators(&self) -> (Option<&str>, Option<&str>) {
        (self.etag.as_deref(), self.modified.as_deref())
    }

    /// Why its feed could not be read the last time it was asked for.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Whether its feed is to be fetched at `now`: never fetched, or last
    /// fetched as long ago as it is fetched every.
    pub fn is_due(&self, now: u64) -> bool {
        self.checked_at
            .is_none_or(|checked| now.saturating_sub(checked) >= self.every.seconds())
    }

    fn was_read(&self, id: &str) -> bool {
        self.items.iter().any(|item| item.id == id && item.read)
            || self.read_before.iter().any(|read| read == id)
    }

    /// Takes in the entries a fetch of its feed brought: the newest it
    /// lists, those read before still read, the others unread.
    fn take_entries(&mut self, entries: &[feeds::Entry]) {
        let newest = feeds::newest(entries, self.count);
        let items: Vec<FeedItem> = newest
            .into_iter()
            .map(|entry| FeedItem {
                read: self.was_read(&entry.id),
                id: entry.id,
                title: entry.title,
                url: entry.url,
                published: entry.published,
            })
            .collect();
        // Those read that leave the list are remembered as read.
        for gone in std::mem::replace(&mut self.items, items) {
            let kept = self.items.iter().any(|item| item.id == gone.id);
            if gone.read && !kept && !self.read_before.contains(&gone.id) {
                self.read_before.push(gone.id);
            }
        }
        let listed: Vec<&str> = self.items.iter().map(|item| item.id.as_str()).collect();
        self.read_before.retain(|id| !listed.contains(&id.as_str()));
        let over = self.read_before.len().saturating_sub(READ_KEPT);
        self.read_before.drain(..over);
    }

    /// What is saved of it.
    fn saved(&self) -> LiveFolderSnapshot {
        LiveFolderSnapshot {
            name: self.name.clone(),
            feed: self.feed.clone(),
            site: self.site.clone(),
            icon: self.icon.clone(),
            every: self.every,
            count: self.count,
            open: self.open,
            items: self.items.clone(),
            read_before: self.read_before.clone(),
            checked_at: self.checked_at,
            etag: self.etag.clone(),
            modified: self.modified.clone(),
            failure: self.failure.clone(),
        }
    }
}

fn shown_count() -> usize {
    SHOWN
}

fn open_by_default() -> bool {
    true
}

/// What is saved of a live folder, with its space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveFolderSnapshot {
    pub name: String,
    pub feed: String,
    #[serde(default)]
    pub site: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub every: RefreshEvery,
    #[serde(default = "shown_count")]
    pub count: usize,
    #[serde(default = "open_by_default")]
    pub open: bool,
    #[serde(default)]
    pub items: Vec<FeedItem>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub read_before: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

/// What became of a fetch of a live folder's feed.
#[derive(Clone, Debug, PartialEq)]
pub enum Refreshed {
    /// The feed came, with what its server said of it.
    Fetched {
        feed: feeds::Feed,
        etag: Option<String>,
        modified: Option<String>,
    },
    /// The server said it has not changed since the last fetch.
    Unchanged,
    /// It could not be fetched or read, for this reason.
    Failed(String),
}

/// What the user changes of a live folder.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveFolderChange {
    pub name: String,
    pub feed: String,
    pub every: RefreshEvery,
    pub count: usize,
}

impl Space {
    /// Its live folders, in the order they were made.
    pub fn live_folders(&self) -> &[LiveFolder] {
        &self.live
    }
}

impl Session {
    /// The live folders of the space shown.
    pub fn live_folders(&self) -> &[LiveFolder] {
        &self.shown_space().live
    }

    /// The live folder `id`, in whichever space it is.
    pub fn live_folder(&self, id: LiveFolderId) -> Option<&LiveFolder> {
        self.spaces
            .iter()
            .flat_map(|space| &space.live)
            .find(|folder| folder.id == id)
    }

    fn live_folder_mut(&mut self, id: LiveFolderId) -> Option<&mut LiveFolder> {
        self.spaces
            .iter_mut()
            .flat_map(|space| &mut space.live)
            .find(|folder| folder.id == id)
    }

    /// The live folders whose feeds are to be fetched at `now`, of every
    /// space, the space shown first.
    pub fn live_folders_due(&self, now: u64) -> Vec<LiveFolderId> {
        let shown = self.shown_index();
        let order = std::iter::once(shown).chain((0..self.spaces.len()).filter(|at| *at != shown));
        order
            .flat_map(|at| &self.spaces[at].live)
            .filter(|folder| folder.is_due(now))
            .map(|folder| folder.id)
            .collect()
    }

    /// Makes a live folder in the space shown, after the others, filled
    /// with `feed` as it was just fetched from `address` at `now`. It is
    /// named after the feed, or its site. A private session has none:
    /// `None`.
    pub fn add_live_folder(
        &mut self,
        address: &str,
        fetched: Refreshed,
        now: u64,
    ) -> Option<LiveFolderId> {
        if self.private {
            return None;
        }
        self.last_folder += 1;
        let id = LiveFolderId(self.last_folder);
        let mut folder = LiveFolder {
            id,
            name: String::new(),
            feed: address.to_string(),
            site: address.to_string(),
            icon: None,
            every: RefreshEvery::default(),
            count: SHOWN,
            open: true,
            items: Vec::new(),
            read_before: Vec::new(),
            checked_at: None,
            etag: None,
            modified: None,
            failure: None,
        };
        if let Refreshed::Fetched { feed, .. } = &fetched {
            folder.name = feed.title.clone();
            if let Some(site) = &feed.site {
                folder.site = site.clone();
            }
        }
        if folder.name.trim().is_empty() {
            folder.name = address::site_of(&folder.site).to_string();
        }
        refresh(&mut folder, fetched, now);
        let space = self.shown_index();
        self.spaces[space].live.push(folder);
        Some(id)
    }

    /// Takes in what became of a fetch of the feed of `id` at `now`.
    pub fn live_refreshed(&mut self, id: LiveFolderId, refreshed: Refreshed, now: u64) {
        if let Some(folder) = self.live_folder_mut(id) {
            refresh(folder, refreshed, now);
        }
    }

    /// Opens a live folder, its items listed under it, or closes it.
    pub fn open_live_folder(&mut self, id: LiveFolderId, open: bool) {
        if let Some(folder) = self.live_folder_mut(id) {
            folder.open = open;
        }
    }

    /// Changes what the user chose of a live folder. Another feed starts it
    /// afresh: its items go, and it is due at once. More items listed than
    /// before have it due too, without asking whether the feed changed.
    pub fn change_live_folder(&mut self, id: LiveFolderId, change: LiveFolderChange) {
        let Some(folder) = self.live_folder_mut(id) else {
            return;
        };
        let name = change.name.trim();
        if !name.is_empty() {
            folder.name = name.to_string();
        }
        if !change.feed.trim().is_empty() && change.feed.trim() != folder.feed {
            folder.feed = change.feed.trim().to_string();
            folder.site = folder.feed.clone();
            folder.icon = None;
            folder.items.clear();
            folder.read_before.clear();
            forget_fetch(folder);
        }
        if change.count > folder.count {
            forget_fetch(folder);
        } else {
            folder.items.truncate(change.count);
        }
        folder.count = change.count.max(1);
        folder.every = change.every;
    }

    /// Deletes a live folder. It holds no tab: nothing else goes.
    pub fn delete_live_folder(&mut self, id: LiveFolderId) {
        for space in &mut self.spaces {
            space.live.retain(|folder| folder.id != id);
        }
    }

    /// Marks the item `item` of a live folder read, or unread.
    pub fn mark_live_item(&mut self, id: LiveFolderId, item: &str, read: bool) {
        if let Some(folder) = self.live_folder_mut(id)
            && let Some(item) = folder.items.iter_mut().find(|listed| listed.id == item)
        {
            item.read = read;
        }
    }

    /// Marks every item of a live folder read.
    pub fn mark_live_folder_read(&mut self, id: LiveFolderId) {
        if let Some(folder) = self.live_folder_mut(id) {
            for item in &mut folder.items {
                item.read = true;
            }
        }
    }

    /// Brings back the saved live folders of the space at `space`.
    pub(super) fn bring_back_live_folders(&mut self, space: usize, saved: Vec<LiveFolderSnapshot>) {
        for saved in saved {
            if saved.feed.trim().is_empty() {
                continue;
            }
            self.last_folder += 1;
            let count = saved.count.clamp(1, *COUNTS.iter().max().unwrap_or(&SHOWN));
            let mut items = saved.items;
            items.truncate(count);
            let site = match saved.site.trim() {
                "" => saved.feed.clone(),
                site => site.to_string(),
            };
            self.spaces[space].live.push(LiveFolder {
                id: LiveFolderId(self.last_folder),
                name: match saved.name.trim() {
                    "" => address::site_of(&site).to_string(),
                    name => name.to_string(),
                },
                feed: saved.feed,
                site,
                icon: saved.icon,
                every: saved.every,
                count,
                open: saved.open,
                items,
                read_before: saved.read_before,
                checked_at: saved.checked_at,
                etag: saved.etag,
                modified: saved.modified,
                failure: saved.failure,
            });
        }
    }
}

/// What is saved of the live folders of `space`. A private session saves
/// nothing, so has nothing to say here.
pub(super) fn saved(space: &Space) -> Vec<LiveFolderSnapshot> {
    space.live.iter().map(LiveFolder::saved).collect()
}

/// Has the next fetch of `folder` ask for its feed whole, and soon.
fn forget_fetch(folder: &mut LiveFolder) {
    folder.checked_at = None;
    folder.etag = None;
    folder.modified = None;
    folder.failure = None;
}

fn refresh(folder: &mut LiveFolder, refreshed: Refreshed, now: u64) {
    folder.checked_at = Some(now);
    match refreshed {
        Refreshed::Fetched {
            feed,
            etag,
            modified,
        } => {
            folder.take_entries(&feed.entries);
            folder.icon = feed.icon;
            folder.etag = etag;
            folder.modified = modified;
            folder.failure = None;
        }
        Refreshed::Unchanged => folder.failure = None,
        Refreshed::Failed(why) => folder.failure = Some(why),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{SessionSnapshot, TabIds};

    const FEED: &str = "https://blog.example/feed.xml";
    const NOW: u64 = 1_000_000;

    fn entry(id: &str, published: i64) -> feeds::Entry {
        feeds::Entry {
            id: id.into(),
            title: format!("Post {id}"),
            url: format!("https://blog.example/{id}"),
            published: Some(published),
        }
    }

    fn fetched(ids: &[&str]) -> Refreshed {
        let count = ids.len() as i64;
        Refreshed::Fetched {
            feed: feeds::Feed {
                title: "The Blog".into(),
                site: Some("https://blog.example/".into()),
                icon: Some("https://blog.example/icon.png".into()),
                // The first is the newest.
                entries: ids
                    .iter()
                    .enumerate()
                    .map(|(at, id)| entry(id, count - at as i64))
                    .collect(),
            },
            etag: Some("\"v1\"".into()),
            modified: None,
        }
    }

    fn ids(folder: &LiveFolder) -> Vec<(&str, bool)> {
        folder
            .items()
            .iter()
            .map(|item| (item.id.as_str(), item.read))
            .collect()
    }

    fn session_with_folder(items: &[&str]) -> (Session, LiveFolderId) {
        let mut session = Session::new();
        let id = session
            .add_live_folder(FEED, fetched(items), NOW)
            .expect("a live folder");
        (session, id)
    }

    #[test]
    fn a_new_live_folder_is_named_after_its_feed_and_lists_its_items_unread() {
        let (session, id) = session_with_folder(&["c", "b", "a"]);
        let folder = session.live_folder(id).expect("there");
        assert_eq!(folder.name(), "The Blog");
        assert_eq!(folder.site(), "https://blog.example/");
        assert_eq!(folder.icon(), Some("https://blog.example/icon.png"));
        assert_eq!(folder.feed(), FEED);
        assert!(folder.is_open());
        assert_eq!(ids(folder), [("c", false), ("b", false), ("a", false)]);
        assert_eq!(folder.unread(), 3);
        assert_eq!(folder.validators(), (Some("\"v1\""), None));
        assert_eq!(session.live_folders().len(), 1);
    }

    #[test]
    fn a_feed_without_a_title_names_the_folder_after_its_site() {
        let mut session = Session::new();
        let fetched = Refreshed::Fetched {
            feed: feeds::Feed {
                title: " ".into(),
                site: None,
                icon: None,
                entries: Vec::new(),
            },
            etag: None,
            modified: None,
        };
        let id = session.add_live_folder("https://www.news.example/rss", fetched, NOW);
        let folder = id.and_then(|id| session.live_folder(id)).expect("there");
        assert_eq!(folder.name(), "news.example");
    }

    #[test]
    fn read_items_stay_read_and_new_ones_come_unread() {
        let (mut session, id) = session_with_folder(&["b", "a"]);
        session.mark_live_item(id, "a", true);
        session.live_refreshed(id, fetched(&["c", "b", "a"]), NOW + 10);
        let folder = session.live_folder(id).expect("there");
        assert_eq!(ids(folder), [("c", false), ("b", false), ("a", true)]);
        assert_eq!(folder.checked_at(), Some(NOW + 10));
        session.mark_live_folder_read(id);
        assert_eq!(session.live_folder(id).map(LiveFolder::unread), Some(0));
        session.mark_live_item(id, "b", false);
        assert_eq!(session.live_folder(id).map(LiveFolder::unread), Some(1));
    }

    #[test]
    fn an_item_read_that_leaves_the_list_and_comes_back_is_still_read() {
        let (mut session, id) = session_with_folder(&["a"]);
        session.mark_live_item(id, "a", true);
        session.change_live_folder(
            id,
            LiveFolderChange {
                name: "The Blog".into(),
                feed: FEED.into(),
                every: RefreshEvery::Hour,
                count: 5,
            },
        );
        // Five newer items push it out of the five listed.
        session.live_refreshed(id, fetched(&["f", "e", "d", "c", "b", "a"]), NOW + 1);
        let folder = session.live_folder(id).expect("there");
        assert!(folder.items().iter().all(|item| item.id != "a"));
        // The feed puts it back on top.
        session.live_refreshed(id, fetched(&["a", "f", "e", "d", "c"]), NOW + 2);
        let folder = session.live_folder(id).expect("there");
        assert_eq!(folder.items()[0].id, "a");
        assert!(folder.items()[0].read);
    }

    #[test]
    fn a_failure_keeps_the_items_and_is_told_until_a_fetch_succeeds() {
        let (mut session, id) = session_with_folder(&["a"]);
        session.live_refreshed(
            id,
            Refreshed::Failed("the server answered 500".into()),
            NOW + 5,
        );
        let folder = session.live_folder(id).expect("there");
        assert_eq!(folder.failure(), Some("the server answered 500"));
        assert_eq!(ids(folder), [("a", false)]);
        session.live_refreshed(id, Refreshed::Unchanged, NOW + 6);
        assert_eq!(session.live_folder(id).and_then(LiveFolder::failure), None);
    }

    #[test]
    fn folders_are_due_once_their_time_has_passed() {
        let (mut session, id) = session_with_folder(&["a"]);
        assert!(session.live_folders_due(NOW + 60).is_empty());
        assert_eq!(session.live_folders_due(NOW + 30 * 60), [id]);
        session.change_live_folder(
            id,
            LiveFolderChange {
                name: String::new(),
                feed: FEED.into(),
                every: RefreshEvery::SixHours,
                count: SHOWN,
            },
        );
        assert!(session.live_folders_due(NOW + 30 * 60).is_empty());
        assert_eq!(session.live_folders_due(NOW + 6 * 3600), [id]);
        // An empty name leaves the one it had.
        assert_eq!(
            session.live_folder(id).map(LiveFolder::name),
            Some("The Blog")
        );
    }

    #[test]
    fn another_feed_starts_the_folder_afresh_and_due_at_once() {
        let (mut session, id) = session_with_folder(&["a"]);
        session.change_live_folder(
            id,
            LiveFolderChange {
                name: "Other".into(),
                feed: "https://other.example/atom".into(),
                every: RefreshEvery::HalfHour,
                count: SHOWN,
            },
        );
        let folder = session.live_folder(id).expect("there");
        assert_eq!(folder.name(), "Other");
        assert!(folder.items().is_empty());
        assert_eq!(folder.validators(), (None, None));
        assert_eq!(session.live_folders_due(NOW + 1), [id]);
    }

    #[test]
    fn deleting_a_live_folder_closes_no_tab() {
        let (mut session, id) = session_with_folder(&["a"]);
        session.open("https://blog.example/a", crate::Placement::End, true);
        session.delete_live_folder(id);
        assert!(session.live_folder(id).is_none());
        assert_eq!(session.tabs().len(), 1);
    }

    #[test]
    fn a_private_session_has_no_live_folder() {
        let mut session = Session::private(TabIds::new());
        assert!(
            session
                .add_live_folder(FEED, fetched(&["a"]), NOW)
                .is_none()
        );
    }

    #[test]
    fn live_folders_are_saved_with_their_space_and_come_back() {
        let (mut session, id) = session_with_folder(&["b", "a"]);
        session.mark_live_item(id, "a", true);
        session.open_live_folder(id, false);
        session.live_refreshed(id, Refreshed::Failed("not a feed".into()), NOW + 1);
        let snapshot = session.snapshot();
        let file = serde_json::to_string(&snapshot).expect("written");
        let read: SessionSnapshot = serde_json::from_str(&file).expect("read back");
        assert_eq!(read, snapshot);
        for restored in [
            Session::restore(read.clone()),
            Session::restore_pinned(read),
        ] {
            let folder = &restored.live_folders()[0];
            assert_eq!(folder.name(), "The Blog");
            assert!(!folder.is_open());
            assert_eq!(ids(folder), [("b", false), ("a", true)]);
            assert_eq!(folder.checked_at(), Some(NOW + 1));
            assert_eq!(folder.failure(), Some("not a feed"));
            assert_eq!(folder.validators(), (Some("\"v1\""), None));
            assert_eq!(folder.icon(), Some("https://blog.example/icon.png"));
        }
    }

    #[test]
    fn a_session_saved_before_there_were_live_folders_has_none() {
        let file = r#"{
            "spaces": [{ "name": "Home", "icon": "house", "tabs": [
                { "url": "https://a.example/", "title": "A" }
            ], "active": 0 }],
            "shown": 0
        }"#;
        let read: SessionSnapshot = serde_json::from_str(file).expect("an old session reads");
        assert!(read.spaces[0].live_folders.is_empty());
        let session = Session::restore(read);
        assert!(session.live_folders().is_empty());
        // And none is written back for a space without one.
        let written = serde_json::to_string(&session.snapshot()).expect("written");
        assert!(!written.contains("live_folders"), "{written}");
    }

    #[test]
    fn a_live_folder_written_with_only_its_feed_reads() {
        let file = r#"{
            "spaces": [{ "name": "Home", "live_folders": [
                { "name": "", "feed": "https://www.blog.example/feed" }
            ]}],
            "shown": 0
        }"#;
        let read: SessionSnapshot = serde_json::from_str(file).expect("reads");
        let session = Session::restore(read);
        let folder = &session.live_folders()[0];
        assert_eq!(folder.name(), "blog.example");
        assert_eq!(folder.count(), SHOWN);
        assert_eq!(folder.every(), RefreshEvery::HalfHour);
        assert!(folder.is_open());
        assert!(folder.is_due(NOW));
    }
}
