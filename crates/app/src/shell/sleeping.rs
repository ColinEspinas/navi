//! The tabs of a window that go to sleep: by themselves, once the user has
//! not seen them for as long as the settings say, or when the user puts
//! one to sleep. A tab put to sleep has its page closed, which gives back
//! what the page held, and loads it again when it is gone to.
//!
//! The window counts how long each of its tabs goes unseen (see
//! [`sleep::may_sleep`]: the active tab is seen all along) and looks when
//! the next one is due, with a single timer, set again whenever what it
//! waits for changes: nothing runs every so often. The tabs of a site the
//! user keeps awake, in its settings or from a tab's menu, are not counted:
//! they sleep only when the user puts one to sleep.
//!
//! A tab that is due stays awake while:
//!
//! * its page films or listens: it uses the camera, the microphone, or
//!   records the screen, as the engine tells;
//! * its page downloads: a page that closes stops its downloads, and one
//!   kept for them is still there under the tab's name;
//! * its page waits on the user, for a dialog, a sign-in or a permission
//!   they have not seen yet;
//! * its page plays sound. One the window knows sounds stays awake without
//!   asking (see [`super::media`]); otherwise the page is asked at the
//!   moment its tab is due (see [`Engine::listen`]), and one that cannot be
//!   told about stays awake rather than be cut short;
//! * its page would have the user asked before it is left, having been
//!   given something they may lose. It is closed so that it says so instead
//!   of asking (see [`Engine::close_page_quietly`]), and stays as it was.
//!
//! A tab found kept awake as it is due is counted again from then, and
//! looked at again once it is due again: what keeps it awake may be over
//! by then. One that stops filming is counted from that moment.
//!
//! Private tabs sleep as the others do: what sites store for them is kept
//! while there is a private tab (see [`Engine::keep_private_storage`]), so
//! that one that wakes finds it as it was.
//!
//! [`Engine::listen`]: engine::Engine::listen
//! [`Engine::close_page_quietly`]: engine::Engine::close_page_quietly
//! [`Engine::keep_private_storage`]: engine::Engine::keep_private_storage

use super::Shell;
use browser_core::{
    Settings, Tab, TabId,
    sleep::{self, SleepClock},
};
use engine::Sound;
use gpui::{Context, Task, Window};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// How long a page has to say whether it plays sound. One that has not
/// said by then is taken to, and stays awake.
const ANSWER_WAIT: Duration = Duration::from_secs(10);

/// Who asked for a tab to sleep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// The tab went unseen for as long as the settings say.
    Unseen,
    /// The user, who is told when it cannot.
    ByUser,
    /// Not for sleep: the tab went unseen long enough to be archived.
    Archive,
}

/// What a window keeps to put its tabs to sleep.
#[derive(Default)]
pub(super) struct Sleeping {
    clock: SleepClock,
    /// The tabs whose page films or listens.
    capturing: HashSet<TabId>,
    /// The tabs whose page was asked whether it plays sound, and when.
    listening: HashMap<TabId, Instant>,
    /// The tabs whose page was asked to close for them to sleep, and who
    /// asked.
    closing: HashMap<TabId, Asked>,
    /// When the window looks next, and the timer that has it look.
    look: Option<(Instant, Task<()>)>,
}

impl Sleeping {
    /// Whether the page of `tab` is being asked about, or closed, for the
    /// tab to sleep.
    pub(super) fn in_question(&self, tab: TabId) -> bool {
        self.listening.contains_key(&tab) || self.closing.contains_key(&tab)
    }

    /// When the window is to look next, with tabs unseen for `after`
    /// before they sleep: when the next of them is due, or when a page
    /// asked whether it plays sound has had its time to say. None when
    /// there is nothing to wait for.
    fn next_look(&self, now: Instant, after: Option<Duration>) -> Option<Instant> {
        let due = after
            .and_then(|after| self.clock.next_due(now, after))
            .map(|left| now + left);
        let answers = self
            .listening
            .values()
            .map(|asked| *asked + ANSWER_WAIT)
            .min();
        due.into_iter().chain(answers).min()
    }

    /// Whether the page of `tab` is being asked whether it plays sound.
    pub(super) fn is_listening(&self, tab: TabId) -> bool {
        self.listening.contains_key(&tab)
    }

    /// The page of `tab` was asked whether it plays sound, for another
    /// reason than sleep: it has as long to say.
    pub(super) fn listen_for(&mut self, tab: TabId) {
        self.listening.insert(tab, Instant::now());
    }

    /// The page of `tab` was asked to close for the tab to be archived.
    pub(super) fn closing_for_archive(&mut self, tab: TabId) {
        self.closing.insert(tab, Asked::Archive);
    }

    /// Counts `tab` again from `now`, as one that was due and stays awake.
    fn seen_again(&mut self, tab: TabId, now: Instant) {
        if self.clock.counts(tab) {
            self.clock.seen(tab, now);
        }
    }
}

