//! The user's notes as the running browser holds them: one list for the
//! whole profile, which every window shows and writes in, kept in
//! `notes.json` (see [`browser_core::notes`]).
//!
//! What is typed is written to the file at most half a second after it
//! was typed, while the user goes on typing, and again as the browser
//! ends: a crash loses that half second at most. The file is replaced in
//! one step ([`browser_core::store::save`]), so a crash while it is written
//! leaves the notes as they were saved before. A file that cannot be read
//! is set aside, never written over: if it cannot be moved, the notes of
//! this run are not written at all.

use crate::profile::Profile;
use browser_core::{
    notes::{Millis, Notes},
    store,
};
use gpui::{Context, Task};
use std::{path::PathBuf, time::Duration};

/// How long after a change the notes are written, at most.
const SAVE_WITHIN: Duration = Duration::from_millis(500);

pub struct NotesStore {
    notes: Notes,
    path: PathBuf,
    /// The notes changed since they were last written.
    unsaved: bool,
    /// Writes them once the time is up, while there is something to write.
    saving: Option<Task<()>>,
    /// The file holds notes that could not be read nor be set aside: it is
    /// left alone.
    held: bool,
}

impl NotesStore {
    pub fn open(profile: &Profile) -> Self {
        let notes = profile.load_notes();
        Self {
            held: notes.is_none(),
            notes: notes.unwrap_or_default(),
            path: profile.notes_path(),
            unsaved: false,
            saving: None,
        }
    }

    pub fn notes(&self) -> &Notes {
        &self.notes
    }

    /// Changes the notes as `change` does, given the time it is, and gives
    /// back what it says. They are written soon after.
    pub fn change<R>(
        &mut self,
        change: impl FnOnce(&mut Notes, Millis) -> R,
        cx: &mut Context<Self>,
    ) -> R {
        let said = change(&mut self.notes, now());
        self.unsaved = true;
        // A change while one waits to be written is written with it: the
        // wait does not start again, so typing on never puts it off.
        if self.saving.is_none() {
            self.saving = Some(cx.spawn(async move |notes, cx| {
                cx.background_executor().timer(SAVE_WITHIN).await;
                let _ = notes.update(cx, |notes, _| {
                    notes.saving = None;
                    notes.save_now();
                });
            }));
        }
        cx.notify();
        said
    }

    /// Writes the notes to the profile now, if they changed. One that
    /// fails is tried again at the next change, and as the browser ends.
    pub fn save_now(&mut self) {
        if !self.unsaved {
            return;
        }
        if self.held {
            log::error!("the notes are not saved: their file could not be read nor set aside");
            return;
        }
        match store::save(&self.path, &self.notes) {
            Ok(()) => self.unsaved = false,
            Err(error) => log::error!("the notes could not be saved: {error:#}"),
        }
    }
}

/// The time it is, in milliseconds since the Unix epoch.
fn now() -> Millis {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as Millis)
}
