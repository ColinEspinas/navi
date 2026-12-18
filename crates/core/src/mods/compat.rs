//! Which versions of Navi a mod is written for: the `navi` field of its
//! manifest, a requirement as Cargo writes them, `">=0.2"`.
//!
//! The field is read before the rest of the manifest. A mod written for a
//! later Navi may use fields this one does not know: its author and its
//! user are told it needs a later Navi, not that a field is misspelled.

use semver::{Comparator, Op, Version, VersionReq};
use serde::Deserialize;

/// The version of Navi this is.
pub fn running() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version::new(0, 0, 0))
}

/// What a manifest says of the versions it is for, and nothing else of it.
#[derive(Deserialize)]
struct Wanted {
    #[serde(default)]
    navi: Option<serde_json::Value>,
}

/// Why the mod whose manifest is `manifest` cannot run on Navi `running`,
/// as its `navi` field says. Nothing when it says nothing, or when the
/// manifest is no JSON object: reading the rest of it says what is wrong.
pub fn problem_with(manifest: &str, running: &Version) -> Option<String> {
    let wanted: Wanted = serde_json::from_str(manifest).ok()?;
    let written = match wanted.navi? {
        serde_json::Value::String(written) => written,
        other => {
            return Some(format!(
                "\"navi\" is a version written as a string, as \">=0.2\", not {other}"
            ));
        }
    };
    let requirement = match VersionReq::parse(written.trim()) {
        Ok(requirement) => requirement,
        Err(error) => {
            return Some(format!(
                "\"navi\": {written:?} is not a version, as \">=0.2\": {error}"
            ));
        }
    };
    // A version of Navi made before a release is that release's, for what
    // mods it runs.
    let release = Version::new(running.major, running.minor, running.patch);
    if requirement.matches(&release) {
        return None;
    }
    let needs = requirement
        .comparators
        .iter()
        .find_map(|comparator| needs_later(comparator, &release))
        .unwrap_or_else(|| format!("Made for Navi {requirement}"));
    Some(format!("{needs}. This is {release}."))
}

/// What `comparator` asks for when `running` is older than the oldest
/// version it takes: nothing when it is not.
fn needs_later(comparator: &Comparator, running: &Version) -> Option<String> {
    let oldest = (
        comparator.major,
        comparator.minor.unwrap_or(0),
        comparator.patch.unwrap_or(0),
    );
    let here = (running.major, running.minor, running.patch);
    let mut written = comparator.major.to_string();
    for part in [comparator.minor, comparator.patch].into_iter().flatten() {
        written.push_str(&format!(".{part}"));
    }
    match comparator.op {
        Op::Greater if here <= oldest => Some(format!("Needs a Navi later than {written}")),
        Op::Exact if here < oldest => Some(format!("Needs Navi {written}")),
        Op::GreaterEq | Op::Tilde | Op::Caret | Op::Wildcard if here < oldest => {
            Some(format!("Needs Navi {written} or later"))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(version: &str, manifest: &str) -> Option<String> {
        problem_with(manifest, &Version::parse(version).expect("a version"))
    }

    #[test]
    fn a_mod_that_says_nothing_runs_on_any_navi() {
        assert_eq!(on("0.2.0", r#"{ "name": "A" }"#), None);
        // What is not JSON is told by the rest of the reading.
        assert_eq!(on("0.2.0", r#"{ "name": "#), None);
    }

    #[test]
    fn a_mod_for_this_navi_or_an_older_one_runs() {
        for written in [
            ">=0.2", ">=0.1.4", "0.2", "^0.2.0", "~0.2", "*", ">0.1", "=0.2.0",
        ] {
            let manifest = format!(r#"{{ "name": "A", "navi": "{written}" }}"#);
            assert_eq!(on("0.2.0", &manifest), None, "{written}");
        }
        // A version made before a release counts as that release.
        assert_eq!(on("0.2.0-beta.1", r#"{ "navi": ">=0.2" }"#), None);
    }

    #[test]
    fn a_mod_for_a_later_navi_says_which() {
        assert_eq!(
            on("0.2.0", r#"{ "navi": ">=0.3" }"#).as_deref(),
            Some("Needs Navi 0.3 or later. This is 0.2.0.")
        );
        assert_eq!(
            on("0.2.0", r#"{ "navi": "^1.0.2" }"#).as_deref(),
            Some("Needs Navi 1.0.2 or later. This is 0.2.0.")
        );
        assert_eq!(
            on("0.2.0", r#"{ "navi": ">0.2.0" }"#).as_deref(),
            Some("Needs a Navi later than 0.2.0. This is 0.2.0.")
        );
        assert_eq!(
            on("0.2.0", r#"{ "navi": ">=0.2, >=0.4" }"#).as_deref(),
            Some("Needs Navi 0.4 or later. This is 0.2.0.")
        );
    }

    #[test]
    fn a_mod_for_older_navis_only_says_what_it_is_for() {
        // "0.1" is "^0.1": before 1.0, a minor version breaks.
        assert_eq!(
            on("0.2.0", r#"{ "navi": "0.1" }"#).as_deref(),
            Some("Made for Navi ^0.1. This is 0.2.0.")
        );
        assert_eq!(
            on("0.2.0", r#"{ "navi": "<0.2" }"#).as_deref(),
            Some("Made for Navi <0.2. This is 0.2.0.")
        );
    }

    #[test]
    fn a_field_that_is_no_version_says_so() {
        let not_text = on("0.2.0", r#"{ "navi": 0.2 }"#).expect("refused");
        assert!(not_text.contains("as a string"), "{not_text}");
        let not_version = on("0.2.0", r#"{ "navi": "soon" }"#).expect("refused");
        assert!(
            not_version.contains("\"soon\" is not a version"),
            "{not_version}"
        );
    }

    #[test]
    fn this_navi_has_a_version() {
        assert_eq!(running().to_string(), env!("CARGO_PKG_VERSION"));
    }
}
