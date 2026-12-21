//! Closing the browser, with a say for its pages.
//!
//! A page may hold what the user has not saved, and says so when it is
//! about to be closed. Closing the browser closes every page, so each is
//! asked first, as it is when its tab alone is closed: one with nothing to
//! say closes at once, and one with something to lose has the user asked.
//! The browser goes when the last page asked has closed.
//!
//! The engine has one way to ask a page: closing it unless the user would
//! rather stay. So the pages that agreed are closed by the time the user
//! answers for the one that did not. Should they stay, the tabs of the
//! closed pages are still there, asleep: their pages load again when the
//! user goes to them. That is why a page closed for this leaves its tab,
//! where a page closed on its own takes its tab with it.

use browser_core::TabId;
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

/// How long a page asked to close may take before the browser goes without
/// it. Chromium itself gives a page half a second to say whether it would
/// rather stay, then half a second to put itself away, and goes on without
/// an answer: this is past both, for a page whose closing is never told.
pub const PAGES_CLOSE_WITHIN: Duration = Duration::from_secs(2);

/// What became of a page that closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// Nobody asked it to close because the browser was closing: a script
    /// did, or the user closed its tab. The tab goes with it.
    OnItsOwn,
    /// It was asked because the browser was closing. Its tab is kept.
    Kept,
    /// As [`Closed::Kept`], and it was the last one waited on: the browser
    /// may go.
    Last,
}

/// The pages asked to close because the browser was asked to.
#[derive(Debug, Default)]
pub struct Quitting {
    /// The tabs whose pages have not closed yet, nor been stayed on.
    waiting: HashSet<TabId>,
    /// The user stayed on a page: the browser stays too.
    called_off: bool,
    /// Since when the pages are waited on with nothing for the user to
    /// answer.
    since: Option<Instant>,
}

impl Quitting {
    /// The browser is asked to close, and the pages of these tabs were
    /// asked in turn. Asked again after the user stayed, it is closing
    /// again.
    pub fn ask(&mut self, asked: impl IntoIterator<Item = TabId>) {
        self.waiting.extend(asked);
        self.called_off = false;
        self.since = None;
    }

    /// Whether the pages waited on had long enough by `now`. While the user
    /// is asked something by one of them, no time passes: the question is
    /// theirs to answer when they please.
    pub fn waited_enough(&mut self, now: Instant, user_is_asked: bool) -> bool {
        let since = *self.since.get_or_insert(now);
        if user_is_asked {
            self.since = Some(now);
            return false;
        }
        self.is_waiting() && now.duration_since(since) >= PAGES_CLOSE_WITHIN
    }

    /// Whether the browser is closing, and waits on a page to do so.
    pub fn is_waiting(&self) -> bool {
        !self.called_off && !self.waiting.is_empty()
    }

    /// Whether the page of `tab` was asked, and has neither closed nor been
    /// stayed on.
    pub fn waits_on(&self, tab: TabId) -> bool {
        self.waiting.contains(&tab)
    }

    /// The page of `tab` closed.
    pub fn closed(&mut self, tab: TabId) -> Closed {
        if !self.waiting.remove(&tab) {
            return Closed::OnItsOwn;
        }
        if self.waiting.is_empty() && !self.called_off {
            Closed::Last
        } else {
            Closed::Kept
        }
    }

    /// The user would rather stay on the page of `tab`. If it was asked
    /// because the browser was closing, the browser stays: the pages still
    /// to close leave their tabs all the same.
    pub fn stayed(&mut self, tab: TabId) {
        if self.waiting.remove(&tab) {
            self.called_off = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64) -> TabId {
        TabId::from_u64(id)
    }

    #[test]
    fn the_browser_goes_when_the_last_page_asked_has_closed() {
        let mut quitting = Quitting::default();
        assert!(!quitting.is_waiting());
        quitting.ask([tab(1), tab(2)]);
        assert!(quitting.is_waiting() && quitting.waits_on(tab(1)));
        assert_eq!(quitting.closed(tab(1)), Closed::Kept);
        assert_eq!(quitting.closed(tab(2)), Closed::Last);
        assert!(!quitting.is_waiting());
    }

    #[test]
    fn a_page_nobody_asked_takes_its_tab_with_it() {
        let mut quitting = Quitting::default();
        assert_eq!(quitting.closed(tab(1)), Closed::OnItsOwn);
        quitting.ask([tab(1)]);
        assert_eq!(quitting.closed(tab(2)), Closed::OnItsOwn);
        // Nor is a page asked twice heard twice.
        assert_eq!(quitting.closed(tab(1)), Closed::Last);
        assert_eq!(quitting.closed(tab(1)), Closed::OnItsOwn);
    }

    #[test]
    fn staying_on_a_page_keeps_the_browser_and_the_tabs_of_the_pages_that_close() {
        let mut quitting = Quitting::default();
        quitting.ask([tab(1), tab(2), tab(3)]);
        assert_eq!(quitting.closed(tab(1)), Closed::Kept);
        quitting.stayed(tab(2));
        assert!(!quitting.is_waiting());
        // The page that closes after that was asked for a browser that
        // stays: its tab does too, and the browser with it.
        assert_eq!(quitting.closed(tab(3)), Closed::Kept);
    }

    #[test]
    fn staying_on_a_page_that_was_not_asked_changes_nothing() {
        let mut quitting = Quitting::default();
        quitting.ask([tab(1)]);
        quitting.stayed(tab(2));
        assert!(quitting.is_waiting());
        assert_eq!(quitting.closed(tab(1)), Closed::Last);
    }

    #[test]
    fn a_page_that_never_closes_is_waited_on_for_a_while_only() {
        let start = Instant::now();
        let mut quitting = Quitting::default();
        quitting.ask([tab(1)]);
        assert!(!quitting.waited_enough(start, false));
        assert!(!quitting.waited_enough(start + PAGES_CLOSE_WITHIN / 2, false));
        assert!(quitting.waited_enough(start + PAGES_CLOSE_WITHIN, false));
        // One that stayed is not waited on, nor one that closed.
        quitting.stayed(tab(1));
        assert!(!quitting.waited_enough(start + PAGES_CLOSE_WITHIN * 2, false));
        // Asked again, the pages have as long again.
        quitting.ask([tab(1)]);
        assert!(!quitting.waited_enough(start + PAGES_CLOSE_WITHIN * 3, false));
    }

    #[test]
    fn a_question_to_the_user_has_all_the_time_it_takes() {
        let start = Instant::now();
        let mut quitting = Quitting::default();
        quitting.ask([tab(1)]);
        assert!(!quitting.waited_enough(start, false));
        let answered = start + PAGES_CLOSE_WITHIN * 100;
        assert!(!quitting.waited_enough(answered, true));
        // Answered, the page has the time it had to close.
        assert!(!quitting.waited_enough(answered + PAGES_CLOSE_WITHIN / 2, false));
        assert!(quitting.waited_enough(answered + PAGES_CLOSE_WITHIN, false));
    }

    #[test]
    fn asked_again_after_staying_the_browser_closes_again() {
        let mut quitting = Quitting::default();
        quitting.ask([tab(1), tab(2)]);
        quitting.stayed(tab(1));
        quitting.ask([tab(1)]);
        assert!(quitting.is_waiting());
        assert_eq!(quitting.closed(tab(2)), Closed::Kept);
        assert_eq!(quitting.closed(tab(1)), Closed::Last);
    }
}
