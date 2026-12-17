//! What the blocker refused, counted.
//!
//! A [`Tally`] counts refusals by category and by who was refused; a
//! [`Ledger`] is the tally of everything since counting began, with the
//! counts of each of the last days. Neither knows which pages the user was
//! on: only what was kept out of them.

use crate::{Refusal, replace};
use anyhow::Result;
use browser_core::blocking::Category;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::Path};

/// The most hosts a tally names. Past it, those refused least are dropped:
/// the tally is read for who was refused most.
const MOST_HOSTS: usize = 400;

/// For how many days the ledger keeps the counts of each day.
const DAYS_KEPT: i64 = 90;

/// A day, as the number of days since the Unix epoch where the user is.
pub type Day = i64;

/// How many requests were refused, in each category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    ads: u64,
    trackers: u64,
    annoyances: u64,
}

impl Counts {
    pub fn of(self, category: Category) -> u64 {
        match category {
            Category::Ads => self.ads,
            Category::Trackers => self.trackers,
            Category::Annoyances => self.annoyances,
        }
    }

    pub fn total(self) -> u64 {
        self.ads + self.trackers + self.annoyances
    }

    fn count(&mut self, category: Category) {
        match category {
            Category::Ads => self.ads += 1,
            Category::Trackers => self.trackers += 1,
            Category::Annoyances => self.annoyances += 1,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    counts: Counts,
    hosts: BTreeMap<String, u64>,
}

impl Tally {
    pub fn record(&mut self, refusal: &Refusal) {
        self.counts.count(refusal.category);
        match self.hosts.get_mut(&refusal.host) {
            Some(count) => *count += 1,
            None => {
                self.hosts.insert(refusal.host.clone(), 1);
                if self.hosts.len() > MOST_HOSTS {
                    self.drop_the_least_refused();
                }
            }
        }
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The hosts refused most, the most refused first, `most` of them at
    /// most. Hosts refused as often are told in the order of the alphabet.
    pub fn top_hosts(&self, most: usize) -> Vec<(&str, u64)> {
        let mut hosts: Vec<(&str, u64)> = self
            .hosts
            .iter()
            .map(|(host, count)| (host.as_str(), *count))
            .collect();
        hosts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        hosts.truncate(most);
        hosts
    }

    fn drop_the_least_refused(&mut self) {
        let kept: Vec<String> = self
            .top_hosts(MOST_HOSTS / 2)
            .into_iter()
            .map(|(host, _)| host.to_string())
            .collect();
        self.hosts.retain(|host, _| kept.contains(host));
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Ledger {
    /// The day counting began. `None` until something is refused.
    since: Option<Day>,
    all: Tally,
    /// The counts of each day something was refused, for the days kept.
    days: BTreeMap<Day, Counts>,
}

impl Ledger {
    /// The ledger kept in the file at `path`. One that is not there, or
    /// cannot be read, is taken as empty.
    pub fn open(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                log::error!("the count of refused requests could not be read: {error}");
                Ledger::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ledger::default(),
            Err(error) => {
                log::error!("the count of refused requests could not be read: {error}");
                Ledger::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(directory) = path.parent() {
            fs::create_dir_all(directory)?;
        }
        replace(path, serde_json::to_string(self)?.as_bytes())
    }

    pub fn record(&mut self, refusal: &Refusal, today: Day) {
        self.since.get_or_insert(today);
        self.all.record(refusal);
        self.days.entry(today).or_default().count(refusal.category);
        self.days.retain(|day, _| today - *day < DAYS_KEPT);
    }

    /// Everything refused since counting began.
    pub fn all(&self) -> &Tally {
        &self.all
    }

    pub fn since(&self) -> Option<Day> {
        self.since
    }

    /// The counts of the `count` days that end with `today`, the oldest
    /// first: a day nothing was refused on has none.
    pub fn last_days(&self, today: Day, count: usize) -> Vec<(Day, Counts)> {
        let count = i64::try_from(count).unwrap_or(i64::MAX);
        (0..count)
            .rev()
            .map(|ago| today - ago)
            .map(|day| (day, self.days.get(&day).copied().unwrap_or_default()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn refusal(category: Category, host: &str) -> Refusal {
        Refusal {
            category,
            host: host.to_string(),
        }
    }

    #[test]
    fn refusals_are_counted_by_category_and_by_host() {
        let mut tally = Tally::default();
        tally.record(&refusal(Category::Ads, "ads.example"));
        tally.record(&refusal(Category::Trackers, "tracker.example"));
        tally.record(&refusal(Category::Trackers, "tracker.example"));
        tally.record(&refusal(Category::Trackers, "a-tracker.example"));

        assert_eq!(tally.counts().of(Category::Ads), 1);
        assert_eq!(tally.counts().of(Category::Trackers), 3);
        assert_eq!(tally.counts().total(), 4);
        assert_eq!(
            tally.top_hosts(2),
            [("tracker.example", 2), ("a-tracker.example", 1)]
        );
    }

    #[test]
    fn a_tally_does_not_grow_without_end() {
        let mut tally = Tally::default();
        for _ in 0..3 {
            tally.record(&refusal(Category::Ads, "often.example"));
        }
        for host in 0..2 * MOST_HOSTS {
            tally.record(&refusal(Category::Ads, &format!("{host}.example")));
        }
        assert!(tally.hosts.len() <= MOST_HOSTS);
        assert_eq!(tally.top_hosts(1), [("often.example", 3)]);
        // What is dropped is still counted.
        assert_eq!(tally.counts().total(), 3 + 2 * MOST_HOSTS as u64);
    }

    #[test]
    fn each_of_the_last_days_has_its_counts() {
        let mut ledger = Ledger::default();
        assert_eq!(ledger.since(), None);
        ledger.record(&refusal(Category::Ads, "ads.example"), 100);
        ledger.record(&refusal(Category::Ads, "ads.example"), 102);
        ledger.record(&refusal(Category::Trackers, "tracker.example"), 102);

        assert_eq!(ledger.since(), Some(100));
        let days = ledger.last_days(102, 4);
        assert_eq!(
            days.iter()
                .map(|(day, counts)| (*day, counts.total()))
                .collect::<Vec<_>>(),
            [(99, 0), (100, 1), (101, 0), (102, 2)]
        );
        assert_eq!(ledger.all().counts().total(), 3);
    }

    #[test]
    fn old_days_are_forgotten_and_their_refusals_still_counted() {
        let mut ledger = Ledger::default();
        ledger.record(&refusal(Category::Ads, "ads.example"), 100);
        ledger.record(&refusal(Category::Ads, "ads.example"), 100 + DAYS_KEPT);
        assert_eq!(ledger.days.len(), 1);
        assert_eq!(ledger.all().counts().total(), 2);
        assert_eq!(ledger.since(), Some(100));
    }

    #[test]
    fn a_ledger_comes_back_as_it_was_saved() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("blocker").join("ledger.json");
        assert_eq!(Ledger::open(&path), Ledger::default());

        let mut ledger = Ledger::default();
        ledger.record(&refusal(Category::Annoyances, "consent.example"), 100);
        ledger.save(&path)?;
        assert_eq!(Ledger::open(&path), ledger);

        fs::write(&path, "not a ledger")?;
        assert_eq!(Ledger::open(&path), Ledger::default());
        Ok(())
    }
}
