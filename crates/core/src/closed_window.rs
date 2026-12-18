//! A window closed while the browser runs on, kept to be reopened whole.
//!
//! The main window is the one window whose tabs are kept: closed while
//! another window stays open, a private one or a mini window, it is kept
//! here with its spaces and their tabs as they were, and comes back so,
//! whatever the settings say of the tabs a start brings back. Its session
//! is the profile's too: should the browser quit before it is reopened,
//! the next start brings it back as after any quit, as they say. A private
//! window, a mini window and an app's window are never kept: nothing of
//! them is.

use crate::{Session, saved_sessions::tab_count_words, session::SessionSnapshot};

/// The main window as it was when it closed.
#[derive(Clone, Debug, PartialEq)]
pub struct ClosedWindow {
    /// Its session, all its tabs in it.
    pub snapshot: SessionSnapshot,
    /// When it closed, in seconds since the Unix epoch.
    pub closed_at: u64,
}

impl ClosedWindow {
    /// What is kept of the window of `session`, closed at `now`. `None` for
    /// a private window, of which nothing is.
    pub fn of(session: &Session, now: u64) -> Option<Self> {
        if session.is_private() {
            return None;
        }
        Some(Self {
            snapshot: session.snapshot(),
            closed_at: now,
        })
    }

    /// How many tabs its spaces held, pinned ones too.
    pub fn tab_count(&self) -> usize {
        self.snapshot
            .spaces
            .iter()
            .map(|space| space.tabs.len())
            .sum()
    }

    /// What it is listed as among what was closed: "Window · 3 tabs".
    pub fn label(&self) -> String {
        format!("Window · {}", tab_count_words(self.tab_count()))
    }

    /// The names of its spaces, as a list of them says them: "Home, Work".
    pub fn spaces(&self) -> String {
        self.snapshot
            .spaces
            .iter()
            .map(|space| space.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Its session as it was, every tab of it, its tabs named from `ids`.
    pub fn reopened(self, ids: crate::TabIds) -> Session {
        Session::restore_from(self.snapshot, ids)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Placement, SpaceIcon};

    #[test]
    fn a_closed_window_comes_back_with_all_its_tabs() {
        let mut session = Session::new();
        let pinned = session.open("https://pinned.example/", Placement::End, true);
        session.pin(pinned);
        session.open("https://a.example/", Placement::End, true);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        session.show_space(work);
        session.open("https://b.example/", Placement::End, true);
        let closed = ClosedWindow::of(&session, 1_000).expect("kept");
        assert_eq!(closed.tab_count(), 3);
        assert_eq!(closed.label(), "Window · 3 tabs");
        assert_eq!(closed.spaces(), "Home, Work");
        let back = closed.reopened(crate::TabIds::new());
        assert_eq!(back.spaces().len(), 2);
        assert_eq!(back.shown_space().name(), "Work");
        assert_eq!(back.spaces()[0].tabs().len(), 2);
        assert_eq!(
            back.active().map(|tab| tab.url()),
            Some("https://b.example/")
        );
    }

    #[test]
    fn a_private_window_is_never_kept() {
        let mut private = Session::private(crate::TabIds::new());
        private.open("https://a.example/", Placement::End, true);
        assert_eq!(ClosedWindow::of(&private, 1_000), None);
    }

    #[test]
    fn one_tab_is_said_so() {
        let mut session = Session::new();
        session.open("https://a.example/", Placement::End, true);
        let closed = ClosedWindow::of(&session, 1_000).expect("kept");
        assert_eq!(closed.label(), "Window · 1 tab");
    }
}