/// How long a tab may go unseen before it sleeps, as the settings say.
///
/// A debug build takes it in seconds from `BROWSER_SLEEP_AFTER`, when the
/// settings do not say never: tabs are seen going to sleep without waiting
/// for it.
pub(super) fn sleep_after(settings: &Settings) -> Option<Duration> {
    let after = settings.sleep_tabs_after.duration()?;
    #[cfg(debug_assertions)]
    if let Some(seconds) = std::env::var("BROWSER_SLEEP_AFTER")
        .ok()
        .and_then(|seconds| seconds.parse().ok())
    {
        return Some(Duration::from_secs(seconds));
    }
    Some(after)
}

impl Shell {
    /// Follows the session after it changed: the tabs that woke, opened, or
    /// were left are counted from now, and those asleep, closed or gone to
    /// are no longer. The window then looks when the next of them is due.
    pub(super) fn follow_sleep(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let sleeping = &mut self.sleeping;
        let sites = self.browser.read(cx).site_settings();
        sleeping
            .clock
            .follow(sleep::may_sleep(&self.session, sites), now);
        let session = &self.session;
        let has_page = |tab: &TabId| session.tab(*tab).is_some_and(Tab::has_working_page);
        sleeping.capturing.retain(has_page);
        // A tab gone to, or gone, needs no answer about its page.
        let counted = |tab: &TabId| sleeping.clock.counts(*tab);
        sleeping.listening.retain(|tab, _| counted(tab));
        // A page closing for its tab to sleep may close after the tab was
        // gone to: it is kept in mind until it says what it did.
        sleeping
            .closing
            .retain(|tab, _| session.tab(*tab).is_some_and(Tab::has_page));
        self.look_for_sleep(now, cx);
    }

    /// Has the window look when there is something to find: when the next
    /// tab is due, as the settings are now. The timer already set stays
    /// when it is for the same moment.
    pub(super) fn look_for_sleep(&mut self, now: Instant, cx: &mut Context<Self>) {
        let after = sleep_after(self.browser.read(cx).settings());
        let next = self.sleeping.next_look(now, after);
        if self.sleeping.look.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        let handle = self.handle;
        // The timer set before is dropped, and with it what it would do.
        self.sleeping.look = next.map(|at| {
            let wait = at.saturating_duration_since(now);
            let look = cx.spawn(async move |_, cx| {
                cx.background_executor().timer(wait).await;
                // The window may have closed meanwhile.
                let _ = handle.update(cx, |shell, window, cx| shell.look_for_sleepers(window, cx));
            });
            (at, look)
        });
    }

