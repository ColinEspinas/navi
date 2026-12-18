//! The tabs of a window that go to the archive: by themselves, once the
//! user has not gone to them for as long as the settings say, and those
//! the user closes. See [`browser_core::archive`].
//!
//! Each tab of the window is counted as seen while it is in view
//! ([`Session::note_seen`]), and the window looks when the next one is
//! due, with a single timer, as it does for sleep. A tab that is due is
//! kept for the same reasons a tab is kept awake (see [`super::sleeping`]):
//! its page films or listens, downloads, waits on the user, plays sound,
//! or holds what the user typed and would lose. Such a tab is counted
//! again from then. Pinned tabs, favorites, private tabs and the tab each
//! space has in view are never archived.
//!
//! [`Session::note_seen`]: browser_core::Session::note_seen

use super::{Shell, now};
use browser_core::{
    Settings, Tab, TabId,
    archive::{self, Why},
};
use engine::Sound;
use gpui::{Context, Task, Window};
use std::{collections::HashSet, time::Duration};

/// What a window keeps to archive its tabs.
#[derive(Default)]
pub(super) struct Archiving {
    /// The tabs whose page was asked whether it plays sound, for the tab
    /// to be archived.
    asked: HashSet<TabId>,
    /// The tabs closed because they went unseen, until the archive keeps
    /// them as such.
    unseen: HashSet<TabId>,
    /// When the window looks next, in seconds since the Unix epoch, and the
    /// timer that has it look.
    look: Option<(u64, Task<()>)>,
}

/// How long a tab may go unseen before it is archived, in seconds, as the
/// settings say.
///
/// A debug build takes it in seconds from `BROWSER_ARCHIVE_AFTER`, when the
/// settings do not say never: tabs are seen going to the archive without
/// waiting for it.
fn archive_after(settings: &Settings) -> Option<u64> {
    let after = settings.archive_tabs_after.seconds()?;
    #[cfg(debug_assertions)]
    if let Some(seconds) = std::env::var("BROWSER_ARCHIVE_AFTER")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
    {
        return Some(seconds);
    }
    Some(after)
}

impl Shell {
    /// Follows the session after it changed: the tabs in view are counted
    /// as seen, those that left are kept in the archive, and the window
    /// looks when the next tab is due.
    pub(super) fn follow_archive(&mut self, cx: &mut Context<Self>) {
        let now = now();
        self.session.note_seen(now);
        let left = self.session.take_left();
        let unseen = &mut self.archiving.unseen;
        if !left.is_empty() {
            self.browser.update(cx, |browser, cx| {
                browser.change_archive(
                    |archive| {
                        for tab in left {
                            let why = match unseen.remove(&tab.id) {
                                true => Why::Unseen,
                                false => Why::Closed,
                            };
                            archive.keep(tab, why, now);
                        }
                    },
                    cx,
                )
            });
        }
        // A tab gone to, or gone, needs no answer about its page.
        let sleeping = &self.sleeping;
        self.archiving
            .asked
            .retain(|tab| sleeping.is_listening(*tab));
        self.look_for_archive(now, cx);
    }

    /// Has the window look when the next tab is due, as the settings are
    /// now. The timer already set stays when it is for the same moment.
    fn look_for_archive(&mut self, now: u64, cx: &mut Context<Self>) {
        let next = archive_after(self.browser.read(cx).settings()).and_then(|after| {
            let asked = &self.archiving.asked;
            let due_now = archive::due(&self.session, now, after)
                .into_iter()
                .any(|tab| !asked.contains(&tab));
            match due_now {
                true => Some(now),
                false => archive::next_due(&self.session, now, after).map(|left| now + left),
            }
        });
        if self.archiving.look.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        let handle = self.handle;
        self.archiving.look = next.map(|at| {
            let wait = Duration::from_secs(at.saturating_sub(now));
            let look = cx.spawn(async move |_, cx| {
                cx.background_executor().timer(wait).await;
                // The window may have closed meanwhile.
                let _ = handle.update(cx, |shell, window, cx| shell.look_for_archived(window, cx));
            });
            (at, look)
        });
    }

    /// Archives the tabs unseen for long enough that nothing keeps, once
    /// their pages said they play nothing.
    fn look_for_archived(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.archiving.look = None;
        let now = now();
        let mut archived = false;
        if let Some(after) = archive_after(self.browser.read(cx).settings()) {
            let due: Vec<TabId> = archive::due(&self.session, now, after)
                .into_iter()
                .filter(|tab| !self.archiving.asked.contains(tab))
                .filter(|tab| !self.sleeping.in_question(*tab))
                .collect();
            for tab in due {
                if self.kept_awake(tab) {
                    self.session.mark_seen(tab, now);
                } else if !self.session.tab(tab).is_some_and(Tab::has_working_page) {
                    // Nothing runs in the page to play or to lose: one
                    // asleep, one that stopped working or could not load.
                    self.archive_tab(tab);
                    archived = true;
                } else if self.pages.listen(tab) {
                    self.sleeping.listen_for(tab);
                    self.archiving.asked.insert(tab);
                } else {
                    // A page that cannot be asked is not cut short.
                    self.session.mark_seen(tab, now);
                }
            }
        }
        if archived {
            self.settle(window, cx);
        } else {
            self.look_for_archive(now, cx);
        }
    }

    /// Whether `tab`'s page was asked whether it plays sound for the tab to
    /// be archived: it is no longer.
    pub(super) fn asked_for_archive(&mut self, tab: TabId) -> bool {
        self.archiving.asked.remove(&tab)
    }

    /// The engine found what plays in the page of `tab`, asked for the tab
    /// to be archived. Silent, the page is closed, and the tab archived
    /// once it is, unless the tab was gone to since or something else keeps
    /// it now. Otherwise it is counted again from now.
    pub(super) fn archive_heard(&mut self, tab: TabId, sound: Sound, cx: &mut Context<Self>) {
        let now = now();
        let still_due = archive_after(self.browser.read(cx).settings())
            .is_some_and(|after| archive::due(&self.session, now, after).contains(&tab));
        if sound == Sound::Silent && still_due && !self.kept_awake(tab) {
            if self.pages.close_quietly(tab) {
                self.sleeping.closing_for_archive(tab);
            }
        } else {
            log::debug!("{tab:?} is not archived: it is heard as {sound:?}");
            self.session.mark_seen(tab, now);
        }
    }

    /// Closes `tab`, which went unseen for long enough: the archive keeps
    /// it as such.
    pub(super) fn archive_tab(&mut self, tab: TabId) {
        log::debug!("{tab:?} goes to the archive");
        self.archiving.unseen.insert(tab);
        self.session.close(tab);
    }

    /// The page of `tab`, closed for it to be archived, stayed open: it
    /// would have had the user asked whether to leave it. The tab stays,
    /// counted from now.
    pub(super) fn kept_from_archive(&mut self, tab: TabId) {
        self.session.mark_seen(tab, now());
    }
}
