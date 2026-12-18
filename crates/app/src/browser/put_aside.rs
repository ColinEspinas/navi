//! What the user put aside, for all windows to find: the tabs saved under a
//! name, kept in the profile, and the main window closed while the browser
//! runs on, kept until it is reopened. See
//! [`browser_core::saved_sessions`] and [`browser_core::closed_window`].

use super::{Browser, WindowKind};
use crate::profile::Profile;
use browser_core::{
    closed_window::ClosedWindow,
    saved_sessions::{SavedSessionId, SavedSessions},
    session::{SessionSnapshot, Shared},
};
use gpui::Context;

/// The saved sessions, and the main window closed last.
pub(super) struct PutAside {
    sessions: SavedSessions,
    /// The main window closed last, and the part it shared with the
    /// windows it can be reopened beside.
    closed_window: Option<(ClosedWindow, Shared)>,
}

impl PutAside {
    pub(super) fn open(profile: &Profile) -> Self {
        Self {
            sessions: profile.load_saved_sessions(),
            closed_window: None,
        }
    }
}

impl Browser {
    /// The tabs the user saved under a name.
    pub fn saved_sessions(&self) -> &SavedSessions {
        &self.put_aside.sessions
    }

    /// Changes the saved sessions as `change` does, writes them to the
    /// profile at once, and gives back what it says. They change seldom,
    /// and each change is one the user made and expects kept. Every window
    /// draws them again.
    pub fn change_saved_sessions<R>(
        &mut self,
        change: impl FnOnce(&mut SavedSessions) -> R,
        cx: &mut Context<Self>,
    ) -> R {
        let said = change(&mut self.put_aside.sessions);
        self.profile.save_saved_sessions(&self.put_aside.sessions);
        cx.notify();
        said
    }

    /// Deletes the saved session `id`.
    pub fn delete_saved_session(&mut self, id: SavedSessionId, cx: &mut Context<Self>) {
        self.change_saved_sessions(|sessions| sessions.delete(id), cx);
    }

    /// The main window closed while another window stays open: it is kept
    /// to be reopened whole, in place of one kept before. It is written to
    /// the profile as the session at once: the browser may quit from the
    /// window left, and the next start then brings it back as a quit from
    /// the main window would, with its tabs or with its pinned tabs alone
    /// as the settings say. Only within this run does it come back whole
    /// whatever they say.
    pub fn keep_closed_window(
        &mut self,
        closed: ClosedWindow,
        shared: Shared,
        cx: &mut Context<Self>,
    ) {
        log::info!("the main window closed with {} tab(s)", closed.tab_count());
        let saved = SessionSnapshot::of_windows(&shared, &[], vec![closed.clone()]);
        self.profile.save_session_snapshot(&saved);
        self.put_aside.closed_window = Some((closed, shared));
        cx.notify();
    }

    /// The main window closed while the browser runs on, while no other is
    /// open in its place.
    pub fn closed_window(&self) -> Option<&ClosedWindow> {
        self.put_aside
            .closed_window
            .as_ref()
            .map(|(closed, _)| closed)
            .filter(|_| self.front_window().is_none())
    }

    /// Takes the main window closed last, for the main window that opens
    /// now to come back as it was, whatever the settings say of the tabs a
    /// start brings back: it is the same run.
    pub fn take_closed_window(&mut self) -> Option<(ClosedWindow, Shared)> {
        self.put_aside.closed_window.take()
    }

    /// Opens the main window closed last, as it was: `false` when there is
    /// none to open, or a main window is open already.
    pub fn reopen_closed_window(this: &gpui::Entity<Self>, cx: &mut gpui::App) -> bool {
        if this.read(cx).closed_window().is_none() {
            return false;
        }
        super::open_window(this, WindowKind::Normal, Vec::new(), cx);
        true
    }
}
