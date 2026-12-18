//! The archive: where tabs go when they leave, to be found again.
//!
//! A tab the user has not gone to for as long as the settings say is
//! closed by itself and kept here, as Arc archives the tabs of its spaces.
//! Which tabs are due is [`due`]'s to say, from when each was last seen
//! ([`crate::Tab::seen_at`]): never a pinned tab, a favorite, a private tab,
//! nor the tab a space has in view. What else keeps a tab (it plays sound,
//! it downloads, it holds typed text) is for the browser to say, as it is
//! for sleep: see [`crate::sleep`].
//!
//! The tabs the user closes are kept here too, marked so: the archive is
//! where every tab that left is found, for a while. It keeps a month of
//! them, and no more than [`KEPT_MOST`]; clearing the history clears it.

use crate::{
    TabId,
    calendar::Clock,
    session::{LeftTab, Session},
};
use serde::{Deserialize, Serialize};

/// How long a tab is kept in the archive, in seconds: thirty days.
pub const KEPT_FOR: u64 = 30 * DAY;
/// How many tabs the archive keeps at most: the oldest go first.
pub const KEPT_MOST: usize = 500;

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;

/// How long a tab may go unseen before it is archived.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ArchiveAfter {
    /// Tabs leave only when the user closes them.
    Never,
    HalfADay,
    ADay,
    /// What a new profile starts with: a tab forgotten for a week is one
    /// the user would have closed, and it is still there to bring back.
    #[default]
    AWeek,
    AMonth,
}

impl ArchiveAfter {
    pub const ALL: [ArchiveAfter; 5] = [
        ArchiveAfter::Never,
        ArchiveAfter::HalfADay,
        ArchiveAfter::ADay,
        ArchiveAfter::AWeek,
        ArchiveAfter::AMonth,
    ];

    /// What a profile from before tabs were archived has: they stay as
    /// the user left them until the user says otherwise.
    pub fn for_existing_profiles() -> Self {
        ArchiveAfter::Never
    }

    pub fn label(self) -> &'static str {
        match self {
            ArchiveAfter::Never => "Never",
            ArchiveAfter::HalfADay => "12 hours",
            ArchiveAfter::ADay => "1 day",
            ArchiveAfter::AWeek => "1 week",
            ArchiveAfter::AMonth => "1 month",
        }
    }

    /// How long that is, in seconds: none for never.
    pub fn seconds(self) -> Option<u64> {
        match self {
            ArchiveAfter::Never => None,
            ArchiveAfter::HalfADay => Some(12 * HOUR),
            ArchiveAfter::ADay => Some(DAY),
            ArchiveAfter::AWeek => Some(7 * DAY),
            ArchiveAfter::AMonth => Some(30 * DAY),
        }
    }
}

/// Whether `tab` is one the archive may close: a tab of a space that is
/// not pinned, not private, and not in view in any space, the one shown or
/// another. A favorite is of no space and is never archived.
fn may_archive(session: &Session, tab: TabId) -> bool {
    let in_view = session
        .spaces()
        .iter()
        .any(|space| space.active_id() == Some(tab))
        || session.shown_tabs().contains(&tab);
    let Some(found) = session.tab(tab) else {
        return false;
    };
    !in_view
        && !found.is_pinned()
        && !found.is_favorite()
        && !found.is_private()
        && session.space_of(tab).is_some()
}

/// The tabs unseen for `after` seconds or longer at `now`, that the
/// archive may close, the longest unseen first. A tab not counted yet is
/// not due: it is counted from when it is first noted (see
/// [`Session::note_seen`]). A private session has none.
pub fn due(session: &Session, now: u64, after: u64) -> Vec<TabId> {
    if session.is_private() {
        return Vec::new();
    }
    let mut due: Vec<(u64, TabId)> = session
        .spaces()
        .iter()
        .flat_map(|space| space.tabs())
        .filter_map(|tab| Some((tab.seen_at()?, tab.id())))
        .filter(|(seen, _)| now.saturating_sub(*seen) >= after)
        .filter(|(_, tab)| may_archive(session, *tab))
        .collect();
    due.sort();
    due.into_iter().map(|(_, tab)| tab).collect()
}

