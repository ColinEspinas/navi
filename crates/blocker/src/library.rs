//! The filter lists kept on the user's machine.
//!
//! A directory holds the text of each list as it was last fetched, when
//! that was, and the blocker made from them in the form that is quick to
//! read back. The library says which lists are due to be fetched again; it
//! does not fetch them.

use crate::Blocker;
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

/// A filter list that is published on the web.
#[derive(Debug, PartialEq, Eq)]
pub struct FilterList {
    /// Names the list in the library. Never changes for a list.
    pub id: &'static str,
    pub name: &'static str,
    /// Where its current text is fetched from.
    pub url: &'static str,
}

/// The lists the blocker follows.
pub const DEFAULT_LISTS: &[FilterList] = &[
    FilterList {
        id: "easylist",
        name: "EasyList",
        url: "https://easylist.to/easylist/easylist.txt",
    },
    FilterList {
        id: "easyprivacy",
        name: "EasyPrivacy",
        url: "https://easylist.to/easylist/easyprivacy.txt",
    },
];

/// How long a list is followed before it is fetched again, in seconds. The
/// lists change every day; their authors ask not to be fetched more often
/// than every few days.
const FRESH_FOR: u64 = 2 * 24 * 60 * 60;

const INDEX: &str = "index.json";
const COMPILED: &str = "blocker.bin";

/// Seconds since the Unix epoch.
type Timestamp = u64;

#[derive(Clone, Debug)]
pub struct Library {
    directory: PathBuf,
    index: Index,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Index {
    /// When each list was last fetched, by its id.
    fetched: BTreeMap<String, Timestamp>,
}

impl Library {
    /// The library kept in `directory`, which need not exist yet. One that
    /// cannot be read is taken as empty: its lists are fetched again.
    pub fn open(directory: impl Into<PathBuf>) -> Self {
        let directory = directory.into();
        let index = match fs::read_to_string(directory.join(INDEX)) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|error| {
                log::error!("the index of the filter lists could not be read: {error}");
                Index::default()
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Index::default(),
            Err(error) => {
                log::error!("the index of the filter lists could not be read: {error}");
                Index::default()
            }
        };
        Self { directory, index }
    }

    /// The lists to fetch at `now`: those never fetched, and those fetched
    /// long enough ago.
    pub fn due(&self, now: Timestamp) -> Vec<&'static FilterList> {
        DEFAULT_LISTS
            .iter()
            .filter(|list| match self.index.fetched.get(list.id) {
                Some(fetched) => now.saturating_sub(*fetched) >= FRESH_FOR,
                None => true,
            })
            .collect()
    }

    /// When the lists were fetched: the time of the one fetched longest ago.
    /// `None` while there is no list at all.
    pub fn fetched(&self) -> Option<Timestamp> {
        self.index.fetched.values().copied().min()
    }

    /// Keeps `text` as the text of `list`, fetched at `now`. Refuses a text
    /// that is not a filter list, which is what a network that answers
    /// everything with its own page gives.
    pub fn keep(&mut self, list: &FilterList, text: &str, now: Timestamp) -> Result<()> {
        ensure!(
            looks_like_a_list(text),
            "what was fetched for {} is not a filter list",
            list.name
        );
        fs::create_dir_all(&self.directory)
            .with_context(|| format!("creating {}", self.directory.display()))?;
        replace(&self.text_of(list), text.as_bytes())?;
        self.index.fetched.insert(list.id.to_string(), now);
        replace(
            &self.directory.join(INDEX),
            serde_json::to_string_pretty(&self.index)?.as_bytes(),
        )?;
        // The blocker made from the previous text is no longer the one to use.
        match fs::remove_file(self.directory.join(COMPILED)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(error).context("discarding the blocker made from the previous lists")
            }
            _ => Ok(()),
        }
    }

    /// A blocker that follows the lists kept here, or `None` when there is
    /// none. Reading the lists takes a moment, so the blocker made from them
    /// is kept beside them and read back the next time.
    pub fn blocker(&self) -> Option<Blocker> {
        let compiled = self.directory.join(COMPILED);
        if let Ok(bytes) = fs::read(&compiled) {
            match Blocker::from_bytes(&bytes) {
                Ok(blocker) => return Some(blocker),
                // Written by another version: made again from the lists.
                Err(error) => log::info!("the kept blocker is set aside: {error}"),
            }
        }
        let lists: Vec<String> = DEFAULT_LISTS
            .iter()
            .filter(|list| self.index.fetched.contains_key(list.id))
            .filter_map(|list| match fs::read_to_string(self.text_of(list)) {
                Ok(text) => Some(text),
                Err(error) => {
                    log::error!("{} could not be read: {error}", list.name);
                    None
                }
            })
            .collect();
        if lists.is_empty() {
            return None;
        }
        let blocker = Blocker::following(lists);
        if let Err(error) = replace(&compiled, &blocker.to_bytes()) {
            log::error!("the blocker could not be kept for the next start: {error:#}");
        }
        Some(blocker)
    }

    fn text_of(&self, list: &FilterList) -> PathBuf {
        self.directory.join(format!("{}.txt", list.id))
    }
}

