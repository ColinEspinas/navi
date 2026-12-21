//! What changed in each version, as the "What's new" page tells it, and
//! when to tell the user the browser was updated.
//!
//! The notes are a JSON file written by hand before each release (see
//! `docs/releasing.md`): the releases, newest first, each with its version,
//! its date and what changed: its features, each with a title, a few
//! sentences, and the name of a picture or a clip with how it is laid out,
//! then its smaller changes, a line each. [`ReleaseNotes::read`] refuses a
//! file whose versions do not parse or are out of order, so that a mistake
//! is found by the tests and never by a user.
//!
//! The notes of the next release are written as the work is done, in an
//! entry marked as a draft: only a debug build shows it, and a feature in
//! it may still wait for something.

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
    /// The day it was published, as `2026-12-18`. A draft may have none.
    pub date: String,
    /// Not released yet: shown by debug builds alone.
    pub draft: bool,
    /// What the release is about, in a few words. Empty for one that needs
    /// no more than its version.
    pub headline: String,
    /// A sentence or two under the headline.
    pub text: String,
    /// What it brought that is worth a picture and a few sentences.
    pub features: Vec<Feature>,
    /// The smaller changes, one plain line each.
    pub changes: Vec<String>,
}

/// A feature of a release.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    /// What it is, in a few words.
    pub title: String,
    /// What it does and how to reach it, in a few plain sentences.
    pub text: String,
    /// The file name of a picture of it, in the folder of the notes; none
    /// when empty. An animated WebP is a clip, and plays.
    #[serde(default)]
    pub image: String,
    /// The room it takes on the page.
    #[serde(default)]
    pub layout: Layout,
    /// As `"layout": "wide"`: how the notes said it before there were
    /// other layouts.
    #[serde(default)]
    wide: bool,
    /// What the picture is set on. Without one it fills its place, as one
    /// that has its ground in it does.
    #[serde(default)]
    pub ground: Option<Ground>,
    /// The picture runs off the ground's right and bottom edges: for a part
    /// of a window, which goes on past what is shown.
    #[serde(default)]
    pub bleed: bool,
    /// A few words under the picture, when it shows something the text does
    /// not say.
    #[serde(default)]
    pub caption: String,
    /// What it waits for before it can be told, such as a branch to be
    /// merged. Only a draft may have a feature that waits.
    #[serde(default)]
    pub waits_for: String,
}

/// The room a feature takes on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Across the page with a larger title, before all the others: what the
    /// release is about. One a release.
    Hero,
    /// Across the page, alone in its row.
    Wide,
    /// Across the page, the words beside the picture and not under it.
    /// From one to the next, the picture changes sides.
    Beside,
    /// Half of a row, with a picture. Without one, as [`Layout::Small`].
    #[default]
    Half,
    /// A third of a row, after the others, with a picture or none.
    Small,
}

/// What a picture is set on: a gradient between two of the hues of fndn's
/// tags, or one plain colour, in light and in dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ground {
    /// Blue to purple.
    Dusk,
    /// Orange to pink.
    Dawn,
    /// Cyan to blue.
    Sea,
    /// Green to cyan.
    Meadow,
    /// One quiet colour, for a picture with colours of its own.
    Plain,
}

impl Feature {
    /// How it is laid out, a feature without a picture being a small one:
    /// the room of the others is for the picture.
    pub fn laid_out(&self) -> Layout {
        match self.layout {
            Layout::Half if self.wide => Layout::Wide,
            Layout::Half if self.image().is_none() => Layout::Small,
            layout => layout,
        }
    }

    /// What it waits for, when it cannot be told yet.
    pub fn waits_for(&self) -> Option<&str> {
        Some(self.waits_for.trim()).filter(|what| !what.is_empty())
    }

    /// The words under its picture, if it has some.
    pub fn caption(&self) -> Option<&str> {
        Some(self.caption.trim()).filter(|caption| !caption.is_empty())
    }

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
    #[serde(default)]
    date: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    headline: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    features: Vec<Feature>,
    #[serde(default)]
    changes: Vec<String>,
}

