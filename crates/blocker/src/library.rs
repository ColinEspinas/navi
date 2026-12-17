//! The filter lists kept on the user's machine.
//!
//! A directory holds the text of each list as it was last fetched, when
//! that was, and for each category the rules made from its lists, in the
//! form that is quick to read back. The library says which lists are due to
//! be fetched again; it does not fetch them.
//!
//! Which lists matter is the user's choice, a [`Selection`]: the library is
//! asked each thing for a selection.

use crate::{Blocker, Categories, Category, Part, Region, replace};
use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io, path::PathBuf};

/// A filter list that is published on the web.
#[derive(Debug, PartialEq, Eq)]
pub struct FilterList {
    /// Names the list in the library. Never changes for a list.
    pub id: &'static str,
    pub name: &'static str,
    /// Where its current text is fetched from.
    pub url: &'static str,
    pub category: Category,
    /// The language of the sites the list is made for, when it is not made
    /// for all.
    pub region: Option<Region>,
}

const fn general(
    id: &'static str,
    name: &'static str,
    url: &'static str,
    category: Category,
) -> FilterList {
    FilterList {
        id,
        name,
        url,
        category,
        region: None,
    }
}

const fn regional(
    id: &'static str,
    name: &'static str,
    url: &'static str,
    region: Region,
) -> FilterList {
    FilterList {
        id,
        name,
        url,
        category: Category::Ads,
        region: Some(region),
    }
}

/// Every list the blocker can follow.
pub const LISTS: &[FilterList] = &[
    general(
        "easylist",
        "EasyList",
        "https://easylist.to/easylist/easylist.txt",
        Category::Ads,
    ),
    general(
        "easyprivacy",
        "EasyPrivacy",
        "https://easylist.to/easylist/easyprivacy.txt",
        Category::Trackers,
    ),
    general(
        "fanboy-annoyance",
        "Fanboy's Annoyance List",
        "https://easylist.to/easylist/fanboy-annoyance.txt",
        Category::Annoyances,
    ),
    regional(
        "easylist-china",
        "EasyList China",
        "https://easylist-downloads.adblockplus.org/easylistchina.txt",
        Region::Chinese,
    ),
    regional(
        "easylist-dutch",
        "EasyList Dutch",
        "https://easylist-downloads.adblockplus.org/easylistdutch.txt",
        Region::Dutch,
    ),
    regional(
        "liste-fr",
        "Liste FR",
        "https://easylist-downloads.adblockplus.org/liste_fr.txt",
        Region::French,
    ),
    regional(
        "easylist-germany",
        "EasyList Germany",
        "https://easylist.to/easylistgermany/easylistgermany.txt",
        Region::German,
    ),
    regional(
        "easylist-italy",
        "EasyList Italy",
        "https://easylist-downloads.adblockplus.org/easylistitaly.txt",
        Region::Italian,
    ),
    regional(
        "easylist-polish",
        "EasyList Polish",
        "https://easylist-downloads.adblockplus.org/easylistpolish.txt",
        Region::Polish,
    ),
    regional(
        "easylist-portuguese",
        "EasyList Portuguese",
        "https://easylist-downloads.adblockplus.org/easylistportuguese.txt",
        Region::Portuguese,
    ),
    regional(
        "ru-adlist",
        "RU AdList",
        "https://easylist-downloads.adblockplus.org/ruadlist.txt",
        Region::Russian,
    ),
    regional(
        "easylist-spanish",
        "EasyList Spanish",
        "https://easylist-downloads.adblockplus.org/easylistspanish.txt",
        Region::Spanish,
    ),
];

/// Which lists to follow, as the user's choices have it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub categories: Categories,
    pub region: Option<Region>,
}

impl Selection {
    /// The lists followed: those of the chosen categories that are made for
    /// all sites, or for those of the chosen language.
    pub fn lists(self) -> impl Iterator<Item = &'static FilterList> {
        LISTS.iter().filter(move |list| {
            self.categories.contains(list.category)
                && list.region.is_none_or(|region| Some(region) == self.region)
        })
    }
}

/// How long a list is followed before it is fetched again, in seconds. The
/// lists change every day; their authors ask not to be fetched more often
/// than every few days.
const FRESH_FOR: u64 = 2 * 24 * 60 * 60;

