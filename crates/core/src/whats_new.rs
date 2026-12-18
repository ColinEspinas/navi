//! What changed in each version, as the "What's new" page tells it, and
//! when to tell the user the browser was updated.
//!
//! The notes are a JSON file written by hand before each release (see
//! `docs/releasing.md`): the releases, newest first, each with its version,
//! its date and what changed, a title and one plain line each, with the
//! name of a picture when there is one. [`ReleaseNotes::read`] refuses a
//! file whose versions do not parse or are out of order, so that a mistake
//! is found by the tests and never by a user.

use semver::Version;
use serde::Deserialize;

/// The months, as a date is written for the user.
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

/// Every release's notes, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNotes {
    releases: Vec<Release>,
}

/// What one version brought.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    /// The day it was published, as `2026-12-18`.
    pub date: String,
    pub items: Vec<Item>,
}

/// One change.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Item {
    /// What it is, in a few words.
    pub title: String,
    /// What it does, in one plain line.
    pub line: String,
    /// The file name of a picture of it, in the folder of the notes; none
    /// when empty.
    #[serde(default)]
    pub image: String,
}

impl Item {
    /// The file name of its picture, if it has one.
    pub fn image(&self) -> Option<&str> {
        Some(self.image.trim()).filter(|name| !name.is_empty())
    }
}

/// The file as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    releases: Vec<WrittenRelease>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenRelease {
    version: String,
    date: String,
    items: Vec<Item>,
}

impl ReleaseNotes {
    /// The notes `json` holds, or what is wrong with it: a version that
    /// does not parse, releases out of order, a date that is no day, an
    /// item with no title or no line, a picture named with a folder.
    pub fn read(json: &str) -> Result<Self, String> {
        let written: Written =
            serde_json::from_str(json).map_err(|error| format!("not the notes' JSON: {error}"))?;
        if written.releases.is_empty() {
            return Err("no release".into());
        }
        let mut releases = Vec::with_capacity(written.releases.len());
        for release in written.releases {
            let version = Version::parse(release.version.trim())
                .map_err(|error| format!("{:?} is not a version: {error}", release.version))?;
            if day_of(&release.date).is_none() {
                return Err(format!(
                    "{version}: {:?} is not a date written as 2026-12-18",
                    release.date
                ));
            }
            if release.items.is_empty() {
                return Err(format!("{version} has no item"));
            }
            for item in &release.items {
                if item.title.trim().is_empty() || item.line.trim().is_empty() {
                    return Err(format!("{version}: an item has no title or no line"));
                }
                if item
                    .image()
                    .is_some_and(|name| name.contains(['/', '\\']) || name.starts_with('.'))
                {
                    return Err(format!(
                        "{version}: {:?} names a folder; pictures are beside the notes",
                        item.image
                    ));
                }
            }
            if let Some(newer) = releases.last().map(|newer: &Release| &newer.version)
                && *newer <= version
            {
                return Err(format!("{version} comes after {newer}: newest first"));
            }
            releases.push(Release {
                version,
                date: release.date.trim().to_string(),
                items: release.items,
            });
        }
        Ok(Self { releases })
    }

    /// The releases, newest first.
    pub fn releases(&self) -> &[Release] {
        &self.releases
    }

    /// Every picture named, in the order the items are.
    pub fn images(&self) -> impl Iterator<Item = &str> {
        self.releases
            .iter()
            .flat_map(|release| &release.items)
            .filter_map(Item::image)
    }
}

impl Release {
    /// The day it was published, for the user: "18 December 2026".
    pub fn date_said(&self) -> String {
        match day_of(&self.date) {
            Some((year, month, day)) => format!("{day} {} {year}", MONTHS[month - 1]),
            None => self.date.clone(),
        }
    }
}

