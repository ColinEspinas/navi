//! Tabs that go to sleep by themselves: an awake tab the user has not seen
//! for a while is put to sleep, and what its page held is given back. It
//! wakes as any asleep tab does, when the user goes to it.
//!
//! [`SleepClock`] keeps when each awake tab was last seen and says which
//! are due, and how long until the next one is, so that the browser looks
//! when there is something to find rather than every so often. Which tabs it
//! counts is [`may_sleep`]'s to say: the tab in view is not among them, and
//! one the user leaves is counted from then. What else keeps a tab awake
//! however long it is unseen (it plays sound, it films) is for the browser
//! to say: the clock asks.

use crate::{
    session::{Session, Tab, TabId},
    site_settings::SiteSettings,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};

/// How long an awake tab may go unseen before it is put to sleep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SleepAfter {
    /// A tab sleeps only when the user puts it to sleep.
    Never,
    HalfAnHour,
    #[default]
    AnHour,
    FourHours,
}

impl SleepAfter {
    pub const ALL: [SleepAfter; 4] = [
        SleepAfter::Never,
        SleepAfter::HalfAnHour,
        SleepAfter::AnHour,
        SleepAfter::FourHours,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SleepAfter::Never => "Never",
            SleepAfter::HalfAnHour => "30 min",
            SleepAfter::AnHour => "1 hour",
            SleepAfter::FourHours => "4 hours",
        }
    }

    /// How long that is: none for never.
    pub fn duration(self) -> Option<Duration> {
        const MINUTE: u64 = 60;
        match self {
            SleepAfter::Never => None,
            SleepAfter::HalfAnHour => Some(Duration::from_secs(30 * MINUTE)),
            SleepAfter::AnHour => Some(Duration::from_secs(60 * MINUTE)),
            SleepAfter::FourHours => Some(Duration::from_secs(240 * MINUTE)),
        }
    }
}

/// The tabs of a window that go to sleep when they go unseen: the awake
/// tabs on a site, in every space, but those in the page area of the space
/// shown, the active one and those of its split, which are seen all along.
/// The active tab of a space left is not seen until the space is shown
/// again. A built-in page holds nothing that sleep would give back. A peek
/// is not a tab: it has no sleep of its own, and stays over its tab when
/// that one sleeps. A tab of a site the user keeps awake, in `sites`, never
/// goes to sleep by itself.
pub fn may_sleep<'a>(
    session: &'a Session,
    sites: &'a SiteSettings,
) -> impl Iterator<Item = TabId> + 'a {
    let shown = session.shown_tabs();
    session
        .all_tabs()
        .filter(move |tab| {
            tab.has_page() && !shown.contains(&tab.id()) && !sites.kept_awake(tab.url())
        })
        .map(Tab::id)
}

/// When each awake tab was last seen.
#[derive(Clone, Debug, Default)]
pub struct SleepClock {
    seen: HashMap<TabId, Instant>,
}

impl SleepClock {
    /// Counts `tabs` and no others: a tab not counted yet is from `now`,
    /// as one the user just left, or that just woke or opened. The others
    /// are forgotten.
    pub fn follow(&mut self, tabs: impl IntoIterator<Item = TabId>, now: Instant) {
        let mut followed: HashMap<TabId, Instant> = tabs
            .into_iter()
            .map(|tab| (tab, self.seen.get(&tab).copied().unwrap_or(now)))
            .collect();
        std::mem::swap(&mut self.seen, &mut followed);
    }

    /// Whether `tab` is counted.
    pub fn counts(&self, tab: TabId) -> bool {
        self.seen.contains_key(&tab)
    }

    /// Whether `tab` is counted and unseen for `after` or longer at `now`.
    pub fn is_due(&self, tab: TabId, now: Instant, after: Duration) -> bool {
        self.seen
            .get(&tab)
            .is_some_and(|seen| now.saturating_duration_since(*seen) >= after)
    }

    /// The user saw `tab` at `at`: it is the one in view, or it was until
    /// then. A tab is counted from the last time it is told of.
    pub fn seen(&mut self, tab: TabId, at: Instant) {
        self.seen.insert(tab, at);
    }

