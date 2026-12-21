//! The windows closed while the browser runs on, kept to be reopened whole.
//!
//! A window closed while another stays open is kept here with its own
//! tabs, the space it showed, its splits, its active tab in each space and
//! its place on the screen, and comes back so. Its pinned tabs and
//! favorites are not kept with it: they are every window's, and stay. Ten
//! closed windows are kept, saved with the session: one pushed past them
//! has its tabs put in the archive, so that none is lost unseen. A private
//! window, a mini window and an app's window are never kept: nothing of
//! them is.
//!
//! What was closed last comes back first: the window's own last closed tab
//! or the last closed window, whichever closed last ([`next_to_reopen`]).

use crate::{
    Session, TabId, TabIds,
    saved_sessions::tab_count_words,
    session::{Shared, TabSnapshot, WindowPlacement, WindowSnapshot},
};
use serde::{Deserialize, Serialize};

/// How many closed windows are kept.
pub const CLOSED_WINDOWS_KEPT: usize = 10;

/// A window as it was when it closed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClosedWindow {
    /// Its own tabs, the space it showed and where it was.
    #[serde(flatten)]
    pub window: WindowSnapshot,
    /// When it closed, in seconds since the Unix epoch.
    #[serde(default)]
    pub closed_at: u64,
}

impl ClosedWindow {
    /// What is kept of the window of `session`, which was at `placement` on
    /// the screen, closed at `now`. `None` for a private window, of which
    /// nothing is, and for a window with no tab of its own: nothing of it
    /// is lost, the pinned tabs and the favorites staying.
    pub fn of(session: &Session, placement: Option<WindowPlacement>, now: u64) -> Option<Self> {
        if session.is_private() {
            return None;
        }
        let mut window = session.window_snapshot();
        if window.tab_count() == 0 {
            return None;
        }
        window.window = placement;
        Some(Self {
            window,
            closed_at: now,
        })
    }

    /// How many tabs of its own it had.
    pub fn tab_count(&self) -> usize {
        self.window.tab_count()
    }

    /// What it is listed as among what was closed: "Window · 3 tabs".
    pub fn label(&self) -> String {
        format!("Window · {}", tab_count_words(self.tab_count()))
    }

    /// The names of the spaces it had tabs of its own in, as a list of them
    /// says them: "Home, Work". With none, the name of the space it showed.
    pub fn spaces(&self) -> String {
        let spaces = &self.window.spaces;
        let with_tabs: Vec<&str> = spaces
            .iter()
            .filter(|space| !space.tabs.is_empty())
            .map(|space| space.name.as_str())
            .collect();
        match with_tabs.is_empty() {
            false => with_tabs.join(", "),
            true => spaces
                .get(self.window.shown)
                .map(|space| space.name.clone())
                .unwrap_or_default(),
        }
    }

    /// Where it was on the screen.
    pub fn placement(&self) -> Option<&WindowPlacement> {
        self.window.window.as_ref()
    }

    /// Its own tabs, each with the name of the space it was in.
    pub fn tabs(&self) -> impl Iterator<Item = (&str, &TabSnapshot)> {
        self.window
            .spaces
            .iter()
            .flat_map(|space| space.tabs.iter().map(|tab| (space.name.as_str(), tab)))
    }

    /// Its session as it was, with the shared part `shared` as it is now,
    /// its tabs named from `ids`. A pinned tab or a favorite it had active
    /// that another window holds now, one of `held_elsewhere`, is not taken
    /// from there.
    pub fn reopened(self, shared: &Shared, ids: TabIds, held_elsewhere: &[TabId]) -> Session {
        Session::restore_window(shared, self.window, ids, true, held_elsewhere)
    }
}

/// The windows closed while the browser ran, the last closed last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClosedWindows {
    closed: Vec<ClosedWindow>,
}

impl ClosedWindows {
    /// The windows `closed`, the last closed last, as a session saved them.
    pub fn of(mut closed: Vec<ClosedWindow>) -> Self {
        closed.retain(|window| window.tab_count() > 0);
        let past = closed.len().saturating_sub(CLOSED_WINDOWS_KEPT);
        closed.drain(..past);
        Self { closed }
    }

    /// Keeps `closed`, closed last. Tells the window it pushed out, the
    /// oldest, once there are more than are kept: its tabs are the
    /// caller's to put in the archive.
    pub fn keep(&mut self, closed: ClosedWindow) -> Option<ClosedWindow> {
        self.closed.push(closed);
        (self.closed.len() > CLOSED_WINDOWS_KEPT).then(|| self.closed.remove(0))
    }

    /// The closed windows, the last closed first.
    pub fn listed(&self) -> impl Iterator<Item = &ClosedWindow> {
        self.closed.iter().rev()
    }

    /// The window closed last.
    pub fn last(&self) -> Option<&ClosedWindow> {
        self.closed.last()
    }

