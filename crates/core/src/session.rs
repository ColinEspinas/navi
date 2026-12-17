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

use crate::{BuiltIn, address};
use serde::{Deserialize, Serialize};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// How many closed tabs can be reopened.
const CLOSED_TABS_KEPT: usize = 25;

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

    /// An id no tab drawn from this source had before.
    fn next(&self) -> TabId {
        TabId(self.0.fetch_add(1, Ordering::Relaxed) + 1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    id: TabId,
    url: String,
    title: String,
    opener: Option<TabId>,
    pinned: bool,
    private: bool,
    awake: bool,
    loading: bool,
    progress: f32,
    can_go_back: bool,
    can_go_forward: bool,
    stopped: Option<Stoppage>,
    failed: Option<LoadFailure>,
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
            opener,
            pinned: false,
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

    /// Whether the user pinned the tab, to keep it: it stands before the
    /// tabs that are not pinned, and comes back at every start.
    /// A private tab leaves nothing behind: the session does not keep it,
    /// nor bring it back once closed, and it is never pinned.
    pub fn is_private(&self) -> bool {
        self.private
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned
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

#[derive(Clone, Debug)]
struct ClosedTab {
    url: String,
    title: String,
    position: usize,
    pinned: bool,
}

/// What is saved of a session between runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    pub tabs: Vec<TabSnapshot>,
    /// The position of the active tab in `tabs`.
    pub active: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabSnapshot {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// A session saved before tabs could be pinned has none that is.
    #[serde(default)]
    pub pinned: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    tabs: Vec<Tab>,
    /// The peeks, one at most over each tab, and none over another peek.
    peeks: Vec<Peek>,
    active: Option<TabId>,
    closed: Vec<ClosedTab>,
    ids: TabIds,
    /// Every tab of it is private: the session of a private window.
    private: bool,
}

impl Session {
    /// A session with no tab, which names its tabs alone: for a browser
    /// with one window.
    pub fn new() -> Self {
        Self::default()
    }

    /// A session with no tab, whose tabs are named from `ids`, as those of
    /// the other windows are.
    pub fn drawing_from(ids: TabIds) -> Self {
        Self {
            ids,
            ..Self::default()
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

    /// Brings back a saved session. Only the active tab is awake: the others
    /// load when the user goes to them.
    pub fn restore(snapshot: SessionSnapshot) -> Self {
        Self::restore_from(snapshot, TabIds::new())
    }

    /// Brings back a saved session as [`Session::restore`] does, naming its
    /// tabs from `ids`.
    pub fn restore_from(snapshot: SessionSnapshot, ids: TabIds) -> Self {
        let mut session = Self::drawing_from(ids);
        // The pinned tabs come first, whatever order the file has them in.
        let (pinned, others): (Vec<_>, Vec<_>) = snapshot
            .tabs
            .into_iter()
            .enumerate()
            .partition(|(_, tab)| tab.pinned);
        let mut active = None;
        for (saved_at, tab) in pinned.into_iter().chain(others) {
            let id = session.bring_back(tab);
            if snapshot.active == Some(saved_at) {
                active = Some(id);
            }
        }
        let active = active.or_else(|| session.tabs.last().map(|tab| tab.id));
        if let Some(id) = active {
            session.activate(id);
        }
        session
    }

    /// Brings back what a saved session has for a user who starts without
    /// the tabs of the last time: its pinned tabs, which are the ones they
    /// chose to keep. All of them are asleep and none is active: the browser
    /// starts as it does with no tab, ready to go somewhere.
    pub fn restore_pinned(snapshot: SessionSnapshot) -> Self {
        Self::restore_pinned_from(snapshot, TabIds::new())
    }

    /// Brings back the pinned tabs of a saved session as
    /// [`Session::restore_pinned`] does, naming them from `ids`.
    pub fn restore_pinned_from(snapshot: SessionSnapshot, ids: TabIds) -> Self {
        let mut session = Self::drawing_from(ids);
        for tab in snapshot.tabs.into_iter().filter(|tab| tab.pinned) {
            session.bring_back(tab);
        }
        session
    }

    /// Adds a saved tab after the others, asleep.
    fn bring_back(&mut self, saved: TabSnapshot) -> TabId {
        let id = self.insert(self.tabs.len(), saved.url, None, false);
        if let Some(tab) = self.tab_mut(id) {
            tab.title = saved.title;
            tab.pinned = saved.pinned;
        }
        id
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            tabs: self
                .tabs
                .iter()
                .filter(|tab| !tab.private)
                .map(|tab| TabSnapshot {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    pinned: tab.pinned,
                })
                .collect(),
            // Its position among the tabs that are saved. With a private
            // tab active, none is: the session comes back on its last tab.
            active: self.active.and_then(|id| {
                self.tabs
                    .iter()
                    .filter(|tab| !tab.private)
                    .position(|tab| tab.id == id)
            }),
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The tab named `id`, or the peek: a peek is told from a tab by
    /// [`Session::peeked_from`].
    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs
            .iter()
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

    pub fn active(&self) -> Option<&Tab> {
        self.active.and_then(|id| self.tab(id))
    }

    pub fn active_id(&self) -> Option<TabId> {
        self.active
    }

    pub fn can_reopen(&self) -> bool {
        !self.closed.is_empty()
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

    /// Opens a tab on `url`. A tab that is not activated loads in the
    /// background. What a private tab opens is private too: nothing leaves
    /// it for the tabs that are kept. What a peek opens is opened by the
    /// tab the peek is over. A private session opens nothing but private
    /// tabs.
    pub fn open(&mut self, url: impl Into<String>, placement: Placement, activate: bool) -> TabId {
        let (position, opener) = match placement {
            Placement::End => (self.tabs.len(), None),
            Placement::OpenedBy(opener) => {
                let opener = self.peeked_from(opener).unwrap_or(opener);
                match self.place_opened_by(opener) {
                    Some(position) => (position, Some(opener)),
                    None => (self.tabs.len(), None),
                }
            }
        };
        let private = self.private
            || opener
                .and_then(|opener| self.tab(opener))
                .is_some_and(|opener| opener.private);
        let id = self.insert(position, url.into(), opener, true);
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
        let under = self.tabs.iter().find(|tab| tab.id == over)?;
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
        let position = self.place_opened_by(over).unwrap_or(self.tabs.len());
        self.tabs.insert(position, tab);
        self.activate(id);
        true
    }

    /// Closes a tab. When it was the active one, the tab that takes its place
    /// in the list becomes active, or the one before it when it was last.
    /// The peek over it goes with it. Closing a peek leaves its tab as it
    /// is, and nothing of the peek to reopen.
    pub fn close(&mut self, id: TabId) {
        self.peeks
            .retain(|peek| peek.tab.id != id && peek.over != id);
        let Some(position) = self.position(id) else {
            return;
        };
        let tab = self.tabs.remove(position);
        // A private tab is gone for good: nothing is kept to reopen it by.
        if !tab.private {
            self.closed.push(ClosedTab {
                url: tab.url,
                title: tab.title,
                position,
                pinned: tab.pinned,
            });
        }
        if self.closed.len() > CLOSED_TABS_KEPT {
            self.closed.remove(0);
        }
        if self.active == Some(id) {
            self.active = None;
            let successor = self
                .tabs
                .get(position)
                .or_else(|| self.tabs.last())
                .map(|tab| tab.id);
            if let Some(successor) = successor {
                self.activate(successor);
            }
        }
    }

    /// Brings back the tab closed last, where it was, and activates it. A
    /// tab that was pinned comes back pinned. Where it was may now be among
    /// the tabs of the other kind: it then comes back at the nearest place
    /// among its own.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let closed = self.closed.pop()?;
        let pinned = self.pinned_count();
        let position = if closed.pinned {
            closed.position.min(pinned)
        } else {
            closed.position.clamp(pinned, self.tabs.len())
        };
        let id = self.insert(position, closed.url, None, true);
        if let Some(tab) = self.tab_mut(id) {
            tab.title = closed.title;
            tab.pinned = closed.pinned;
        }
        self.activate(id);
        Some(id)
    }

    /// Pins a tab: it goes after the tabs that are pinned already. The
    /// active tab stays the active one. A tab that is pinned stays where it
    /// is, and so does a private tab, which is not kept and so not pinned.
    pub fn pin(&mut self, id: TabId) {
        let unpinned = |tab: &Tab| tab.id == id && !tab.pinned && !tab.private;
        let Some(from) = self.tabs.iter().position(unpinned) else {
            return;
        };
        let last_pinned = self.pinned_count();
        let mut tab = self.tabs.remove(from);
        tab.pinned = true;
        self.tabs.insert(last_pinned, tab);
    }

    /// Unpins a tab: it goes before the tabs that are not pinned. The active
    /// tab stays the active one. A tab that is not pinned stays where it is.
    pub fn unpin(&mut self, id: TabId) {
        let pinned = |tab: &Tab| tab.id == id && tab.pinned;
        let Some(from) = self.tabs.iter().position(pinned) else {
            return;
        };
        let mut tab = self.tabs.remove(from);
        tab.pinned = false;
        self.tabs.insert(self.pinned_count(), tab);
    }

    /// The tabs that go when every tab but `id` is closed: the others that
    /// are not pinned. A pinned tab stays until it is closed itself.
    pub fn others_to_close(&self, id: TabId) -> impl Iterator<Item = &Tab> {
        self.tabs
            .iter()
            .filter(move |tab| tab.id != id && !tab.pinned)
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

    /// Makes a tab the active one, waking it if it was asleep. A peek comes
    /// into view with the tab it is over: that tab is made the active one.
    pub fn activate(&mut self, id: TabId) {
        let id = self.peeked_from(id).unwrap_or(id);
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        if !tab.awake {
            tab.awake = true;
            tab.loading = tab.built_in().is_none();
        }
        self.active = Some(id);
    }

    /// Activates the tab after the active one, going around at the end. With
    /// no tab active it is the first one.
    pub fn activate_next(&mut self) {
        match self.active.and_then(|id| self.position(id)) {
            Some(position) => self.activate_at((position + 1) % self.tabs.len()),
            None => self.activate_at(0),
        }
    }

    /// Activates the tab before the active one, going around at the start.
    /// With no tab active it is the last one.
    pub fn activate_previous(&mut self) {
        let last = self.tabs.len().saturating_sub(1);
        match self.active.and_then(|id| self.position(id)) {
            Some(position) => self.activate_at(position.checked_sub(1).unwrap_or(last)),
            None => self.activate_at(last),
        }
    }

    /// Activates the tab at a position counted from 0, when there is one.
    fn activate_at(&mut self, position: usize) {
        if let Some(id) = self.tabs.get(position).map(|tab| tab.id) {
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
        self.activate_at(self.tabs.len().saturating_sub(1));
    }

    /// Moves a tab to `position` among the tabs, counted from 0 as
    /// [`Self::position`] counts. A tab stays among its own kind: a pinned
    /// tab goes no further than the last pinned place, a tab that is not
    /// pinned no earlier than the first place after them, and past the last
    /// place is the last place. The other tabs keep their order, and the
    /// active tab stays the active one.
    pub fn move_to(&mut self, id: TabId, position: usize) {
        let Some(from) = self.position(id) else {
            return;
        };
        let tab = self.tabs.remove(from);
        let pinned = self.pinned_count();
        let (first, last) = if tab.pinned {
            (0, pinned)
        } else {
            (pinned, self.tabs.len())
        };
        self.tabs.insert(position.clamp(first, last), tab);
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

    pub fn position(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    /// How many tabs are pinned: they are the first ones.
    fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|tab| tab.pinned).count()
    }

    /// Where a tab that `opener` opens goes: next to it, after the tabs it
    /// opened already, and after the pinned tabs when it is one of them.
    /// `None` when `opener` is not among the tabs.
    fn place_opened_by(&self, opener: TabId) -> Option<usize> {
        let next = (self.position(opener)? + 1).max(self.pinned_count());
        let opened_already = self.tabs[next..]
            .iter()
            .take_while(|tab| tab.opener == Some(opener))
            .count();
        Some(next + opened_already)
    }

    fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs
            .iter_mut()
            .chain(self.peeks.iter_mut().map(|peek| &mut peek.tab))
            .find(|tab| tab.id == id)
    }

    fn insert(
        &mut self,
        position: usize,
        url: String,
        opener: Option<TabId>,
        awake: bool,
    ) -> TabId {
        let id = self.ids.next();
        let mut tab = Tab::new(id, url, opener, awake);
        tab.private = self.private;
        self.tabs.insert(position, tab);
        id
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
    fn sessions_that_draw_from_one_source_never_name_two_tabs_alike() {
        let ids = TabIds::new();
        let snapshot = SessionSnapshot {
            tabs: vec![TabSnapshot {
                url: "https://kept.example".into(),
                title: String::new(),
                pinned: false,
            }],
            active: Some(0),
        };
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
        let saved_urls: Vec<&str> = saved.tabs.iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(
            saved_urls,
            [
                "https://a.example",
                "https://b.example",
                "https://c.example"
            ]
        );
        // The active tab is told by its place among the tabs that are saved.
        assert_eq!(saved.active, Some(2));
    }

    #[test]
    fn a_session_saved_on_a_private_tab_comes_back_on_its_last_tab() {
        let (mut session, _) = session_of(&["https://a.example", "https://b.example"]);
        session.open_private("https://secret.example", Placement::End, true);
        let saved = session.snapshot();
        assert_eq!(saved.active, None);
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
            pinned,
        }
    }

    #[test]
    fn a_snapshot_with_a_wrong_active_position_still_restores() {
        let snapshot = SessionSnapshot {
            tabs: vec![saved("a", false)],
            active: Some(9),
        };
        assert_eq!(active_url(&Session::restore(snapshot)), Some("a"));
        assert_eq!(Session::restore(SessionSnapshot::default()).active(), None);
    }

    #[test]
    fn with_no_tab_active_the_next_tab_is_the_first_and_the_previous_the_last() {
        let snapshot = SessionSnapshot {
            tabs: vec![saved("a", true), saved("b", true), saved("c", true)],
            active: None,
        };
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
    fn a_closed_pinned_tab_comes_back_pinned_where_it_was() {
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        for tab in &ids[..3] {
            session.pin(*tab);
        }
        session.close(ids[1]);
        assert_eq!(pinned_urls(&session), ["a", "c"]);
        session.reopen_closed();
        assert_eq!(urls(&session), ["a", "b", "c", "d"]);
        assert_eq!(pinned_urls(&session), ["a", "b", "c"]);
        assert_eq!(active_url(&session), Some("b"));
    }

    #[test]
    fn a_closed_tab_comes_back_among_its_own_kind() {
        // A pinned tab whose place is now among the others comes back last
        // of the pinned ones.
        let (mut session, ids) = session_of(&["a", "b", "c", "d"]);
        for tab in &ids[..3] {
            session.pin(*tab);
        }
        session.close(ids[2]);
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
        let snapshot = SessionSnapshot {
            tabs: vec![
                saved("a", false),
                saved("b", true),
                saved("c", false),
                saved("d", true),
            ],
            active: Some(2),
        };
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
            session
                .snapshot()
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
        let saved_urls: Vec<&str> = saved.tabs.iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(saved_urls, ["https://a.example", "https://b.example"]);
        assert_eq!(saved.active, Some(1));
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
        assert_eq!(session.snapshot().tabs.len(), 5);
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
}