    /// `tab` is asleep or closed: there is nothing to count for it until it
    /// is seen again.
    pub fn forget(&mut self, tab: TabId) {
        self.seen.remove(&tab);
    }

    /// The tabs unseen for `after` or longer at `now`, those `kept_awake`
    /// says nothing of, in the order they were last seen.
    pub fn due(
        &self,
        now: Instant,
        after: Duration,
        kept_awake: impl Fn(TabId) -> bool,
    ) -> Vec<TabId> {
        let mut due: Vec<(TabId, Instant)> = self
            .seen
            .iter()
            .filter(|(_, seen)| now.saturating_duration_since(**seen) >= after)
            .filter(|(tab, _)| !kept_awake(**tab))
            .map(|(tab, seen)| (*tab, *seen))
            .collect();
        due.sort_by_key(|(tab, seen)| (*seen, *tab));
        due.into_iter().map(|(tab, _)| tab).collect()
    }

    /// How long after `now` the next tab is due, counted for those not due
    /// yet: none when no tab is counted. A tab kept awake when it is due is
    /// due again at each look, so whoever keeps it awake says when to look
    /// again once it no longer is.
    pub fn next_due(&self, now: Instant, after: Duration) -> Option<Duration> {
        self.seen
            .values()
            .map(|seen| (*seen + after).saturating_duration_since(now))
            .filter(|left| !left.is_zero())
            .min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(3600);

    fn tab(number: u64) -> TabId {
        TabId::from_u64(number)
    }

    #[test]
    fn a_tab_unseen_long_enough_is_due_and_the_others_say_when_they_will_be() {
        let start = Instant::now();
        let mut clock = SleepClock::default();
        clock.seen(tab(1), start);
        clock.seen(tab(2), start + HOUR / 2);
        let none = |_| false;

        assert!(clock.due(start + HOUR / 2, HOUR, none).is_empty());
        assert_eq!(clock.next_due(start + HOUR / 2, HOUR), Some(HOUR / 2));

        let later = start + HOUR;
        assert_eq!(clock.due(later, HOUR, none), [tab(1)]);
        assert_eq!(clock.next_due(later, HOUR), Some(HOUR / 2));

        let much_later = start + 3 * HOUR;
        assert_eq!(clock.due(much_later, HOUR, none), [tab(1), tab(2)]);
        assert_eq!(clock.next_due(much_later, HOUR), None);
    }

    #[test]
    fn seeing_a_tab_again_counts_from_then_and_forgetting_it_stops_counting() {
        let start = Instant::now();
        let mut clock = SleepClock::default();
        clock.seen(tab(1), start);
        clock.seen(tab(1), start + HOUR);
        assert!(clock.due(start + HOUR, HOUR, |_| false).is_empty());
        clock.forget(tab(1));
        assert!(clock.due(start + 5 * HOUR, HOUR, |_| false).is_empty());
        assert_eq!(clock.next_due(start, HOUR), None);
    }

    #[test]
    fn a_tab_kept_awake_is_not_due() {
        let start = Instant::now();
        let mut clock = SleepClock::default();
        clock.seen(tab(1), start);
        clock.seen(tab(2), start);
        let playing = |tab: TabId| tab.as_u64() == 2;
        assert_eq!(clock.due(start + HOUR, HOUR, playing), [tab(1)]);
    }

    #[test]
    fn following_counts_new_tabs_from_now_keeps_the_others_and_forgets_the_rest() {
        let start = Instant::now();
        let mut clock = SleepClock::default();
        clock.follow([tab(1), tab(2)], start);
        clock.follow([tab(2), tab(3)], start + HOUR / 2);
        assert!(!clock.counts(tab(1)));
        // The tab counted already keeps its time; the new one is from then.
        assert_eq!(clock.due(start + HOUR, HOUR, |_| false), [tab(2)]);
        assert_eq!(clock.next_due(start + HOUR, HOUR), Some(HOUR / 2));
    }

    #[test]
    fn the_tabs_that_may_sleep_are_the_awake_ones_on_a_site_but_the_active_one() {
        use crate::{BuiltIn, Placement};
        let mut session = Session::new();
        let site = session.open("https://example.org/", Placement::End, true);
        let settings = session.open(BuiltIn::Settings.url(), Placement::End, true);
        let asleep = session.open("https://example.com/", Placement::End, true);
        session.put_to_sleep(asleep);
        let active = session.open("https://example.net/", Placement::End, true);
        let peek = session.peek(site, "https://example.edu/").expect("a peek");
        let may: Vec<TabId> = may_sleep(&session, &SiteSettings::default()).collect();
        assert_eq!(may, [site]);
        assert!(
            ![settings, asleep, active, peek]
                .iter()
                .any(|tab| may.contains(tab))
        );

        // Left, the active tab may sleep; the one gone to may not.
        session.activate(site);
        let may: Vec<TabId> = may_sleep(&session, &SiteSettings::default()).collect();
        assert_eq!(may, [active]);
    }

    #[test]
    fn the_tabs_of_a_site_kept_awake_never_sleep_by_themselves() {
        use crate::{Placement, site_settings::SiteChoices};
        let mut session = Session::new();
        let mail = session.open("https://mail.example.com/inbox", Placement::End, true);
        let other = session.open("https://example.org/", Placement::End, true);
        session.open("https://example.net/", Placement::End, true);
        let mut sites = SiteSettings::default();
        sites.set(
            "https://mail.example.com/",
            SiteChoices {
                keep_awake: true,
                ..SiteChoices::default()
            },
        );
        let may: Vec<TabId> = may_sleep(&session, &sites).collect();
        assert_eq!(may, [other]);
        assert!(!may.contains(&mail));
    }

    #[test]
    fn the_tabs_of_the_split_in_view_are_seen_and_do_not_sleep() {
        use crate::Placement;
        let mut session = Session::new();
        let left = session.open("https://example.org/", Placement::End, true);
        let right = session.open("https://example.com/", Placement::End, true);
        let other = session.open("https://example.net/", Placement::End, true);
        session.split(left, right);
        session.activate(right);
        assert_eq!(
            may_sleep(&session, &SiteSettings::default()).collect::<Vec<_>>(),
            [other]
        );
    }

    #[test]
    fn the_tabs_of_a_space_left_may_sleep_its_active_one_too() {
        use crate::{Placement, SpaceIcon};
        let mut session = Session::new();
        let here = session.open("https://example.org/", Placement::End, true);
        let space = session
            .add_space("Work", SpaceIcon::House, None)
            .expect("a space");
        let there = session.open("https://example.com/", Placement::End, true);
        session.move_to_space(there, space);
        // The tab moved is the active one of its space, which is not shown.
        assert_eq!(
            may_sleep(&session, &SiteSettings::default()).collect::<Vec<_>>(),
            [there]
        );

        // Shown, its space has it seen, and the one left does not.
        session.show_space(space);
        assert_eq!(
            may_sleep(&session, &SiteSettings::default()).collect::<Vec<_>>(),
            [here]
        );
    }

    #[test]
    fn a_tab_left_is_counted_from_when_it_was_left() {
        use crate::Placement;
        let start = Instant::now();
        let mut session = Session::new();
        let first = session.open("https://example.org/", Placement::End, true);
        let second = session.open("https://example.com/", Placement::End, false);
        let mut clock = SleepClock::default();
        clock.follow(may_sleep(&session, &SiteSettings::default()), start);
        // The first tab is in view for two hours, then left.
        session.activate(second);
        clock.follow(
            may_sleep(&session, &SiteSettings::default()),
            start + 2 * HOUR,
        );
        let none = |_| false;
        assert!(clock.due(start + 2 * HOUR, HOUR, none).is_empty());
        assert_eq!(clock.due(start + 3 * HOUR, HOUR, none), [first]);
    }

    #[test]
    fn never_has_no_duration_and_an_hour_is_the_default() {
        assert_eq!(SleepAfter::Never.duration(), None);
        assert_eq!(SleepAfter::default(), SleepAfter::AnHour);
        assert_eq!(SleepAfter::AnHour.duration(), Some(HOUR));
        for after in SleepAfter::ALL {
            let written = serde_json::to_string(&after).expect("written");
            let read: SleepAfter = serde_json::from_str(&written).expect("read");
            assert_eq!(read, after);
        }
    }
}