/// How many seconds after `now` the next tab the archive may close is due,
/// counted for those not due yet: none when there is none to wait for.
pub fn next_due(session: &Session, now: u64, after: u64) -> Option<u64> {
    if session.is_private() {
        return None;
    }
    session
        .spaces()
        .iter()
        .flat_map(|space| space.tabs())
        .filter(|tab| may_archive(session, tab.id()))
        .filter_map(|tab| tab.seen_at())
        .map(|seen| (seen + after).saturating_sub(now))
        .filter(|left| *left > 0)
        .min()
}

/// Whether a tab on `url` is worth keeping: a page of a site or a file. A
/// built-in page, or one that went nowhere, is not.
pub fn worth_keeping(url: &str) -> bool {
    let url = url.trim().to_ascii_lowercase();
    ["http://", "https://", "file://"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
}

/// Why a tab is in the archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// It went unseen for as long as the settings say.
    Unseen,
    /// The user closed it.
    Closed,
}

/// A tab kept in the archive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchivedTab {
    /// Tells it from the others, for as long as it is kept.
    pub id: u64,
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// The name the user gave the tab: it is listed by it, and has it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab_name: Option<String>,
    /// The name of the space it was in: it goes back there.
    #[serde(default)]
    pub space: String,
    /// When it left, in seconds since the Unix epoch.
    pub at: u64,
    pub why: Why,
}

impl ArchivedTab {
    /// What to call it: the name the user gave it, its title, or its
    /// address when it had neither.
    pub fn name(&self) -> &str {
        if let Some(name) = self.tab_name.as_deref() {
            return name;
        }
        match self.title.trim() {
            "" => crate::address::display(&self.url),
            title => title,
        }
    }

    /// Whether it is one of those the user looks for with `query`: every
    /// word of it is in its name, its title, its address or its space's
    /// name.
    pub fn matches(&self, query: &str) -> bool {
        let named = self.tab_name.as_deref().unwrap_or_default();
        let within = format!("{named} {} {} {}", self.title, self.url, self.space).to_lowercase();
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| within.contains(word))
    }
}

/// The tabs that left, the last one first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Archive {
    #[serde(default)]
    tabs: Vec<ArchivedTab>,
}

/// The archived tabs of one day, as a list shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Day<'a> {
    /// The day, counted as [`Clock::today`] counts.
    pub day: i64,
    pub tabs: Vec<&'a ArchivedTab>,
}

impl Archive {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every tab kept, the last that left first.
    pub fn tabs(&self) -> &[ArchivedTab] {
        &self.tabs
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    /// Keeps `left`, which left at `now` for `why`, unless it is not worth
    /// keeping. What is older than the archive keeps, or more than it keeps,
    /// goes.
    pub fn keep(&mut self, left: LeftTab, why: Why, now: u64) {
        if !worth_keeping(&left.url) {
            return;
        }
        let id = self.tabs.iter().map(|tab| tab.id).max().unwrap_or(0) + 1;
        self.tabs.insert(
            0,
            ArchivedTab {
                id,
                url: left.url,
                title: left.title,
                tab_name: left.name,
                space: left.space,
                at: now,
                why,
            },
        );
        self.prune(now);
    }

    /// Lets go of what is older than the archive keeps, and of the oldest
    /// past as many as it keeps. Says whether anything went.
    pub fn prune(&mut self, now: u64) -> bool {
        let before = self.tabs.len();
        self.tabs
            .retain(|tab| now.saturating_sub(tab.at) < KEPT_FOR);
        self.tabs.truncate(KEPT_MOST);
        self.tabs.len() != before
    }

    /// Takes the tab `id` out of the archive, as it is brought back or
    /// forgotten, and gives it.
    pub fn take(&mut self, id: u64) -> Option<ArchivedTab> {
        let at = self.tabs.iter().position(|tab| tab.id == id)?;
        Some(self.tabs.remove(at))
    }

    /// Forgets every tab.
    pub fn clear(&mut self) {
        self.tabs.clear();
    }

    /// Forgets the tabs that left since `since`, in seconds since the Unix
    /// epoch, or every tab when it is `None`. Tells how many went.
    pub fn forget_since(&mut self, since: Option<u64>) -> usize {
        let before = self.tabs.len();
        self.tabs
            .retain(|tab| !crate::clearing::is_within(tab.at, since));
        before - self.tabs.len()
    }

    /// Forgets the tabs that were on a page of `site`. Tells how many went.
    pub fn forget_site(&mut self, site: &str) -> usize {
        let before = self.tabs.len();
        self.tabs
            .retain(|tab| !crate::clearing::is_of_site(&tab.url, site));
        before - self.tabs.len()
    }

    /// The tabs `query` finds, by the day they left on where the user is,
    /// the last day first and the last tab first in each.
    pub fn days(&self, query: &str, clock: &Clock) -> Vec<Day<'_>> {
        let mut days: Vec<Day<'_>> = Vec::new();
        for tab in self.tabs.iter().filter(|tab| tab.matches(query)) {
            let day = clock.day_of(tab.at);
            match days.last_mut() {
                Some(last) if last.day == day => last.tabs.push(tab),
                _ => days.push(Day {
                    day,
                    tabs: vec![tab],
                }),
            }
        }
        days
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Placement, SpaceIcon};

