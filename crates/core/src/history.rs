//! The pages the user has visited, kept on their machine to complete what
//! they type.

use crate::{
    address,
    calendar::{Clock, Period},
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// How many addresses are remembered. The least useful are forgotten first.
const ENTRIES_KEPT: usize = 5000;

/// How many visits to the pages of a site make its name one to complete: a
/// site come across once does not take the place of a search for a word its
/// name starts with.
const VISITS_TO_COMPLETE: u32 = 2;

/// Seconds since the Unix epoch.
pub type Timestamp = u64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Visited {
    pub url: String,
    #[serde(default)]
    pub title: String,
    pub visits: u32,
    pub last_visit: Timestamp,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    entries: Vec<Visited>,
}

impl History {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Records that a page was loaded. Only web pages are remembered.
    pub fn record_visit(&mut self, url: &str, now: Timestamp) {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return;
        }
        match self.entries.iter_mut().find(|entry| entry.url == url) {
            Some(entry) => {
                entry.visits = entry.visits.saturating_add(1);
                entry.last_visit = now;
            }
            None => self.entries.push(Visited {
                url: url.to_string(),
                title: String::new(),
                visits: 1,
                last_visit: now,
            }),
        }
        if self.entries.len() > ENTRIES_KEPT {
            self.forget_least_useful(now);
        }
    }

    /// Takes in pages visited in another browser. A page known already
    /// adds their visits to its own, and keeps the later of the last
    /// visits and a title it lacked. Only web pages are taken, and with
    /// more than are remembered the least useful are forgotten. Tells how
    /// many pages were taken in.
    pub fn take_in(&mut self, visited: Vec<Visited>, now: Timestamp) -> usize {
        let mut taken = 0;
        for page in visited {
            if !(page.url.starts_with("https://") || page.url.starts_with("http://")) {
                continue;
            }
            taken += 1;
            match self.entries.iter_mut().find(|entry| entry.url == page.url) {
                Some(entry) => {
                    entry.visits = entry.visits.saturating_add(page.visits);
                    entry.last_visit = entry.last_visit.max(page.last_visit);
                    if entry.title.is_empty() {
                        entry.title = page.title;
                    }
                }
                None => self.entries.push(Visited {
                    visits: page.visits.max(1),
                    ..page
                }),
            }
        }
        if self.entries.len() > ENTRIES_KEPT {
            self.forget_least_useful(now);
        }
        taken
    }

    /// Records the title of a visited page, once it is known.
    pub fn record_title(&mut self, url: &str, title: &str) {
        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.url == url) {
            entry.title = title.to_string();
        }
    }

    /// The visited pages that match what is typed, best first. Without a
    /// query, the pages the user goes to most.
    pub fn matching(&self, query: &str, now: Timestamp, limit: usize) -> Vec<&Visited> {
        let query = query.trim().to_lowercase();
        let mut scored: Vec<(f64, &Visited)> = self
            .entries
            .iter()
            .filter_map(|entry| {
                let relevance = relevance(entry, &query)?;
                Some((relevance * usefulness(entry, now), entry))
            })
            .collect();
        scored.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        scored
            .into_iter()
            .take(limit)
            .map(|(_, entry)| entry)
            .collect()
    }

    /// The sites the user goes to most, best first: for each, the page of it
    /// they go to most.
    pub fn top_sites(&self, now: Timestamp, limit: usize) -> Vec<&Visited> {
        let mut entries: Vec<&Visited> = self.entries.iter().collect();
        entries.sort_by(|a, b| usefulness(b, now).total_cmp(&usefulness(a, now)));
        let mut sites = HashSet::new();
        entries
            .into_iter()
            .filter(|entry| sites.insert(address::site_of(&entry.url)))
            .take(limit)
            .collect()
    }

    /// The page that says where the site is whose name `start` begins, the
    /// one the user goes to most among the sites gone to more than once.
    /// The name is the host without its `www.`, and `start` is in lower
    /// case. Only pages on `scheme` count when it is given. `None` when no
    /// name begins so, and when `start` is the whole name of a site: it
    /// says where to go, and a longer name is another place.
    pub fn site_starting(
        &self,
        start: &str,
        scheme: Option<&str>,
        now: Timestamp,
    ) -> Option<&Visited> {
        struct Site<'a> {
            usefulness: f64,
            visits: u32,
            /// The page gone to most, and how much.
            page: (f64, &'a Visited),
        }
        if start.is_empty() {
            return None;
        }
        let mut sites: HashMap<&str, Site> = HashMap::new();
        for entry in &self.entries {
            let site = address::site_of(&entry.url);
            if !site.starts_with(start) {
                continue;
            }
            if scheme.is_some_and(|scheme| entry.url.split("://").next() != Some(scheme)) {
                continue;
            }
            if site == start {
                return None;
            }
            let usefulness = usefulness(entry, now);
            let known = sites.entry(site).or_insert(Site {
                usefulness: 0.,
                visits: 0,
                page: (usefulness, entry),
            });
            known.usefulness += usefulness;
            known.visits = known.visits.saturating_add(entry.visits);
            if usefulness > known.page.0 {
                known.page = (usefulness, entry);
            }
        }
        sites
            .into_iter()
            .filter(|(_, site)| site.visits >= VISITS_TO_COMPLETE)
            // Two as useful: the first by name, whichever the map gave first.
            .max_by(|(a_name, a), (b_name, b)| {
                a.usefulness
                    .total_cmp(&b.usefulness)
                    .then_with(|| b_name.cmp(a_name))
            })
            .map(|(_, site)| site.page.1)
    }

    /// The pages visited in `period` that `query` names, the last visited
    /// first: every word of the query must be in the page's title or address.
    /// Without a query, all of the period's pages.
    pub fn visited(&self, query: &str, period: Period, clock: &Clock) -> Vec<&Visited> {
        let query = query.to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let mut visited: Vec<&Visited> = self
            .entries
            .iter()
            .filter(|entry| clock.is_in(entry.last_visit, period))
            .filter(|entry| {
                let title = entry.title.to_lowercase();
                let shown = address::display(&entry.url).to_lowercase();
                words
                    .iter()
                    .all(|word| title.contains(word) || shown.contains(word))
            })
            .collect();
        visited.sort_by_key(|entry| std::cmp::Reverse(entry.last_visit));
        visited
    }

    /// Forgets one page: its visits and its title. Visited again, it is
    /// remembered as new.
    pub fn forget(&mut self, url: &str) {
        self.entries.retain(|entry| entry.url != url);
    }

    /// Forgets every page.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Every page remembered, in no particular order.
    pub fn entries(&self) -> impl Iterator<Item = &Visited> {
        self.entries.iter()
    }

    /// Forgets the pages last visited since `since`, in seconds since the
    /// Unix epoch, or every page when it is `None`. A page visited before
    /// and again since goes whole: only its last visit is known. Tells how
    /// many went.
    pub fn forget_since(&mut self, since: Option<u64>) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !crate::clearing::is_within(entry.last_visit, since));
        before - self.entries.len()
    }

    /// Forgets every page of `site`. Tells how many went.
    pub fn forget_site(&mut self, site: &str) -> usize {
        let before = self.entries.len();
        self.entries
            .retain(|entry| !crate::clearing::is_of_site(&entry.url, site));
        before - self.entries.len()
    }

    fn forget_least_useful(&mut self, now: Timestamp) {
        self.entries
            .sort_by(|a, b| usefulness(b, now).total_cmp(&usefulness(a, now)));
        self.entries.truncate(ENTRIES_KEPT * 9 / 10);
    }
}