/// The year, the month (from 1) and the day of `date`, written as
/// `2026-12-18`, when it is one.
fn day_of(date: &str) -> Option<(u32, usize, u32)> {
    let mut parts = date.trim().split('-');
    let mut number = |digits: usize| {
        let part = parts.next()?;
        (part.len() == digits && part.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let (year, month, day) = (number(4)?, number(2)?, number(2)?);
    if parts.next().is_some() || !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days)
        .contains(&day)
        .then_some((year, month as usize, day))
}

/// Whether to tell the user, as the browser starts, that it was updated:
/// the profile last ran `last`, an older version than `running`, which it
/// runs now. A profile made by this start is never told: the welcome
/// covers it. One that kept no version was last run by a browser that kept
/// none, which is older than this one.
pub fn tells_update(last: Option<&str>, running: &str, new_profile: bool) -> bool {
    if new_profile {
        return false;
    }
    let Ok(running) = Version::parse(running.trim()) else {
        return false;
    };
    match last {
        None => true,
        Some(last) => Version::parse(last.trim()).is_ok_and(|last| last < running),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes(releases: &str) -> Result<ReleaseNotes, String> {
        ReleaseNotes::read(&format!(r#"{{ "releases": [{releases}] }}"#))
    }

    const ITEM: &str = r#"{ "title": "Splits", "line": "Drag a tab onto a split." }"#;

    #[test]
    fn the_notes_are_read_newest_first() {
        let read = notes(&format!(
            r#"{{ "version": "0.2.0", "date": "2026-12-18", "items": [{ITEM}] }},
               {{ "version": "0.1.0", "date": "2026-11-02",
                  "items": [{{ "title": "Peek", "line": "Shift and a click.", "image": "peek.png" }}] }}"#
        ))
        .expect("the notes are well written");
        let versions: Vec<String> = read
            .releases()
            .iter()
            .map(|release| release.version.to_string())
            .collect();
        assert_eq!(versions, ["0.2.0", "0.1.0"]);
        assert_eq!(read.releases()[0].items[0].image(), None);
        assert_eq!(read.images().collect::<Vec<_>>(), ["peek.png"]);
        assert_eq!(read.releases()[0].date_said(), "18 December 2026");
        assert_eq!(read.releases()[1].date_said(), "2 November 2026");
    }

    #[test]
    fn notes_out_of_order_or_unreadable_are_refused() {
        let item = |version: &str, date: &str| {
            format!(r#"{{ "version": "{version}", "date": "{date}", "items": [{ITEM}] }}"#)
        };
        for wrong in [
            String::new(),
            item("0.1", "2026-12-18"),
            item("v0.1.0", "2026-12-18"),
            item("0.1.0", "18/12/2026"),
            item("0.1.0", "2026-02-30"),
            item("0.1.0", "2026-13-01"),
            format!(
                "{}, {}",
                item("0.1.0", "2026-12-01"),
                item("0.2.0", "2026-12-18")
            ),
            format!(
                "{}, {}",
                item("0.1.0", "2026-12-01"),
                item("0.1.0", "2026-12-18")
            ),
            r#"{ "version": "0.1.0", "date": "2026-12-18", "items": [] }"#.into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "items": [{ "title": " ", "line": "Something." }] }"#
                .into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "items": [{ "title": "A", "line": "B", "image": "../a.png" }] }"#
                .into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "items": [{ "title": "A", "line": "B", "picture": "a.png" }] }"#
                .into(),
        ] {
            assert!(notes(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn an_update_is_told_once_from_an_older_version() {
        // Updated.
        assert!(tells_update(Some("0.1.0"), "0.2.0", false));
        assert!(tells_update(Some("0.1.9"), "0.1.10", false));
        // Kept by a browser that kept no version: an older one.
        assert!(tells_update(None, "0.2.0", false));
        // The same version again, an older one, or a new profile.
        assert!(!tells_update(Some("0.2.0"), "0.2.0", false));
        assert!(!tells_update(Some("0.3.0"), "0.2.0", false));
        assert!(!tells_update(None, "0.2.0", true));
        assert!(!tells_update(Some("0.1.0"), "0.2.0", true));
        // What cannot be read tells nothing.
        assert!(!tells_update(Some("soon"), "0.2.0", false));
    }
}
