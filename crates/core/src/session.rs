//! The tabs of a window: which exist, in what order, and which one is active.
//!
//! A tab can be pinned: the user keeps it. The pinned tabs come first, in an
//! order of their own, and every place a tab is given here is one among its
//! own kind: no tab that is not pinned stands before a pinned one.
//!
//! A tab can have a peek over it: a page the user looks at without leaving
//! the tab. A peek is held as a tab is, with an id, an address and a title
//! of its own, and what its page reports is taken in the same way, but it
//! is not one of the tabs: it has no place in the list, is not saved, and
//! goes with the tab it is over. Kept, it becomes a tab like another.
//!
//! The tabs are in spaces: each space has its own tabs, pinned and not, in
//! an order of their own, and its own active tab. One space is shown at a
//! time, and what is said here of the tabs, of their places and of the
//! active tab, is said of those of the space shown, unless a tab is named:
//! a tab named is found in whichever space it is, and going to it shows
//! that space. Showing a space wakes its active tab alone: the others stay
//! as they are, asleep or awake. A session has one space at least, and a
//! private one has never more.
//!
//! Tabs of a space can be shown side by side, in a split: see [`split`].
//! The active tab is then the one of them the user works in.
//!
//! The pinned tabs of a space can be put in folders: see [`folders`]. A
//! pinned tab keeps the address it was pinned at, its pinned address:
//! closed, it goes back there and to sleep, and stays in its place. The
//! other tabs can be put in groups: see [`groups`].
//!
//! Some tabs are of no space: the favorites, which every space shows the
//! same (see [`favorites`]). Each keeps a pinned address as a pinned tab
//! does, and going to one makes it the active tab of the space shown.
//!
//! A space can be separate, keeping what sites store for its tabs apart,
//! and can claim sites, whose links from outside open in it: see the
//! `impl` of [`Session::set_storage`].

mod favorites;
mod folders;
mod groups;
pub mod live_folders;
mod saved;
mod shared;
mod split;
mod window;

use crate::{
    BuiltIn, address,
    space::{self, SpaceColor, SpaceIcon, StorageId},
};
pub use folders::{
    EntrySnapshot, Folder, FolderId, NEW_FOLDER, OutlinePlace, OutlineRow, PinnedTree,
    place_at_top, place_between, rows_carrying,
};
pub use groups::NEW_GROUP;
pub use saved::{Brought, ClosedTabView};
use serde::{Deserialize, Serialize};
pub use shared::Shared;
use split::SplitPlace;
pub use split::{Arrangement, Edge, GridShares, JoinRefusal, MOST_TABS, Split, SplitSnapshot};
use std::{
    collections::HashSet,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};
pub use window::{WindowSnapshot, WindowSpaceSnapshot};

/// How many closed tabs can be reopened.
const CLOSED_TABS_KEPT: usize = 25;
/// What the space a session starts with is called: numbered as every new
/// space is (see `name_for_new_space`), as Arc names a space with no name.
const FIRST_SPACE: &str = "Space 1";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TabId(u64);

impl TabId {
    /// The number behind the id, for naming the tab's page to the engine.
    pub fn as_u64(self) -> u64 {
        self.0
    }

    pub fn from_u64(id: u64) -> Self {
        Self(id)
    }
}

/// Where the ids of tabs come from. The engine knows a page by the id of
/// its tab, whatever window the tab is in: the sessions of all the windows
/// draw their ids from one source, and no two tabs of the browser, nor two
/// peeks, are ever named alike. A clone draws from the same source.
#[derive(Clone, Debug, Default)]
pub struct TabIds(Arc<AtomicU64>);

impl TabIds {
    pub fn new() -> Self {
        Self::default()
    }

    /// A source that names no tab `last` or before it.
    fn past(last: TabId) -> Self {
        Self(Arc::new(AtomicU64::new(last.0)))
    }

    /// An id no tab drawn from this source had before.
    fn next(&self) -> TabId {
        TabId(self.0.fetch_add(1, Ordering::Relaxed) + 1)
    }

    /// An id for a page that is no tab's, as a web panel's: the engine
    /// tells it from every tab's page.
    pub fn draw(&self) -> TabId {
        self.next()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    id: TabId,
    url: String,
    title: String,
    /// What the user named the tab, shown in place of its page's title
    /// until they take it back: see [`Session::rename_tab`].
    name: Option<String>,
    /// The name was given by Claude, from a long title, and not by the
    /// user: see [`Session::tidy_tab_name`].
    tidied: bool,
    opener: Option<TabId>,
    /// Where a pinned tab was pinned: none for a tab that is not. A
    /// favorite keeps its address here too.
    pinned: Option<PinnedAddress>,
    /// The tab is a favorite: of no space, shown in all of them.
    favorite: bool,
    /// When the user last saw the tab, in seconds since the Unix epoch:
    /// see [`Session::note_seen`]. None until it is first counted.
    seen_at: Option<u64>,
    private: bool,
    awake: bool,
    loading: bool,
    progress: f32,
    can_go_back: bool,
    can_go_forward: bool,
    stopped: Option<Stoppage>,
    failed: Option<LoadFailure>,
}

/// The address a pinned tab was pinned at, and what it was called there:
/// where it goes back to when it is closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PinnedAddress {
    pub url: String,
    #[serde(default)]
    pub title: String,
}

/// How a tab's page stopped working.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stoppage {
    /// Something went wrong in it.
    Failed,
    /// It ran out of memory.
    OutOfMemory,
    /// It was closed from outside the browser.
    ClosedFromOutside,
}

/// Why a tab's page could not be loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadFailure {
    /// The computer has no connection to go by.
    NoConnection,
    /// Nothing is known by the name in the address.
    UnknownName,
    /// What is at the address did not take the connection.
    Refused,
    /// No answer came in time.
    TimedOut,
    /// What answered did not prove that it is the site: its certificate is
    /// not one to trust.
    Untrusted,
    /// The address is one the browser does not go to.
    NotAllowed,
    /// The site could not be reached over a secure connection, and the
    /// browser keeps to secure ones.
    NotSecure,
    /// Anything else.
    Other,
}

impl Tab {
    /// A tab that has been nowhere but `url` yet. Awake, it loads at once,
    /// unless what it is on is a built-in page, which is there at once.
    fn new(id: TabId, url: String, opener: Option<TabId>, awake: bool) -> Self {
        Self {
            id,
            title: String::new(),
            name: None,
            tidied: false,
            opener,
            pinned: None,
            favorite: false,
            seen_at: None,
            private: false,
            awake,
            loading: awake && BuiltIn::of(&url).is_none(),
            url,
            progress: 0.,
            can_go_back: false,
            can_go_forward: false,
            stopped: None,
            failed: None,
        }
    }

    pub fn id(&self) -> TabId {
        self.id
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The built-in page the tab is on, when it is on one.
    pub fn built_in(&self) -> Option<BuiltIn> {
        BuiltIn::of(&self.url)
    }

    /// What to call the tab: its page's title, or its address until there is one.
    pub fn title(&self) -> &str {
        match (self.title.is_empty(), self.built_in()) {
            (false, _) => &self.title,
            (true, Some(page)) => page.title(),
            (true, None) => address::display(&self.url),
        }
    }

    /// The name the user gave the tab, if they gave it one.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    /// The tab whose page opened this one, if a page did.
    pub fn opener(&self) -> Option<TabId> {
        self.opener
    }

    /// Whether the tab's name was given by Claude from a long title, as the
    /// user asked in the settings, and not by the user.
    pub fn is_tidied(&self) -> bool {
        self.tidied && self.name.is_some()
    }

    /// What the tab is listed as: the name the user gave it, or else what
    /// its page is called ([`Tab::title`]).
    pub fn label(&self) -> &str {
        self.name.as_deref().unwrap_or_else(|| self.title())
    }

    /// What the user starts from to name the tab: its name, or what its page
    /// is called without the count of what is unread, which is no part of a
    /// name: it would stay once read.
    pub fn to_name(&self) -> String {
        match &self.name {
            Some(name) => name.clone(),
            None => crate::unread::unmarked(self.title(), address::site_of(&self.url)),
        }
    }

    /// Whether the user pinned the tab, to keep it: it stands before the
    /// tabs that are not pinned, and comes back at every start.
    /// A private tab leaves nothing behind: the session does not keep it,
    /// nor bring it back once closed, and it is never pinned.
    pub fn is_private(&self) -> bool {
        self.private
    }

    /// Whether the tab is one of the pinned tabs of its space. A favorite,
    /// which is of no space, is not.
    pub fn is_pinned(&self) -> bool {
        self.pinned.is_some() && !self.favorite
    }

    /// Whether the tab is a favorite: of no space, shown in every one.
    pub fn is_favorite(&self) -> bool {
        self.favorite
    }

    /// The address a pinned tab or a favorite was pinned at, which it goes
    /// back to when it is closed. None for a tab that is neither.
    pub fn pinned_address(&self) -> Option<&PinnedAddress> {
        self.pinned.as_ref()
    }

    /// Whether a pinned tab or a favorite is somewhere else than its pinned
    /// address.
    pub fn is_away_from_pin(&self) -> bool {
        self.pinned.as_ref().is_some_and(|pin| pin.url != self.url)
    }

    /// When the user last saw the tab, in seconds since the Unix epoch.
    /// None until it was first counted: see [`Session::note_seen`].
    pub fn seen_at(&self) -> Option<u64> {
        self.seen_at
    }

    /// Whether the engine is to hold a page for this tab: it is awake, and
    /// what it shows is not drawn by the browser itself.
    pub fn has_page(&self) -> bool {
        self.awake && self.built_in().is_none()
    }

    /// How the tab's page stopped working, when it did and has not loaded
    /// since. Such a page shows nothing and is not loading; the tab keeps
    /// it, with its address and its title, and it works again when it loads.
    pub fn stopped_working(&self) -> Option<Stoppage> {
        self.stopped
    }

    /// Why the tab's page could not be loaded, when it could not and has
    /// not loaded since. Such a page shows nothing of the site and is not
    /// loading; the tab stays on the address that failed, for the user to
    /// try again or to correct.
    pub fn load_failed(&self) -> Option<LoadFailure> {
        self.failed
    }

    /// Whether the tab has a page that works: the engine holds one for it,
    /// which has not stopped working, and what it was to load came. Only
    /// such a page is shown.
    pub fn has_working_page(&self) -> bool {
        self.has_page() && self.stopped.is_none() && self.failed.is_none()
    }

    /// An awake tab has been used since the browser started: its page is
    /// loaded, or its built-in page is ready to show. An asleep one keeps only
    /// its address and title, and wakes when it is activated.
    pub fn is_awake(&self) -> bool {
        self.awake
    }

    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// How much of the page has loaded, from 0 to 1.
    pub fn progress(&self) -> f32 {
        self.progress
    }

    pub fn can_go_back(&self) -> bool {
        self.can_go_back
    }

    pub fn can_go_forward(&self) -> bool {
        self.can_go_forward
    }

    /// What is saved of the tab.
    fn saved(&self) -> TabSnapshot {
        TabSnapshot {
            url: self.url.clone(),
            title: self.title.clone(),
            name: self.name.clone(),
            tidied: self.is_tidied(),
            pinned: self.is_pinned(),
            pinned_at: self.pinned.clone(),
            seen_at: self.seen_at,
        }
    }
}

/// Where a new tab goes in the list. It is never among the pinned tabs:
/// a tab is pinned by the user, not by where it opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// After every other tab: a tab the user opened themselves.
    End,
    /// Next to the tab whose page opened it, after the tabs that page already
    /// opened. What a pinned tab opens comes first among the tabs that are
    /// not pinned.
    OpenedBy(TabId),
}

/// What a tab's page reports about itself.
#[derive(Clone, Debug, PartialEq)]
pub enum PageUpdate {
    Title(String),
    Url(String),
    Load {
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// From 0 to 1.
    Progress(f32),
    /// The page stopped working. It works again when it says that it loads.
    StoppedWorking(Stoppage),
    /// The page was to load `url` and could not. That is over when it says
    /// that it loads.
    LoadFailed {
        url: String,
        failure: LoadFailure,
    },
}

/// A peek: the page it shows, held as a tab is, and the tab it is over.
#[derive(Clone, Debug)]
struct Peek {
    over: TabId,
    tab: Tab,
}

/// Where a tab stood as it was closed: at `position` of its space, at
/// `place` in its outline, and at `split` in its split.
struct Closing {
    position: usize,
    place: Option<OutlinePlace>,
    split: Option<SplitPlace>,
}

#[derive(Clone, Debug)]
struct ClosedTab {
    url: String,
    title: String,
    name: Option<String>,
    tidied: bool,
    /// Where it was among the tabs of its space.
    position: usize,
    pinned: Option<PinnedAddress>,
    /// Where it stood among the pinned tabs, in their folders, or in its
    /// group among the others.
    place: Option<OutlinePlace>,
    /// Where it stood in its split, when it was in one.
    split: Option<SplitPlace>,
    /// When it was closed, in seconds since the Unix epoch, once it was
    /// told: see [`Session::date_closed`].
    closed_at: Option<u64>,
    space: SpaceId,
}

/// A tab that was closed, as it is told to whoever keeps closed tabs for
/// the user to find again: see [`Session::take_left`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftTab {
    /// The id the tab had.
    pub id: TabId,
    pub url: String,
    pub title: String,
    /// The name the user gave it, if they gave it one.
    pub name: Option<String>,
    /// The name of the space it was in.
    pub space: String,
}

/// Which space of a session a space is, while the browser runs. It is not
/// saved: a space is saved at its place among the others.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SpaceId(u64);

impl SpaceId {
    /// The number of the space, for what keeps something of each space by
    /// it: what a view keeps of the space it draws, for instance.
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// A set of tabs of its own in a window, under a name and a mark: its
/// pinned tabs and its others, in their order, and the one of them that is
/// active while the space is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    id: SpaceId,
    name: String,
    icon: SpaceIcon,
    color: Option<SpaceColor>,
    /// The pinned tabs first, as in every list of tabs.
    tabs: Vec<Tab>,
    /// The tab in view while the space is shown. It is kept while the space
    /// is not, and woken only when it is shown again.
    active: Option<TabId>,
    /// The tabs of the space shown side by side. A tab is in one at most,
    /// and the tabs of each follow each other in the list.
    splits: Vec<Split>,
    /// The pinned tabs in their folders: see [`folders`].
    outline: Vec<folders::Entry>,
    /// The other tabs in their groups: see [`groups`].
    grouped: Vec<folders::Entry>,
    /// Where what sites store for its tabs is kept, when it is a separate
    /// space: apart from the profile's and from every other space's.
    storage: Option<StorageId>,
    /// The sites it claims, as [`space::claimed_site`] writes them.
    claimed: Vec<String>,
    /// Its live folders: see [`live_folders`].
    live: Vec<live_folders::LiveFolder>,
}

impl Space {
    fn new(id: SpaceId, name: String, icon: SpaceIcon, color: Option<SpaceColor>) -> Self {
        Self {
            id,
            name,
            icon,
            color,
            tabs: Vec::new(),
            active: None,
            splits: Vec::new(),
            outline: Vec::new(),
            grouped: Vec::new(),
            storage: None,
            claimed: Vec::new(),
            live: Vec::new(),
        }
    }

    /// Where what sites store for its tabs is kept, when it is a separate
    /// space. `None` for a space that shares the profile's.
    pub fn storage(&self) -> Option<StorageId> {
        self.storage
    }

    /// Whether what sites store for its tabs is kept apart.
    pub fn is_separate(&self) -> bool {
        self.storage.is_some()
    }

    /// The sites it claims, in the order the user gave them.
    pub fn claimed_sites(&self) -> &[String] {
        &self.claimed
    }

    pub fn id(&self) -> SpaceId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn icon(&self) -> SpaceIcon {
        self.icon
    }

    /// The colour of its mark: none unless the user gave it one.
    pub fn color(&self) -> Option<SpaceColor> {
        self.color
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.active
    }

    /// The tabs of the space shown side by side, each set of them once.
    pub fn splits(&self) -> &[Split] {
        &self.splits
    }

    /// How many tabs are pinned: they are the first ones.
    fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|tab| tab.is_pinned()).count()
    }

    fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }
}

/// What is saved of a session between runs: its spaces, in their order,
/// and which of them is shown.
///
/// A session saved before there were spaces has its tabs and its active
/// tab where the spaces are now: it is read as one space that holds them.
///
/// With several windows open, the one last in front is saved as one window
/// was before there were several: its tabs and the pinned tabs together in
/// `spaces`. The others are beside it, each with its own tabs alone, and
/// so are the windows closed while the browser ran: see
/// [`SessionSnapshot::of_windows`]. A session saved before there were
/// several windows has one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedSession")]
pub struct SessionSnapshot {
    pub spaces: Vec<SpaceSnapshot>,
    /// The position of the space shown in `spaces`.
    pub shown: usize,
    /// The favorites, in their order. A session saved before there were
    /// favorites has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub favorites: Vec<TabSnapshot>,
    /// Where the window in front was on the screen. Not the session's own: the
    /// window it was in, saved with it. A session saved before it was has
    /// none, and the window opens in the middle of the screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<WindowPlacement>,
    /// The other windows that were open, from the one in front to the
    /// one at the back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other_windows: Vec<WindowSnapshot>,
    /// The windows closed while the browser ran, the last closed last.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub closed_windows: Vec<crate::closed_window::ClosedWindow>,
}

/// Where a window was on the screen, for it to open there again: its
/// display, its frame in the system's coordinates, and whether it filled
/// the screen, maximized (its frame is then the one it goes back to).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowPlacement {
    /// The display it was on, as the system names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<String>,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    #[serde(default)]
    pub maximized: bool,
}

/// What is saved of a space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpaceSnapshot {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: SpaceIcon,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "space::read_color"
    )]
    pub color: Option<SpaceColor>,
    #[serde(default)]
    pub tabs: Vec<TabSnapshot>,
    /// The position of the space's active tab in `tabs`.
    #[serde(default)]
    pub active: Option<usize>,
    /// The tabs shown side by side. A session saved before there were
    /// splits has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<SplitSnapshot>,
    /// The pinned tabs in their folders. None when there is no folder, as
    /// in a session saved before there were folders: the pinned tabs are
    /// then at the top, in the order of `tabs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<EntrySnapshot>,
    /// The other tabs in their groups, as `outline` has the pinned ones in
    /// their folders. None when there is no group, as in a session saved
    /// before there were groups: the tabs are then in the order of `tabs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<EntrySnapshot>,
    /// The favorite that is the space's active tab, by its position among
    /// the favorites saved: `active` is then none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_favorite: Option<usize>,
    /// Where a separate space keeps what sites store. A space saved before
    /// there were separate spaces shares the profile's.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "space::read_storage"
    )]
    pub storage: Option<StorageId>,
    /// The sites the space claims. A space saved before it could claim
    /// any claims none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sites: Vec<String>,
    /// Its live folders, with what they last read of their feeds. A space
    /// saved before there were live folders has none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub live_folders: Vec<live_folders::LiveFolderSnapshot>,
}

impl SpaceSnapshot {
    /// The space a session starts with, holding `tabs`.
    pub fn first(tabs: Vec<TabSnapshot>, active: Option<usize>) -> Self {
        Self {
            name: FIRST_SPACE.to_string(),
            icon: SpaceIcon::ALL[0],
            color: None,
            tabs,
            active,
            splits: Vec::new(),
            outline: Vec::new(),
            groups: Vec::new(),
            active_favorite: None,
            storage: None,
            sites: Vec::new(),
            live_folders: Vec::new(),
        }
    }
}

/// A session as a file has it, written before there were spaces or since.
#[derive(Deserialize)]
struct SavedSession {
    #[serde(default)]
    spaces: Vec<SpaceSnapshot>,
    #[serde(default)]
    shown: usize,
    #[serde(default)]
    favorites: Vec<TabSnapshot>,
    #[serde(default)]
    window: Option<WindowPlacement>,
    #[serde(default)]
    other_windows: Vec<WindowSnapshot>,
    #[serde(default)]
    closed_windows: Vec<crate::closed_window::ClosedWindow>,
    /// The tabs of a session saved before there were spaces.
    #[serde(default)]
    tabs: Vec<TabSnapshot>,
    /// Its active tab, by its position in `tabs`.
    #[serde(default)]
    active: Option<usize>,
}

