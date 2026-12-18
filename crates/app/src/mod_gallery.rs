//! The gallery: the mods people publish on GitHub, as repositories with the
//! topic `navi-mod`.
//!
//! GitHub's search is asked only when the user opens the gallery, and what
//! it said is kept in memory for a few minutes: going back and forth does
//! not ask again. Each mod's picture, `preview.png` at the root of its
//! repository, is fetched only for the gallery as well. Nothing here
//! reaches the network: it says what to fetch, and reads what came.

use crate::mod_install::{Failure, Link};
use serde::Deserialize;
use std::time::{Duration, Instant};

/// The topic a repository has to be listed.
pub const TOPIC: &str = "navi-mod";
/// What GitHub is asked: the repositories with the topic, the most starred
/// first.
pub const SEARCH: &str =
    "https://api.github.com/search/repositories?q=topic:navi-mod&sort=stars&order=desc&per_page=50";
/// How long what GitHub said is shown without asking again.
pub const KEPT_FOR: Duration = Duration::from_secs(10 * 60);
/// The largest preview fetched.
pub const PREVIEW_LIMIT: usize = 2 * 1024 * 1024;

/// A mod of the gallery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    /// `owner/repo`.
    pub full_name: String,
    pub name: String,
    pub owner: String,
    pub description: String,
    pub stars: u64,
    default_branch: String,
}

impl Listing {
    /// Where it is added from: its repository.
    pub fn link(&self) -> Link {
        Link::GitHub {
            owner: self.owner.clone(),
            repo: self.name.clone(),
            reference: None,
            path: String::new(),
        }
    }

    /// Where its picture is.
    pub fn preview(&self) -> String {
        format!(
            "https://raw.githubusercontent.com/{}/{}/preview.png",
            self.full_name, self.default_branch
        )
    }
}

#[derive(Deserialize)]
struct Found {
    items: Vec<Repository>,
}

#[derive(Deserialize)]
struct Repository {
    name: String,
    full_name: String,
    owner: Owner,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    stargazers_count: u64,
    #[serde(default)]
    default_branch: Option<String>,
    #[serde(default)]
    archived: bool,
}

#[derive(Deserialize)]
struct Owner {
    login: String,
}

/// The mods of what GitHub's search answered, in its order. A repository
/// whose names cannot be put in an address is left out, as is one its
/// owner archived.
pub fn read(json: &[u8]) -> Result<Vec<Listing>, String> {
    let found: Found =
        serde_json::from_slice(json).map_err(|_| "GitHub answered something else.".to_string())?;
    let plain = |part: &str| {
        !part.is_empty()
            && part != ".."
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    Ok(found
        .items
        .into_iter()
        .filter(|repository| !repository.archived)
        .filter_map(|repository| {
            let branch = repository.default_branch.unwrap_or_else(|| "HEAD".into());
            let named = plain(&repository.owner.login)
                && plain(&repository.name)
                && repository.full_name
                    == format!("{}/{}", repository.owner.login, repository.name)
                && branch.split('/').all(plain);
            named.then(|| Listing {
                full_name: repository.full_name,
                name: repository.name,
                owner: repository.owner.login,
                description: repository
                    .description
                    .unwrap_or_default()
                    .chars()
                    .take(300)
                    .collect(),
                stars: repository.stargazers_count,
                default_branch: branch,
            })
        })
        .collect())
}

/// What the gallery shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Gallery {
    /// Not opened yet: GitHub was not asked.
    #[default]
    Unasked,
    Loading,
    Listed {
        mods: Vec<Listing>,
        at: Instant,
    },
    /// GitHub did not answer, for this reason.
    Failed(String),
}

impl Gallery {
    /// Whether GitHub is to be asked as the gallery opens: it was not, or
    /// what it said is old, or it failed.
    pub fn wants_asking(&self, now: Instant) -> bool {
        match self {
            Gallery::Unasked | Gallery::Failed(_) => true,
            Gallery::Loading => false,
            Gallery::Listed { at, .. } => now.duration_since(*at) >= KEPT_FOR,
        }
    }

    /// GitHub answered, at `now`.
    pub fn answered(&mut self, result: Result<Vec<u8>, Failure>, now: Instant) {
        *self = match result {
            Ok(json) => match read(&json) {
                Ok(mods) => Gallery::Listed { mods, at: now },
                Err(problem) => Gallery::Failed(problem),
            },
            Err(Failure::Status(403 | 429)) => Gallery::Failed(
                "GitHub limits how often the gallery can load. Try again in a minute.".into(),
            ),
            Err(Failure::Network) => Gallery::Failed("GitHub could not be reached.".into()),
            Err(failure) => Gallery::Failed(crate::mod_install::failure_said(SEARCH, failure)),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUND: &str = r#"{
        "total_count": 3,
        "incomplete_results": false,
        "items": [
            { "name": "clock", "full_name": "someone/clock", "owner": { "login": "someone" },
              "description": "A clock in the sidebar.", "stargazers_count": 12, "default_branch": "main" },
            { "name": "old", "full_name": "someone/old", "owner": { "login": "someone" },
              "description": null, "stargazers_count": 40, "default_branch": "main", "archived": true },
            { "name": "odd", "full_name": "someone/odd", "owner": { "login": "someone" },
              "stargazers_count": 1, "default_branch": "../../x" }
        ]
    }"#;

    #[test]
    fn the_gallery_lists_the_repositories_github_found() {
        let listed = read(FOUND.as_bytes()).expect("listed");
        assert_eq!(listed.len(), 1);
        let clock = &listed[0];
        assert_eq!((clock.owner.as_str(), clock.stars), ("someone", 12));
        assert_eq!(
            clock.preview(),
            "https://raw.githubusercontent.com/someone/clock/main/preview.png"
        );
        assert_eq!(clock.link().address(), "https://github.com/someone/clock");
        assert!(read(b"[]").is_err());
        assert_eq!(read(br#"{ "items": [] }"#), Ok(vec![]));
    }

    #[test]
    fn what_github_said_is_kept_a_while_and_a_limit_is_said_plainly() {
        let now = Instant::now();
        let mut gallery = Gallery::default();
        assert!(gallery.wants_asking(now));
        gallery = Gallery::Loading;
        assert!(!gallery.wants_asking(now));
        gallery.answered(Ok(FOUND.as_bytes().to_vec()), now);
        assert!(matches!(&gallery, Gallery::Listed { mods, .. } if mods.len() == 1));
        assert!(!gallery.wants_asking(now + Duration::from_secs(60)));
        assert!(gallery.wants_asking(now + KEPT_FOR));

        gallery.answered(Err(Failure::Status(403)), now);
        assert_eq!(
            gallery,
            Gallery::Failed(
                "GitHub limits how often the gallery can load. Try again in a minute.".into()
            )
        );
        assert!(gallery.wants_asking(now));
    }
}
