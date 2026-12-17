//! The tabs of a window: which exist, in what order, and which one is active.

use crate::{BuiltIn, address};
use serde::{Deserialize, Serialize};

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

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    id: TabId,
    url: String,
    title: String,
    opener: Option<TabId>,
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

/// Where a new tab goes in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// After every other tab: a tab the user opened themselves.
    End,
    /// Next to the tab whose page opened it, after the tabs that page already opened.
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

#[derive(Clone, Debug)]
struct ClosedTab {
    url: String,
    title: String,
    position: usize,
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
}

#[derive(Clone, Debug, Default)]
pub struct Session {
    tabs: Vec<Tab>,
    active: Option<TabId>,
    closed: Vec<ClosedTab>,
    last_id: u64,
}

impl Session {
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings back a saved session. Only the active tab is awake: the others
    /// load when the user goes to them.
    pub fn restore(snapshot: SessionSnapshot) -> Self {
        let mut session = Self::new();
        for tab in snapshot.tabs {
            let id = session.insert(session.tabs.len(), tab.url, None, false);
            if let Some(restored) = session.tab_mut(id) {
                restored.title = tab.title;
            }
        }
        let active = snapshot
            .active
            .filter(|position| *position < session.tabs.len())
            .or_else(|| session.tabs.len().checked_sub(1));
        if let Some(position) = active {
            session.activate(session.tabs[position].id);
        }
        session
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            tabs: self
                .tabs
                .iter()
                .map(|tab| TabSnapshot {
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                })
                .collect(),
            active: self.active.and_then(|id| self.position(id)),
        }
    }

    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    pub fn tab(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|tab| tab.id == id)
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

    /// Opens a tab on `url`. A tab that is not activated loads in the background.
    pub fn open(&mut self, url: impl Into<String>, placement: Placement, activate: bool) -> TabId {
        let (position, opener) = match placement {
            Placement::End => (self.tabs.len(), None),
            Placement::OpenedBy(opener) => match self.position(opener) {
                Some(opener_position) => {
                    let opened_already = self.tabs[opener_position + 1..]
                        .iter()
                        .take_while(|tab| tab.opener == Some(opener))
                        .count();
                    (opener_position + 1 + opened_already, Some(opener))
                }
                None => (self.tabs.len(), None),
            },
        };
        let id = self.insert(position, url.into(), opener, true);
        if activate {
            self.activate(id);
        }
        id
    }

    /// Closes a tab. When it was the active one, the tab that takes its place
    /// in the list becomes active, or the one before it when it was last.
    pub fn close(&mut self, id: TabId) {
        let Some(position) = self.position(id) else {
            return;
        };
        let tab = self.tabs.remove(position);
        self.closed.push(ClosedTab {
            url: tab.url,
            title: tab.title,
            position,
        });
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

    /// Brings back the tab closed last, where it was, and activates it.
    pub fn reopen_closed(&mut self) -> Option<TabId> {
        let closed = self.closed.pop()?;
        let position = closed.position.min(self.tabs.len());
        let id = self.insert(position, closed.url, None, true);
        if let Some(tab) = self.tab_mut(id) {
            tab.title = closed.title;
        }
        self.activate(id);
        Some(id)
    }

    /// Makes a tab the active one, waking it if it was asleep.
    pub fn activate(&mut self, id: TabId) {
        let Some(tab) = self.tab_mut(id) else {
            return;
        };
        if !tab.awake {
            tab.awake = true;
            tab.loading = tab.built_in().is_none();
        }
        self.active = Some(id);
    }

    /// Activates the tab after the active one, going around at the end.
    pub fn activate_next(&mut self) {
        self.activate_by_offset(1);
    }

    /// Activates the tab before the active one, going around at the start.
    pub fn activate_previous(&mut self) {
        self.activate_by_offset(self.tabs.len().saturating_sub(1));
    }

    fn activate_by_offset(&mut self, offset: usize) {
        let Some(position) = self.active.and_then(|id| self.position(id)) else {
            return;
        };
        let next = (position + offset) % self.tabs.len();
        self.activate(self.tabs[next].id);
    }

    /// Activates the tab at a position counted from 1. Does nothing when
    /// there is no tab there.
    pub fn activate_position(&mut self, position: usize) {
        let tab = position
            .checked_sub(1)
            .and_then(|index| self.tabs.get(index));
        if let Some(id) = tab.map(|tab| tab.id) {
            self.activate(id);
        }
    }

    pub fn activate_last(&mut self) {
        if let Some(id) = self.tabs.last().map(|tab| tab.id) {
            self.activate(id);
        }
    }

    /// Moves a tab to `position` among the tabs, counted from 0 as
    /// [`Self::position`] counts; past the last place is the last place. The
    /// other tabs keep their order, and the active tab stays the active one.
    pub fn move_to(&mut self, id: TabId, position: usize) {
        let Some(from) = self.position(id) else {
            return;
        };
        let tab = self.tabs.remove(from);
        self.tabs.insert(position.min(self.tabs.len()), tab);
    }

    /// Records that a tab was sent to a new address, before its page says so.
    ///
    /// Whether the tab loads is left to its page to say, when it has one:
    /// the engine may make nothing of an address.
    pub fn navigate(&mut self, id: TabId, url: impl Into<String>) {
        if let Some(tab) = self.tab_mut(id) {
            let had_page = tab.has_page();
            tab.url = url.into();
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

    fn tab_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|tab| tab.id == id)
    }

    fn insert(
        &mut self,
        position: usize,
        url: String,
        opener: Option<TabId>,
        awake: bool,
    ) -> TabId {
        self.last_id += 1;
        let id = TabId(self.last_id);
        self.tabs.insert(
            position,
            Tab {
                id,
                title: String::new(),
                opener,
                awake,
                loading: awake && BuiltIn::of(&url).is_none(),
                url,
                progress: 0.,
                can_go_back: false,
                can_go_forward: false,
                stopped: None,
                failed: None,
            },
        );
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

    #[test]
    fn a_snapshot_with_a_wrong_active_position_still_restores() {
        let snapshot = SessionSnapshot {
            tabs: vec![TabSnapshot {
                url: "a".into(),
                title: String::new(),
            }],
            active: Some(9),
        };
        assert_eq!(active_url(&Session::restore(snapshot)), Some("a"));
        assert_eq!(Session::restore(SessionSnapshot::default()).active(), None);
    }
}