impl From<SavedSession> for SessionSnapshot {
    fn from(saved: SavedSession) -> Self {
        let spaces = match saved.spaces.is_empty() {
            false => saved.spaces,
            true => vec![SpaceSnapshot::first(saved.tabs, saved.active)],
        };
        Self {
            spaces,
            shown: saved.shown,
            favorites: saved.favorites,
            window: saved.window,
            other_windows: saved.other_windows,
            closed_windows: saved.closed_windows,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// The name the user gave the tab. A session saved before tabs were
    /// named has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The name was given by Claude from a long title, not by the user.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tidied: bool,
    /// A session saved before tabs could be pinned has none that is.
    #[serde(default)]
    pub pinned: bool,
    /// The pinned address of a pinned tab. A tab pinned before pinned tabs
    /// kept one has its address for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pinned_at: Option<PinnedAddress>,
    /// When the user last saw the tab, in seconds since the Unix epoch. A
    /// session saved before this was kept has none: its tabs are counted
    /// from when they come back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seen_at: Option<u64>,
}

/// The name a tab is given for `typed`: what was typed, without the
/// spaces around it, and on one line. None for nothing.
fn tab_name(typed: &str) -> Option<String> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    (!name.is_empty()).then_some(name)
}

#[derive(Clone, Debug)]
pub struct Session {
    /// Never empty.
    spaces: Vec<Space>,
    /// The space shown, whose tabs are the ones listed.
    shown: SpaceId,
    /// The id the last space made was given.
    last_space: u64,
    /// The id the last folder made was given.
    last_folder: u64,
    /// The peeks, one at most over each tab, and none over another peek.
    peeks: Vec<Peek>,
    /// The favorites, in their order: tabs of no space.
    favorites: Vec<Tab>,
    /// The tabs in view when [`Session::note_seen`] last looked.
    in_view_last: Vec<TabId>,
    closed: Vec<ClosedTab>,
    /// The tabs closed since [`Session::take_left`] last told of them.
    left: Vec<LeftTab>,
    ids: TabIds,
    /// Every tab of it is private: the session of a private window.
    private: bool,
}

impl Default for Session {
    fn default() -> Self {
        Self::drawing_from(TabIds::new())
    }
}

impl Session {
    /// A session with no tab, which names its tabs alone: for a browser
    /// with one window.
    pub fn new() -> Self {
        Self::default()
    }

    /// A session with no tab, whose tabs are named from `ids`, as those of
    /// the other windows are. It has one space, the first.
    pub fn drawing_from(ids: TabIds) -> Self {
        let first = SpaceId(1);
        Self {
            spaces: vec![Space::new(
                first,
                FIRST_SPACE.to_string(),
                SpaceIcon::ALL[0],
                None,
            )],
            shown: first,
            last_space: 1,
            last_folder: 0,
            peeks: Vec::new(),
            favorites: Vec::new(),
            in_view_last: Vec::new(),
            closed: Vec::new(),
            left: Vec::new(),
            ids,
            private: false,
        }
    }

    /// The session of a private window: every tab it opens is private, so
    /// that nothing of it is saved or reopened, and its tabs are named from
    /// `ids`, as those of the other windows are.
    pub fn private(ids: TabIds) -> Self {
        Self {
            private: true,
            ..Self::drawing_from(ids)
        }
    }

    /// Whether every tab of the session is private: see [`Session::private`].
    pub fn is_private(&self) -> bool {
        self.private
    }

    /// Brings back a saved session: its spaces, each with its tabs and its
    /// active tab, and the one shown. Only the active tab of the space shown
    /// is awake: the others load when the user goes to them.
    pub fn restore(snapshot: SessionSnapshot) -> Self {
        Self::restore_from(snapshot, TabIds::new())
    }

    /// Brings back a saved session as [`Session::restore`] does, naming its
    /// tabs from `ids`.
    pub fn restore_from(snapshot: SessionSnapshot, ids: TabIds) -> Self {
        Self::bring_back_spaces(snapshot, ids, false)
    }

    /// Brings back what a saved session has for a user who starts without
    /// the tabs of the last time: its spaces, with their pinned tabs, which
    /// are the ones they chose to keep. All of them are asleep and none is
    /// active: the browser starts as it does with no tab, ready to go
    /// somewhere, in the space that was shown.
    pub fn restore_pinned(snapshot: SessionSnapshot) -> Self {
        Self::restore_pinned_from(snapshot, TabIds::new())
    }

    /// Brings back the pinned tabs of a saved session as
    /// [`Session::restore_pinned`] does, naming them from `ids`.
    pub fn restore_pinned_from(snapshot: SessionSnapshot, ids: TabIds) -> Self {
        Self::bring_back_spaces(snapshot, ids, true)
    }

    /// Brings back the spaces of `snapshot`, with all their tabs, or with
    /// their pinned tabs alone and none active.
    fn bring_back_spaces(snapshot: SessionSnapshot, ids: TabIds, pinned_only: bool) -> Self {
        let mut session = Self::drawing_from(ids);
        // The favorites come back whatever else does, asleep, as pinned
        // tabs do.
        let favorites = session.bring_back_favorites(snapshot.favorites);
        if snapshot.spaces.is_empty() {
            return session;
        }
        session.spaces.clear();
        session.last_space = 0;
        for saved in snapshot.spaces {
            let name = match saved.name.trim() {
                "" => session.name_for_new_space(),
                name => name.to_string(),
            };
            let id = session.make_space(name, saved.icon, saved.color);
            let at = session.spaces.len() - 1;
            // Two spaces never share a storage: deleting one's would take
            // the other's. A file written by hand may name one twice.
            let taken = session.spaces[..at]
                .iter()
                .any(|space| space.storage.is_some() && space.storage == saved.storage);
            session.spaces[at].storage = saved.storage.filter(|_| !taken);
            session.spaces[at].claimed = sites_claimed(saved.sites.iter().map(String::as_str)).0;
            let saved_tabs = saved.tabs.len();
            // The pinned tabs come first, whatever order the file has them
            // in.
            let (pinned, others): (Vec<_>, Vec<_>) = saved
                .tabs
                .into_iter()
                .enumerate()
                .filter(|(_, tab)| tab.pinned || !pinned_only)
                .partition(|(_, tab)| tab.pinned);
            let outline = saved.outline;
            let groups = saved.groups;
            let live = saved.live_folders;
            let mut active = None;
            // Each tab brought back, by its position in the file.
            let mut brought = vec![None; saved_tabs];
            for (saved_at, tab) in pinned.into_iter().chain(others) {
                let tab = session.bring_back(at, tab);
                brought[saved_at] = Some(tab);
                if saved.active == Some(saved_at) {
                    active = Some(tab);
                }
            }
            session.bring_back_splits(at, &saved.splits, &brought);
            session.bring_back_outline(at, &outline, &brought);
            session.bring_back_groups(at, &groups, &brought);
            session.bring_back_live_folders(at, live);
            if !pinned_only {
                let favorite = saved
                    .active_favorite
                    .and_then(|at| favorites.get(at).copied());
                let space = &mut session.spaces[at];
                space.active = active
                    .or(favorite)
                    .or_else(|| space.tabs.last().map(|tab| tab.id));
            }
            if session.spaces.len() == 1 {
                session.shown = id;
            }
        }
        // A file that names a space that is not there comes back on the
        // first.
        if let Some(shown) = session.spaces.get(snapshot.shown) {
            session.shown = shown.id;
        }
        if let Some(active) = session.active_id() {
            session.activate(active);
        }
        session
    }

    /// Adds a saved tab after the others of a space, asleep.
    fn bring_back(&mut self, space: usize, saved: TabSnapshot) -> TabId {
        let position = self.spaces[space].tabs.len();
        let id = self.insert(space, position, saved.url, None, false);
        if let Some(tab) = self.tab_mut(id) {
            tab.pinned = saved.pinned.then(|| {
                saved.pinned_at.unwrap_or_else(|| PinnedAddress {
                    url: tab.url.clone(),
                    title: saved.title.clone(),
                })
            });
            tab.title = saved.title;
            tab.name = saved.name.as_deref().and_then(tab_name);
            tab.tidied = saved.tidied;
            tab.seen_at = saved.seen_at;
        }
        id
    }

    /// What is saved of the session. Nothing of a private session is.
    pub fn snapshot(&self) -> SessionSnapshot {
        if self.private {
            return SessionSnapshot::default();
        }
        let spaces = self.spaces.iter().map(|space| {
            let kept: Vec<&Tab> = space.tabs.iter().filter(|tab| !tab.private).collect();
            SpaceSnapshot {
                name: space.name.clone(),
                icon: space.icon,
                color: space.color,
                tabs: kept.iter().map(|tab| tab.saved()).collect(),
                active_favorite: space
                    .active
                    .and_then(|id| self.favorites.iter().position(|tab| tab.id == id)),
                // Its position among the tabs that are saved. With a
                // private tab active, none is: the space comes back on its
                // last tab.
                active: space
                    .active
                    .and_then(|id| kept.iter().position(|tab| tab.id == id)),
                splits: split::saved(&space.splits, &kept),
                outline: space.outline_snapshot(&kept),
                groups: space.groups_snapshot(&kept),
                storage: space.storage,
                sites: space.claimed.clone(),
                live_folders: live_folders::saved(space),
            }
        });
        SessionSnapshot {
            spaces: spaces.collect(),
            shown: self.shown_index(),
            favorites: self.favorites.iter().map(Tab::saved).collect(),
            window: None,
            ..Default::default()
        }
    }

    /// The tabs of the space shown, in their order.
    pub fn tabs(&self) -> &[Tab] {
        &self.shown_space().tabs
    }

    /// Every tab of the session, whatever space it is in: the favorites
    /// first, then the space shown, then the others in their order.
    pub fn all_tabs(&self) -> impl Iterator<Item = &Tab> {
        let shown = self.shown_index();
        let others = self
            .spaces
            .iter()
            .enumerate()
            .filter(move |(at, _)| *at != shown)
            .map(|(_, space)| space);
        let spaces = std::iter::once(&self.spaces[shown])
            .chain(others)
            .flat_map(|space| space.tabs.iter());
        self.favorites.iter().chain(spaces)
    }

    /// The tab named `id`, or the peek, in whichever space it is, or among
    /// the favorites: a peek is told from a tab by
    /// [`Session::peeked_from`].
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.spaces
            .iter()
            .flat_map(|space| space.tabs.iter())
            .chain(&self.favorites)
            .chain(self.peeks())
            .find(|tab| tab.id == id)
    }

    /// The peeks, over whichever tab they are.
    pub fn peeks(&self) -> impl Iterator<Item = &Tab> {
        self.peeks.iter().map(|peek| &peek.tab)
    }

    /// The peek over a tab, when it has one.
    pub fn peek_over(&self, tab: TabId) -> Option<&Tab> {
        self.peeks
            .iter()
            .find(|peek| peek.over == tab)
            .map(|peek| &peek.tab)
    }

    /// The tab the peek named `id` is over. `None` for a tab, which is how
    /// the two are told apart.
    pub fn peeked_from(&self, id: TabId) -> Option<TabId> {
        self.peeks
            .iter()
            .find(|peek| peek.tab.id == id)
            .map(|peek| peek.over)
    }

    /// What the user is on: the peek over the active tab when it has one,
    /// and the active tab otherwise. It is what a command about the page
    /// is run on.
    pub fn in_view(&self) -> Option<&Tab> {
        let active = self.active()?;
        Some(self.peek_over(active.id).unwrap_or(active))
    }

    pub fn in_view_id(&self) -> Option<TabId> {
        self.in_view().map(|tab| tab.id)
    }

    /// The active tab of the space shown.
    pub fn active(&self) -> Option<&Tab> {
        self.active_id().and_then(|id| self.tab(id))
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.shown_space().active
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
    }

    /// Dates the tabs closed since this was last asked: they were closed
    /// at `now`, in seconds since the Unix epoch. Asked each time the
    /// session changes, it tells when each closed tab was closed.
    pub fn date_closed(&mut self, now: u64) {
        for closed in self.closed.iter_mut().rev() {
            if closed.closed_at.is_some() {
                break;
            }
            closed.closed_at = Some(now);
        }
    }

    /// When the tab closed last was closed, in seconds since the Unix
    /// epoch: see [`Session::date_closed`]. `None` with none to reopen; a
    /// tab not dated yet was closed just now.
    pub fn last_closed_at(&self, now: u64) -> Option<u64> {
        self.closed
            .last()
            .map(|closed| closed.closed_at.unwrap_or(now))
    }

    /// The tabs closed since this was last asked, the first closed first,
    /// to keep where the user finds them again. A private tab is never
    /// among them, nor a pinned tab or a favorite that went back to its
    /// pinned address.
    pub fn take_left(&mut self) -> Vec<LeftTab> {
        std::mem::take(&mut self.left)
    }

    /// Counts the tabs as seen at `now`, in seconds since the Unix epoch:
    /// those in view, and those that were the last time this was asked,
    /// which the user saw until now. A tab not counted yet, as one that
    /// just opened or came back with a session saved before tabs were
    /// counted, is counted from `now` too. Asked each time the session
    /// changes, it has each tab's [`Tab::seen_at`] say when the user last
    /// had it in view.
    pub fn note_seen(&mut self, now: u64) {
        let in_view = self.shown_tabs();
        let seen: Vec<TabId> = self.in_view_last.iter().chain(&in_view).copied().collect();
        for tab in self
            .spaces
            .iter_mut()
            .flat_map(|space| space.tabs.iter_mut())
            .chain(self.favorites.iter_mut())
        {
            if tab.seen_at.is_none() || seen.contains(&tab.id) {
                tab.seen_at = Some(now);
            }
        }
        self.in_view_last = in_view;
    }

    /// Counts `tab` as seen at `now`, as one that is kept awake for a
    /// reason of its own: it is counted again from then.
    pub fn mark_seen(&mut self, tab: TabId, now: u64) {
        if let Some(tab) = self.tab_mut(tab) {
            tab.seen_at = Some(now);
        }
    }

    /// Opens a private tab on `url`, as [`Session::open`] opens any other.
    pub fn open_private(
        &mut self,
        url: impl Into<String>,
        placement: Placement,
        activate: bool,
    ) -> TabId {
        let id = self.open(url, placement, false);
        if let Some(tab) = self.tab_mut(id) {
            tab.private = true;
        }
        if activate {
            self.activate(id);
        }
        id
    }

    /// Opens a tab on `url`: in the space shown, or in the space of the tab
    /// that opened it. A tab that is not activated loads in the background.
    /// What a private tab opens is private too: nothing leaves it for the
    /// tabs that are kept. What a peek opens is opened by the tab the peek
    /// is over. A private session opens nothing but private tabs.
    pub fn open(&mut self, url: impl Into<String>, placement: Placement, activate: bool) -> TabId {
        let shown = self.shown_index();
        let at_end = (shown, self.spaces[shown].tabs.len());
        let ((space, position), opener) = match placement {
            Placement::End => (at_end, None),
            Placement::OpenedBy(opener) => {
                let opener = self.peeked_from(opener).unwrap_or(opener);
                match self.place_opened_by(opener) {
                    Some(place) => (place, Some(opener)),
                    None => (at_end, None),
                }
            }
        };
        let private = self.private
            || opener
                .and_then(|opener| self.tab(opener))
                .is_some_and(|opener| opener.private);
        let id = self.insert(space, position, url.into(), opener, true);
        if let Some(tab) = self.tab_mut(id) {
            tab.private = private;
        }
        if activate {
            self.activate(id);
        }
        id
    }

    /// Opens a peek on `url` over the tab `from`, and tells its id. A tab
    /// has one peek at a time: when it has one already, that peek is sent
    /// to `url`, and so it is when `from` is the peek itself, as a link
    /// followed in it asks. The peek is private when its tab is.
    ///
    /// `None` when there is nothing to peek over or at: `from` is gone, or
    /// its tab has no page of a site, or `url` is a built-in page, which is
    /// a tab's to show.
    pub fn peek(&mut self, from: TabId, url: impl Into<String>) -> Option<TabId> {
        let url = url.into();
        let over = self.peeked_from(from).unwrap_or(from);
        let under = match self.locate(over) {
            Some((space, position)) => &self.spaces[space].tabs[position],
            None => self.favorites.iter().find(|tab| tab.id == over)?,
        };
        if !under.has_page() || BuiltIn::of(&url).is_some() {
            return None;
        }
        let private = under.private;
        if let Some(peek) = self.peek_over(over).map(|peek| peek.id) {
            self.navigate(peek, url);
            return Some(peek);
        }
        let id = self.ids.next();
        let mut tab = Tab::new(id, url, Some(over), true);
        tab.private = private;
        self.peeks.push(Peek { over, tab });
        Some(id)
    }

    /// Keeps a peek: it becomes a tab of its own, next to the tab it was
    /// over as a tab that one opened, and the active one. It keeps its id,
    /// and so its page, and is private when the tab it was over is. `false`
    /// when `id` names no peek.
    pub fn keep(&mut self, id: TabId) -> bool {
        let Some(at) = self.peeks.iter().position(|peek| peek.tab.id == id) else {
            return false;
        };
        let Peek { over, tab } = self.peeks.remove(at);
        let shown = self.shown_index();
        let (space, position) = self
            .place_opened_by(over)
            .unwrap_or((shown, self.spaces[shown].tabs.len()));
        self.spaces[space].tabs.insert(position, tab);
        self.keep_splits_together(space);
        self.activate(id);
        true
    }

    /// Takes a tab out of the session, to go to another window's with its
    /// page: nothing of it is kept to reopen, and the tab that takes its
    /// place is the one that would if it were closed. A pinned tab and a
    /// favorite stay where they are, and so does a peek: `None`.
    pub fn take_out(&mut self, id: TabId) -> Option<Tab> {
        let (space, position) = self.locate(id)?;
        if self.spaces[space].tabs[position].pinned.is_some() {
            return None;
        }
        self.peeks
            .retain(|peek| peek.tab.id != id && peek.over != id);
        let beside = self.taking_over_from(id);
        self.leave_split(id);
        let mut tab = self.spaces[space].tabs.remove(position);
        // What opened it is another window's.
        tab.opener = None;
        self.tidy_outlines(space);
        match beside {
            Some(beside) if self.spaces[space].id == self.shown => self.activate(beside),
            Some(beside) => self.spaces[space].active = Some(beside),
            None => self.find_successor(space, id, position),
        }
        Some(tab)
    }

    /// Takes in a tab another window's session gave up, after the tabs of
    /// the space shown, and makes it the active one. It keeps its id, and
    /// so its page. A private session makes it private.
    pub fn take_in(&mut self, mut tab: Tab) -> TabId {
        let id = tab.id;
        tab.private |= self.private;
        tab.opener = None;
        let shown = self.shown_index();
        self.spaces[shown].tabs.push(tab);
        self.keep_splits_together(shown);
        self.activate(id);
        id
    }

    /// Closes a tab. When it was the active one of its space, the tab that
    /// takes its place in the list becomes active, or the one before it
    /// when it was last: woken if the space is shown, and when it is shown
    /// next otherwise. A tab shown beside it in a split takes its place
    /// first: the split ends. The peek over it goes with it. Closing a peek
    /// leaves its tab as it is, and nothing of the peek to reopen.
    ///
    /// A pinned tab is not closed but goes back to its pinned address,
    /// asleep, where it stands: see [`Session::reset_pinned`]. It goes
    /// when it is unpinned, or when its folder is deleted.
    ///
    /// A favorite is not closed either: it goes back to its pinned address
    /// and to sleep, as a pinned tab does, in every space it is in view in.
    pub fn close(&mut self, id: TabId) {
        if self.is_favorite(id) {
            return self.reset_favorite(id);
        }
        if self.tab(id).is_some_and(Tab::is_pinned) && self.peeked_from(id).is_none() {
            return self.reset_pinned(id);
        }
        self.remove(id);
    }

