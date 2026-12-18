//! Clearing browsing data: what the browser keeps of where the user went,
//! deleted on their word, for a span of time counted back from now.
//!
//! The user chooses what goes ([`Choice`]), how far back ([`Span`]) and, in
//! a window with separate spaces, in which storages what sites store goes
//! ([`Scope`]). What the browser keeps itself (the history, the archive,
//! the downloads list, the permissions) is cleared by the stores, each with
//! a `forget_since`; what sites stored is cleared by the engine, which is
//! told by a [`Plan`] which storages to clear, and the sites whose site
//! data goes.
//!
//! Forgetting a site ([`site_origins`]) is the same for one site, over
//! every storage and the whole of the time.

use crate::{History, address, space::StorageId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// How far back a clearing goes, counted back from now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Span {
    LastHour,
    LastDay,
    #[default]
    LastWeek,
    LastFourWeeks,
    AllTime,
}

impl Span {
    /// In the order the dialog offers them.
    pub const ALL: [Span; 5] = [
        Span::LastHour,
        Span::LastDay,
        Span::LastWeek,
        Span::LastFourWeeks,
        Span::AllTime,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Span::LastHour => "Last hour",
            Span::LastDay => "Last day",
            Span::LastWeek => "Last week",
            Span::LastFourWeeks => "Last 4 weeks",
            Span::AllTime => "All time",
        }
    }

    /// How many seconds back it goes: `None` for the whole of the time.
    pub fn seconds(self) -> Option<u64> {
        const HOUR: u64 = 3600;
        match self {
            Span::LastHour => Some(HOUR),
            Span::LastDay => Some(24 * HOUR),
            Span::LastWeek => Some(7 * 24 * HOUR),
            Span::LastFourWeeks => Some(28 * 24 * HOUR),
            Span::AllTime => None,
        }
    }

    /// The first second it covers, in seconds since the Unix epoch, when it
    /// is `now`: `None` for the whole of the time.
    pub fn since(self, now: u64) -> Option<u64> {
        self.seconds().map(|seconds| now.saturating_sub(seconds))
    }
}

/// Whether something that happened at `at` is within what goes from
/// `since`: everything goes when `since` is `None`.
pub fn is_within(at: u64, since: Option<u64>) -> bool {
    since.is_none_or(|since| at >= since)
}

/// What the user chose to clear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The pages visited, which the command bar suggests, and the tabs the
    /// archive keeps.
    pub history: bool,
    /// What sites stored: cookies, local storage, IndexedDB, service
    /// workers and the rest.
    pub cookies: bool,
    /// What the engine kept of pages to load them faster.
    pub cache: bool,
    /// The downloads list. The files stay.
    pub downloads: bool,
    /// What the user allowed or blocked for each site.
    pub permissions: bool,
}

impl Default for Choice {
    /// As other browsers offer it: what says where the user went, and
    /// what sites keep of them.
    fn default() -> Self {
        Self {
            history: true,
            cookies: true,
            cache: true,
            downloads: false,
            permissions: false,
        }
    }
}

impl Choice {
    /// Whether anything is chosen at all.
    pub fn any(self) -> bool {
        self.history || self.cookies || self.cache || self.downloads || self.permissions
    }

    /// Whether the engine is asked: something of what sites store is chosen.
    pub fn touches_storages(self) -> bool {
        self.cookies || self.cache
    }
}

/// Where what sites stored is cleared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    /// The profile's storage and every separate space's.
    #[default]
    AllSpaces,
    /// The profile's storage alone: that of the spaces that share it.
    Shared,
    /// The storage of one separate space alone.
    Separate(StorageId),
}

/// One choice of [`Scope`] the dialog offers, with what it is called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeChoice {
    pub label: String,
    pub scope: Scope,
}

/// The scopes a window with these spaces offers, each given as its name
/// and its storage: every space, each separate space by its name, then the
/// spaces that share the profile's storage, named together. None to choose
/// from when no space is separate: every space shares one storage.
pub fn scopes<'a>(
    spaces: impl IntoIterator<Item = (&'a str, Option<StorageId>)>,
) -> Vec<ScopeChoice> {
    let mut separate = Vec::new();
    let mut shared = Vec::new();
    for (name, storage) in spaces {
        match storage {
            Some(storage) => separate.push(ScopeChoice {
                label: name.to_string(),
                scope: Scope::Separate(storage),
            }),
            None => shared.push(name),
        }
    }
    if separate.is_empty() {
        return Vec::new();
    }
    let mut choices = vec![ScopeChoice {
        label: "All spaces".to_string(),
        scope: Scope::AllSpaces,
    }];
    choices.extend(separate);
    if !shared.is_empty() {
        choices.push(ScopeChoice {
            label: shared.join(", "),
            scope: Scope::Shared,
        });
    }
    choices
}