impl ReleaseNotes {
    /// The notes `json` holds, or what is wrong with it: a version that
    /// does not parse, releases out of order, a date that is no day, a
    /// release that tells nothing, a feature with no title or no text, an
    /// empty change, a picture named with a folder, a layout that has no
    /// picture to lay out. And what only a draft may have: no date, a
    /// feature that waits, a place that is not the first.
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
            if release.draft && !releases.is_empty() {
                return Err(format!("{version} is a draft, and not the newest"));
            }
            let undated = release.draft && release.date.trim().is_empty();
            if day_of(&release.date).is_none() && !undated {
                return Err(format!(
                    "{version}: {:?} is not a date written as 2026-12-18",
                    release.date
                ));
            }
            if release.features.is_empty() && release.changes.is_empty() {
                return Err(format!("{version} tells of no feature and no change"));
            }
            if release
                .changes
                .iter()
                .any(|change| change.trim().is_empty())
            {
                return Err(format!("{version}: a change is empty"));
            }
            let heroes = release
                .features
                .iter()
                .filter(|feature| feature.laid_out() == Layout::Hero);
            if heroes.count() > 1 {
                return Err(format!("{version}: more than one hero"));
            }
            for feature in &release.features {
                if feature.title.trim().is_empty() || feature.text.trim().is_empty() {
                    return Err(format!("{version}: a feature has no title or no text"));
                }
                if feature
                    .image()
                    .is_some_and(|name| name.contains(['/', '\\']) || name.starts_with('.'))
                {
                    return Err(format!(
                        "{version}: {:?} names a folder; pictures are beside the notes",
                        feature.image
                    ));
                }
                let set = feature.ground.is_some() || feature.bleed || feature.caption().is_some();
                let shows = matches!(
                    feature.laid_out(),
                    Layout::Hero | Layout::Wide | Layout::Beside
                );
                // A feature that waits has its picture to come.
                if feature.image().is_none() && feature.waits_for().is_none() && (shows || set) {
                    return Err(format!(
                        "{version}: {:?} is laid out for a picture and has none",
                        feature.title
                    ));
                }
                if feature.bleed && feature.ground.is_none() {
                    return Err(format!(
                        "{version}: {:?} runs off a ground it does not have",
                        feature.title
                    ));
                }
                if let Some(what) = feature.waits_for()
                    && !release.draft
                {
                    return Err(format!(
                        "{version}: {:?} waits for {what}: tell it or take it out",
                        feature.title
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
                draft: release.draft,
                headline: release.headline.trim().to_string(),
                text: release.text.trim().to_string(),
                features: release.features,
                changes: release.changes,
            });
        }
        Ok(Self { releases })
    }

    /// The releases that are out, newest first.
    pub fn releases(&self) -> &[Release] {
        &self.releases[usize::from(self.draft().is_some())..]
    }

    /// The release being written, if there is one.
    pub fn draft(&self) -> Option<&Release> {
        self.releases.first().filter(|release| release.draft)
    }

    /// The releases, newest first, the one being written before them.
    pub fn with_draft(&self) -> &[Release] {
        &self.releases
    }