    /// Takes the window `back` places from the last closed, 0 for the last,
    /// to be reopened.
    pub fn take(&mut self, back: usize) -> Option<ClosedWindow> {
        let at = self.closed.len().checked_sub(back + 1)?;
        Some(self.closed.remove(at))
    }

    pub fn is_empty(&self) -> bool {
        self.closed.is_empty()
    }

    /// The closed windows, the last closed last, to be saved.
    pub fn to_vec(&self) -> Vec<ClosedWindow> {
        self.closed.clone()
    }
}

/// What `Ctrl+Shift+T` reopens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopen {
    /// The window's own last closed tab.
    Tab,
    /// The last closed window.
    Window,
    /// Nothing was closed.
    Nothing,
}

/// What was closed last, of the window's last closed tab, closed at `tab`,
/// and the last closed window, closed at `window`, each in seconds since
/// the Unix epoch when there is one. Closed in the same second, the window
/// is: it holds more to lose.
pub fn next_to_reopen(tab: Option<u64>, window: Option<u64>) -> Reopen {
    match (tab, window) {
        (Some(tab), Some(window)) if tab > window => Reopen::Tab,
        (_, Some(_)) => Reopen::Window,
        (Some(_), None) => Reopen::Tab,
        (None, None) => Reopen::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Placement;

    fn closed(url: &str, at: u64) -> ClosedWindow {
        let mut session = Session::new();
        session.open(url, Placement::End, true);
        ClosedWindow::of(&session, None, at).expect("kept")
    }

    #[test]
    fn a_private_window_is_never_kept() {
        let mut private = Session::private(TabIds::new());
        private.open("https://a.example/", Placement::End, true);
        assert_eq!(ClosedWindow::of(&private, None, 1_000), None);
    }

    #[test]
    fn a_window_with_no_tab_of_its_own_is_not_kept() {
        let mut session = Session::new();
        let pinned = session.open("https://pinned.example/", Placement::End, true);
        session.pin(pinned);
        assert_eq!(ClosedWindow::of(&session, None, 1_000), None);
    }

    #[test]
    fn several_tabs_are_said_so() {
        let mut session = Session::new();
        session.open("https://a.example/", Placement::End, true);
        session.open("https://b.example/", Placement::End, true);
        let closed = ClosedWindow::of(&session, None, 1_000).expect("kept");
        assert_eq!(closed.label(), "Window · 2 tabs");
        assert_eq!(closed.spaces(), "Space 1");
    }

    #[test]
    fn ctrl_shift_t_reopens_what_was_closed_last_tab_or_window() {
        assert_eq!(next_to_reopen(Some(20), Some(10)), Reopen::Tab);
        assert_eq!(next_to_reopen(Some(10), Some(20)), Reopen::Window);
        assert_eq!(next_to_reopen(Some(10), Some(10)), Reopen::Window);
        assert_eq!(next_to_reopen(Some(10), None), Reopen::Tab);
        assert_eq!(next_to_reopen(None, Some(10)), Reopen::Window);
        assert_eq!(next_to_reopen(None, None), Reopen::Nothing);
    }

    #[test]
    fn the_eleventh_closed_window_sends_the_oldest_to_the_archive() {
        let mut windows = ClosedWindows::default();
        for at in 0..CLOSED_WINDOWS_KEPT as u64 {
            let url = format!("https://{at}.example/");
            assert_eq!(windows.keep(closed(&url, at)), None);
        }
        let out = windows
            .keep(closed("https://last.example/", 99))
            .expect("the oldest goes");
        let tabs: Vec<&str> = out.tabs().map(|(_, tab)| tab.url.as_str()).collect();
        assert_eq!(tabs, ["https://0.example/"]);
        assert_eq!(windows.listed().count(), CLOSED_WINDOWS_KEPT);
        assert_eq!(windows.last().map(|last| last.closed_at), Some(99));
    }

    #[test]
    fn a_closed_tab_is_dated_once_told() {
        let mut session = Session::new();
        let tab = session.open("https://a.example/", Placement::End, true);
        session.open("https://b.example/", Placement::End, true);
        assert_eq!(session.last_closed_at(50), None);
        session.close(tab);
        // Not told yet: it closed just now.
        assert_eq!(session.last_closed_at(50), Some(50));
        session.date_closed(10);
        session.date_closed(20);
        assert_eq!(session.last_closed_at(50), Some(10));
    }

    #[test]
    fn a_closed_window_is_taken_by_its_place_from_the_last() {
        let mut windows = ClosedWindows::default();
        windows.keep(closed("https://a.example/", 1));
        windows.keep(closed("https://b.example/", 2));
        let taken = windows.take(1).expect("there");
        assert_eq!(taken.closed_at, 1);
        assert_eq!(windows.listed().count(), 1);
        assert_eq!(windows.take(1), None);
    }
}