/// The storages a clearing reaches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Storages {
    /// The profile's own, which the spaces that are not separate share.
    pub profile: bool,
    /// The storages of separate spaces, by their numbers.
    pub separate: Vec<u64>,
}

impl Storages {
    /// The storages `scope` reaches, among `separate`, those of every
    /// separate space there is. A separate space no longer among them is
    /// reached by none.
    pub fn of(scope: Scope, separate: &[StorageId]) -> Self {
        match scope {
            Scope::AllSpaces => {
                let mut ids: Vec<u64> = separate.iter().map(|id| id.as_u64()).collect();
                ids.sort_unstable();
                ids.dedup();
                Self {
                    profile: true,
                    separate: ids,
                }
            }
            Scope::Shared => Self {
                profile: true,
                separate: Vec::new(),
            },
            Scope::Separate(id) => Self {
                profile: false,
                separate: separate
                    .iter()
                    .filter(|known| **known == id)
                    .map(|known| known.as_u64())
                    .take(1)
                    .collect(),
            },
        }
    }
}

/// What the engine is asked to clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub storages: Storages,
    /// Cookies made since then, in seconds since the Unix epoch: all of
    /// them when `None`.
    pub since: Option<u64>,
    /// Cookies and site data.
    pub cookies: bool,
    pub cache: bool,
    /// The origins whose site data goes, as far as the browser knows them:
    /// those of the pages visited in the span. The engine adds those of the
    /// cookies it deletes, and more when it clears the whole of the time.
    pub origins: Vec<String>,
}

impl Plan {
    /// What `choice` asks of the engine over `span`, at `now`, in the
    /// storages of `scope` among the `separate` ones there are, with the
    /// sites of the pages of `history`.
    pub fn new(
        choice: Choice,
        span: Span,
        scope: Scope,
        separate: &[StorageId],
        history: &History,
        now: u64,
    ) -> Option<Self> {
        if !choice.touches_storages() {
            return None;
        }
        let since = span.since(now);
        Some(Self {
            storages: Storages::of(scope, separate),
            since,
            cookies: choice.cookies,
            cache: choice.cache,
            origins: if choice.cookies {
                visited_origins(history, since)
            } else {
                Vec::new()
            },
        })
    }
}

/// The origin of a page of the web, as `https://example.com` or
/// `http://localhost:8080`: `None` for an address of another kind.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host)
        .to_ascii_lowercase();
    (!host.is_empty()).then(|| format!("{scheme}://{host}"))
}

/// The origins of the pages of `history` visited since `since`, each once,
/// in the order of the alphabet.
pub fn visited_origins(history: &History, since: Option<u64>) -> Vec<String> {
    let origins: BTreeSet<String> = history
        .entries()
        .filter(|entry| is_within(entry.last_visit, since))
        .filter_map(|entry| origin_of(&entry.url))
        .collect();
    origins.into_iter().collect()
}

/// The origins a site's data may be kept under: its host over HTTPS and
/// over HTTP, with and without `www.`, as [`address::site_of`] names one
/// site for all of them.
pub fn site_origins(site: &str) -> Vec<String> {
    if site.is_empty() {
        return Vec::new();
    }
    ["https://", "http://", "https://www.", "http://www."]
        .iter()
        .map(|start| format!("{start}{site}"))
        .collect()
}

/// Whether a page at `url` is of `site`.
pub fn is_of_site(url: &str, site: &str) -> bool {
    !site.is_empty() && address::site_of(url).eq_ignore_ascii_case(site)
}

/// What the browser clears as it quits, as the settings choose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ClearOnQuit {
    /// Cookies and site data, in every storage.
    pub cookies: bool,
    /// The history, and the archive with it.
    pub history: bool,
}