const INDEX: &str = "index.json";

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

/// How a part is made from its lists. It changes when the same lists would
/// make another part, so that those a version made otherwise are made again:
/// 2 since the rules that hide parts of a page are kept with those about
/// requests.
const MAKING: u32 = 2;

/// How a kept part was made: what it begins with in its file.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Made {
    making: u32,
    /// The lists it was made from, each with when it had been fetched.
    lists: Vec<(String, Timestamp)>,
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

    /// The lists of `selection` to fetch at `now`: those never fetched, and
    /// those fetched long enough ago.
    pub fn due(&self, selection: Selection, now: Timestamp) -> Vec<&'static FilterList> {
        selection
            .lists()
            .filter(|list| match self.index.fetched.get(list.id) {
                Some(fetched) => now.saturating_sub(*fetched) >= FRESH_FOR,
                None => true,
            })
            .collect()
    }

    /// When the lists of `selection` were fetched: the time of the one
    /// fetched longest ago. `None` while none of them is there.
    pub fn fetched(&self, selection: Selection) -> Option<Timestamp> {
        selection
            .lists()
            .filter_map(|list| self.index.fetched.get(list.id).copied())
            .min()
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
        )
    }

    /// A blocker that follows the lists of `selection` kept here, or `None`
    /// when none is. Reading the lists takes a moment, so what is made from
    /// those of a category is kept beside them and read back the next time.
    pub fn blocker(&self, selection: Selection) -> Option<Blocker> {
        // Left by a version that kept one blocker for all the lists.
        let _ = fs::remove_file(self.directory.join("blocker.bin"));
        let parts: Vec<Part> = selection
            .categories
            .iter()
            .filter_map(|category| self.part(category, selection))
            .collect();
        (!parts.is_empty()).then(|| Blocker::of(parts))
    }

    /// The rules of the lists of `category` in `selection` that are kept
    /// here: read back when they were made from these lists as last fetched,
    /// made from them otherwise.
    fn part(&self, category: Category, selection: Selection) -> Option<Part> {
        let lists: Vec<(&FilterList, Timestamp)> = selection
            .lists()
            .filter(|list| list.category == category)
            .filter_map(|list| Some((list, *self.index.fetched.get(list.id)?)))
            .collect();
        if lists.is_empty() {
            return None;
        }
        let made = Made {
            making: MAKING,
            lists: lists
                .iter()
                .map(|(list, fetched)| (list.id.to_string(), *fetched))
                .collect(),
        };
        let kept = self.directory.join(format!("{}.bin", category.id()));
        if let Some(part) = read_part(&kept, category, &made) {
            return Some(part);
        }
        let texts: Vec<String> = lists
            .iter()
            .filter_map(|(list, _)| match fs::read_to_string(self.text_of(list)) {
                Ok(text) => Some(text),
                Err(error) => {
                    log::error!("{} could not be read: {error}", list.name);
                    None
                }
            })
            .collect();
        if texts.is_empty() {
            return None;
        }
        let part = Part::following(category, texts);
        if let Err(error) = write_part(&kept, &part, &made) {
            log::error!("the blocker could not be kept for the next start: {error:#}");
        }
        Some(part)
    }

    fn text_of(&self, list: &FilterList) -> PathBuf {
        self.directory.join(format!("{}.txt", list.id))
    }
}

/// The part kept in the file at `path`, when it was made as `made` says. A
/// file from another version, or of other lists, is not read: the part is
/// made again.
fn read_part(path: &std::path::Path, category: Category, made: &Made) -> Option<Part> {
    let bytes = fs::read(path).ok()?;
    let end = bytes.iter().position(|byte| *byte == b'\n')?;
    let of: Made = serde_json::from_slice(&bytes[..end]).ok()?;
    if of != *made {
        return None;
    }
    match Part::from_bytes(category, &bytes[end + 1..]) {
        Ok(part) => Some(part),
        Err(error) => {
            log::info!(
                "the kept rules for {} are set aside: {error}",
                category.id()
            );
            None
        }
    }
}