    /// Closes a pinned tab for good, as a tab that is not pinned is closed,
    /// where [`Session::close`] puts it back to its pinned address: it is
    /// reopened pinned, where it stood. A tab that is not pinned is closed
    /// as `close` does; a favorite stays.
    pub fn close_pinned(&mut self, id: TabId) {
        if self.is_favorite(id) {
            return;
        }
        self.remove(id);
    }

    /// Closes a tab, pinned or not: see [`Session::close`].
    fn remove(&mut self, id: TabId) {
        self.peeks
            .retain(|peek| peek.tab.id != id && peek.over != id);
        let Some((space, position)) = self.locate(id) else {
            return;
        };
        let place = self.outline_place_of(id);
        let beside = self.taking_over_from(id);
        let split = self.split_place(id);
        self.leave_split(id);
        let tab = self.spaces[space].tabs.remove(position);
        let (from, name) = (self.spaces[space].id, self.spaces[space].name.clone());
        let at = Closing {
            position,
            place,
            split,
        };
        self.keep_closed(tab, at, from, &name);
        self.tidy_outlines(space);
        match beside {
            Some(beside) if self.spaces[space].id == self.shown => self.activate(beside),
            Some(beside) => self.spaces[space].active = Some(beside),
            None => self.find_successor(space, id, position),
        }
    }

    /// Sends a pinned tab back to its pinned address and puts it to sleep,
    /// where it stands: the page it had is let go, as when it is closed.
    /// When it was the active tab of its space, the tab of a split it was
    /// in takes its place, or else the nearest tab that is awake: a pinned
    /// tab asleep is not woken for it. With none, no tab is active.
    pub fn reset_pinned(&mut self, id: TabId) {
        self.peeks
            .retain(|peek| peek.tab.id != id && peek.over != id);
        let Some((space, position)) = self.locate(id) else {
            return;
        };
        let beside = self.taking_over_from(id);
        self.leave_split(id);
        self.put_to_sleep(id);
        if let Some(tab) = self.tab_mut(id)
            && let Some(pin) = tab.pinned.clone()
        {
            // What was unread when it was pinned says nothing of now.
            tab.title = crate::unread::unmarked(&pin.title, address::site_of(&pin.url));
            tab.url = pin.url;
        }
        let left = &self.spaces[space];
        if left.active != Some(id) {
            return;
        }
        let awake = |tab: &&Tab| tab.awake && tab.id != id;
        let successor = beside.or_else(|| {
            let after = left.tabs[position..].iter().find(awake);
            let before = left.tabs[..position].iter().rev().find(awake);
            after.or(before).map(|tab| tab.id)
        });
        match successor {
            Some(successor) if left.id == self.shown => self.activate(successor),
            successor => self.spaces[space].active = successor,
        }
    }

    /// Sends a pinned tab back to its pinned address, awake, as a user who
    /// went away from it asks.
    pub fn back_to_pin(&mut self, id: TabId) {
        let Some(pin) = self.tab(id).and_then(|tab| tab.pinned.clone()) else {
            return;
        };
        self.navigate(id, pin.url);
    }

    /// Makes the address a pinned tab is at its pinned address.
    pub fn pin_here(&mut self, id: TabId) {
        if let Some(tab) = self.tab_mut(id).filter(|tab| tab.pinned.is_some()) {
            tab.pinned = Some(PinnedAddress {
                url: tab.url.clone(),
                title: tab.title.clone(),
            });
        }
    }

    /// Keeps what it takes to reopen a tab that was closed `at` its place
    /// in `space`, named `name`; it is told of by [`Session::take_left`]
    /// too. A private tab is gone for good: nothing is kept to reopen it by.
    fn keep_closed(&mut self, tab: Tab, at: Closing, space: SpaceId, name: &str) {
        let Closing {
            position,
            place,
            split,
        } = at;
        if tab.private {
            return;
        }
        self.left.push(LeftTab {
            id: tab.id,
            url: tab.url.clone(),
            title: tab.title.clone(),
            name: tab.name.clone(),
            space: name.to_string(),
        });
        self.closed.push(ClosedTab {
            url: tab.url,
            title: tab.title,
            name: tab.name,
            tidied: tab.tidied,
            position,
            pinned: tab.pinned,
            place,
            split,
            closed_at: None,
            space,
        });
        if self.closed.len() > CLOSED_TABS_KEPT {
            self.closed.remove(0);
        }
    }

    /// The tab `gone` left `space` from `position`: when it was the active
    /// one there, the tab that takes its place becomes active, or the one
    /// before it when it was last. It is woken if the space is shown, and
    /// when the space is shown next otherwise.
    fn find_successor(&mut self, space: usize, gone: TabId, position: usize) {
        let left = &mut self.spaces[space];
        if left.active != Some(gone) {
            return;
        }
        left.active = None;
        let successor = left
            .tabs
            .get(position)
            .or_else(|| left.tabs.last())
            .map(|tab| tab.id);
        match successor {
            Some(successor) if left.id == self.shown => self.activate(successor),
            successor => left.active = successor,
        }
    }

    /// Brings back the tab closed last, where it was, and activates it. It
    /// comes back in its space, which is shown, or in the space shown when
    /// its own is gone. A tab that was pinned comes back pinned. Where it
    /// was may now be among the tabs of the other kind: it then comes back
    /// at the nearest place among its own.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let closed = self.closed.pop()?;
        let space = self
            .space_index(closed.space)
            .unwrap_or_else(|| self.shown_index());
        let pinned = self.spaces[space].pinned_count();
        let position = if closed.pinned.is_some() {
            closed.position.min(pinned)
        } else {
            closed.position.clamp(pinned, self.spaces[space].tabs.len())
        };
        let id = self.insert(space, position, closed.url.clone(), None, true);
        if let Some(tab) = self.tab_mut(id) {
            tab.title = closed.title.clone();
            tab.name = closed.name.clone();
            tab.tidied = closed.tidied;
            tab.pinned = closed.pinned.clone();
        }
        // Brought back among its kind, it may have landed in a split.
        self.keep_splits_together(space);
        // A pinned tab goes back where it stood among the pinned ones.
        self.bring_back_place(id, &closed);
        // A tab of a split goes back in it, beside the tab it stood by.
        if let Some(split) = &closed.split {
            self.rejoin_split(id, split);
        }
        self.activate(id);
        Some(id)
    }

    /// Brings back a tab kept since it was closed, on `url` and called
    /// `title` until its page says otherwise: after the others of the space
    /// named `space`, or of the space shown when there is none of that name
    /// any more, and goes to it.
    pub fn bring_back_left(
        &mut self,
        url: &str,
        title: &str,
        name: Option<&str>,
        space: &str,
    ) -> TabId {
        let at = self
            .spaces
            .iter()
            .position(|held| held.name == space)
            .unwrap_or_else(|| self.shown_index());
        let position = self.spaces[at].tabs.len();
        let id = self.insert(at, position, url.to_string(), None, true);
        if let Some(tab) = self.tab_mut(id) {
            tab.title = title.to_string();
            tab.name = name.and_then(tab_name);
        }
        self.activate(id);
        id
    }

    /// Gives a tab, or a favorite, a name of the user's: it is listed by it
    /// in place of what its page is called, wherever it goes, until the
    /// name is taken back. A name of nothing but spaces takes it back, as
    /// [`Session::reset_tab_name`] does. A peek is no tab to name.
    pub fn rename_tab(&mut self, id: TabId, name: &str) {
        if self.peeked_from(id).is_some() {
            return;
        }
        if let Some(tab) = self.tab_mut(id) {
            tab.name = tab_name(name);
            tab.tidied = false;
        }
    }

    /// Takes back the name the user gave a tab: it is listed by what its
    /// page is called again.
    pub fn reset_tab_name(&mut self, id: TabId) {
        if let Some(tab) = self.tab_mut(id) {
            tab.name = None;
            tab.tidied = false;
        }
    }

    /// Gives a tab a short name Claude made of its page's long title, as
    /// the user asked in the settings: it is listed by it as by a name of
    /// their own, which it never takes the place of. A private tab, a
    /// favorite and a peek are not named so. `None` takes back such a
    /// name, and only such a name.
    pub fn tidy_tab_name(&mut self, id: TabId, name: Option<&str>) {
        if self.peeked_from(id).is_some() {
            return;
        }
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        if tab.private || tab.favorite || (tab.name.is_some() && !tab.tidied) {
            return;
        }
        tab.name = name.and_then(tab_name);
        tab.tidied = tab.name.is_some();
    }

    /// Pins a tab: it goes after the tabs of its space that are pinned
    /// already. The active tab stays the active one. A tab that is pinned
    /// stays where it is, and so does a private tab, which is not kept and
    /// so not pinned. The tabs of a split are pinned together, or none of
    /// them when one is private.
    pub fn pin(&mut self, id: TabId) {
        let together = self.split_tabs_of(id);
        let pinnable = together
            .iter()
            .all(|tab| self.tab(*tab).is_some_and(|tab| !tab.private));
        if !pinnable {
            return;
        }
        // In their order: each goes after the one before.
        for tab in together {
            self.pin_one(tab);
        }
    }

    /// Pins a tab at the address it is on, which becomes its pinned
    /// address, at the end of the top of the outline.
    fn pin_one(&mut self, id: TabId) {
        let Some((at, from)) = self.locate(id) else {
            return;
        };
        let space = &mut self.spaces[at];
        if space.tabs[from].is_pinned() || space.tabs[from].private {
            return;
        }
        let last_pinned = space.pinned_count();
        let mut tab = space.tabs.remove(from);
        tab.pinned = Some(PinnedAddress {
            url: tab.url.clone(),
            title: tab.title.clone(),
        });
        space.tabs.insert(last_pinned, tab);
        self.tidy_outlines(at);
    }

    /// Unpins a tab: it goes before the tabs of its space that are not
    /// pinned. The active tab stays the active one. A tab that is not pinned
    /// stays where it is. The tabs of a split are unpinned together.
    pub fn unpin(&mut self, id: TabId) {
        // The last first: each goes before the one after.
        for tab in self.split_tabs_of(id).into_iter().rev() {
            self.unpin_one(tab);
        }
    }

    fn unpin_one(&mut self, id: TabId) {
        let Some((at, from)) = self.locate(id) else {
            return;
        };
        let space = &mut self.spaces[at];
        if !space.tabs[from].is_pinned() {
            return;
        }
        let mut tab = space.tabs.remove(from);
        tab.pinned = None;
        let first_other = space.pinned_count();
        space.tabs.insert(first_other, tab);
        self.tidy_outlines(at);
    }

    /// The tabs that go when every tab but `id` is closed: the others of
    /// its space that are not pinned. A pinned tab stays until it is closed
    /// itself.
    pub fn others_to_close(&self, id: TabId) -> impl Iterator<Item = &Tab> {
        let tabs: &[Tab] = match self.locate(id) {
            Some((space, _)) => &self.spaces[space].tabs,
            None => &[],
        };
        tabs.iter()
            .filter(move |tab| tab.id != id && !tab.is_pinned())
    }

    /// Puts a tab to sleep: it keeps its address and its title, and no
    /// page, as a tab that came back with the session and was not gone to
    /// yet. It wakes when it is activated, the active tab too. A peek over
    /// it stays, to be found there when the tab is gone to. A peek has no
    /// sleep of its own: put to sleep, it is closed.
    pub fn put_to_sleep(&mut self, id: TabId) {
        self.peeks.retain(|peek| peek.tab.id != id);
        if let Some(tab) = self.tab_mut(id) {
            tab.awake = false;
            tab.loading = false;
            tab.progress = 0.;
            tab.can_go_back = false;
            tab.can_go_forward = false;
            tab.stopped = None;
            tab.failed = None;
        }
    }

    /// Makes a tab the active one, waking it if it was asleep. A tab of
    /// another space is gone to there: that space is shown. A peek comes
    /// into view with the tab it is over: that tab is made the active one.
    /// A tab of a split comes into view with the others of it, which wake
    /// too.
    ///
    /// A favorite, of no space, is gone to in the space shown.
    pub fn activate(&mut self, id: TabId) {
        let id = self.peeked_from(id).unwrap_or(id);
        let space = match self.locate(id) {
            Some((space, _)) => space,
            None if self.is_favorite(id) => self.shown_index(),
            None => return,
        };
        for shown in self.split_tabs_of(id) {
            if let Some(tab) = self.tab_mut(shown).filter(|tab| !tab.awake) {
                tab.awake = true;
                tab.loading = tab.built_in().is_none();
            }
        }
        let space = &mut self.spaces[space];
        space.active = Some(id);
        self.shown = space.id;
    }

    /// Activates the tab after the active one, going around at the end. With
    /// no tab active it is the first one.
    pub fn activate_next(&mut self) {
        let listed = self.listed_tabs();
        let count = listed.len().max(1);
        match self
            .active_id()
            .and_then(|id| listed.iter().position(|tab| *tab == id))
        {
            Some(position) => self.activate_at((position + 1) % count),
            None => self.activate_at(0),
        }
    }

    /// Activates the tab before the active one, going around at the start.
    /// With no tab active it is the last one.
    pub fn activate_previous(&mut self) {
        let listed = self.listed_tabs();
        let last = listed.len().saturating_sub(1);
        match self
            .active_id()
            .and_then(|id| listed.iter().position(|tab| *tab == id))
        {
            Some(position) => self.activate_at(position.checked_sub(1).unwrap_or(last)),
            None => self.activate_at(last),
        }
    }

    /// The tabs of the space shown as its list has them, after the
    /// favorites: those a closed folder or a closed group holds are left
    /// out, save the one in view. The tabs gone to one after the other, or
    /// by their place, are these.
    pub fn listed_tabs(&self) -> Vec<TabId> {
        let favorites = self.favorites.iter().map(|tab| tab.id);
        let tabs = |rows: Vec<OutlineRow>| {
            rows.into_iter().filter_map(|row| match row {
                OutlineRow::Tab { id, .. } => Some(id),
                OutlineRow::Folder { .. } => None,
            })
        };
        favorites
            .chain(tabs(self.pinned_rows()))
            .chain(tabs(self.group_rows()))
            .collect()
    }

    /// Activates the listed tab at a position counted from 0, when there is
    /// one.
    fn activate_at(&mut self, position: usize) {
        if let Some(id) = self.listed_tabs().get(position).copied() {
            self.activate(id);
        }
    }

    /// Activates the tab at a position counted from 1. Does nothing when
    /// there is no tab there.
    pub fn activate_position(&mut self, position: usize) {
        if let Some(index) = position.checked_sub(1) {
            self.activate_at(index);
        }
    }

    pub fn activate_last(&mut self) {
        self.activate_at(self.listed_tabs().len().saturating_sub(1));
    }

    /// Moves a tab to `position` among the tabs of its space, counted from
    /// 0 as [`Self::position`] counts. A tab stays among its own kind: a
    /// pinned tab goes no further than the last pinned place, a tab that is
    /// not pinned no earlier than the first place after them, and past the
    /// last place is the last place. The other tabs keep their order, and
    /// the active tab stays the active one.
    ///
    /// The tabs of a split move together, the one named landing at
    /// `position` where there is room. No tab lands between them: one that
    /// would goes after them.
    ///
    /// A tab that is not pinned lands in the group it lands in the middle
    /// of, and stays in its own when it lands beside it: see
    /// [`Session::loosen`].
    pub fn move_to(&mut self, id: TabId, position: usize) {
        let Some((at, _)) = self.locate(id) else {
            return;
        };
        let together = self.split_tabs_of(id);
        let along = together.iter().position(|tab| *tab == id).unwrap_or(0);
        let own = self.group_of(id);
        let loosened = self.loosen(at, &together, own);
        let space = &mut self.spaces[at];
        let moved: Vec<Tab> = together
            .iter()
            .filter_map(|tab| Some(space.tabs.remove(space.position(*tab)?)))
            .collect();
        let Some(pinned_kind) = moved.first().map(Tab::is_pinned) else {
            return;
        };
        let pinned = space.pinned_count();
        let (first, last) = if pinned_kind {
            (0, pinned)
        } else {
            (pinned, space.tabs.len())
        };
        let start = position.saturating_sub(along).clamp(first, last);
        space.tabs.splice(start..start, moved);
        if pinned_kind {
            self.follow_pinned_move(at, id);
        }
        self.settle_loosened(at, &loosened);
        self.keep_splits_together(at);
    }

    /// Brings `tabs`, given in their order, to stand together where `lead`,
    /// one of them, stands now: those before it in `tabs` just before it,
    /// those after just after, as tabs picked together are let go where
    /// one of them is. Each takes the kind of `lead`: next to a pinned tab
    /// it is pinned, in that tab's folder, and next to another it is
    /// unpinned. A private tab is not pinned, and stays where it is; so does
    /// a tab of another space. The tabs of a split move together. The active
    /// tab stays the active one.
    pub fn gather(&mut self, lead: TabId, tabs: &[TabId]) {
        let Some(at) = tabs.iter().position(|tab| *tab == lead) else {
            return;
        };
        let Some((space, _)) = self.locate(lead) else {
            return;
        };
        let pinned = self.tab(lead).is_some_and(Tab::is_pinned);
        let lead_split = self.split_tabs_of(lead);
        let mut placed: HashSet<TabId> = lead_split.iter().copied().collect();
        let mut bring = |session: &mut Self, tab: TabId, anchor: TabId, after: bool| {
            if placed.contains(&tab) || session.locate(tab).map(|(at, _)| at) != Some(space) {
                return None;
            }
            if pinned {
                session.place_pinned_beside(tab, anchor, after);
            } else {
                session.unpin(tab);
                session.move_beside(tab, anchor, after);
            }
            // Where it could not go, it stays, and the next is brought
            // beside the last that went.
            let unit = session.split_tabs_of(tab);
            let of_kind = session
                .tab(tab)
                .is_some_and(|tab| tab.is_pinned() == pinned);
            placed.extend(unit.iter().copied());
            of_kind.then_some(unit)
        };
        let mut anchor = lead_split.last().copied().unwrap_or(lead);
        for &tab in &tabs[at + 1..] {
            if let Some(unit) = bring(self, tab, anchor, true) {
                anchor = unit.last().copied().unwrap_or(tab);
            }
        }
        let mut anchor = lead_split.first().copied().unwrap_or(lead);
        for &tab in tabs[..at].iter().rev() {
            if let Some(unit) = bring(self, tab, anchor, false) {
                anchor = unit.first().copied().unwrap_or(tab);
            }
        }
    }

    /// Moves `id`, a tab that is not pinned, with the tabs of its split,
    /// next to `anchor`, another of its space that is not pinned: just
    /// after it, or just before, in its group.
    fn move_beside(&mut self, id: TabId, anchor: TabId, after: bool) {
        let (Some((space, _)), Some((anchor_space, _))) = (self.locate(id), self.locate(anchor))
        else {
            return;
        };
        let together = self.split_tabs_of(id);
        let pinned = |id: TabId| self.tab(id).is_some_and(Tab::is_pinned);
        if space != anchor_space || together.contains(&anchor) || pinned(id) || pinned(anchor) {
            return;
        }
        let loosened = self.loosen(space, &together, self.group_of(anchor));
        let held = &mut self.spaces[space];
        let moved: Vec<Tab> = together
            .iter()
            .filter_map(|tab| Some(held.tabs.remove(held.position(*tab)?)))
            .collect();
        let to = held
            .position(anchor)
            .map_or(held.tabs.len(), |to| to + usize::from(after));
        held.tabs.splice(to..to, moved);
        self.settle_loosened(space, &loosened);
        self.keep_splits_together(space);
    }

    /// Records that a tab was sent to a new address, before its page says so.
    ///
    /// Whether the tab loads is left to its page to say, when it has one:
    /// the engine may make nothing of an address.
    ///
    /// A built-in page is a tab's to show, with nothing over it: a peek sent
    /// to one is kept as a tab first, and a tab sent to one loses its peek.
    pub fn navigate(&mut self, id: TabId, url: impl Into<String>) {
        let url = url.into();
        if BuiltIn::of(&url).is_some() {
            self.keep(id);
            self.peeks.retain(|peek| peek.over != id);
        }
        if let Some(tab) = self.tab_mut(id) {
            let had_page = tab.has_page();
            tab.url = url;
            tab.title.clear();
            tab.progress = 0.;
            // What could not be loaded is behind it.
            tab.failed = None;
            // A built-in page is there at once, and starts a tab over: the
            // engine's page, with what it could go back to, is let go.
            if tab.built_in().is_some() {
                tab.can_go_back = false;
                tab.can_go_forward = false;
                tab.stopped = None;
            }
            // A page made for the address loads it at once, and a built-in
            // page is there at once. A page the tab had already goes on as
            // it was, loading or not, until it says otherwise.
            if !(had_page && tab.has_page()) {
                tab.loading = tab.has_page();
            }
        }
    }

    /// Takes in what a tab's page reports.
    pub fn update(&mut self, id: TabId, update: PageUpdate) {
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        match update {
            PageUpdate::Title(title) => tab.title = title,
            PageUpdate::Url(url) => {
                if tab.url != url {
                    tab.url = url;
                }
            }
            PageUpdate::Load {
                loading,
                can_go_back,
                can_go_forward,
            } => {
                // Nothing loads in a page that does not work, and a page
                // that loads is trying again.
                if loading {
                    tab.stopped = None;
                    tab.failed = None;
                }
                tab.loading = loading;
                tab.can_go_back = can_go_back;
                tab.can_go_forward = can_go_forward;
                if !loading {
                    tab.progress = 1.;
                }
            }
            PageUpdate::Progress(progress) => tab.progress = progress.clamp(0., 1.),
            // Only a page stops working: a built-in page is none.
            PageUpdate::StoppedWorking(stoppage) if tab.has_page() => {
                tab.stopped = Some(stoppage);
                tab.loading = false;
                tab.progress = 0.;
            }
            PageUpdate::StoppedWorking(_) => {}
            // Only a page fails to load: a built-in page is there at once.
            PageUpdate::LoadFailed { url, failure } if tab.has_page() => {
                // The tab is where its page was going, also when a link or
                // a server sent it there. What it was called named another
                // address: no page came to give this one a title.
                if tab.url != url && !url.is_empty() {
                    tab.url = url;
                    tab.title.clear();
                }
                tab.failed = Some(failure);
                tab.loading = false;
                tab.progress = 0.;
            }
            PageUpdate::LoadFailed { .. } => {}
        }
    }

    /// Where a tab is among the tabs of its space, counted from 0.
    pub fn position(&self, id: TabId) -> Option<usize> {
        self.locate(id).map(|(_, position)| position)
    }

    /// Where a tab that `opener` opens goes: in its space, next to it,
    /// after the tabs it opened already, and after the pinned tabs when it
    /// is one of them. `None` when `opener` is not among the tabs.
    fn place_opened_by(&self, opener: TabId) -> Option<(usize, usize)> {
        let (space, _) = self.locate(opener)?;
        let tabs = &self.spaces[space];
        // Next to it is after the split it is in, when it is in one.
        let position = self
            .split_tabs_of(opener)
            .into_iter()
            .filter_map(|tab| tabs.position(tab))
            .max()?;
        let next = (position + 1).max(tabs.pinned_count());
        let opened_already = tabs.tabs[next..]
            .iter()
            .take_while(|tab| tab.opener == Some(opener))
            .count();
        Some((space, next + opened_already))
    }

    fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.spaces
            .iter_mut()
            .flat_map(|space| space.tabs.iter_mut())
            .chain(self.favorites.iter_mut())
            .chain(self.peeks.iter_mut().map(|peek| &mut peek.tab))
            .find(|tab| tab.id == id)
    }

    /// Opens a tab at `position` among those of the space at `space`.
    fn insert(
        &mut self,
        space: usize,
        position: usize,
        url: String,
        opener: Option<TabId>,
        awake: bool,
    ) -> TabId {
        let id = self.ids.next();
        let mut tab = Tab::new(id, url, opener, awake);
        tab.private = self.private;
        self.spaces[space].tabs.insert(position, tab);
        // A tab never opens between two of a split: it goes after them.
        self.keep_splits_together(space);
        id
    }

    /// Where a tab is: the place of its space among the spaces, and its
    /// own among the tabs of that space. `None` for a peek, or a tab that
    /// is gone.
    fn locate(&self, id: TabId) -> Option<(usize, usize)> {
        self.spaces
            .iter()
            .enumerate()
            .find_map(|(at, space)| Some((at, space.position(id)?)))
    }
}