impl ClearOnQuit {
    pub fn any(self) -> bool {
        self.cookies || self.history
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000 * 24 * 3600;

    #[test]
    fn each_span_goes_back_from_now() {
        assert_eq!(Span::LastHour.since(NOW), Some(NOW - 3600));
        assert_eq!(Span::LastDay.since(NOW), Some(NOW - 24 * 3600));
        assert_eq!(Span::LastWeek.since(NOW), Some(NOW - 7 * 24 * 3600));
        assert_eq!(Span::LastFourWeeks.since(NOW), Some(NOW - 28 * 24 * 3600));
        assert_eq!(Span::AllTime.since(NOW), None);
        // Early in the clock's life, nothing goes back before its start.
        assert_eq!(Span::LastWeek.since(10), Some(0));
    }

    #[test]
    fn what_happened_since_the_start_of_the_span_is_within_it() {
        let since = Span::LastHour.since(NOW);
        assert!(is_within(NOW, since));
        assert!(is_within(NOW - 3600, since));
        assert!(!is_within(NOW - 3601, since));
        assert!(is_within(0, None));
    }

    #[test]
    fn a_window_without_separate_spaces_offers_no_scope() {
        assert!(scopes([("Personal", None), ("Work", None)]).is_empty());
        assert!(scopes(std::iter::empty()).is_empty());
    }

    #[test]
    fn separate_spaces_are_offered_by_name_and_the_others_together() {
        let work = StorageId::from_u64(7);
        let offered = scopes([("Personal", None), ("Work", Some(work)), ("Reading", None)]);
        let labels: Vec<&str> = offered.iter().map(|choice| choice.label.as_str()).collect();
        assert_eq!(labels, ["All spaces", "Work", "Personal, Reading"]);
        assert_eq!(offered[0].scope, Scope::AllSpaces);
        assert_eq!(offered[1].scope, Scope::Separate(work));
        assert_eq!(offered[2].scope, Scope::Shared);
        // With every space separate, none shares the profile's storage.
        let only = scopes([("Work", Some(work))]);
        assert_eq!(only.len(), 2);
    }

    #[test]
    fn every_space_reaches_the_profile_and_each_separate_storage_once() {
        let (a, b) = (StorageId::from_u64(2), StorageId::from_u64(1));
        let storages = Storages::of(Scope::AllSpaces, &[a, b, a]);
        assert_eq!(
            storages,
            Storages {
                profile: true,
                separate: vec![1, 2],
            }
        );
    }

    #[test]
    fn one_space_reaches_its_storage_alone() {
        let (a, b) = (StorageId::from_u64(2), StorageId::from_u64(1));
        assert_eq!(
            Storages::of(Scope::Separate(a), &[a, b]),
            Storages {
                profile: false,
                separate: vec![2],
            }
        );
        assert_eq!(
            Storages::of(Scope::Shared, &[a, b]),
            Storages {
                profile: true,
                separate: Vec::new(),
            }
        );
        // A space deleted meanwhile has no storage left to clear.
        assert_eq!(
            Storages::of(Scope::Separate(StorageId::from_u64(9)), &[a, b]),
            Storages::default()
        );
    }

    fn history(visits: &[(&str, u64)]) -> History {
        let mut history = History::new();
        for (url, at) in visits {
            history.record_visit(url, *at);
        }
        history
    }

    #[test]
    fn the_engine_is_given_the_sites_visited_in_the_span() {
        let history = history(&[
            ("https://news.example/today", NOW - 60),
            ("https://news.example/other", NOW - 120),
            ("http://localhost:8080/page", NOW - 10),
            ("https://old.example/", NOW - 30 * 24 * 3600),
        ]);
        let plan = Plan::new(
            Choice::default(),
            Span::LastHour,
            Scope::AllSpaces,
            &[],
            &history,
            NOW,
        )
        .expect("cookies and the cache are chosen");
        assert_eq!(
            plan.origins,
            ["http://localhost:8080", "https://news.example"]
        );
        assert_eq!(plan.since, Some(NOW - 3600));
        let all = Plan::new(
            Choice::default(),
            Span::AllTime,
            Scope::AllSpaces,
            &[],
            &history,
            NOW,
        )
        .expect("a plan");
        assert_eq!(all.origins.len(), 3);
        assert_eq!(all.since, None);
    }

    #[test]
    fn the_engine_is_not_asked_for_what_the_browser_keeps_alone() {
        let choice = Choice {
            history: true,
            cookies: false,
            cache: false,
            downloads: true,
            permissions: true,
        };
        assert!(choice.any());
        assert!(
            Plan::new(
                choice,
                Span::AllTime,
                Scope::AllSpaces,
                &[],
                &History::new(),
                NOW
            )
            .is_none()
        );
        // The cache alone needs no site.
        let cache = Choice {
            cache: true,
            ..choice
        };
        let plan = Plan::new(
            cache,
            Span::AllTime,
            Scope::AllSpaces,
            &[],
            &history(&[("https://a.example/", NOW)]),
            NOW,
        )
        .expect("a plan");
        assert!(plan.origins.is_empty() && !plan.cookies && plan.cache);
    }

    #[test]
    fn an_origin_is_a_scheme_and_a_host() {
        assert_eq!(
            origin_of("https://Example.com/a?b#c").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of("http://user@localhost:8080/").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(origin_of("file:///C:/notes.html"), None);
        assert_eq!(origin_of("about:blank"), None);
        assert_eq!(origin_of("https:///"), None);
    }

    #[test]
    fn a_site_stands_for_four_origins() {
        assert_eq!(
            site_origins("example.com"),
            [
                "https://example.com",
                "http://example.com",
                "https://www.example.com",
                "http://www.example.com"
            ]
        );
        assert!(site_origins("").is_empty());
        assert!(is_of_site("https://www.example.com/a", "example.com"));
        assert!(!is_of_site("https://mail.example.com/", "example.com"));
        assert!(!is_of_site("https://example.com/", ""));
    }
}