/// Writes a part with, on a first line, how it was made.
fn write_part(path: &std::path::Path, part: &Part, made: &Made) -> Result<()> {
    let mut bytes = serde_json::to_vec(made)?;
    bytes.push(b'\n');
    bytes.extend(part.to_bytes());
    replace(path, &bytes)
}

/// Whether `text` begins as a filter list does: with its format in brackets,
/// or with a comment.
fn looks_like_a_list(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(|line| line.starts_with("[Adblock") || line.starts_with('!'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Kind, Request};

    const DAY: Timestamp = 24 * 60 * 60;
    const NOW: Timestamp = 1000 * DAY;
    const RULES: &str = "[Adblock Plus 2.0]\n||ads.example^\n";
    const HIDING: &str = "[Adblock Plus 2.0]\n||ads.example^\nnews.example##.advert\n";
    const EASYLIST: &FilterList = &LISTS[0];
    const EASYPRIVACY: &FilterList = &LISTS[1];

    fn usual() -> Selection {
        Selection {
            categories: [Category::Ads, Category::Trackers].into_iter().collect(),
            region: None,
        }
    }

    fn list(id: &str) -> &'static FilterList {
        LISTS
            .iter()
            .find(|list| list.id == id)
            .expect("a list of that name")
    }

    fn blocks_the_ad(blocker: &Blocker) -> bool {
        let ad = Request {
            url: "https://ads.example/show.js",
            page_url: "https://news.example/",
            kind: Kind::Script,
        };
        blocker.blocks(&ad, blocker.categories()).is_some()
    }

    fn hides_the_advert(blocker: &Blocker) -> bool {
        blocker
            .hides("https://news.example/", blocker.categories())
            .selectors()
            .eq([".advert"])
    }

    #[test]
    fn a_selection_follows_the_lists_of_its_categories_and_its_language() {
        let ids = |selection: Selection| selection.lists().map(|list| list.id).collect::<Vec<_>>();
        assert_eq!(ids(usual()), ["easylist", "easyprivacy"]);
        assert_eq!(
            ids(Selection {
                region: Some(Region::French),
                ..usual()
            }),
            ["easylist", "easyprivacy", "liste-fr"]
        );
        // A language's list is one of ads: it is not followed without them.
        assert_eq!(
            ids(Selection {
                categories: [Category::Annoyances].into_iter().collect(),
                region: Some(Region::French),
            }),
            ["fanboy-annoyance"]
        );
    }

    #[test]
    fn every_list_has_a_name_of_its_own() {
        for (place, list) in LISTS.iter().enumerate() {
            assert!(LISTS[..place].iter().all(|other| other.id != list.id));
        }
    }

    #[test]
    fn every_list_is_due_until_it_is_kept() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path().join("lists"));
        assert_eq!(library.due(usual(), NOW), [EASYLIST, EASYPRIVACY]);
        assert_eq!(library.fetched(usual()), None);

        library.keep(EASYLIST, RULES, NOW)?;
        assert_eq!(library.due(usual(), NOW), [EASYPRIVACY]);
        Ok(())
    }

    #[test]
    fn a_list_is_due_again_once_it_is_old() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        for list in usual().lists() {
            library.keep(list, RULES, NOW)?;
        }
        assert!(library.due(usual(), NOW + DAY).is_empty());
        assert_eq!(library.due(usual(), NOW + 3 * DAY).len(), 2);
        // A clock set back does not make a list due.
        assert!(library.due(usual(), NOW - DAY).is_empty());
        Ok(())
    }

    #[test]
    fn the_lists_are_as_old_as_the_oldest_followed() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(list("fanboy-annoyance"), RULES, NOW - DAY)?;
        library.keep(EASYLIST, RULES, NOW)?;
        library.keep(EASYPRIVACY, RULES, NOW + DAY)?;
        assert_eq!(library.fetched(usual()), Some(NOW));
        Ok(())
    }

    #[test]
    fn what_is_kept_is_there_at_the_next_start() -> Result<()> {
        let directory = tempfile::tempdir()?;
        Library::open(directory.path()).keep(EASYLIST, RULES, NOW)?;

        let library = Library::open(directory.path());
        assert_eq!(library.fetched(usual()), Some(NOW));
        let blocker = library.blocker(usual()).expect("a list was kept");
        assert!(blocks_the_ad(&blocker));
        Ok(())
    }

    #[test]
    fn there_is_no_blocker_without_a_list() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        assert!(library.blocker(usual()).is_none());

        // Nor with lists that are not followed.
        library.keep(list("fanboy-annoyance"), RULES, NOW)?;
        assert!(library.blocker(usual()).is_none());
        Ok(())
    }

    #[test]
    fn the_blocker_follows_the_lists_as_last_fetched() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(EASYLIST, RULES, NOW)?;
        assert!(
            library
                .blocker(usual())
                .is_some_and(|it| blocks_the_ad(&it))
        );
        assert!(directory.path().join("ads.bin").exists());

        // The list no longer names the request: neither does the blocker.
        library.keep(EASYLIST, "[Adblock Plus 2.0]\n||other.example^\n", NOW + 1)?;
        assert!(
            library
                .blocker(usual())
                .is_some_and(|it| !blocks_the_ad(&it))
        );
        Ok(())
    }

    #[test]
    fn a_language_adds_its_list_to_the_ads() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(EASYLIST, "[Adblock Plus 2.0]\n||other.example^\n", NOW)?;
        library.keep(list("liste-fr"), RULES, NOW)?;
        assert!(
            library
                .blocker(usual())
                .is_some_and(|it| !blocks_the_ad(&it))
        );

        let french = Selection {
            region: Some(Region::French),
            ..usual()
        };
        // What was kept for the ads was made without the language's list.
        assert!(library.blocker(french).is_some_and(|it| blocks_the_ad(&it)));
        assert!(
            library
                .blocker(usual())
                .is_some_and(|it| !blocks_the_ad(&it))
        );
        Ok(())
    }

    #[test]
    fn kept_rules_that_cannot_be_read_are_made_again() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(EASYLIST, RULES, NOW)?;
        fs::write(directory.path().join("ads.bin"), b"from another version")?;
        assert!(
            library
                .blocker(usual())
                .is_some_and(|it| blocks_the_ad(&it))
        );

        let made = serde_json::to_string(&Made {
            making: MAKING,
            lists: vec![("easylist".to_string(), NOW)],
        })?;
        fs::write(
            directory.path().join("ads.bin"),
            format!("{made}\nnot rules"),
        )?;
        assert!(
            library
                .blocker(usual())
                .is_some_and(|it| blocks_the_ad(&it))
        );
        Ok(())
    }

    #[test]
    fn what_is_hidden_is_kept_with_the_rules_about_requests() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(EASYLIST, HIDING, NOW)?;
        // Made from the list, then read back from what was kept.
        for _ in 0..2 {
            let blocker = library.blocker(usual()).expect("a list was kept");
            assert!(hides_the_advert(&blocker));
        }
        Ok(())
    }

    #[test]
    fn rules_kept_when_nothing_was_hidden_are_made_again() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        library.keep(EASYLIST, HIDING, NOW)?;

        // As the version before kept them: the lists alone on the first
        // line, then the rules about requests and no other.
        let mut rules = adblock::FilterSet::new(false);
        rules.add_filter_list(
            HIDING.to_string(),
            adblock::lists::ParseOptions {
                rule_types: adblock::lists::RuleTypes::NetworkOnly,
                ..Default::default()
            },
        );
        let mut kept = serde_json::to_vec(&vec![("easylist", NOW)])?;
        kept.push(b'\n');
        kept.extend(adblock::Engine::new_with_filter_set(rules).serialize());
        fs::write(directory.path().join("ads.bin"), kept)?;

        let blocker = library.blocker(usual()).expect("a list was kept");
        assert!(blocks_the_ad(&blocker));
        assert!(hides_the_advert(&blocker));
        Ok(())
    }

    #[test]
    fn a_page_that_is_not_a_list_is_refused() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let mut library = Library::open(directory.path());
        let portal = "<!DOCTYPE html><html><body>Sign in to this network</body></html>";
        assert!(library.keep(EASYLIST, portal, NOW).is_err());
        assert!(library.keep(EASYLIST, "", NOW).is_err());
        assert_eq!(library.fetched(usual()), None);
        assert!(library.keep(EASYLIST, "! Title: a list\n", NOW).is_ok());
        Ok(())
    }
}