/// The spaces of a session.
impl Session {
    /// The spaces, in their order. There is always one at least.
    pub fn spaces(&self) -> &[Space] {
        &self.spaces
    }

    pub fn space(&self, id: SpaceId) -> Option<&Space> {
        self.spaces.iter().find(|space| space.id == id)
    }

    /// The space shown: the one whose tabs are listed, and whose active tab
    /// is in view.
    pub fn shown_space(&self) -> &Space {
        &self.spaces[self.shown_index()]
    }

    pub fn shown_space_id(&self) -> SpaceId {
        self.shown
    }

    /// The space a tab is in. `None` for a peek, or a tab that is gone.
    pub fn space_of(&self, tab: TabId) -> Option<SpaceId> {
        self.locate(tab).map(|(space, _)| self.spaces[space].id)
    }

    /// Shows a space: its tabs are the ones listed, and its active tab,
    /// woken if it was asleep, is in view. Its other tabs stay as they are,
    /// and so do those of the space that was shown.
    pub fn show_space(&mut self, id: SpaceId) {
        let Some(space) = self.space(id) else {
            return;
        };
        let active = space.active;
        // Shown first: a favorite is gone to in the space shown.
        self.shown = id;
        if let Some(active) = active {
            self.activate(active);
        }
    }

    /// The space after the one shown: none past the last.
    pub fn next_space_id(&self) -> Option<SpaceId> {
        self.spaces
            .get(self.shown_index() + 1)
            .map(|space| space.id)
    }

    /// The space before the one shown: none before the first.
    pub fn previous_space_id(&self) -> Option<SpaceId> {
        let previous = self.shown_index().checked_sub(1)?;
        self.spaces.get(previous).map(|space| space.id)
    }

    /// Adds a space with no tab after the others, and tells its id. It is
    /// not shown: [`Session::show_space`] shows it. A private session has
    /// one space and makes no other: `None`.
    pub fn add_space(
        &mut self,
        name: impl Into<String>,
        icon: SpaceIcon,
        color: Option<SpaceColor>,
    ) -> Option<SpaceId> {
        if self.private {
            return None;
        }
        let name = match name.into().trim() {
            "" => self.name_for_new_space(),
            name => name.to_string(),
        };
        Some(self.make_space(name, icon, color))
    }

    /// Makes a space with no tab, after the others.
    fn make_space(&mut self, name: String, icon: SpaceIcon, color: Option<SpaceColor>) -> SpaceId {
        self.last_space += 1;
        let id = SpaceId(self.last_space);
        self.spaces.push(Space::new(id, name, icon, color));
        id
    }

    /// Names a space anew. A name of nothing but spaces leaves it as it was.
    pub fn rename_space(&mut self, id: SpaceId, name: &str) {
        let name = name.trim();
        if let Some(space) = self.space_mut(id).filter(|_| !name.is_empty()) {
            space.name = name.to_string();
        }
    }

    /// Gives a space another mark: its icon, and the colour that tints it.
    pub fn mark_space(&mut self, id: SpaceId, icon: SpaceIcon, color: Option<SpaceColor>) {
        if let Some(space) = self.space_mut(id) {
            space.icon = icon;
            space.color = color;
        }
    }

    /// What a new space is called until the user names it: the first of
    /// "Space 2", "Space 3" and so on that no space is called yet.
    pub fn name_for_new_space(&self) -> String {
        (self.spaces.len() + 1..)
            .map(|number| format!("Space {number}"))
            .find(|name| self.spaces.iter().all(|space| space.name != *name))
            .expect("the names are endless")
    }

    /// The icon a new space is given until the user chooses one: the first
    /// that no space has yet, or the first of all when every one is taken.
    pub fn icon_for_new_space(&self) -> SpaceIcon {
        SpaceIcon::ALL
            .into_iter()
            .find(|icon| self.spaces.iter().all(|space| space.icon != *icon))
            .unwrap_or_default()
    }

    /// Deletes a space, and closes its tabs: each can be reopened as any
    /// closed tab, in the space shown. When it was the space shown, the one
    /// that takes its place is shown, or the one before it when it was
    /// last. The last space is not deleted: `false`, as for a space that is
    /// not there.
    pub fn delete_space(&mut self, id: SpaceId) -> bool {
        let Some(at) = self.space_index(id) else {
            return false;
        };
        if self.spaces.len() == 1 {
            return false;
        }
        let space = self.spaces.remove(at);
        let gone: Vec<TabId> = space.tabs.iter().map(|tab| tab.id).collect();
        self.peeks
            .retain(|peek| !gone.contains(&peek.over) && !gone.contains(&peek.tab.id));
        for (position, tab) in space.tabs.into_iter().enumerate() {
            let at = Closing {
                position,
                place: None,
                split: None,
            };
            self.keep_closed(tab, at, id, &space.name);
        }
        if self.shown == id {
            let next = self.spaces[at.min(self.spaces.len() - 1)].id;
            self.show_space(next);
        }
        true
    }

    /// Moves a tab to another space, after the tabs of its kind there. It
    /// keeps its page, its peek, and whether it is pinned. When it was the
    /// active tab of the space it leaves, another takes its place as it
    /// would if it were closed. In a space that has no active tab, it is the
    /// active one. The space shown stays the one shown. A tab of a split
    /// leaves it: the split ends.
    pub fn move_to_space(&mut self, id: TabId, to: SpaceId) {
        let (Some((from, position)), Some(to)) = (self.locate(id), self.space_index(to)) else {
            return;
        };
        if from == to {
            return;
        }
        self.leave_split(id);
        let mut tab = self.spaces[from].tabs.remove(position);
        // What opened it is in the space it left.
        tab.opener = None;
        self.tidy_outlines(from);
        self.find_successor(from, id, position);
        let space = &mut self.spaces[to];
        let place = if tab.is_pinned() {
            space.pinned_count()
        } else {
            space.tabs.len()
        };
        space.tabs.insert(place, tab);
        self.tidy_outlines(to);
        let space = &mut self.spaces[to];
        if space.active.is_none() {
            if space.id == self.shown {
                self.activate(id);
            } else {
                space.active = Some(id);
            }
        }
    }

    fn space_mut(&mut self, id: SpaceId) -> Option<&mut Space> {
        self.spaces.iter_mut().find(|space| space.id == id)
    }

    fn space_index(&self, id: SpaceId) -> Option<usize> {
        self.spaces.iter().position(|space| space.id == id)
    }

    /// The place of the space shown among the spaces.
    fn shown_index(&self) -> usize {
        self.space_index(self.shown).unwrap_or(0)
    }
}

/// The sites in `typed`, as spaces claim them, each once and in their
/// order; and what was typed that names no site.
fn sites_claimed<'a>(typed: impl IntoIterator<Item = &'a str>) -> (Vec<String>, Vec<String>) {
    let mut sites: Vec<String> = Vec::new();
    let mut unread = Vec::new();
    for typed in typed {
        match space::claimed_site(typed) {
            Some(site) if !sites.contains(&site) => sites.push(site),
            Some(_) => {}
            None => unread.push(typed.trim().to_string()),
        }
    }
    (sites, unread)
}

/// What the spaces of a session keep apart: where what sites store is kept,
/// and the sites each claims.
///
/// A separate space keeps what sites store for its tabs apart from the
/// profile's and from every other space's: signed in there, the user is
/// not elsewhere. A space claims sites: an address of one of them that the
/// browser is given by another program, or that the user types in a new
/// tab, opens in that space. Of the spaces that claim it, the one that
/// names it most closely has it (`mail.example.org` over `example.org`),
/// and the first of them when they name it alike. A private session has
/// neither.
impl Session {
    /// Makes a space separate, keeping what sites store for its tabs in
    /// `storage`, or has it share the profile's again with `None`. The
    /// pages of its tabs are made again where they now keep it: see
    /// [`crate::pages::plan`]. Tells where it kept them before, which no
    /// space uses any more, for it to be deleted. A private session has no
    /// space to make separate.
    pub fn set_storage(&mut self, id: SpaceId, storage: Option<StorageId>) -> Option<StorageId> {
        if self.private {
            return None;
        }
        // Each space keeps its own: one already used is not given again.
        let used = storage.is_some()
            && self
                .spaces
                .iter()
                .any(|space| space.id != id && space.storage == storage);
        if used {
            return None;
        }
        let space = self.space_mut(id)?;
        if space.storage == storage {
            return None;
        }
        std::mem::replace(&mut space.storage, storage)
    }