/// How well an entry answers the typed text. `None` when it does not.
fn relevance(entry: &Visited, query: &str) -> Option<f64> {
    if query.is_empty() {
        return Some(1.);
    }
    let shown = address::display(&entry.url).to_lowercase();
    if shown.starts_with(query) {
        // What the user would type to get there.
        return Some(4.);
    }
    let after_a_separator = |text: &str| {
        text.match_indices(query).any(|(at, _)| {
            text[..at]
                .chars()
                .next_back()
                .is_none_or(|before| !before.is_alphanumeric())
        })
    };
    let title = entry.title.to_lowercase();
    if after_a_separator(&shown) || after_a_separator(&title) {
        return Some(2.);
    }
    (shown.contains(query) || title.contains(query)).then_some(1.)
}

/// How much the user goes to a page: more for more visits, less as the last
/// one gets older. A visit counts half after a week.
fn usefulness(entry: &Visited, now: Timestamp) -> f64 {
    const HALF_LIFE_SECONDS: f64 = 7. * 24. * 3600.;
    let age = now.saturating_sub(entry.last_visit) as f64;
    let freshness = 0.5f64.powf(age / HALF_LIFE_SECONDS);
    (1. + f64::from(entry.visits).ln()) * freshness
}

#[cfg(test)]
mod tests {
    use super::*;

    fn visited_at(times: &[(&str, &str, Timestamp)]) -> History {
        let mut history = History::new();
        for (url, title, time) in times {
            history.record_visit(url, *time);
            history.record_title(url, title);
        }
        history
    }