    const NOW: u64 = 1_797_456_600;

    fn left(url: &str) -> LeftTab {
        LeftTab {
            id: TabId::from_u64(1),
            url: url.into(),
            title: format!("Title of {url}"),
            name: None,
            space: "Home".into(),
        }
    }

    /// A session with a tab on each of `urls`, the last one in view, each
    /// counted as seen `ago` seconds before [`NOW`].
    fn session_seen(urls: &[&str], ago: u64) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let tabs = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        session.note_seen(NOW - ago);
        (session, tabs)
    }

    #[test]
    fn a_tab_unseen_for_long_enough_is_due_and_the_others_say_when_they_will_be() {
        let (mut session, tabs) = session_seen(&["https://a.example/", "https://b.example/"], 0);
        // The tab in view is seen all along; the other is not.
        session.note_seen(NOW);
        assert!(due(&session, NOW, DAY).is_empty());
        assert_eq!(next_due(&session, NOW, DAY), Some(DAY));
        assert_eq!(due(&session, NOW + DAY, DAY), [tabs[0]]);
        // Seen again, it is counted from then.
        session.activate(tabs[0]);
        session.note_seen(NOW + DAY);
        session.activate(tabs[1]);
        session.note_seen(NOW + DAY + 1);
        assert!(due(&session, NOW + DAY, DAY).is_empty());
        assert_eq!(due(&session, NOW + 2 * DAY + 1, DAY), [tabs[0]]);
    }

    #[test]
    fn a_tab_in_view_pinned_a_favorite_or_private_is_never_due() {
        let (mut session, tabs) = session_seen(
            &[
                "https://pinned.example/",
                "https://fav.example/",
                "https://other.example/",
                "https://active.example/",
            ],
            2 * DAY,
        );
        session.pin(tabs[0]);
        session.add_favorite(tabs[1], None);
        let private = session.open_private("https://private.example/", Placement::End, false);
        session.note_seen(NOW - 2 * DAY);
        assert_eq!(session.active_id(), Some(tabs[3]));
        assert_eq!(due(&session, NOW, DAY), [tabs[2]]);
        assert!(!due(&session, NOW, DAY).contains(&private));
    }

    #[test]
    fn the_tab_another_space_has_in_view_is_never_due() {
        let (mut session, tabs) = session_seen(&["https://a.example/", "https://b.example/"], 0);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        session.move_to_space(tabs[0], work);
        // It is the active tab of Work, which is not shown.
        assert_eq!(due(&session, NOW + 5 * DAY, DAY), []);
        assert_eq!(next_due(&session, NOW, DAY), None);
    }

    #[test]
    fn a_tab_not_counted_yet_is_not_due_until_it_is() {
        let mut session = Session::new();
        session.open("https://a.example/", Placement::End, true);
        let other = session.open("https://b.example/", Placement::End, false);
        assert!(due(&session, NOW, 1).is_empty());
        session.note_seen(NOW);
        assert_eq!(due(&session, NOW + 1, 1), [other]);
    }

    #[test]
    fn the_tabs_seen_last_are_saved_and_a_tab_from_before_is_counted_anew() {
        let (session, _) = session_seen(&["https://a.example/", "https://b.example/"], DAY);
        let saved = session.snapshot();
        assert_eq!(saved.spaces[0].tabs[0].seen_at, Some(NOW - DAY));
        let back = Session::restore(saved);
        assert_eq!(back.tabs()[0].seen_at(), Some(NOW - DAY));
        assert_eq!(due(&back, NOW, DAY), [back.tabs()[0].id()]);
        // A tab saved before tabs were counted is counted from its return.
        let mut older = back.snapshot();
        older.spaces[0].tabs[0].seen_at = None;
        let mut back = Session::restore(older);
        assert!(due(&back, NOW, DAY).is_empty());
        back.note_seen(NOW);
        assert_eq!(back.tabs()[0].seen_at(), Some(NOW));
    }

    #[test]
    fn a_private_session_archives_nothing() {
        let mut session = Session::private(crate::TabIds::new());
        session.open("https://a.example/", Placement::End, true);
        session.open("https://b.example/", Placement::End, false);
        session.note_seen(NOW - 5 * DAY);
        assert!(due(&session, NOW, DAY).is_empty());
        assert_eq!(next_due(&session, NOW, DAY), None);
    }

    #[test]
    fn the_archive_keeps_pages_of_sites_the_last_first_for_a_month_at_most() {
        let mut archive = Archive::new();
        archive.keep(left("https://a.example/"), Why::Unseen, NOW - 31 * DAY);
        archive.keep(left("about:newtab"), Why::Closed, NOW);
        archive.keep(left("https://b.example/"), Why::Closed, NOW - DAY);
        // The tab of 31 days ago went as the next came.
        assert_eq!(archive.len(), 1);
        archive.keep(left("https://c.example/"), Why::Unseen, NOW);
        let urls: Vec<&str> = archive.tabs().iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(urls, ["https://c.example/", "https://b.example/"]);
        assert!(!archive.prune(NOW));
        assert!(archive.prune(NOW + 30 * DAY));
        assert!(archive.is_empty());
    }

    #[test]
    fn clearing_a_span_forgets_the_tabs_that_left_in_it() {
        let mut archive = Archive::new();
        archive.keep(left("https://a.example/"), Why::Closed, NOW - 2 * DAY);
        archive.keep(left("https://b.example/"), Why::Unseen, NOW - 600);
        archive.keep(left("https://www.a.example/other"), Why::Closed, NOW);
        assert_eq!(archive.forget_since(Some(NOW - 3600)), 2);
        let urls: Vec<&str> = archive.tabs().iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(urls, ["https://a.example/"]);
        assert_eq!(archive.forget_since(None), 1);
        assert!(archive.is_empty());
    }

    #[test]
    fn forgetting_a_site_forgets_its_tabs_alone() {
        let mut archive = Archive::new();
        archive.keep(left("https://a.example/"), Why::Closed, NOW);
        archive.keep(left("https://b.example/"), Why::Closed, NOW);
        archive.keep(left("https://www.a.example/other"), Why::Closed, NOW);
        assert_eq!(archive.forget_site("a.example"), 2);
        assert_eq!(archive.tabs()[0].url, "https://b.example/");
    }

    #[test]
    fn the_archive_keeps_as_many_tabs_as_it_may() {
        let mut archive = Archive::new();
        for at in 0..KEPT_MOST as u64 + 10 {
            archive.keep(
                left(&format!("https://{at}.example/")),
                Why::Closed,
                NOW + at,
            );
        }
        assert_eq!(archive.len(), KEPT_MOST);
        assert_eq!(
            archive.tabs()[0].url,
            format!("https://{}.example/", KEPT_MOST + 9)
        );
    }

    #[test]
    fn a_tab_is_taken_out_by_its_id_and_found_by_its_words() {
        let mut archive = Archive::new();
        archive.keep(left("https://a.example/docs"), Why::Closed, NOW);
        archive.keep(left("https://b.example/"), Why::Unseen, NOW);
        let ids: Vec<u64> = archive.tabs().iter().map(|tab| tab.id).collect();
        assert_ne!(ids[0], ids[1]);
        assert!(archive.tabs()[1].matches("A.EXAMPLE docs"));
        assert!(archive.tabs()[1].matches("home"));
        assert!(!archive.tabs()[1].matches("b.example"));
        let taken = archive.take(ids[1]).expect("a tab");
        assert_eq!(taken.url, "https://a.example/docs");
        assert_eq!(archive.take(ids[1]), None);
        archive.clear();
        assert!(archive.is_empty());
    }

    #[test]
    fn the_archive_lists_its_tabs_by_day_the_last_first() {
        let clock = Clock {
            now: NOW,
            utc_offset: 0,
        };
        let mut archive = Archive::new();
        archive.keep(left("https://old.example/"), Why::Unseen, NOW - 2 * DAY);
        archive.keep(left("https://yesterday.example/"), Why::Closed, NOW - DAY);
        archive.keep(left("https://today.example/"), Why::Closed, NOW - 60);
        archive.keep(left("https://now.example/"), Why::Unseen, NOW);
        let days = archive.days("", &clock);
        let shape: Vec<(i64, usize)> = days.iter().map(|day| (day.day, day.tabs.len())).collect();
        let today = clock.today();
        assert_eq!(shape, [(today, 2), (today - 1, 1), (today - 2, 1)]);
        assert_eq!(days[0].tabs[0].url, "https://now.example/");
        assert_eq!(archive.days("yesterday", &clock).len(), 1);
    }

    #[test]
    fn a_new_profile_archives_after_a_week_and_one_from_before_never() {
        assert_eq!(ArchiveAfter::default(), ArchiveAfter::AWeek);
        assert_eq!(ArchiveAfter::for_existing_profiles(), ArchiveAfter::Never);
        assert_eq!(ArchiveAfter::Never.seconds(), None);
        assert_eq!(ArchiveAfter::ADay.seconds(), Some(DAY));
        for after in ArchiveAfter::ALL {
            let written = serde_json::to_string(&after).expect("written");
            let read: ArchiveAfter = serde_json::from_str(&written).expect("read");
            assert_eq!(read, after);
            assert!(!after.label().is_empty());
        }
    }

    #[test]
    fn a_tab_the_user_named_keeps_its_name_in_the_archive_and_back() {
        let mut session = Session::new();
        let named = session.open("https://a.example/", Placement::End, true);
        session.open("https://b.example/", Placement::End, false);
        session.rename_tab(named, "Reading");
        session.close(named);
        let mut archive = Archive::new();
        for left in session.take_left() {
            archive.keep(left, Why::Closed, NOW);
        }
        let kept = &archive.tabs()[0];
        assert_eq!(kept.name(), "Reading");
        assert!(kept.matches("reading"));
        let json = serde_json::to_string(&archive).expect("written");
        let read: Archive = serde_json::from_str(&json).expect("read");
        assert_eq!(read, archive);
        let kept = archive.tabs()[0].clone();
        let back = session.bring_back_left(
            &kept.url,
            &kept.title,
            kept.tab_name.as_deref(),
            &kept.space,
        );
        assert_eq!(
            session.tab(back).and_then(|tab| tab.name()),
            Some("Reading")
        );
    }

    #[test]
    fn the_archive_is_saved_and_read_back() {
        let mut archive = Archive::new();
        archive.keep(left("https://a.example/"), Why::Unseen, NOW);
        let json = serde_json::to_string(&archive).expect("written");
        let read: Archive = serde_json::from_str(&json).expect("read");
        assert_eq!(read, archive);
        let empty: Archive = serde_json::from_str("{}").expect("read");
        assert!(empty.is_empty());
    }
}