    /// Has a space claim the sites in `typed`, as the user typed them, in
    /// place of those it claimed. A site that another space claimed is
    /// this one's alone from now on. Tells what was typed that names no
    /// site, and is left out.
    pub fn claim_sites<'a>(
        &mut self,
        id: SpaceId,
        typed: impl IntoIterator<Item = &'a str>,
    ) -> Vec<String> {
        if self.private || self.space(id).is_none() {
            return Vec::new();
        }
        let (sites, unread) = sites_claimed(typed);
        for space in self.spaces.iter_mut().filter(|space| space.id != id) {
            space.claimed.retain(|site| !sites.contains(site));
        }
        if let Some(space) = self.space_mut(id) {
            space.claimed = sites;
        }
        unread
    }

    /// Has a space claim the site of `url`, after those it claims already,
    /// and alone: another space that claimed it no longer does. `false`
    /// when the address has no site to claim.
    pub fn claim_site_of(&mut self, id: SpaceId, url: &str) -> bool {
        let Some(site) = space::site_to_claim(url) else {
            return false;
        };
        if self.private || self.space(id).is_none() {
            return false;
        }
        for space in &mut self.spaces {
            if space.id == id {
                if !space.claimed.contains(&site) {
                    space.claimed.push(site.clone());
                }
            } else {
                space.claimed.retain(|claimed| *claimed != site);
            }
        }
        true
    }

    /// Has a space no longer claim the site of `url`.
    pub fn release_site_of(&mut self, id: SpaceId, url: &str) {
        let Some(site) = space::site_to_claim(url) else {
            return;
        };
        if let Some(space) = self.space_mut(id) {
            space.claimed.retain(|claimed| *claimed != site);
        }
    }

    /// The space that claims the site of `url`, if one does.
    pub fn claimant(&self, url: &str) -> Option<SpaceId> {
        if self.private {
            return None;
        }
        let host = space::site_to_claim(url)?;
        let mut best: Option<(usize, SpaceId)> = None;
        for space in &self.spaces {
            let closest = space
                .claimed
                .iter()
                .filter_map(|site| space::closeness(site, &host))
                .max();
            // The first space wins over those after it that name the site
            // as closely.
            if let Some(closeness) = closest
                && best.is_none_or(|(best, _)| closeness > best)
            {
                best = Some((closeness, space.id));
            }
        }
        best.map(|(_, id)| id)
    }

    /// Opens a tab on `url`, which the browser was given from outside, as
    /// a link another program opened: in the space that claims its site,
    /// or else in the space shown. It is the active tab, and its space the
    /// one shown.
    pub fn open_claimed(&mut self, url: impl Into<String>) -> TabId {
        let url = url.into();
        let Some(at) = self
            .claimant(&url)
            .and_then(|space| self.space_index(space))
        else {
            return self.open(url, Placement::End, true);
        };
        let end = self.spaces[at].tabs.len();
        let id = self.insert(at, end, url, None, true);
        self.activate(id);
        id
    }

    /// The user typed `url` to go to in the tab `id`. A tab on the new tab
    /// page, that has been nowhere yet, goes first to the space that claims
    /// the site of `url`, as a new tab opened there would, and that space is
    /// shown. Tells the space it went to; `None` when it stays where it is:
    /// no other space claims the site, the tab is private, pinned, in a
    /// split or has been somewhere.
    pub fn send_to_claimant(&mut self, id: TabId, url: &str) -> Option<SpaceId> {
        let tab = self.tab(id)?;
        let fresh = tab.built_in() == Some(BuiltIn::NewTab)
            && !tab.private
            && !tab.is_pinned()
            && !tab.is_favorite()
            && !tab.can_go_back;
        if !fresh || self.split_of(id).is_some() || self.peeked_from(id).is_some() {
            return None;
        }
        let to = self.claimant(url)?;
        if self.space_of(id) == Some(to) {
            return None;
        }
        self.move_to_space(id, to);
        self.activate(id);
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn urls(session: &Session) -> Vec<&str> {
        session.tabs().iter().map(Tab::url).collect()
    }

    fn active_url(session: &Session) -> Option<&str> {
        session.active().map(Tab::url)
    }

    fn session_of(urls: &[&str]) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let ids = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        (session, ids)
    }

    #[test]
    fn tabs_picked_together_gather_where_the_one_let_go_is_in_their_order() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e", "f"]);
        // `b`, `d` and `f` picked, `d` let go after `e`.
        session.move_to(tabs[3], 4);
        assert_eq!(urls(&session), ["a", "b", "c", "e", "d", "f"]);
        session.gather(tabs[3], &[tabs[1], tabs[3], tabs[5]]);
        assert_eq!(urls(&session), ["a", "c", "e", "b", "d", "f"]);
        // The active tab stays the active one.
        assert_eq!(active_url(&session), Some("f"));
    }

    #[test]
    fn tabs_gathered_by_a_pinned_one_are_pinned_and_by_another_unpinned() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        session.pin(tabs[0]);
        session.pin(tabs[1]);
        // Pinned `a` with `c` and `d`: they are pinned after it.
        session.gather(tabs[0], &[tabs[0], tabs[2], tabs[3]]);
        assert_eq!(urls(&session), ["a", "c", "d", "b"]);
        assert_eq!(
            session.tabs().iter().filter(|tab| tab.is_pinned()).count(),
            4
        );
        // `b`, unpinned, takes `a` along: unpinned before it.
        session.unpin(tabs[1]);
        session.gather(tabs[1], &[tabs[0], tabs[1]]);
        assert_eq!(urls(&session), ["c", "d", "a", "b"]);
        assert!(!session.tab(tabs[0]).expect("a tab").is_pinned());
    }

    #[test]
    fn tabs_gathered_by_a_pinned_one_go_into_its_folder() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        for tab in &tabs[..3] {
            session.pin(*tab);
        }
        let folder = session
            .fold_together(tabs[1], tabs[0])
            .expect("two pinned tabs make a folder");
        session.gather(tabs[1], &[tabs[1], tabs[3], tabs[2]]);
        assert_eq!(
            session.pinned_rows(),
            [
                OutlineRow::Folder {
                    folder: session.folder(folder).expect("the folder").clone(),
                    depth: 0,
                    tabs: 4,
                },
                // The carried tab first, the others it took after it, and
                // the tab it was let go onto last.
                OutlineRow::Tab {
                    id: tabs[1],
                    depth: 1
                },
                OutlineRow::Tab {
                    id: tabs[3],
                    depth: 1
                },
                OutlineRow::Tab {
                    id: tabs[2],
                    depth: 1
                },
                OutlineRow::Tab {
                    id: tabs[0],
                    depth: 1
                },
            ]
        );
    }

    #[test]
    fn a_private_tab_is_not_gathered_among_pinned_ones_and_a_split_comes_whole() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d"]);
        let private = session.open_private("p", Placement::End, false);
        session.pin(tabs[0]);
        session.gather(tabs[0], &[tabs[0], private]);
        assert_eq!(urls(&session), ["a", "b", "c", "d", "p"]);
        // `c` and `d` split: `d` picked brings `c` along.
        session.split(tabs[2], tabs[3]);
        session.gather(tabs[1], &[tabs[3], tabs[1]]);
        assert_eq!(urls(&session), ["a", "c", "d", "b", "p"]);
    }

    /// A saved session of one space, which holds `tabs`.
    fn saved_session(tabs: Vec<TabSnapshot>, active: Option<usize>) -> SessionSnapshot {
        SessionSnapshot {
            spaces: vec![SpaceSnapshot::first(tabs, active)],
            shown: 0,
            favorites: Vec::new(),
            window: None,
            ..Default::default()
        }
    }

    #[test]
    fn where_the_window_was_is_saved_with_the_session_and_read_back() {
        let mut snapshot = saved_session(vec![saved("https://kept.example", false)], Some(0));
        snapshot.window = Some(WindowPlacement {
            display: Some("display".into()),
            x: 10.,
            y: 20.,
            width: 1000.,
            height: 700.,
            maximized: true,
        });
        let file = serde_json::to_string(&snapshot).expect("written");
        let read: SessionSnapshot = serde_json::from_str(&file).expect("read back");
        assert_eq!(read, snapshot);
        // A session saved before has none, and the session itself keeps none.
        let read: SessionSnapshot =
            serde_json::from_str(r#"{ "spaces": [], "shown": 0 }"#).expect("read");
        assert_eq!(read.window, None);
        assert_eq!(Session::restore(snapshot).snapshot().window, None);
    }

    #[test]
    fn sessions_that_draw_from_one_source_never_name_two_tabs_alike() {
        let ids = TabIds::new();
        let snapshot = saved_session(vec![saved("https://kept.example", false)], Some(0));
        let mut first = Session::restore_from(snapshot, ids.clone());
        let mut second = Session::drawing_from(ids.clone());
        let mut named: Vec<TabId> = first.tabs().iter().map(Tab::id).collect();
        named.push(first.open("https://a.example", Placement::End, true));
        named.push(second.open("https://b.example", Placement::End, true));
        named.extend(second.peek(named[2], "https://peek.example"));
        named.push(first.open("https://c.example", Placement::End, true));
        // A session that comes after the others still draws from the same
        // source: one restored again, as a window that opens again.
        let mut third = Session::restore_pinned_from(SessionSnapshot::default(), ids);
        named.push(third.open("https://d.example", Placement::End, true));
        let mut unique = named.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), named.len(), "{named:?}");
        assert_eq!(named.len(), 6);
    }

    #[test]
    fn a_private_session_keeps_nothing_of_any_tab() {
        let mut session = Session::private(TabIds::new());
        assert!(session.is_private());
        let first = session.open("https://a.example", Placement::End, true);
        let opened = session.open("https://b.example", Placement::OpenedBy(first), false);
        let duplicate = session.open("https://a.example", Placement::OpenedBy(first), true);
        let peek = session
            .peek(first, "https://peek.example")
            .expect("a peek over a tab with a page");
        session.keep(peek);
        let private_of = |id| session.tab(id).is_some_and(Tab::is_private);
        for tab in [first, opened, duplicate, peek] {
            assert!(private_of(tab), "{tab:?}");
        }
        // Nothing is saved, and nothing is pinned.
        session.pin(first);
        assert!(!session.tab(first).is_some_and(Tab::is_pinned));
        assert_eq!(session.snapshot(), SessionSnapshot::default());
        // Nor is a tab closed there brought back.
        session.close(first);
        assert!(!session.can_reopen());
        assert_eq!(session.reopen_closed(), None);
        // A session that is not private keeps its tabs as ever.
        assert!(!Session::new().is_private());
    }

    #[test]
    fn a_session_alone_names_its_tabs_from_its_own_source() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        session.close(ids[0]);
        let reopened = session.reopen_closed().expect("a tab to reopen");
        // An id is not given again, also for the tab of a closed one.
        assert!(!ids.contains(&reopened));
        // A copy of the session goes on from the same source.
        let mut copy = session.clone();
        let from_copy = copy.open("https://c.example", Placement::End, true);
        let from_session = session.open("https://d.example", Placement::End, true);
        assert_ne!(from_copy, from_session);
    }

    #[test]
    fn a_private_tab_is_not_saved_with_the_session() {
        let (mut session, _) = session_of(&["https://a.example", "https://b.example"]);
        session.open_private("https://secret.example", Placement::End, false);
        session.open("https://c.example", Placement::End, true);
        let saved = session.snapshot();
        let saved_urls: Vec<&str> = saved.spaces[0]
            .tabs
            .iter()
            .map(|tab| tab.url.as_str())
            .collect();
        assert_eq!(
            saved_urls,
            [
                "https://a.example",
                "https://b.example",
                "https://c.example"
            ]
        );
        // The active tab is told by its place among the tabs that are saved.
        assert_eq!(saved.spaces[0].active, Some(2));
    }

    #[test]
    fn a_session_saved_on_a_private_tab_comes_back_on_its_last_tab() {
        let (mut session, _) = session_of(&["https://a.example", "https://b.example"]);
        session.open_private("https://secret.example", Placement::End, true);
        let saved = session.snapshot();
        assert_eq!(saved.spaces[0].active, None);
        let restored = Session::restore(saved);
        assert_eq!(urls(&restored), ["https://a.example", "https://b.example"]);
        assert_eq!(active_url(&restored), Some("https://b.example"));
    }

    #[test]
    fn a_tab_put_to_sleep_keeps_its_place_and_wakes_when_gone_to() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        session.put_to_sleep(ids[1]);
        let tab = session.tab(ids[1]).expect("the tab is kept");
        assert!(!tab.is_awake() && !tab.has_page() && !tab.is_loading());
        assert_eq!(urls(&session), ["https://a.example", "https://b.example"]);
        // The active tab stays the active one, asleep, and wakes when it is
        // gone to again.
        assert_eq!(session.active_id(), Some(ids[1]));
        session.activate(ids[1]);
        let tab = session.tab(ids[1]).expect("the tab is kept");
        assert!(tab.is_awake() && tab.is_loading());
    }

    #[test]
    fn a_closed_private_tab_is_not_brought_back() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        let private = session.open_private("https://secret.example", Placement::End, true);
        session.close(ids[1]);
        session.close(private);
        assert_eq!(active_url(&session), Some("https://a.example"));
        // What comes back is the tab closed before it.
        session.reopen_closed();
        assert_eq!(urls(&session), ["https://a.example", "https://b.example"]);
        assert!(!session.can_reopen());
    }

    #[test]
    fn what_a_private_tab_opens_is_private() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        let private = session.open_private("https://secret.example", Placement::End, true);
        let opened = session.open("https://more.example", Placement::OpenedBy(private), false);
        let beside = session.open("https://plain.example", Placement::OpenedBy(ids[0]), false);
        let alone = session.open("https://other.example", Placement::End, false);
        let private_of = |id| session.tab(id).is_some_and(Tab::is_private);
        assert!(private_of(private));
        assert!(private_of(opened));
        assert!(!private_of(beside));
        assert!(!private_of(alone));
        assert!(!private_of(ids[0]));
    }

    #[test]
    fn a_private_tab_is_not_pinned() {
        let (mut session, _) = session_of(&["https://a.example"]);
        let private = session.open_private("https://secret.example", Placement::End, true);
        session.pin(private);
        assert!(!session.tab(private).is_some_and(Tab::is_pinned));
        assert_eq!(
            urls(&session),
            ["https://a.example", "https://secret.example"]
        );
    }

    #[test]
    fn a_new_session_has_no_tabs() {
        let session = Session::new();
        assert!(session.tabs().is_empty());
        assert_eq!(session.active(), None);
    }

    #[test]
    fn a_tab_the_user_opens_goes_last_and_becomes_active() {
        let (session, _) = session_of(&["a", "b", "c"]);
        assert_eq!(urls(&session), ["a", "b", "c"]);
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn a_background_tab_loads_without_becoming_active() {
        let (mut session, ids) = session_of(&["a"]);
        let background = session.open("b", Placement::OpenedBy(ids[0]), false);
        assert_eq!(active_url(&session), Some("a"));
        let tab = session.tab(background).expect("the tab was opened");
        assert!(tab.is_awake() && tab.is_loading());
    }

    #[test]
    fn tabs_a_page_opens_follow_it_in_the_order_they_were_opened() {
        let (mut session, ids) = session_of(&["a", "b"]);
        session.open("a1", Placement::OpenedBy(ids[0]), false);
        session.open("a2", Placement::OpenedBy(ids[0]), false);
        assert_eq!(urls(&session), ["a", "a1", "a2", "b"]);
    }

    #[test]
    fn a_tab_opened_by_a_closed_tab_goes_last() {
        let (mut session, ids) = session_of(&["a", "b"]);
        session.close(ids[0]);
        session.open("c", Placement::OpenedBy(ids[0]), true);
        assert_eq!(urls(&session), ["b", "c"]);
    }

    #[test]
    fn closing_the_active_tab_activates_the_one_that_takes_its_place() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.activate(ids[1]);
        session.close(ids[1]);
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn closing_the_last_tab_in_the_list_activates_the_one_before() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.close(ids[2]);
        assert_eq!(active_url(&session), Some("b"));
    }

    #[test]
    fn closing_another_tab_keeps_the_active_one() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.close(ids[0]);
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn closing_the_only_tab_leaves_none() {
        let (mut session, ids) = session_of(&["a"]);
        session.close(ids[0]);
        assert!(session.tabs().is_empty());
        assert_eq!(session.active(), None);
    }

    #[test]
    fn a_closed_tab_comes_back_where_it_was() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.update(ids[1], PageUpdate::Title("Bee".into()));
        session.close(ids[1]);
        assert!(session.can_reopen());
        session.reopen_closed();
        assert_eq!(urls(&session), ["a", "b", "c"]);
        assert_eq!(session.active().map(Tab::title), Some("Bee"));
        assert!(!session.can_reopen());
    }

    #[test]
    fn closed_tabs_come_back_most_recent_first() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.close(ids[0]);
        session.close(ids[1]);
        session.reopen_closed();
        assert_eq!(active_url(&session), Some("b"));
        session.reopen_closed();
        assert_eq!(active_url(&session), Some("a"));
        assert_eq!(session.reopen_closed(), None);
    }

    #[test]
    fn going_to_the_next_tab_goes_around() {
        let (mut session, _) = session_of(&["a", "b", "c"]);
        session.activate_next();
        assert_eq!(active_url(&session), Some("a"));
        session.activate_previous();
        assert_eq!(active_url(&session), Some("c"));
        session.activate_previous();
        assert_eq!(active_url(&session), Some("b"));
    }

    #[test]
    fn tabs_are_reached_by_position() {
        let (mut session, _) = session_of(&["a", "b", "c"]);
        session.activate_position(1);
        assert_eq!(active_url(&session), Some("a"));
        session.activate_position(7);
        assert_eq!(active_url(&session), Some("a"));
        session.activate_position(0);
        assert_eq!(active_url(&session), Some("a"));
        session.activate_last();
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn a_tab_moves_to_another_place_among_the_others() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        // Later in the list: the tabs it passes each come one place earlier.
        session.move_to(ids[0], 2);
        assert_eq!(urls(&session), ["b", "c", "a", "d"]);
        assert_eq!(session.position(ids[0]), Some(2));
        // And earlier.
        session.move_to(ids[3], 0);
        assert_eq!(urls(&session), ["d", "b", "c", "a"]);
        // To where it already is, nothing changes.
        session.move_to(ids[1], 1);
        assert_eq!(urls(&session), ["d", "b", "c", "a"]);
    }

    #[test]
    fn a_tab_moved_past_the_last_place_goes_last() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.move_to(ids[0], 9);
        assert_eq!(urls(&session), ["b", "c", "a"]);
        session.move_to(ids[0], 3);
        assert_eq!(urls(&session), ["b", "c", "a"]);
    }

    #[test]
    fn moving_a_tab_keeps_the_active_one() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        // The active tab is moved: it is still the one shown.
        session.move_to(ids[2], 0);
        assert_eq!(urls(&session), ["c", "a", "b"]);
        assert_eq!(active_url(&session), Some("c"));
        // Another tab is moved across it.
        session.move_to(ids[1], 0);
        assert_eq!(urls(&session), ["b", "c", "a"]);
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn moving_a_tab_that_is_not_there_changes_nothing() {
        let (mut session, ids) = session_of(&["a", "b"]);
        session.close(ids[0]);
        session.move_to(ids[0], 1);
        assert_eq!(urls(&session), ["b"]);
        assert_eq!(active_url(&session), Some("b"));
    }

    #[test]
    fn a_session_is_saved_in_the_order_its_tabs_were_moved_to() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.activate(ids[1]);
        session.move_to(ids[1], 2);
        session.move_to(ids[2], 0);

        let restored = Session::restore(session.snapshot());
        assert_eq!(urls(&restored), ["c", "a", "b"]);
        assert_eq!(active_url(&restored), Some("b"));
    }

    #[test]
    fn a_tab_is_called_by_its_address_until_its_page_has_a_title() {
        let (mut session, ids) = session_of(&["https://www.example.com/"]);
        assert_eq!(session.active().map(Tab::title), Some("example.com"));
        session.update(ids[0], PageUpdate::Title("Example Domain".into()));
        assert_eq!(session.active().map(Tab::title), Some("Example Domain"));
    }

    #[test]
    fn a_tab_on_a_built_in_page_has_its_name_and_no_page_to_load() {
        let (mut session, ids) = session_of(&["about:settings"]);
        let tab = session.active().expect("an active tab");
        assert_eq!(tab.built_in(), Some(BuiltIn::Settings));
        assert_eq!(tab.title(), "Settings");
        assert!(!tab.is_loading());
        assert!(!tab.has_page());

        // Sent to a site, it is a tab like any other.
        session.navigate(ids[0], "https://a.example");
        let tab = session.active().expect("an active tab");
        assert_eq!(tab.built_in(), None);
        assert!(tab.is_loading());
        assert!(tab.has_page());
    }

    #[test]
    fn a_tab_sent_to_a_built_in_page_starts_over() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(
            ids[0],
            PageUpdate::Load {
                loading: false,
                can_go_back: true,
                can_go_forward: true,
            },
        );
        session.navigate(ids[0], "about:newtab");
        let tab = session.active().expect("an active tab");
        assert_eq!(tab.title(), "New tab");
        assert!(!tab.is_loading());
        assert!(!tab.can_go_back() && !tab.can_go_forward());
    }

    #[test]
    fn navigating_shows_the_new_address_at_once() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], PageUpdate::Title("A".into()));
        session.update(
            ids[0],
            PageUpdate::Load {
                loading: false,
                can_go_back: false,
                can_go_forward: false,
            },
        );
        session.navigate(ids[0], "https://b.example");
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.title(), "b.example");
        assert_eq!(tab.progress(), 0.);
    }

    #[test]
    fn a_tab_sent_elsewhere_loads_when_its_page_says_so() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], loads(false));
        let is_loading = |session: &Session| session.active().is_some_and(Tab::is_loading);

        // The engine may make nothing of the address: nothing loads then.
        session.navigate(ids[0], "https://b.example");
        assert!(!is_loading(&session));
        session.update(ids[0], loads(true));
        assert!(is_loading(&session));

        // Sent on while it loads, the page goes on loading.
        session.navigate(ids[0], "https://c.example");
        assert!(is_loading(&session));
    }

    #[test]
    fn a_page_that_finished_loading_is_fully_loaded() {
        let (mut session, ids) = session_of(&["a"]);
        session.update(ids[0], PageUpdate::Progress(0.4));
        session.update(
            ids[0],
            PageUpdate::Load {
                loading: false,
                can_go_back: true,
                can_go_forward: false,
            },
        );
        let tab = session.active().expect("a tab is active");
        assert!(!tab.is_loading() && tab.can_go_back() && !tab.can_go_forward());
        assert_eq!(tab.progress(), 1.);
    }

    fn loads(loading: bool) -> PageUpdate {
        PageUpdate::Load {
            loading,
            can_go_back: false,
            can_go_forward: false,
        }
    }

    #[test]
    fn a_page_that_stopped_working_says_how_and_is_not_loading() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], PageUpdate::Title("A".into()));
        session.update(ids[0], PageUpdate::Progress(0.4));
        session.update(ids[0], PageUpdate::StoppedWorking(Stoppage::OutOfMemory));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.stopped_working(), Some(Stoppage::OutOfMemory));
        assert!(!tab.is_loading());
        assert_eq!(tab.progress(), 0.);
        // The tab is still on its page, which the engine still holds.
        assert!(tab.has_page() && !tab.has_working_page());
        assert_eq!((tab.url(), tab.title()), ("https://a.example", "A"));

        // That it was loading may be taken back after it stopped.
        session.update(ids[0], loads(false));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.stopped_working(), Some(Stoppage::OutOfMemory));
    }

    #[test]
    fn a_page_that_stopped_working_works_again_when_it_loads() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], loads(false));
        session.update(ids[0], PageUpdate::StoppedWorking(Stoppage::Failed));
        session.update(ids[0], loads(true));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.stopped_working(), None);
        assert!(tab.is_loading() && tab.has_working_page());
    }

    #[test]
    fn a_page_that_stopped_working_does_not_load_before_it_says_so() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], PageUpdate::StoppedWorking(Stoppage::Failed));
        // It may make nothing of the address.
        session.navigate(ids[0], "https://b.example");
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.url(), "https://b.example");
        assert_eq!(tab.stopped_working(), Some(Stoppage::Failed));
        assert!(!tab.is_loading());
    }

    #[test]
    fn a_tab_sent_to_a_built_in_page_leaves_the_page_that_stopped_working() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(
            ids[0],
            PageUpdate::StoppedWorking(Stoppage::ClosedFromOutside),
        );
        session.navigate(ids[0], "about:settings");
        assert_eq!(session.active().and_then(Tab::stopped_working), None);

        // A built-in page is no page of the engine's: it cannot stop.
        session.update(ids[0], PageUpdate::StoppedWorking(Stoppage::Failed));
        assert_eq!(session.active().and_then(Tab::stopped_working), None);

        // The page the tab gets when it goes to a site again is another.
        session.navigate(ids[0], "https://a.example");
        let tab = session.active().expect("a tab is active");
        assert!(tab.is_loading() && tab.has_working_page());
    }

    fn fails(url: &str, failure: LoadFailure) -> PageUpdate {
        PageUpdate::LoadFailed {
            url: url.into(),
            failure,
        }
    }

    #[test]
    fn a_page_that_could_not_be_loaded_says_why_and_is_not_loading() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], PageUpdate::Progress(0.4));
        session.update(ids[0], fails("https://a.example", LoadFailure::TimedOut));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), Some(LoadFailure::TimedOut));
        assert!(!tab.is_loading());
        assert_eq!(tab.progress(), 0.);
        // The engine still holds its page, which has nothing to show.
        assert!(tab.has_page() && !tab.has_working_page());
        assert_eq!(tab.url(), "https://a.example");

        // That it was loading is taken back after it failed.
        session.update(ids[0], loads(false));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), Some(LoadFailure::TimedOut));
        assert!(!tab.is_loading());
    }

    #[test]
    fn a_tab_stays_on_the_address_that_could_not_be_loaded() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], PageUpdate::Title("A".into()));
        session.update(ids[0], loads(false));

        // Loaded again, the page it had does not come: the tab is still
        // called what that page called it.
        session.update(ids[0], loads(true));
        session.update(
            ids[0],
            fails("https://a.example", LoadFailure::NoConnection),
        );
        let tab = session.active().expect("a tab is active");
        assert_eq!((tab.url(), tab.title()), ("https://a.example", "A"));

        // A link in the page led somewhere that did not answer: the tab is
        // there, and no page came to say what it is called.
        session.update(ids[0], loads(true));
        session.update(ids[0], fails("https://b.example/x", LoadFailure::Refused));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), Some(LoadFailure::Refused));
        assert_eq!(
            (tab.url(), tab.title()),
            ("https://b.example/x", "b.example/x")
        );
    }

    #[test]
    fn a_page_that_could_not_be_loaded_is_tried_again_when_it_loads() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], fails("https://a.example", LoadFailure::UnknownName));
        session.update(ids[0], loads(true));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), None);
        assert!(tab.is_loading() && tab.has_working_page());

        // It may fail again, for another reason.
        session.update(ids[0], fails("https://a.example", LoadFailure::TimedOut));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), Some(LoadFailure::TimedOut));
    }

    #[test]
    fn a_tab_sent_elsewhere_leaves_what_could_not_be_loaded() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], fails("https://a.example", LoadFailure::Untrusted));
        session.navigate(ids[0], "https://b.example");
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), None);
        assert_eq!(tab.url(), "https://b.example");
        assert!(tab.has_working_page());

        session.update(ids[0], fails("https://b.example", LoadFailure::Other));
        session.navigate(ids[0], "about:settings");
        assert_eq!(session.active().and_then(Tab::load_failed), None);

        // A built-in page is no page of the engine's: it cannot fail.
        session.update(ids[0], fails("https://b.example", LoadFailure::Other));
        let tab = session.active().expect("a tab is active");
        assert_eq!(tab.load_failed(), None);
        assert_eq!(tab.url(), "about:settings");
    }

    #[test]
    fn a_restored_session_wakes_only_its_active_tab() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.update(ids[0], PageUpdate::Title("Ay".into()));
        session.activate(ids[1]);

        let restored = Session::restore(session.snapshot());
        assert_eq!(urls(&restored), ["a", "b", "c"]);
        assert_eq!(active_url(&restored), Some("b"));
        assert_eq!(restored.tabs()[0].title(), "Ay");
        let awake: Vec<bool> = restored.tabs().iter().map(Tab::is_awake).collect();
        assert_eq!(awake, [false, true, false]);
    }

    #[test]
    fn an_asleep_tab_wakes_when_activated() {
        let (session, _) = session_of(&["a", "b"]);
        let mut restored = Session::restore(session.snapshot());
        restored.activate_position(1);
        assert!(restored.tabs()[0].is_awake());
    }

    fn saved(url: &str, pinned: bool) -> TabSnapshot {
        TabSnapshot {
            url: url.into(),
            title: String::new(),
            name: None,
            tidied: false,
            pinned,
            pinned_at: None,
            seen_at: None,
        }
    }

    #[test]
    fn a_snapshot_with_a_wrong_active_position_still_restores() {
        let snapshot = saved_session(vec![saved("a", false)], Some(9));
        assert_eq!(active_url(&Session::restore(snapshot)), Some("a"));
        assert_eq!(Session::restore(SessionSnapshot::default()).active(), None);
    }

    #[test]
    fn with_no_tab_active_the_next_tab_is_the_first_and_the_previous_the_last() {
        let snapshot = saved_session(
            vec![saved("a", true), saved("b", true), saved("c", true)],
            None,
        );
        let mut session = Session::restore_pinned(snapshot.clone());
        session.activate_next();
        assert_eq!(active_url(&session), Some("a"));

        let mut session = Session::restore_pinned(snapshot);
        session.activate_previous();
        assert_eq!(active_url(&session), Some("c"));

        // With no tab at all there is none to go to.
        let mut empty = Session::new();
        empty.activate_next();
        empty.activate_previous();
        assert_eq!(empty.active(), None);
    }

    fn pinned_urls(session: &Session) -> Vec<&str> {
        let pinned = session.tabs().iter().filter(|tab| tab.is_pinned());
        pinned.map(Tab::url).collect()
    }

    #[test]
    fn a_pinned_tab_goes_after_the_tabs_already_pinned() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.pin(ids[2]);
        assert_eq!(urls(&session), ["c", "a", "b", "d"]);
        session.pin(ids[3]);
        assert_eq!(urls(&session), ["c", "d", "a", "b"]);
        assert_eq!(pinned_urls(&session), ["c", "d"]);
        // The first of the others is pinned where it stands.
        session.pin(ids[0]);
        assert_eq!(urls(&session), ["c", "d", "a", "b"]);
        assert_eq!(pinned_urls(&session), ["c", "d", "a"]);
    }

    #[test]
    fn an_unpinned_tab_goes_before_the_others() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        for tab in &ids[..3] {
            session.pin(*tab);
        }
        session.unpin(ids[0]);
        assert_eq!(urls(&session), ["b", "c", "a", "d"]);
        assert_eq!(pinned_urls(&session), ["b", "c"]);
        // The last pinned one is unpinned where it stands.
        session.unpin(ids[2]);
        assert_eq!(urls(&session), ["b", "c", "a", "d"]);
        assert_eq!(pinned_urls(&session), ["b"]);
    }

    #[test]
    fn pinning_and_unpinning_keep_the_active_tab() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        // The active tab is pinned: it is still the one shown.
        session.pin(ids[2]);
        assert_eq!(active_url(&session), Some("c"));
        // Another tab is pinned, and unpinned, around it.
        session.pin(ids[1]);
        assert_eq!(active_url(&session), Some("c"));
        session.unpin(ids[1]);
        assert_eq!(active_url(&session), Some("c"));
        session.unpin(ids[2]);
        assert_eq!(urls(&session), ["c", "b", "a"]);
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn pinning_a_tab_twice_changes_nothing_more() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        // Pinned again, the first does not go after the second.
        session.pin(ids[0]);
        assert_eq!(urls(&session), ["a", "b", "c"]);
        // A tab that is not pinned is not put first by unpinning it.
        session.unpin(ids[2]);
        assert_eq!(urls(&session), ["a", "b", "c"]);
        // Nor is anything done about a tab that is closed.
        session.close(ids[2]);
        session.pin(ids[2]);
        assert_eq!(pinned_urls(&session), ["a", "b"]);
    }

    #[test]
    fn a_tab_is_moved_only_among_its_own_kind() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d", "e"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        // A pinned tab goes no further than the last pinned place.
        session.move_to(ids[0], 4);
        assert_eq!(urls(&session), ["b", "a", "c", "d", "e"]);
        session.move_to(ids[0], 0);
        assert_eq!(urls(&session), ["a", "b", "c", "d", "e"]);
        // A tab that is not pinned goes no earlier than the first place
        // after the pinned ones.
        session.move_to(ids[4], 0);
        assert_eq!(urls(&session), ["a", "b", "e", "c", "d"]);
        session.move_to(ids[4], 1);
        assert_eq!(urls(&session), ["a", "b", "e", "c", "d"]);
        session.move_to(ids[4], 9);
        assert_eq!(urls(&session), ["a", "b", "c", "d", "e"]);
        assert_eq!(pinned_urls(&session), ["a", "b"]);
    }

    #[test]
    fn the_only_tab_of_its_kind_stays_where_it_is() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.pin(ids[0]);
        session.move_to(ids[0], 2);
        assert_eq!(urls(&session), ["a", "b", "c"]);
        session.pin(ids[1]);
        session.move_to(ids[2], 0);
        assert_eq!(urls(&session), ["a", "b", "c"]);
    }

    #[test]
    fn a_new_tab_never_opens_among_the_pinned_ones() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        // What a pinned tab opens comes first among the others, in the
        // order it was opened.
        session.open("a1", Placement::OpenedBy(ids[0]), false);
        assert_eq!(urls(&session), ["a", "b", "a1", "c"]);
        session.open("a2", Placement::OpenedBy(ids[0]), false);
        assert_eq!(urls(&session), ["a", "b", "a1", "a2", "c"]);
        session.open("b1", Placement::OpenedBy(ids[1]), false);
        assert_eq!(urls(&session), ["a", "b", "b1", "a1", "a2", "c"]);
        // A tab the user opens goes last, as ever.
        session.open("d", Placement::End, true);
        assert_eq!(urls(&session), ["a", "b", "b1", "a1", "a2", "c", "d"]);
        assert_eq!(pinned_urls(&session), ["a", "b"]);
    }

    #[test]
    fn with_every_tab_pinned_a_new_one_opens_after_them() {
        let (mut session, ids) = session_of(&["a", "b"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        session.open("a1", Placement::OpenedBy(ids[0]), false);
        session.open("c", Placement::End, false);
        assert_eq!(urls(&session), ["a", "b", "a1", "c"]);
        assert_eq!(pinned_urls(&session), ["a", "b"]);
    }

    #[test]
    fn a_closed_pinned_tab_goes_back_to_its_pinned_address_asleep_where_it_is() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        for tab in &ids[..3] {
            session.pin(*tab);
        }
        session.activate(ids[1]);
        session.navigate(ids[1], "b/further");
        session.close(ids[1]);
        assert_eq!(urls(&session), ["a", "b", "c", "d"]);
        assert_eq!(pinned_urls(&session), ["a", "b", "c"]);
        let closed = session.tab(ids[1]).expect("a pinned tab stays");
        assert!(!closed.is_awake() && !closed.is_away_from_pin());
        // The nearest tab awake takes its place: the pinned ones after it
        // were all awake here, the first of them is.
        assert_eq!(active_url(&session), Some("c"));
        // Nothing was closed to reopen.
        assert!(!session.can_reopen());
    }

    #[test]
    fn a_pinned_tab_closed_for_good_goes_and_comes_back_pinned_where_it_was() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        for tab in &ids[..3] {
            session.pin(*tab);
        }
        session.close_pinned(ids[1]);
        assert_eq!(urls(&session), ["a", "c", "d"]);
        assert_eq!(pinned_urls(&session), ["a", "c"]);
        let back = session.reopen_closed().expect("it was closed");
        assert_eq!(urls(&session), ["a", "b", "c", "d"]);
        assert!(session.tab(back).is_some_and(Tab::is_pinned));
    }

    #[test]
    fn a_tab_is_named_from_its_title_without_what_is_unread() {
        let mut session = Session::new();
        let tab = session.open("https://chat.example/", Placement::End, false);
        session.update(tab, PageUpdate::Title("(3) Harbour chat".into()));
        assert_eq!(
            session.tab(tab).map(Tab::to_name).as_deref(),
            Some("Harbour chat")
        );
        // A name is the user's, whatever is in it.
        session.rename_tab(tab, "(3) boats");
        assert_eq!(
            session.tab(tab).map(Tab::to_name).as_deref(),
            Some("(3) boats")
        );
    }

    #[test]
    fn a_closed_pinned_tab_forgets_what_was_unread_when_it_was_pinned() {
        let (mut session, ids) = session_of(&["a"]);
        session.update(ids[0], PageUpdate::Title("(3) Inbox".into()));
        session.pin(ids[0]);
        session.update(ids[0], PageUpdate::Title("(5) Inbox".into()));
        // Asleep, it keeps the count its page last told.
        session.put_to_sleep(ids[0]);
        assert_eq!(session.tab(ids[0]).map(Tab::title), Some("(5) Inbox"));
        session.close(ids[0]);
        assert_eq!(session.tab(ids[0]).map(Tab::title), Some("Inbox"));
    }

    #[test]
    fn a_pinned_tab_closed_wakes_no_pinned_tab_asleep_for_its_place() {
        let snapshot = saved_session(
            vec![saved("a", true), saved("b", true), saved("c", true)],
            Some(0),
        );
        let mut session = Session::restore(snapshot);
        let first = session.tabs()[0].id();
        session.close(first);
        assert_eq!(session.active_id(), None);
        assert!(session.tabs().iter().all(|tab| !tab.is_awake()));
    }

    #[test]
    fn a_pinned_tab_goes_back_to_its_pinned_address_or_is_pinned_where_it_went() {
        let (mut session, ids) = session_of(&["a"]);
        session.pin(ids[0]);
        session.navigate(ids[0], "a/elsewhere");
        assert!(session.tab(ids[0]).is_some_and(Tab::is_away_from_pin));
        session.back_to_pin(ids[0]);
        assert_eq!(urls(&session), ["a"]);
        session.navigate(ids[0], "a/elsewhere");
        session.pin_here(ids[0]);
        let pin = session.tab(ids[0]).and_then(Tab::pinned_address);
        assert_eq!(pin.map(|pin| pin.url.as_str()), Some("a/elsewhere"));
    }

    #[test]
    fn a_closed_tab_comes_back_among_its_own_kind() {
        // A pinned tab whose place is now among the others comes back last
        // of the pinned ones.
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        for tab in &ids[..3] {
            session.pin(*tab);
        }
        // A pinned tab is closed for good with its folder.
        let folder = session.add_folder("Gone").expect("a folder");
        session.place_pinned(
            ids[2],
            OutlinePlace {
                folder: Some(folder),
                index: 0,
            },
        );
        session.delete_folder(folder);
        session.unpin(ids[1]);
        session.reopen_closed();
        assert_eq!(urls(&session), ["a", "c", "b", "d"]);
        assert_eq!(pinned_urls(&session), ["a", "c"]);

        // A tab that was not pinned and whose place is now a pinned one
        // comes back first of the others.
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.close(ids[0]);
        session.pin(ids[1]);
        session.pin(ids[2]);
        session.reopen_closed();
        assert_eq!(urls(&session), ["b", "c", "a"]);
        assert_eq!(pinned_urls(&session), ["b", "c"]);
    }

    #[test]
    fn closing_the_other_tabs_leaves_the_pinned_ones() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        let closed = |session: &Session, tab: TabId| -> Vec<String> {
            let others = session.others_to_close(tab);
            others.map(|tab| tab.url().to_string()).collect()
        };
        assert_eq!(closed(&session, ids[2]), ["d"]);
        // Asked of a pinned tab, every tab that is not pinned goes.
        assert_eq!(closed(&session, ids[0]), ["c", "d"]);
        // With only pinned tabs beside it, a tab has none to close.
        session.close(ids[3]);
        assert!(closed(&session, ids[2]).is_empty());
    }

    #[test]
    fn pinned_tabs_are_saved_with_the_session() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.pin(ids[2]);
        session.activate(ids[0]);

        let restored = Session::restore(session.snapshot());
        assert_eq!(urls(&restored), ["c", "a", "b"]);
        assert_eq!(pinned_urls(&restored), ["c"]);
        assert_eq!(active_url(&restored), Some("a"));
    }

    #[test]
    fn a_session_saved_before_tabs_could_be_pinned_still_loads() {
        let saved = r#"{ "tabs": [{ "url": "a", "title": "Ay" }, { "url": "b" }], "active": 1 }"#;
        let snapshot: SessionSnapshot =
            serde_json::from_str(saved).expect("the file of an older version");
        let restored = Session::restore(snapshot);
        assert_eq!(urls(&restored), ["a", "b"]);
        assert!(pinned_urls(&restored).is_empty());
        assert_eq!(active_url(&restored), Some("b"));
    }

    #[test]
    fn a_saved_session_comes_back_with_its_pinned_tabs_first() {
        // A file that has them in another order, as none is written here.
        let snapshot = saved_session(
            vec![
                saved("a", false),
                saved("b", true),
                saved("c", false),
                saved("d", true),
            ],
            Some(2),
        );
        let restored = Session::restore(snapshot);
        assert_eq!(urls(&restored), ["b", "d", "a", "c"]);
        assert_eq!(pinned_urls(&restored), ["b", "d"]);
        // The active tab is the one the file names, wherever it went.
        assert_eq!(active_url(&restored), Some("c"));
    }

    #[test]
    fn only_the_pinned_tabs_come_back_to_a_user_who_starts_without_their_tabs() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        session.update(ids[1], PageUpdate::Title("Bee".into()));
        session.pin(ids[1]);
        session.pin(ids[3]);
        session.activate(ids[3]);

        let restored = Session::restore_pinned(session.snapshot());
        assert_eq!(urls(&restored), ["b", "d"]);
        assert_eq!(pinned_urls(&restored), ["b", "d"]);
        assert_eq!(restored.tabs()[0].title(), "Bee");
        // None is in view, and none is loaded: the user starts afresh.
        assert_eq!(restored.active(), None);
        assert!(restored.tabs().iter().all(|tab| !tab.is_awake()));

        // With no tab pinned, nothing comes back.
        let (session, _) = session_of(&["a", "b"]);
        assert!(
            Session::restore_pinned(session.snapshot())
                .tabs()
                .is_empty()
        );
    }
    #[test]
    fn a_peek_is_over_its_tab_and_not_among_the_tabs() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        let peek = session
            .peek(ids[1], "https://c.example")
            .expect("a page can be peeked from");
        assert_eq!(urls(&session), ["https://a.example", "https://b.example"]);
        assert_eq!(session.position(peek), None);
        assert_eq!(session.peeked_from(peek), Some(ids[1]));
        assert_eq!(session.peeked_from(ids[1]), None);
        assert_eq!(session.peek_over(ids[1]).map(Tab::id), Some(peek));
        assert_eq!(session.peek_over(ids[0]), None);
        // It is held as a tab is: awake, loading, with a page to be made.
        let held = session.tab(peek).expect("the peek is held");
        assert_eq!(held.url(), "https://c.example");
        assert!(held.has_page() && held.is_loading() && !held.is_pinned());
        // The tab it is over stays the active one.
        assert_eq!(session.active_id(), Some(ids[1]));
    }

    #[test]
    fn the_peek_over_the_active_tab_is_what_is_in_view() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        assert_eq!(session.in_view_id(), Some(ids[1]));
        let peek = session.peek(ids[1], "https://c.example");
        assert!(peek.is_some());
        assert_eq!(session.in_view_id(), peek);
        // A peek stays with its tab: another tab is in view as it is, and
        // the peek is found again when its tab is gone back to.
        session.activate(ids[0]);
        assert_eq!(session.in_view_id(), Some(ids[0]));
        assert_eq!(session.peek_over(ids[1]).map(Tab::id), peek);
        session.activate(ids[1]);
        assert_eq!(session.in_view_id(), peek);
        // With no tab active, nothing is in view.
        assert_eq!(Session::new().in_view(), None);
    }

    #[test]
    fn a_tab_has_one_peek_at_a_time() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        let peek = session.peek(ids[0], "https://b.example");
        // Asked for again, from the tab or from the peek itself, the peek
        // that is there goes to the address.
        assert_eq!(session.peek(ids[0], "https://c.example"), peek);
        assert_eq!(session.in_view().map(Tab::url), Some("https://c.example"));
        let from_peek = peek.and_then(|peek| session.peek(peek, "https://d.example"));
        assert_eq!(from_peek, peek);
        assert_eq!(session.in_view().map(Tab::url), Some("https://d.example"));
        assert_eq!(session.peeks().count(), 1);
    }

    #[test]
    fn nothing_is_peeked_over_or_at_a_built_in_page() {
        let (mut session, ids) = session_of(&["about:settings", "https://a.example"]);
        assert_eq!(session.peek(ids[0], "https://b.example"), None);
        assert_eq!(session.peek(ids[1], "about:history"), None);
        // Nor over a tab that is gone, or one that is asleep.
        session.put_to_sleep(ids[1]);
        assert_eq!(session.peek(ids[1], "https://b.example"), None);
        session.close(ids[1]);
        assert_eq!(session.peek(ids[1], "https://b.example"), None);
        assert_eq!(session.peeks().count(), 0);
    }

    #[test]
    fn a_peek_is_private_when_its_tab_is() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        let private = session.open_private("https://secret.example", Placement::End, true);
        let peek = session
            .peek(private, "https://more.example")
            .expect("a private page can be peeked from");
        assert!(session.tab(peek).is_some_and(Tab::is_private));
        // Kept, it is a private tab.
        assert!(session.keep(peek));
        assert!(session.tab(peek).is_some_and(Tab::is_private));
        assert!(
            session.snapshot().spaces[0]
                .tabs
                .iter()
                .all(|tab| tab.url != "https://more.example")
        );
        // Over a tab that is kept, it is not.
        let plain = session
            .peek(ids[0], "https://plain.example")
            .expect("a page can be peeked from");
        assert!(session.tab(plain).is_some_and(|tab| !tab.is_private()));
    }

    #[test]
    fn a_peek_is_not_saved_with_the_session_nor_reopened_once_closed() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        let peek = session
            .peek(ids[1], "https://c.example")
            .expect("a page can be peeked from");
        let saved = session.snapshot();
        let saved_urls: Vec<&str> = saved.spaces[0]
            .tabs
            .iter()
            .map(|tab| tab.url.as_str())
            .collect();
        assert_eq!(saved_urls, ["https://a.example", "https://b.example"]);
        assert_eq!(saved.spaces[0].active, Some(1));
        let restored = Session::restore(saved);
        assert_eq!(restored.peeks().count(), 0);
        assert_eq!(restored.in_view().map(Tab::url), Some("https://b.example"));

        session.close(peek);
        assert_eq!(session.tab(peek), None);
        assert!(!session.can_reopen());
    }

    #[test]
    fn closing_a_peek_leaves_its_tab_and_closing_the_tab_takes_its_peek() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        let peek = session
            .peek(ids[1], "https://c.example")
            .expect("a page can be peeked from");
        session.close(peek);
        assert_eq!(urls(&session), ["https://a.example", "https://b.example"]);
        assert_eq!(session.in_view_id(), Some(ids[1]));
        assert_eq!(session.peek_over(ids[1]), None);

        let peek = session
            .peek(ids[1], "https://c.example")
            .expect("a page can be peeked from");
        session.close(ids[1]);
        assert_eq!(session.tab(peek), None);
        assert_eq!(session.peeks().count(), 0);
        assert_eq!(session.in_view_id(), Some(ids[0]));
    }

    #[test]
    fn a_peek_that_is_kept_becomes_the_active_tab_next_to_the_one_it_was_over() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.activate(ids[0]);
        session.open("a1", Placement::OpenedBy(ids[0]), false);
        let peek = session
            .peek(ids[0], "peeked")
            .expect("a page can be peeked from");
        session.update(peek, PageUpdate::Title("Peeked".into()));
        assert!(session.keep(peek));
        // After what its tab opened already, as a tab that tab opened.
        assert_eq!(urls(&session), ["a", "a1", "peeked", "b", "c"]);
        assert_eq!(session.active_id(), Some(peek));
        assert_eq!(session.in_view_id(), Some(peek));
        // It is a tab like another: no peek any more, with what it had.
        assert_eq!(session.peeked_from(peek), None);
        assert_eq!(session.peek_over(ids[0]), None);
        assert_eq!(session.tab(peek).map(Tab::title), Some("Peeked"));
        assert_eq!(session.snapshot().spaces[0].tabs.len(), 5);
        // What its tab opens next comes after it.
        session.open("a2", Placement::OpenedBy(ids[0]), false);
        assert_eq!(urls(&session), ["a", "a1", "peeked", "a2", "b", "c"]);
        // Closed, it is reopened as any tab.
        session.close(peek);
        assert!(session.can_reopen());
        // Only a peek is kept.
        assert!(!session.keep(ids[1]));
    }

    #[test]
    fn a_tab_taken_out_goes_to_another_session_with_its_id_and_leaves_nothing_to_reopen() {
        let ids = TabIds::new();
        let mut mini = Session::drawing_from(ids.clone());
        let mut main = Session::drawing_from(ids);
        main.open("https://kept.example", Placement::End, true);
        let tab = mini.open("https://handed.example", Placement::End, true);
        mini.update(tab, PageUpdate::Title("Handed".into()));
        let taken = mini.take_out(tab).expect("a tab of the session");
        assert!(mini.tabs().is_empty());
        assert!(mini.active().is_none());
        assert!(!mini.can_reopen());
        assert!(mini.take_left().is_empty());
        assert_eq!(main.take_in(taken), tab);
        assert_eq!(
            urls(&main),
            ["https://kept.example", "https://handed.example"]
        );
        assert_eq!(main.active_id(), Some(tab));
        let moved = main.tab(tab).expect("taken in");
        assert_eq!(moved.title(), "Handed");
        assert!(moved.has_page(), "it comes with its page");
    }

    #[test]
    fn a_pinned_tab_is_not_taken_out_and_the_next_tab_takes_the_place_of_one_that_is() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.pin(ids[0]);
        assert!(session.take_out(ids[0]).is_none());
        session.activate(ids[1]);
        let taken = session.take_out(ids[1]).expect("a tab of the session");
        assert_eq!(taken.url(), "b");
        assert_eq!(urls(&session), ["a", "c"]);
        assert_eq!(active_url(&session), Some("c"));
    }

    #[test]
    fn a_private_session_makes_a_tab_it_takes_in_private() {
        let ids = TabIds::new();
        let mut from = Session::drawing_from(ids.clone());
        let mut private = Session::private(ids);
        let tab = from.open("https://a.example", Placement::End, true);
        let taken = from.take_out(tab).expect("a tab of the session");
        private.take_in(taken);
        assert!(private.tab(tab).is_some_and(Tab::is_private));
    }

    #[test]
    fn a_peek_kept_from_over_a_pinned_tab_is_not_pinned() {
        let (mut session, ids) = session_of(&["a", "b", "c"]);
        session.pin(ids[0]);
        session.pin(ids[1]);
        session.activate(ids[0]);
        let peek = session
            .peek(ids[0], "peeked")
            .expect("a page can be peeked from");
        assert!(session.keep(peek));
        assert_eq!(urls(&session), ["a", "b", "peeked", "c"]);
        assert!(session.tab(peek).is_some_and(|tab| !tab.is_pinned()));
    }

    #[test]
    fn what_a_peek_opens_is_opened_by_the_tab_it_is_over() {
        let (mut session, ids) = session_of(&["a", "b"]);
        let private = session.open_private("secret", Placement::End, true);
        session.activate(ids[0]);
        let peek = session
            .peek(ids[0], "peeked")
            .expect("a page can be peeked from");
        let opened = session.open("from-peek", Placement::OpenedBy(peek), false);
        assert_eq!(urls(&session), ["a", "from-peek", "b", "secret"]);
        assert!(session.tab(opened).is_some_and(|tab| !tab.is_private()));
        // The peek is still what is in view: the tab opened behind it.
        assert_eq!(session.in_view_id(), Some(peek));
        // From a peek over a private tab, it is private.
        let hidden = session
            .peek(private, "more")
            .expect("a page can be peeked from");
        let opened = session.open("from-private", Placement::OpenedBy(hidden), false);
        assert!(session.tab(opened).is_some_and(Tab::is_private));
        assert_eq!(
            urls(&session),
            ["a", "from-peek", "b", "secret", "from-private"]
        );
    }

    #[test]
    fn what_the_page_of_a_peek_reports_is_the_peek_s_and_not_its_tab_s() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        session.update(ids[0], PageUpdate::Title("A".into()));
        let peek = session
            .peek(ids[0], "https://b.example")
            .expect("a page can be peeked from");
        session.update(peek, PageUpdate::Title("B".into()));
        session.update(peek, PageUpdate::Url("https://b.example/landed".into()));
        session.update(
            peek,
            PageUpdate::Load {
                loading: false,
                can_go_back: true,
                can_go_forward: false,
            },
        );
        let under = session.tab(ids[0]).expect("the tab is there");
        assert_eq!(
            (under.title(), under.url(), under.can_go_back()),
            ("A", "https://a.example", false)
        );
        let held = session.tab(peek).expect("the peek is held");
        assert_eq!(
            (held.title(), held.url(), held.can_go_back()),
            ("B", "https://b.example/landed", true)
        );
        // A peek whose page fails says so of itself alone.
        session.update(
            peek,
            PageUpdate::LoadFailed {
                url: "https://b.example/landed".into(),
                failure: LoadFailure::Refused,
            },
        );
        assert!(
            session
                .tab(peek)
                .is_some_and(|peek| !peek.has_working_page())
        );
        assert!(session.tab(ids[0]).is_some_and(Tab::has_working_page));
    }

    #[test]
    fn a_built_in_page_is_a_tab_s_to_show_with_nothing_over_it() {
        // A peek sent to one becomes a tab first.
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        session.activate(ids[0]);
        let peek = session
            .peek(ids[0], "https://c.example")
            .expect("a page can be peeked from");
        session.navigate(peek, "about:settings");
        assert_eq!(
            urls(&session),
            ["https://a.example", "about:settings", "https://b.example"]
        );
        assert_eq!(session.active_id(), Some(peek));
        assert_eq!(session.peeks().count(), 0);

        // A tab sent to one loses its peek.
        let peek = session
            .peek(ids[1], "https://c.example")
            .expect("a page can be peeked from");
        session.navigate(ids[1], "about:history");
        assert_eq!(session.tab(peek), None);
        // Sent anywhere else, it keeps it.
        let peek = session.peek(ids[0], "https://c.example");
        session.navigate(ids[0], "https://a.example/next");
        assert_eq!(session.peek_over(ids[0]).map(Tab::id), peek);
    }

    #[test]
    fn a_peek_comes_into_view_with_its_tab() {
        let (mut session, ids) = session_of(&["https://a.example", "https://b.example"]);
        let peek = session
            .peek(ids[1], "https://c.example")
            .expect("a page can be peeked from");
        session.activate(ids[0]);
        session.activate(peek);
        assert_eq!(session.active_id(), Some(ids[1]));
        assert_eq!(session.in_view_id(), Some(peek));
    }

    #[test]
    fn a_peek_stays_over_a_tab_put_to_sleep_and_has_no_sleep_of_its_own() {
        let (mut session, ids) = session_of(&["https://a.example"]);
        let peek = session
            .peek(ids[0], "https://b.example")
            .expect("a page can be peeked from");
        session.put_to_sleep(ids[0]);
        assert_eq!(session.peek_over(ids[0]).map(Tab::id), Some(peek));
        assert!(session.tab(peek).is_some_and(Tab::has_page));
        session.put_to_sleep(peek);
        assert_eq!(session.tab(peek), None);
        assert_eq!(urls(&session), ["https://a.example"]);
    }

    fn space_names(session: &Session) -> Vec<&str> {
        session.spaces().iter().map(Space::name).collect()
    }

    fn awake(session: &Session, tabs: &[TabId]) -> Vec<bool> {
        tabs.iter()
            .map(|tab| session.tab(*tab).is_some_and(Tab::is_awake))
            .collect()
    }

    /// A session with a space of its own for each list of addresses, each
    /// tab opened in it and the last one active; the first space is shown.
    fn session_of_spaces(spaces: &[&[&str]]) -> (Session, Vec<SpaceId>, Vec<Vec<TabId>>) {
        let mut session = Session::new();
        let mut space_ids = vec![session.shown_space_id()];
        for _ in 1..spaces.len() {
            let space = session
                .add_space("", SpaceIcon::Code, None)
                .expect("a session that is kept has spaces");
            space_ids.push(space);
        }
        let mut tabs = Vec::new();
        for (space, urls) in space_ids.iter().zip(spaces) {
            session.show_space(*space);
            tabs.push(
                urls.iter()
                    .map(|url| session.open(*url, Placement::End, true))
                    .collect(),
            );
        }
        session.show_space(space_ids[0]);
        (session, space_ids, tabs)
    }

    #[test]
    fn a_session_starts_with_one_space_and_no_tab() {
        let session = Session::new();
        assert_eq!(space_names(&session), ["Space 1"]);
        assert_eq!(session.shown_space().icon(), SpaceIcon::Globe);
        assert_eq!(session.shown_space().color(), None);
        assert!(session.tabs().is_empty());
        assert_eq!(session.space_of(TabId(1)), None);
    }

    #[test]
    fn a_new_space_has_no_tab_and_comes_after_the_others() {
        let (mut session, ids) = session_of(&["a", "b"]);
        let work = session
            .add_space("Work", SpaceIcon::Code, Some(SpaceColor::Blue))
            .expect("a session that is kept has spaces");
        assert_eq!(space_names(&session), ["Space 1", "Work"]);
        // It is not shown until it is asked to be.
        assert_eq!(urls(&session), ["a", "b"]);
        session.show_space(work);
        assert_eq!(session.shown_space_id(), work);
        assert!(session.tabs().is_empty());
        assert_eq!(session.active(), None);
        // A tab the user opens goes into the space shown.
        let c = session.open("c", Placement::End, true);
        assert_eq!(urls(&session), ["c"]);
        assert_eq!(session.space_of(c), Some(work));
        // The first space kept its tabs, and its active tab.
        assert_eq!(session.spaces()[0].tabs().len(), 2);
        assert_eq!(session.spaces()[0].active_id(), Some(ids[1]));
        assert_eq!(session.all_tabs().count(), 3);
    }

    #[test]
    fn a_new_space_is_named_and_marked_as_no_other_is() {
        let mut session = Session::new();
        assert_eq!(session.name_for_new_space(), "Space 2");
        assert_eq!(session.icon_for_new_space(), SpaceIcon::Folder);
        let space = session.add_space("  ", SpaceIcon::Folder, None);
        assert_eq!(space_names(&session), ["Space 1", "Space 2"]);
        // A name taken already is not given again.
        if let Some(space) = space {
            session.rename_space(space, "Space 3");
        }
        assert_eq!(session.name_for_new_space(), "Space 4");
        assert_eq!(session.icon_for_new_space(), SpaceIcon::Users);
    }

    #[test]
    fn a_space_is_renamed_and_marked_anew() {
        let mut session = Session::new();
        let home = session.shown_space_id();
        session.rename_space(home, "  Reading ");
        session.mark_space(home, SpaceIcon::Article, Some(SpaceColor::Green));
        let space = session.shown_space();
        assert_eq!(space.name(), "Reading");
        assert_eq!(
            (space.icon(), space.color()),
            (SpaceIcon::Article, Some(SpaceColor::Green))
        );
        // A name of nothing leaves it as it was.
        session.rename_space(home, " ");
        assert_eq!(session.shown_space().name(), "Reading");
    }

    #[test]
    fn another_space_is_renamed_and_marked_without_being_shown() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &["b"]]);
        session.rename_space(spaces[1], "Work");
        session.mark_space(spaces[1], SpaceIcon::Code, Some(SpaceColor::Blue));
        assert_eq!(session.shown_space_id(), spaces[0]);
        assert_eq!(urls(&session), ["a"]);
        let work = session.space(spaces[1]).expect("the space is there");
        assert_eq!(
            (work.name(), work.icon(), work.color()),
            ("Work", SpaceIcon::Code, Some(SpaceColor::Blue))
        );
        assert_eq!(session.shown_space().name(), "Space 1");
    }

    #[test]
    fn showing_a_space_lists_its_tabs_and_its_active_tab() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a", "b"], &["c", "d"]]);
        session.activate(tabs[0][0]);
        session.show_space(spaces[1]);
        assert_eq!(urls(&session), ["c", "d"]);
        assert_eq!(active_url(&session), Some("d"));
        // Back, the first space is as it was left.
        session.show_space(spaces[0]);
        assert_eq!(urls(&session), ["a", "b"]);
        assert_eq!(active_url(&session), Some("a"));
    }

    #[test]
    fn showing_a_space_wakes_its_active_tab_alone() {
        let (session, _, _) = session_of_spaces(&[&["a", "b"], &["c", "d", "e"]]);
        let mut restored = Session::restore(session.snapshot());
        let second = restored.spaces()[1].id();
        let tabs: Vec<TabId> = restored.spaces()[1].tabs().iter().map(Tab::id).collect();
        let first: Vec<TabId> = restored.tabs().iter().map(Tab::id).collect();
        assert_eq!(awake(&restored, &tabs), [false, false, false]);
        restored.show_space(second);
        assert_eq!(awake(&restored, &tabs), [false, false, true]);
        // What was awake in the space left stays awake.
        assert_eq!(awake(&restored, &first), [false, true]);
    }

    #[test]
    fn going_to_a_tab_of_another_space_shows_that_space() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a"], &["b", "c"]]);
        session.activate(tabs[1][0]);
        assert_eq!(session.shown_space_id(), spaces[1]);
        assert_eq!(active_url(&session), Some("b"));
        // The space left keeps its active tab.
        assert_eq!(session.spaces()[0].active_id(), Some(tabs[0][0]));
    }

    #[test]
    fn the_spaces_beside_stop_at_the_first_and_the_last() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &["b"], &["c"]]);
        session.show_space(spaces[0]);
        assert_eq!(session.next_space_id(), Some(spaces[1]));
        assert_eq!(session.previous_space_id(), None);
        session.show_space(spaces[2]);
        assert_eq!(session.next_space_id(), None);
        assert_eq!(session.previous_space_id(), Some(spaces[1]));
    }

    #[test]
    fn what_a_tab_opens_goes_into_its_space() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a"], &["b", "c"]]);
        // A page of a space not shown opens a tab, in the background.
        let opened = session.open("b1", Placement::OpenedBy(tabs[1][0]), false);
        assert_eq!(session.space_of(opened), Some(spaces[1]));
        let second: Vec<&str> = session.spaces()[1].tabs().iter().map(Tab::url).collect();
        assert_eq!(second, ["b", "b1", "c"]);
        assert_eq!(urls(&session), ["a"]);
        assert_eq!(session.shown_space_id(), spaces[0]);
    }

    #[test]
    fn a_tab_moves_to_another_space_after_those_of_its_kind() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a", "b", "c"], &["d", "e"]]);
        session.pin(tabs[1][0]);
        session.activate(tabs[0][1]);
        // The active tab leaves: the one that takes its place is active.
        session.move_to_space(tabs[0][1], spaces[1]);
        assert_eq!(urls(&session), ["a", "c"]);
        assert_eq!(active_url(&session), Some("c"));
        assert_eq!(session.shown_space_id(), spaces[0]);
        let second: Vec<&str> = session.spaces()[1].tabs().iter().map(Tab::url).collect();
        assert_eq!(second, ["d", "e", "b"]);
        // It keeps its page, and the space it went to its active tab.
        assert!(session.tab(tabs[0][1]).is_some_and(Tab::has_page));
        assert_eq!(session.spaces()[1].active_id(), Some(tabs[1][1]));
        // A pinned tab goes after the pinned tabs there.
        session.pin(tabs[0][0]);
        session.move_to_space(tabs[0][0], spaces[1]);
        let second: Vec<&str> = session.spaces()[1].tabs().iter().map(Tab::url).collect();
        assert_eq!(second, ["d", "a", "e", "b"]);
        assert!(session.tab(tabs[0][0]).is_some_and(Tab::is_pinned));
    }

    #[test]
    fn a_tab_moved_to_a_space_with_no_tab_is_its_active_one() {
        let (mut session, ids) = session_of(&["a", "b"]);
        let empty = session
            .add_space("", SpaceIcon::Star, None)
            .expect("a session that is kept has spaces");
        session.move_to_space(ids[0], empty);
        assert_eq!(urls(&session), ["b"]);
        assert_eq!(active_url(&session), Some("b"));
        session.show_space(empty);
        assert_eq!(active_url(&session), Some("a"));
        // Moved where it already is, nothing changes.
        session.move_to_space(ids[0], empty);
        assert_eq!(urls(&session), ["a"]);
    }

    #[test]
    fn deleting_the_space_shown_closes_its_tabs_and_shows_the_next() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &["b", "c"], &["d"]]);
        session.show_space(spaces[1]);
        assert!(session.delete_space(spaces[1]));
        assert_eq!(space_names(&session), ["Space 1", "Space 3"]);
        assert_eq!(session.shown_space_id(), spaces[2]);
        assert_eq!(urls(&session), ["d"]);
        // Its tabs can be reopened, in the space shown.
        assert!(session.can_reopen());
        session.reopen_closed();
        assert_eq!(urls(&session), ["d", "c"]);
        // The last space deleted, the one before it is shown.
        assert!(session.delete_space(spaces[2]));
        assert_eq!(session.shown_space_id(), spaces[0]);
        assert_eq!(active_url(&session), Some("a"));
    }

    #[test]
    fn deleting_another_space_leaves_the_one_shown_as_it_is() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a", "b"], &["c"]]);
        let peek = session.peek(tabs[1][0], "https://peek.example");
        assert!(session.delete_space(spaces[1]));
        assert_eq!(session.shown_space_id(), spaces[0]);
        assert_eq!(urls(&session), ["a", "b"]);
        assert_eq!(active_url(&session), Some("b"));
        assert_eq!(session.all_tabs().count(), 2);
        // The peek over a tab of it went with it.
        assert_eq!(peek.and_then(|peek| session.tab(peek)), None);
        assert_eq!(session.peeks().count(), 0);
    }

    #[test]
    fn deleting_a_space_with_no_tab_leaves_nothing_to_reopen() {
        let (mut session, _) = session_of(&["a"]);
        let empty = session
            .add_space("", SpaceIcon::Star, None)
            .expect("a session that is kept has spaces");
        assert!(session.delete_space(empty));
        assert_eq!(space_names(&session), ["Space 1"]);
        assert!(!session.can_reopen());
    }

    #[test]
    fn the_last_space_is_not_deleted() {
        let (mut session, _) = session_of(&["a"]);
        let home = session.shown_space_id();
        assert!(!session.delete_space(home));
        assert_eq!(space_names(&session), ["Space 1"]);
        assert_eq!(urls(&session), ["a"]);
        assert!(!session.can_reopen());
    }

    #[test]
    fn a_tab_closed_in_a_space_comes_back_in_it() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a"], &["b", "c"]]);
        session.close(tabs[1][0]);
        session.reopen_closed();
        assert_eq!(session.shown_space_id(), spaces[1]);
        assert_eq!(urls(&session), ["b", "c"]);
        assert_eq!(active_url(&session), Some("b"));
    }

    #[test]
    fn the_active_tab_closed_in_a_space_not_shown_is_followed_without_waking() {
        let (session, _, _) = session_of_spaces(&[&["a"], &["b", "c"]]);
        let mut restored = Session::restore(session.snapshot());
        let second = &restored.spaces()[1];
        let (b, c) = (second.tabs()[0].id(), second.tabs()[1].id());
        restored.close(c);
        assert_eq!(restored.spaces()[1].active_id(), Some(b));
        assert_eq!(awake(&restored, &[b]), [false]);
        assert_eq!(active_url(&restored), Some("a"));
    }

    #[test]
    fn a_private_session_makes_no_other_space() {
        let mut session = Session::private(TabIds::new());
        assert_eq!(session.add_space("Work", SpaceIcon::Code, None), None);
        assert_eq!(session.spaces().len(), 1);
    }

    #[test]
    fn spaces_are_saved_and_come_back_with_their_tabs() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a", "b"], &["c", "d"]]);
        session.rename_space(spaces[1], "Work");
        session.mark_space(spaces[1], SpaceIcon::Code, Some(SpaceColor::Purple));
        session.pin(tabs[1][1]);
        session.activate(tabs[0][0]);
        session.show_space(spaces[1]);

        let restored = Session::restore(session.snapshot());
        assert_eq!(space_names(&restored), ["Space 1", "Work"]);
        let work = restored.shown_space();
        assert_eq!(work.name(), "Work");
        assert_eq!(
            (work.icon(), work.color()),
            (SpaceIcon::Code, Some(SpaceColor::Purple))
        );
        assert_eq!(urls(&restored), ["d", "c"]);
        assert_eq!(pinned_urls(&restored), ["d"]);
        assert_eq!(active_url(&restored), Some("d"));
        let home = &restored.spaces()[0];
        let active = home.active_id().and_then(|tab| restored.tab(tab));
        assert_eq!(active.map(Tab::url), Some("a"));
        // Only the active tab of the space shown is awake.
        let awake: Vec<&str> = restored
            .all_tabs()
            .filter(|tab| tab.is_awake())
            .map(Tab::url)
            .collect();
        assert_eq!(awake, ["d"]);
    }

    #[test]
    fn spaces_are_written_by_name_and_mark() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &[]]);
        session.rename_space(spaces[1], "Work");
        session.mark_space(spaces[1], SpaceIcon::RocketLaunch, Some(SpaceColor::Blue));
        let written = serde_json::to_value(session.snapshot()).expect("a session is written");
        assert_eq!(
            written,
            serde_json::json!({
                "spaces": [
                    {
                        "name": "Space 1",
                        "icon": "globe",
                        "tabs": [{ "url": "a", "title": "", "pinned": false }],
                        "active": 0
                    },
                    {
                        "name": "Work",
                        "icon": "rocket-launch",
                        "color": "blue",
                        "tabs": [],
                        "active": null
                    }
                ],
                "shown": 0
            })
        );
    }

    #[test]
    fn a_session_saved_before_there_were_spaces_loads_as_one_space() {
        let saved = r#"{
            "tabs": [
                { "url": "a", "title": "Ay", "pinned": true },
                { "url": "b" },
                { "url": "c" }
            ],
            "active": 1
        }"#;
        let snapshot: SessionSnapshot =
            serde_json::from_str(saved).expect("the file of an older version");
        let restored = Session::restore(snapshot);
        assert_eq!(space_names(&restored), ["Space 1"]);
        assert_eq!(restored.shown_space().icon(), SpaceIcon::Globe);
        assert_eq!(urls(&restored), ["a", "b", "c"]);
        assert_eq!(pinned_urls(&restored), ["a"]);
        assert_eq!(restored.tabs()[0].title(), "Ay");
        assert_eq!(active_url(&restored), Some("b"));
        // It is written back in spaces.
        let written = restored.snapshot();
        assert_eq!(written.spaces.len(), 1);
        assert_eq!(written.spaces[0].tabs.len(), 3);
    }

    #[test]
    fn a_session_written_by_a_later_version_still_loads() {
        // A mark this version does not know, a colour as nothing it reads,
        // words it does not know, and a space shown that is not there.
        let saved = r#"{
            "spaces": [
                { "name": "One", "icon": "anchor", "color": "teal", "layout": "grid",
                  "tabs": [{ "url": "a" }], "active": 0 },
                { "name": "", "icon": "moon", "color": 4, "tabs": [] }
            ],
            "shown": 7,
            "groups": []
        }"#;
        let snapshot: SessionSnapshot =
            serde_json::from_str(saved).expect("the file of a later version");
        let restored = Session::restore(snapshot);
        assert_eq!(space_names(&restored), ["One", "Space 2"]);
        let spaces = restored.spaces();
        assert_eq!(
            (spaces[0].icon(), spaces[0].color()),
            (SpaceIcon::Globe, None)
        );
        assert_eq!(
            (spaces[1].icon(), spaces[1].color()),
            (SpaceIcon::Moon, None)
        );
        assert_eq!(restored.shown_space_id(), spaces[0].id());
        assert_eq!(active_url(&restored), Some("a"));
    }

    #[test]
    fn a_user_who_starts_without_their_tabs_keeps_their_spaces_and_pinned_tabs() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a", "b"], &["c", "d"]]);
        session.pin(tabs[1][0]);
        session.show_space(spaces[1]);
        let restored = Session::restore_pinned(session.snapshot());
        assert_eq!(space_names(&restored), ["Space 1", "Space 2"]);
        assert!(restored.spaces()[0].tabs().is_empty());
        assert_eq!(urls(&restored), ["c"]);
        // The space that was shown is, with no tab in view.
        assert_eq!(restored.shown_space().name(), "Space 2");
        assert_eq!(restored.active(), None);
        assert!(restored.all_tabs().all(|tab| !tab.is_awake()));
    }

    #[test]
    fn a_separate_space_and_its_claimed_sites_are_kept_with_the_session() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &["b"]]);
        let storage = StorageId::from_u64(7);
        assert_eq!(session.set_storage(spaces[1], Some(storage)), None);
        session.claim_sites(spaces[1], ["github.com", "https://www.Linear.app/team"]);
        for restored in [
            Session::restore(session.snapshot()),
            Session::restore_pinned(session.snapshot()),
        ] {
            let work = &restored.spaces()[1];
            assert_eq!(work.storage(), Some(storage));
            assert!(work.is_separate());
            assert_eq!(work.claimed_sites(), ["github.com", "linear.app"]);
            assert!(!restored.spaces()[0].is_separate());
        }
        let written = serde_json::to_string(&session.snapshot()).expect("a session is written");
        assert!(
            written.contains(r#""storage":"0000000000000007""#),
            "{written}"
        );
        assert!(written.contains(r#""sites":["github.com","linear.app"]"#));
    }

    #[test]
    fn a_session_saved_before_separate_spaces_has_none_and_claims_nothing() {
        let read: SessionSnapshot = serde_json::from_str(
            r#"{"spaces":[{"name":"Home","tabs":[{"url":"a"}]},
                {"name":"Work","storage":"not a storage","sites":["github", "example.org"]}]}"#,
        )
        .expect("a session is read");
        let session = Session::restore(read);
        assert!(session.spaces().iter().all(|space| !space.is_separate()));
        assert!(session.spaces()[0].claimed_sites().is_empty());
        // What names no site is left out.
        assert_eq!(session.spaces()[1].claimed_sites(), ["example.org"]);
    }

    #[test]
    fn two_spaces_never_share_a_storage() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &["b"]]);
        let storage = StorageId::from_u64(7);
        session.set_storage(spaces[0], Some(storage));
        assert_eq!(session.set_storage(spaces[1], Some(storage)), None);
        assert!(!session.spaces()[1].is_separate());
        // Nor do they when a file says they do.
        let mut snapshot = session.snapshot();
        snapshot.spaces[1].storage = Some(storage);
        let restored = Session::restore(snapshot);
        assert_eq!(restored.spaces()[0].storage(), Some(storage));
        assert_eq!(restored.spaces()[1].storage(), None);
    }

    #[test]
    fn the_storage_a_space_leaves_is_told_to_be_deleted() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"]]);
        let (first, second) = (StorageId::from_u64(1), StorageId::from_u64(2));
        assert_eq!(session.set_storage(spaces[0], Some(first)), None);
        // Given the one it has, it leaves nothing.
        assert_eq!(session.set_storage(spaces[0], Some(first)), None);
        assert_eq!(session.set_storage(spaces[0], Some(second)), Some(first));
        assert_eq!(session.set_storage(spaces[0], None), Some(second));
        assert_eq!(session.set_storage(spaces[0], None), None);
    }

    #[test]
    fn a_private_session_has_no_separate_space_and_claims_nothing() {
        let mut session = Session::private(TabIds::new());
        let only = session.shown_space_id();
        assert_eq!(
            session.set_storage(only, Some(StorageId::from_u64(1))),
            None
        );
        assert!(!session.shown_space().is_separate());
        assert!(!session.claim_site_of(only, "https://example.org/"));
        session.claim_sites(only, ["example.org"]);
        assert!(session.shown_space().claimed_sites().is_empty());
        assert_eq!(session.claimant("https://example.org/"), None);
    }

    #[test]
    fn a_site_is_claimed_by_the_space_that_names_it_most_closely_then_by_the_first() {
        let (mut session, spaces, _) = session_of_spaces(&[&[], &[], &[]]);
        session.claim_sites(spaces[1], ["google.com"]);
        session.claim_sites(spaces[2], ["mail.google.com"]);
        assert_eq!(session.claimant("https://google.com/"), Some(spaces[1]));
        assert_eq!(
            session.claimant("https://docs.google.com/a"),
            Some(spaces[1])
        );
        assert_eq!(
            session.claimant("https://mail.google.com/u/0"),
            Some(spaces[2])
        );
        assert_eq!(
            session.claimant("https://www.mail.google.com/"),
            Some(spaces[2])
        );
        assert_eq!(session.claimant("https://notgoogle.com/"), None);
        assert_eq!(session.claimant("about:newtab"), None);
        // Two spaces that name it alike: the first has it. Only a file
        // written by hand says so: claiming takes it from the other.
        let mut snapshot = session.snapshot();
        snapshot.spaces[2].sites = vec!["google.com".into()];
        let restored = Session::restore(snapshot);
        let ids: Vec<SpaceId> = restored.spaces().iter().map(Space::id).collect();
        assert_eq!(restored.claimant("https://google.com/"), Some(ids[1]));
    }

    #[test]
    fn a_site_claimed_by_a_space_is_taken_from_the_others() {
        let (mut session, spaces, _) = session_of_spaces(&[&[], &[]]);
        let unread = session.claim_sites(spaces[0], ["github.com", "linear.app", "nonsense", ""]);
        assert_eq!(unread, ["nonsense", ""]);
        assert!(session.claim_site_of(spaces[1], "https://github.com/colin"));
        assert_eq!(session.spaces()[0].claimed_sites(), ["linear.app"]);
        assert_eq!(session.spaces()[1].claimed_sites(), ["github.com"]);
        // Claimed twice, it is named once.
        assert!(session.claim_site_of(spaces[1], "https://www.github.com/"));
        assert_eq!(session.spaces()[1].claimed_sites(), ["github.com"]);
        session.claim_sites(spaces[1], ["linear.app", "github.com"]);
        assert!(session.spaces()[0].claimed_sites().is_empty());
        session.release_site_of(spaces[1], "https://linear.app/");
        assert_eq!(session.spaces()[1].claimed_sites(), ["github.com"]);
        assert!(!session.claim_site_of(spaces[1], "about:settings"));
    }

    #[test]
    fn a_link_from_outside_opens_in_the_space_that_claims_its_site() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a"], &["b"]]);
        session.claim_sites(spaces[1], ["github.com"]);
        let tab = session.open_claimed("https://github.com/colin");
        assert_eq!(session.space_of(tab), Some(spaces[1]));
        assert_eq!(session.shown_space_id(), spaces[1]);
        assert_eq!(session.active_id(), Some(tab));
        assert_eq!(urls(&session), ["b", "https://github.com/colin"]);
        // Another site opens in the space shown.
        session.activate(tabs[0][0]);
        let other = session.open_claimed("https://example.org/");
        assert_eq!(session.space_of(other), Some(spaces[0]));
        assert_eq!(session.active_id(), Some(other));
    }

    #[test]
    fn a_new_tab_sent_to_a_claimed_site_goes_to_the_space_that_claims_it() {
        let (mut session, spaces, _) = session_of_spaces(&[&["a"], &["b"]]);
        session.claim_sites(spaces[1], ["github.com"]);
        let new_tab = session.open(BuiltIn::NewTab.url(), Placement::End, true);
        assert_eq!(
            session.send_to_claimant(new_tab, "https://github.com/"),
            Some(spaces[1])
        );
        assert_eq!(session.space_of(new_tab), Some(spaces[1]));
        assert_eq!(session.shown_space_id(), spaces[1]);
        assert_eq!(session.active_id(), Some(new_tab));
        // Already there, it stays.
        assert_eq!(
            session.send_to_claimant(new_tab, "https://github.com/"),
            None
        );
    }

    #[test]
    fn only_a_fresh_tab_of_the_user_goes_to_the_space_that_claims_a_site() {
        let (mut session, spaces, tabs) = session_of_spaces(&[&["a", "b"], &[]]);
        session.claim_sites(spaces[1], ["github.com"]);
        // A tab on a page: what is typed in it is followed there.
        assert_eq!(
            session.send_to_claimant(tabs[0][0], "https://github.com/"),
            None
        );
        // A site no space claims.
        let new_tab = session.open(BuiltIn::NewTab.url(), Placement::End, true);
        assert_eq!(
            session.send_to_claimant(new_tab, "https://example.org/"),
            None
        );
        // A private tab is never sent anywhere.
        let private = session.open_private(BuiltIn::NewTab.url(), Placement::End, true);
        assert_eq!(
            session.send_to_claimant(private, "https://github.com/"),
            None
        );
        assert_eq!(session.space_of(private), Some(spaces[0]));
        // Nor a pinned one.
        session.pin(new_tab);
        assert_eq!(
            session.send_to_claimant(new_tab, "https://github.com/"),
            None
        );
        // Nor one in a split.
        let split = session.open(BuiltIn::NewTab.url(), Placement::End, true);
        session.split(tabs[0][1], split);
        assert_eq!(session.send_to_claimant(split, "https://github.com/"), None);
    }

    #[test]
    fn a_private_session_opens_a_claimed_site_among_its_own_tabs() {
        let mut session = Session::private(TabIds::new());
        let tab = session.open_claimed("https://github.com/");
        assert!(session.tab(tab).is_some_and(Tab::is_private));
    }

    #[test]
    fn a_tab_renamed_is_listed_by_its_name_until_it_is_taken_back() {
        let (mut session, tabs) = session_of(&["https://a.example"]);
        session.update(tabs[0], PageUpdate::Title("Inbox (3)".into()));
        session.rename_tab(tabs[0], "  Mail\n for  work ");
        let tab = session.tab(tabs[0]).expect("the tab");
        assert_eq!(
            (tab.name(), tab.label()),
            (Some("Mail for work"), "Mail for work")
        );
        // What the page calls itself goes on changing under the name.
        session.update(tabs[0], PageUpdate::Title("Inbox (4)".into()));
        let tab = session.tab(tabs[0]).expect("the tab");
        assert_eq!((tab.title(), tab.label()), ("Inbox (4)", "Mail for work"));
        session.reset_tab_name(tabs[0]);
        assert_eq!(session.tab(tabs[0]).map(Tab::label), Some("Inbox (4)"));
        // A name of nothing is no name.
        session.rename_tab(tabs[0], "Mail");
        session.rename_tab(tabs[0], "   ");
        assert_eq!(session.tab(tabs[0]).and_then(Tab::name), None);
    }

    #[test]
    fn a_tidied_name_never_takes_a_user_s_place_and_is_kept_as_tidied() {
        let (mut session, tabs) = session_of(&["https://a.example", "https://b.example"]);
        session.tidy_tab_name(tabs[0], Some("Gmail inbox"));
        let tab = session.tab(tabs[0]).expect("the tab");
        assert_eq!((tab.label(), tab.is_tidied()), ("Gmail inbox", true));
        // Another tidied name may follow it, and none takes it back.
        session.tidy_tab_name(tabs[0], Some("Gmail thread"));
        assert_eq!(session.tab(tabs[0]).map(Tab::label), Some("Gmail thread"));
        // The user's own name is never replaced.
        session.rename_tab(tabs[1], "Mine");
        session.tidy_tab_name(tabs[1], Some("Not mine"));
        session.tidy_tab_name(tabs[1], None);
        let tab = session.tab(tabs[1]).expect("the tab");
        assert_eq!((tab.label(), tab.is_tidied()), ("Mine", false));
        // Saved and brought back, it is still told apart.
        let restored = Session::restore(session.snapshot());
        let tidied: Vec<bool> = restored.tabs().iter().map(Tab::is_tidied).collect();
        assert_eq!(tidied, [true, false]);
        // Renamed or reset by the user, it is theirs.
        session.rename_tab(tabs[0], "Mail");
        assert!(!session.tab(tabs[0]).is_some_and(Tab::is_tidied));
        session.tidy_tab_name(tabs[0], None);
        assert_eq!(session.tab(tabs[0]).and_then(Tab::name), Some("Mail"));
        // A private tab is never named so.
        let mut private = Session::private(TabIds::new());
        let tab = private.open("https://c.example", Placement::End, true);
        private.tidy_tab_name(tab, Some("Short"));
        assert_eq!(private.tab(tab).and_then(Tab::name), None);
    }

    #[test]
    fn a_name_stays_with_its_tab_pinned_closed_reopened_and_saved() {
        let (mut session, tabs) = session_of(&["https://a.example", "https://b.example"]);
        session.rename_tab(tabs[0], "Docs");
        session.pin(tabs[0]);
        // A pinned tab closed goes back to its address, and keeps its name.
        session.close(tabs[0]);
        assert_eq!(session.tab(tabs[0]).and_then(Tab::name), Some("Docs"));
        session.rename_tab(tabs[1], "Board");
        session.close(tabs[1]);
        let reopened = session.reopen_closed().expect("a tab to reopen");
        assert_eq!(session.tab(reopened).and_then(Tab::name), Some("Board"));

        let snapshot = session.snapshot();
        assert_eq!(snapshot.spaces[0].tabs[0].name.as_deref(), Some("Docs"));
        let restored = Session::restore(snapshot);
        let names: Vec<Option<&str>> = restored.tabs().iter().map(Tab::name).collect();
        assert_eq!(names, [Some("Docs"), Some("Board")]);
    }

    #[test]
    fn a_favorite_keeps_its_name_and_a_peek_has_none() {
        let (mut session, tabs) = session_of(&["https://a.example"]);
        session.add_favorite(tabs[0], None);
        session.rename_tab(tabs[0], "Home");
        let restored = Session::restore(session.snapshot());
        assert_eq!(restored.favorites()[0].label(), "Home");
        let peek = session.peek(tabs[0], "https://b.example").expect("a peek");
        session.rename_tab(peek, "Nope");
        assert_eq!(session.tab(peek).and_then(Tab::name), None);
    }

    #[test]
    fn a_session_saved_before_tabs_had_names_has_none_and_writes_none() {
        let saved = r#"{ "spaces": [ { "name": "Home", "icon": "house",
            "tabs": [{ "url": "a", "title": "A" }], "active": 0 } ], "shown": 0 }"#;
        let snapshot: SessionSnapshot = serde_json::from_str(saved).expect("an older file");
        let restored = Session::restore(snapshot);
        assert_eq!(restored.tabs()[0].name(), None);
        assert_eq!(restored.tabs()[0].label(), "A");
        let written = serde_json::to_value(restored.snapshot()).expect("written");
        assert!(written["spaces"][0]["tabs"][0].get("name").is_none());
    }
}