    #[test]
    fn visited_pages_are_listed_the_last_first() {
        let now = 100 * DAY + DAY / 2;
        let history = visited_at(&[
            ("https://a.example/", "Alpha", now - 3 * DAY),
            ("https://b.example/", "Beta", now - 10),
            ("https://c.example/", "Gamma", now - DAY),
        ]);
        let clock = Clock { now, utc_offset: 0 };
        let titles = |query: &str, period| -> Vec<String> {
            history
                .visited(query, period, &clock)
                .into_iter()
                .map(|visited| visited.title.clone())
                .collect()
        };
        assert_eq!(titles("", Period::AllTime), ["Beta", "Gamma", "Alpha"]);
        assert_eq!(titles("", Period::Yesterday), ["Gamma"]);
        assert_eq!(titles("example ALP", Period::AllTime), ["Alpha"]);
        assert!(titles("alpha", Period::Today).is_empty());
    }

    const DAY: Timestamp = 24 * 3600;
    const NOW: Timestamp = 400 * DAY;

    fn history(visits: &[(&str, &str, Timestamp)]) -> History {
        let mut history = History::new();
        for (url, title, when) in visits {
            history.record_visit(url, *when);
            history.record_title(url, title);
        }
        history
    }

    fn urls<'a>(matches: &[&'a Visited]) -> Vec<&'a str> {
        matches.iter().map(|entry| entry.url.as_str()).collect()
    }

    #[test]
    fn visiting_a_page_again_counts_instead_of_adding() {
        let history = history(&[
            ("https://example.com/", "Example", NOW - DAY),
            ("https://example.com/", "Example", NOW),
        ]);
        assert_eq!(history.len(), 1);
        let entry = history.matching("", NOW, 10)[0];
        assert_eq!((entry.visits, entry.last_visit), (2, NOW));
    }

    #[test]
    fn only_web_pages_are_remembered() {
        let history = history(&[
            ("about:blank", "", NOW),
            ("file:///C:/notes.html", "", NOW),
            ("devtools://devtools/inspector.html", "", NOW),
        ]);
        assert!(history.is_empty());
    }

    #[test]
    fn the_source_of_a_page_is_not_remembered() {
        let source = address::source_of("https://example.com/").expect("a page of the web");
        let mut history = history(&[(source.as_str(), "", NOW)]);
        assert!(history.is_empty());
        // Nor is it taken for a visit to its page, or given its title.
        history.record_visit("https://example.com/", NOW);
        history.record_visit(&source, NOW + 1);
        history.record_title(&source, "view-source:https://example.com/");
        let entry = history.matching("", NOW, 10)[0];
        assert_eq!(history.len(), 1);
        assert_eq!((entry.visits, entry.last_visit), (1, NOW));
        assert_eq!(entry.title, "");
    }

    #[test]
    fn typing_the_start_of_an_address_finds_it_first() {
        let history = history(&[
            (
                "https://news.example/rust-release",
                "Rust 2.0 released",
                NOW,
            ),
            (
                "https://www.rust-lang.org/",
                "Rust Programming Language",
                NOW,
            ),
        ]);
        assert_eq!(
            urls(&history.matching("rust", NOW, 10)),
            [
                "https://www.rust-lang.org/",
                "https://news.example/rust-release"
            ]
        );
    }

    #[test]
    fn a_page_is_found_by_a_word_of_its_title() {
        let history = history(&[("https://example.com/a", "Borrow checker explained", NOW)]);
        assert_eq!(history.matching("Checker", NOW, 10).len(), 1);
        assert!(history.matching("zebra", NOW, 10).is_empty());
    }

    #[test]
    fn a_page_visited_often_comes_before_one_visited_once() {
        let mut history = history(&[
            ("https://docs.example/once", "Docs", NOW),
            ("https://docs.example/often", "Docs", NOW),
        ]);
        for _ in 0..5 {
            history.record_visit("https://docs.example/often", NOW);
        }
        assert_eq!(
            urls(&history.matching("docs", NOW, 1)),
            ["https://docs.example/often"]
        );
    }

    #[test]
    fn a_recent_page_comes_before_an_old_one() {
        let history = history(&[
            ("https://docs.example/old", "Docs", NOW - 60 * DAY),
            ("https://docs.example/recent", "Docs", NOW - DAY),
        ]);
        assert_eq!(
            urls(&history.matching("docs", NOW, 1)),
            ["https://docs.example/recent"]
        );
    }

    #[test]
    fn nothing_typed_gives_the_most_visited_pages() {
        let mut history = history(&[
            ("https://a.example/", "", NOW),
            ("https://b.example/", "", NOW),
        ]);
        history.record_visit("https://b.example/", NOW);
        assert_eq!(
            urls(&history.matching("  ", NOW, 10)),
            ["https://b.example/", "https://a.example/"]
        );
    }

    #[test]
    fn the_least_useful_pages_are_forgotten_when_history_is_full() {
        let mut history = History::new();
        history.record_visit("https://keep.example/", NOW);
        history.record_visit("https://keep.example/", NOW);
        for n in 0..ENTRIES_KEPT {
            history.record_visit(&format!("https://old.example/{n}"), NOW - 300 * DAY);
        }
        assert!(history.len() <= ENTRIES_KEPT);
        assert_eq!(history.matching("keep", NOW, 1).len(), 1);
    }

    #[test]
    fn each_top_site_is_there_once_with_its_most_visited_page() {
        let history = history(&[
            ("https://docs.example/guide", "", NOW),
            ("https://docs.example/api", "", NOW),
            ("https://docs.example/api", "", NOW),
            ("https://news.example/", "", NOW),
            ("https://news.example/", "", NOW),
            ("https://news.example/", "", NOW),
            ("https://old.example/", "", NOW - 60 * DAY),
        ]);
        let urls = |limit| -> Vec<&str> {
            history
                .top_sites(NOW, limit)
                .into_iter()
                .map(|visited| visited.url.as_str())
                .collect()
        };
        assert_eq!(
            urls(8),
            [
                "https://news.example/",
                "https://docs.example/api",
                "https://old.example/"
            ]
        );
        assert_eq!(urls(1), ["https://news.example/"]);
    }

    #[test]
    fn a_forgotten_page_is_no_longer_listed_nor_found() {
        let mut history = history(&[
            ("https://docs.example/guide", "Guide", NOW - DAY),
            ("https://news.example/", "News", NOW),
            ("https://news.example/", "News", NOW),
        ]);
        history.forget("https://news.example/");
        let clock = Clock {
            now: NOW,
            utc_offset: 0,
        };
        let guide = ["https://docs.example/guide"];
        assert_eq!(urls(&history.visited("", Period::AllTime, &clock)), guide);
        assert_eq!(urls(&history.matching("", NOW, 10)), guide);
        assert!(history.matching("news", NOW, 10).is_empty());
        assert_eq!(urls(&history.top_sites(NOW, 8)), guide);
    }

    #[test]
    fn forgetting_a_page_keeps_the_others_of_its_site() {
        let mut history = history(&[
            ("https://docs.example/guide", "Guide", NOW),
            ("https://docs.example/api", "Reference", NOW),
        ]);
        history.forget("https://docs.example/guide");
        assert_eq!(
            urls(&history.matching("docs", NOW, 10)),
            ["https://docs.example/api"]
        );
    }

    #[test]
    fn a_forgotten_page_visited_again_is_remembered_as_new() {
        let mut history = history(&[
            ("https://example.com/", "Example", NOW - DAY),
            ("https://example.com/", "Example", NOW - DAY),
        ]);
        history.forget("https://example.com/");
        history.record_visit("https://example.com/", NOW);
        let entry = history.matching("", NOW, 10)[0];
        assert_eq!((entry.visits, entry.last_visit), (1, NOW));
        assert!(entry.title.is_empty());
    }

    #[test]
    fn forgetting_a_page_never_visited_changes_nothing() {
        let mut history = history(&[("https://example.com/", "Example", NOW)]);
        let before = history.clone();
        history.forget("https://example.com/other");
        assert_eq!(history, before);
    }

    #[test]
    fn only_the_pages_visited_in_the_span_are_forgotten() {
        let mut history = history(&[
            ("https://old.example/", "Old", NOW - 3 * DAY),
            ("https://recent.example/", "Recent", NOW - 600),
            ("https://edge.example/", "Edge", NOW - 3600),
        ]);
        assert_eq!(history.forget_since(Some(NOW - 3600)), 2);
        assert_eq!(
            urls(&history.matching("", NOW, 10)),
            ["https://old.example/"]
        );
        // A page visited long ago and again lately goes with its last visit.
        history.record_visit("https://old.example/", NOW);
        assert_eq!(history.forget_since(Some(NOW - 60)), 1);
        assert!(history.is_empty());
    }

    #[test]
    fn the_whole_of_the_time_forgets_every_page() {
        let mut history = history(&[
            ("https://a.example/", "", NOW - 300 * DAY),
            ("https://b.example/", "", NOW),
        ]);
        assert_eq!(history.forget_since(None), 2);
        assert!(history.is_empty());
    }

    #[test]
    fn forgetting_a_site_forgets_its_pages_alone() {
        let mut history = history(&[
            ("https://www.example.com/a", "", NOW),
            ("http://example.com/b", "", NOW),
            ("https://mail.example.com/", "", NOW),
            ("https://other.example/", "", NOW),
        ]);
        assert_eq!(history.forget_site("example.com"), 2);
        let mut left: Vec<&str> = history.entries().map(|entry| entry.url.as_str()).collect();
        left.sort_unstable();
        assert_eq!(
            left,
            ["https://mail.example.com/", "https://other.example/"]
        );
    }

    #[test]
    fn a_cleared_history_is_empty() {
        let mut history = history(&[("https://docs.example/", "", NOW)]);
        history.clear();
        assert!(history.is_empty());
        assert!(history.top_sites(NOW, 8).is_empty());
    }
}