    /// Puts to sleep the tabs unseen for long enough that nothing keeps
    /// awake, once their pages said they play nothing.
    fn look_for_sleepers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = Instant::now();
        self.sleeping.look = None;
        // A page that did not say in time whether it plays sound is taken
        // to, and its tab stays awake.
        let unanswered: Vec<TabId> = self
            .sleeping
            .listening
            .iter()
            .filter(|(_, asked)| now.saturating_duration_since(**asked) >= ANSWER_WAIT)
            .map(|(tab, _)| *tab)
            .collect();
        for tab in unanswered {
            log::debug!("{tab:?} did not say whether it plays sound: it stays awake");
            self.sleeping.listening.remove(&tab);
            if self.asked_for_archive(tab) {
                self.kept_from_archive(tab);
            } else {
                self.sleeping.seen_again(tab, now);
            }
        }
        let mut slept = false;
        if let Some(after) = sleep_after(self.browser.read(cx).settings()) {
            let sleeping = &self.sleeping;
            let due = sleeping
                .clock
                .due(now, after, |tab| sleeping.in_question(tab));
            for tab in due {
                // Kept awake in another window since this one last
                // followed the session: no longer counted.
                if self.site_kept_awake(tab, cx) {
                    self.sleeping.clock.forget(tab);
                } else if self.kept_awake(tab) {
                    self.sleeping.seen_again(tab, now);
                } else if !self.session.tab(tab).is_some_and(Tab::has_working_page) {
                    // Nothing runs in the page to play or to lose: one that
                    // stopped working, or could not load.
                    self.session.put_to_sleep(tab);
                    slept = true;
                } else if self.pages.listen(tab) {
                    self.sleeping.listening.insert(tab, now);
                }
            }
        }
        if slept {
            self.settle(window, cx);
        } else {
            self.look_for_sleep(now, cx);
        }
    }

    /// Whether something keeps `tab` awake, however long it goes unseen,
    /// that is known without asking its page.
    pub(super) fn kept_awake(&self, tab: TabId) -> bool {
        self.sleeping.capturing.contains(&tab)
            || self.sounds(tab)
            || self.pages.is_downloading(tab)
            || self.waiting.iter().any(|waiting| waiting.tab == tab)
            || self.asking.iter().any(|asking| asking.tab == tab)
    }

    /// Whether the user keeps the site of `tab` awake.
    fn site_kept_awake(&self, tab: TabId, cx: &gpui::App) -> bool {
        self.session
            .tab(tab)
            .is_some_and(|tab| self.browser.read(cx).site_settings().kept_awake(tab.url()))
    }

    /// The engine found what plays in the page of `tab`. Silent, the page
    /// is closed for its tab to sleep, unless the tab was gone to since, or
    /// something else keeps it awake now.
    pub(super) fn sleep_heard(&mut self, tab: TabId, sound: Sound, cx: &mut Context<Self>) {
        if self.sleeping.listening.remove(&tab).is_none() {
            return;
        }
        if self.asked_for_archive(tab) {
            return self.archive_heard(tab, sound, cx);
        }
        let now = Instant::now();
        let after = sleep_after(self.browser.read(cx).settings());
        let still_due = after.is_some_and(|after| self.sleeping.clock.is_due(tab, now, after));
        if sound == Sound::Silent
            && still_due
            && !self.kept_awake(tab)
            && !self.site_kept_awake(tab, cx)
        {
            if self.pages.close_quietly(tab) {
                self.sleeping.closing.insert(tab, Asked::Unseen);
            }
        } else {
            log::debug!("{tab:?} stays awake: it is heard as {sound:?}");
            self.sleeping.seen_again(tab, now);
        }
    }

    /// The page of `tab` goes to another window: nothing is waited on here
    /// of it any more. Whether it films or listens goes with it, for
    /// [`Shell::capturing`] there.
    pub(super) fn sleep_let_go(&mut self, tab: TabId) -> bool {
        self.sleeping.listening.remove(&tab);
        self.sleeping.closing.remove(&tab);
        self.sleeping.capturing.remove(&tab)
    }

    /// The page of `tab` films or listens, or stopped. A tab that stops is
    /// counted from then.
    pub(super) fn capturing(&mut self, tab: TabId, capturing: bool) {
        if capturing {
            self.sleeping.capturing.insert(tab);
        } else if self.sleeping.capturing.remove(&tab) {
            self.sleeping.seen_again(tab, Instant::now());
        }
    }

    /// The page of `tab` closed. Whether it closed for its tab to sleep,
    /// which it then does: the tab stays, asleep. A tab gone to as its page
    /// closed wakes at once, and loads its page again.
    pub(super) fn fell_asleep(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.sleeping.closing.remove(&tab) {
            None => return false,
            Some(Asked::Archive) => {
                self.archive_tab(tab);
                return true;
            }
            Some(Asked::Unseen | Asked::ByUser) => {}
        }
        self.session.put_to_sleep(tab);
        if self.session.active_id() == Some(tab) {
            // The pages follow the session first: the one that closed is
            // gone from them, and another is opened.
            self.settle(window, cx);
            self.session.activate(tab);
        }
        true
    }

    /// The page of `tab` was closed for its tab to sleep, and stayed open:
    /// it would have had the user asked whether to leave it. The tab stays
    /// awake, and is counted from now. The user who asked is told.
    pub(super) fn stayed_awake(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(asked) = self.sleeping.closing.remove(&tab) else {
            return;
        };
        if asked == Asked::Archive {
            return self.kept_from_archive(tab);
        }
        self.sleeping.seen_again(tab, Instant::now());
        if asked == Asked::ByUser {
            self.tell_of_sleep("Tab stays awake: it has unsaved changes", cx);
        }
    }

    /// Puts `tab` to sleep, as the user asked. Another tab is gone to
    /// first when it is the active one: the one after it in its space, or
    /// the one before when it is the last. The only tab of its space, and a
    /// tab on a built-in page, which has nothing to give back, stay as they
    /// are.
    pub(super) fn put_tab_to_sleep(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(working) = self
            .session
            .all_tabs()
            .find(|candidate| candidate.id() == tab && candidate.has_page())
            .map(Tab::has_working_page)
        else {
            return;
        };
        if self.pages.is_downloading(tab) {
            return self.tell_of_sleep("Tab stays awake: it's downloading", cx);
        }
        // A tab beside the one in view would be seen as it sleeps: it
        // leaves its split first, the others staying together.
        self.session.leave_split_alone(tab);
        if self.session.active_id() == Some(tab) {
            let tabs = self.session.tabs();
            let at = tabs.iter().position(|candidate| candidate.id() == tab);
            let neighbour = at.and_then(|at| {
                tabs.get(at + 1)
                    .or_else(|| at.checked_sub(1).and_then(|before| tabs.get(before)))
            });
            let Some(neighbour) = neighbour.map(Tab::id) else {
                return;
            };
            self.session.activate(neighbour);
        }
        self.sleeping.listening.remove(&tab);
        if !working {
            self.session.put_to_sleep(tab);
        } else if self.pages.close_quietly(tab) {
            self.sleeping.closing.insert(tab, Asked::ByUser);
        }
    }

    /// Tells the user why a tab they put to sleep is not, over the page in
    /// view.
    fn tell_of_sleep(&mut self, text: &'static str, cx: &mut Context<Self>) {
        if let Some(in_view) = self.session.in_view_id() {
            self.tell(in_view, text, cx);
        }
    }
}