/// Whether `text` begins as a filter list does: with its format in brackets,
/// or with a comment.
fn looks_like_a_list(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.starts_with("[Adblock") || line.starts_with('!'))
}

/// Writes a file in one step: a crash while writing leaves the previous file.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let unfinished = path.with_extension("tmp");
    fs::write(&unfinished, bytes).with_context(|| format!("writing {}", unfinished.display()))?;
    fs::rename(&unfinished, path).with_context(|| format!("replacing {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Request};

    const DAY: Timestamp = 24 * 60 * 60;
    const NOW: Timestamp = 1000 * DAY;
    const RULES: &str = "[Adblock Plus 2.0]\n||ads.example^\n";

    fn ad() -> Request<'static> {
        Request {
            url: "https://ads.example/show.js",
            page_url: "https://news.example/",
            kind: Kind::Script,
        }
    }

    #[test]
    fn every_list_is_due_until_it_is_kept() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path().join("lists"));
        assert_eq!(library.due(NOW).len(), DEFAULT_LISTS.len());
        assert_eq!(library.fetched(), None);

        library.keep(&DEFAULT_LISTS[0], RULES, NOW)?;
        assert_eq!(library.due(NOW), [&DEFAULT_LISTS[1]]);
        Ok(())
    }

    #[test]
    fn a_list_is_due_again_once_it_is_old() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        for list in DEFAULT_LISTS {
            library.keep(list, RULES, NOW)?;
        }
        assert!(library.due(NOW + DAY).is_empty());
        assert_eq!(library.due(NOW + 3 * DAY).len(), DEFAULT_LISTS.len());
        // A clock set back does not make a list due.
        assert!(library.due(NOW - DAY).is_empty());
        Ok(())
    }

    #[test]
    fn the_lists_are_as_old_as_the_oldest() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(&DEFAULT_LISTS[0], RULES, NOW)?;
        library.keep(&DEFAULT_LISTS[1], RULES, NOW + DAY)?;
        assert_eq!(library.fetched(), Some(NOW));
        Ok(())
    }

    #[test]
    fn what_is_kept_is_there_at_the_next_start() -> Result<()> {
        let directory = tempfile::tempdir()?;
        Library::open(directory.path()).keep(&DEFAULT_LISTS[0], RULES, NOW)?;

        let library = Library::open(directory.path());
        assert_eq!(library.fetched(), Some(NOW));
        let blocker = library.blocker().expect("a list was kept");
        assert!(blocker.blocks(&ad()));
        Ok(())
    }

    #[test]
    fn there_is_no_blocker_without_a_list() -> Result<()> {
        let directory = tempfile::tempdir()?;
        assert!(Library::open(directory.path()).blocker().is_none());
        Ok(())
    }

    #[test]
    fn the_blocker_is_kept_and_follows_the_lists_as_last_fetched() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(&DEFAULT_LISTS[0], RULES, NOW)?;
        assert!(
            library
                .blocker()
                .is_some_and(|blocker| blocker.blocks(&ad()))
        );
        assert!(directory.path().join(COMPILED).exists());

        // The list no longer names the request: neither does the blocker.
        library.keep(
            &DEFAULT_LISTS[0],
            "[Adblock Plus 2.0]\n||other.example^\n",
            NOW,
        )?;
        assert!(
            library
                .blocker()
                .is_some_and(|blocker| !blocker.blocks(&ad()))
        );
        Ok(())
    }

    #[test]
    fn a_kept_blocker_that_cannot_be_read_is_made_again() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(&DEFAULT_LISTS[0], RULES, NOW)?;
        fs::write(directory.path().join(COMPILED), b"from another version")?;
        assert!(
            library
                .blocker()
                .is_some_and(|blocker| blocker.blocks(&ad()))
        );
        Ok(())
    }

    #[test]
    fn a_page_that_is_not_a_list_is_refused() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        let portal = "<!DOCTYPE html><html><body>Sign in to this network</body></html>";
        assert!(library.keep(&DEFAULT_LISTS[0], portal, NOW).is_err());
        assert!(library.keep(&DEFAULT_LISTS[0], "", NOW).is_err());
        assert_eq!(library.fetched(), None);
        assert!(
            library
                .keep(&DEFAULT_LISTS[0], "! Title: a list\n", NOW)
                .is_ok()
        );
        Ok(())
    }
}