    /// Every picture named, in the order the features are.
    pub fn images(&self) -> impl Iterator<Item = &str> {
        self.releases
            .iter()
            .flat_map(|release| &release.features)
            .filter_map(Feature::image)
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

    const FEATURE: &str = r#"{ "title": "Splits", "text": "Drag a tab onto a split." }"#;

    #[test]
    fn the_notes_are_read_newest_first() {
        let read = notes(&format!(
            r#"{{ "version": "0.2.0", "date": "2026-12-18", "features": [{FEATURE}] }},
               {{ "version": "0.1.0", "date": "2026-11-02",
                  "features": [{{ "title": "Peek", "text": "Shift and a click.", "image": "peek.png" }}],
                  "changes": ["Tabs open faster."] }}"#
        ))
        .expect("the notes are well written");
        let versions: Vec<String> = read
            .releases()
            .iter()
            .map(|release| release.version.to_string())
            .collect();
        assert_eq!(versions, ["0.2.0", "0.1.0"]);
        assert_eq!(read.releases()[0].features[0].image(), None);
        assert!(read.releases()[0].changes.is_empty());
        assert_eq!(read.releases()[1].changes, ["Tabs open faster."]);
        assert_eq!(read.images().collect::<Vec<_>>(), ["peek.png"]);
        assert_eq!(read.releases()[0].date_said(), "18 December 2026");
        assert_eq!(read.releases()[1].date_said(), "2 November 2026");
    }

    #[test]
    fn notes_out_of_order_or_unreadable_are_refused() {
        let item = |version: &str, date: &str| {
            format!(r#"{{ "version": "{version}", "date": "{date}", "features": [{FEATURE}] }}"#)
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
            r#"{ "version": "0.1.0", "date": "2026-12-18", "features": [], "changes": [] }"#.into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18", "changes": [" "] }"#.into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "features": [{ "title": " ", "text": "Something." }] }"#
                .into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "features": [{ "title": "A", "text": "B", "image": "../a.png" }] }"#
                .into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "features": [{ "title": "A", "text": "B", "picture": "a.png" }] }"#
                .into(),
            r#"{ "version": "0.1.0", "date": "2026-12-18",
                 "items": [{ "title": "A", "line": "B" }] }"#
                .into(),
        ] {
            assert!(notes(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_draft_is_kept_apart_from_what_is_out() {
        let out =
            format!(r#"{{ "version": "0.1.0", "date": "2026-12-18", "features": [{FEATURE}] }}"#);
        let waits = r#"{ "title": "Passkeys", "text": "Soon.", "layout": "wide",
                         "waits_for": "its branch" }"#;
        let read = notes(&format!(
            r#"{{ "version": "0.2.0", "draft": true, "headline": "More", "features": [{waits}] }}, {out}"#
        ))
        .expect("a draft needs no date");
        assert_eq!(read.releases().len(), 1);
        assert_eq!(read.with_draft().len(), 2);
        let draft = read.draft().expect("there is a draft");
        assert_eq!(draft.headline, "More");
        assert_eq!(draft.features[0].waits_for(), Some("its branch"));
        assert!(notes(&out).expect("the notes are read").draft().is_none());

        // What a release may not have: no date, a feature that waits.
        for wrong in [
            format!(r#"{{ "version": "0.2.0", "features": [{FEATURE}] }}, {out}"#),
            format!(
                r#"{{ "version": "0.2.0", "date": "2026-12-20", "features": [{waits}] }}, {out}"#
            ),
            // And a draft comes first.
            format!(r#"{out}, {{ "version": "0.0.9", "draft": true, "features": [{FEATURE}] }}"#),
        ] {
            assert!(notes(&wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_feature_is_laid_out_by_what_it_has() {
        let read = |rest: &str| {
            notes(&format!(
                r#"{{ "version": "0.1.0", "date": "2026-12-18",
                      "features": [{{ "title": "A", "text": "B"{rest} }}] }}"#
            ))
            .map(|notes| notes.releases()[0].features[0].clone())
        };
        let laid_out = |rest: &str| read(rest).expect(rest).laid_out();
        assert_eq!(laid_out(""), Layout::Small);
        assert_eq!(laid_out(r#", "image": "a.png""#), Layout::Half);
        // As the notes of 0.2.0 say it.
        assert_eq!(
            laid_out(r#", "image": "a.png", "wide": true"#),
            Layout::Wide
        );
        assert_eq!(
            laid_out(r#", "image": "a.png", "layout": "beside""#),
            Layout::Beside
        );
        let set = read(
            r#", "image": "a.webp", "layout": "hero", "ground": "dusk", "bleed": true,
                 "caption": "In dark." "#,
        )
        .expect("a feature with all it can have");
        assert_eq!(set.ground, Some(Ground::Dusk));
        assert_eq!(set.caption(), Some("In dark."));
        for wrong in [
            r#", "layout": "wide""#,
            r#", "ground": "dusk""#,
            r#", "caption": "Nothing over it.""#,
            r#", "image": "a.png", "bleed": true"#,
            r#", "image": "a.png", "ground": "teal""#,
            r#", "image": "a.png", "layout": "huge""#,
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_release_has_one_hero() {
        let hero = r#"{ "title": "A", "text": "B", "image": "a.png", "layout": "hero" }"#;
        let with = |features: &str| {
            notes(&format!(
                r#"{{ "version": "0.1.0", "date": "2026-12-18", "features": [{features}] }}"#
            ))
        };
        assert!(with(hero).is_ok());
        assert!(with(&format!("{hero}, {hero}")).is_err());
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
