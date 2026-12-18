//! What the user put aside, for all windows to find: the tabs saved under a
//! name, kept in the profile, and the normal windows closed while the
//! browser ran on, kept with the session until they are reopened. See
//! [`browser_core::saved_sessions`] and [`browser_core::closed_window`].

use super::{Browser, Restored, WindowKind};
use crate::profile::Profile;
use browser_core::{
    TabId,
    archive::Why,
    closed_window::{ClosedWindow, ClosedWindows},
    saved_sessions::{SavedSessionId, SavedSessions},
    session::LeftTab,
};
use gpui::{App, Context, Entity, TaskExt as _};

/// The saved sessions, and the normal windows closed while the browser ran.
pub(super) struct PutAside {
    sessions: SavedSessions,
    closed_windows: ClosedWindows,
}

impl PutAside {
    pub(super) fn open(profile: &Profile) -> Self {
        Self {
            sessions: profile.load_saved_sessions(),
            closed_windows: ClosedWindows::default(),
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

    /// The windows closed in the runs before, as the session kept them.
    pub(super) fn take_up_closed_windows(&mut self, closed: Vec<ClosedWindow>) {
        self.put_aside.closed_windows = ClosedWindows::of(closed);
    }

    /// A normal window closed while the browser runs on: it is kept to be
    /// reopened whole, and written with the session at once, so that the
    /// next start lists it too. With no normal window left, it is the one
    /// the next start opens, with its tabs or with the pinned tabs alone as
    /// the settings say. Past as many as are kept, the oldest one's tabs go
    /// to the archive, where every tab that left is found.
    pub fn keep_closed_window(&mut self, closed: ClosedWindow, cx: &mut Context<Self>) {
        log::info!("a window closed with {} tab(s)", closed.tab_count());
        if let Some(out) = self.put_aside.closed_windows.keep(closed) {
            let now = out.closed_at;
            for (space, tab) in out.tabs() {
                let left = LeftTab {
                    id: TabId::from_u64(0),
                    url: tab.url.clone(),
                    title: tab.title.clone(),
                    name: tab.name.clone(),
                    space: space.to_string(),
                };
                self.archive.keep(left, Why::Closed, now);
            }
            self.archive_changed();
        }
        self.write_session();
        cx.notify();
    }

    /// The normal windows closed while the browser ran, the last closed
    /// first.
    pub fn closed_windows(&self) -> impl Iterator<Item = &ClosedWindow> {
        self.put_aside.closed_windows.listed()
    }

    /// The normal window closed last.
    pub fn closed_window(&self) -> Option<&ClosedWindow> {
        self.put_aside.closed_windows.last()
    }

    /// What is saved of the closed windows, the last closed last.
    pub(super) fn closed_windows_saved(&self) -> Vec<ClosedWindow> {
        self.put_aside.closed_windows.to_vec()
    }

    /// Reopens the window closed `back` places from the last, 0 for the
    /// last, as it was and where it was: its own tabs, the space it showed,
    /// the pinned tab or favorite it was on unless another window has its
    /// page now, and opens `launch` in it. Gives `launch` back when there is
    /// none to reopen.
    pub fn reopen_closed_window(
        this: &Entity<Self>,
        back: usize,
        launch: Vec<String>,
        cx: &mut App,
    ) -> Result<(), Vec<String>> {
        let taken = this.update(cx, |browser, _| {
            let shared = browser.shared()?.clone();
            let closed = browser.put_aside.closed_windows.take(back)?;
            let held: Vec<TabId> = browser.together.held().collect();
            let placement = closed.placement().cloned();
            let session = closed.reopened(&shared, browser.tab_ids(), &held);
            Some(Restored {
                session,
                placement,
                greets: false,
            })
        });
        let Some(restored) = taken else {
            return Err(launch);
        };
        super::open_window_with(this, WindowKind::Normal, launch, Some(restored), cx)
            .detach_and_log_err(cx);
        this.read(cx).write_session();
        Ok(())
    }
}
