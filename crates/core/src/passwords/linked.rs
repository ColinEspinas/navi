//! Sites that share their logins though their names differ: `amazon.com`
//! and `amazon.co.uk` are one account. Which do is what Apple's
//! password-manager-resources lists (`vendor/password-manager-resources`,
//! MIT licensed), as the Passwords app of macOS uses it.
//!
//! A login of a linked site is only ever suggested, apart from those of the
//! page's own site, and filled when the user chooses it: the list asks
//! that of who uses it.
//!
//! An entry of the list either has sites that all share (`shared`), or goes
//! one way: logins of `from` may be offered on `to`, where the site moved.
//! Those that shared in the past only (`shared-credentials-historical`)
//! are used for one thing: the same password on both is not one reused.

use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

const NOW: &str =
    include_str!("../../../../vendor/password-manager-resources/shared-credentials.json");
const BEFORE: &str = include_str!(
    "../../../../vendor/password-manager-resources/shared-credentials-historical.json"
);

#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    shared: Vec<String>,
    #[serde(default)]
    from: Vec<String>,
    #[serde(default)]
    to: Vec<String>,
}

/// What a site does in one entry of the list.
#[derive(Clone, Copy)]
struct Part {
    entry: usize,
    /// Its logins may be offered on the sites that take them.
    gives: bool,
    /// The logins of those that give are offered on it.
    takes: bool,
}

type Parts = HashMap<String, Vec<Part>>;

static LINKS: LazyLock<Parts> = LazyLock::new(|| parts(&[NOW]));
static LINKS_EVER: LazyLock<Parts> = LazyLock::new(|| parts(&[NOW, BEFORE]));

fn parts(lists: &[&str]) -> Parts {
    let mut parts = Parts::new();
    let mut entry = 0;
    for list in lists {
        let listed: Vec<Listed> = serde_json::from_str(list).unwrap_or_else(|error| {
            log::error!("the list of linked sites cannot be read: {error}");
            Vec::new()
        });
        for one in listed {
            for (sites, gives, takes) in [
                (one.shared, true, true),
                (one.from, true, false),
                (one.to, false, true),
            ] {
                for site in sites {
                    parts.entry(site).or_default().push(Part {
                        entry,
                        gives,
                        takes,
                    });
                }
            }
            entry += 1;
        }
    }
    parts
}

/// The parts of `host`: those of its own name, and of the names it is
/// under, as `login.example.com` is under `example.com`.
fn parts_of<'a>(parts: &'a Parts, host: &'a str) -> impl Iterator<Item = &'a Part> {
    std::iter::successors(Some(host), |name| Some(name.split_once('.')?.1))
        .filter_map(|name| parts.get(name))
        .flatten()
}

/// Whether a login kept for the host `kept` may be offered on `page`.
pub fn offered_on(kept: &str, page: &str) -> bool {
    parts_of(&LINKS, kept)
        .filter(|part| part.gives)
        .any(|gives| parts_of(&LINKS, page).any(|takes| takes.takes && takes.entry == gives.entry))
}

/// Whether the hosts `one` and `other` have, or had, the same accounts:
/// one password on both is then one login, not a password reused.
pub fn one_account(one: &str, other: &str) -> bool {
    parts_of(&LINKS_EVER, one)
        .any(|part| parts_of(&LINKS_EVER, other).any(|its| its.entry == part.entry))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_read_whole() {
        for list in [NOW, BEFORE] {
            let listed: Vec<Listed> = serde_json::from_str(list).expect("a list");
            assert!(listed.len() > 50);
            assert!(listed.iter().all(|one| {
                one.shared.len() > 1 || (!one.from.is_empty() && !one.to.is_empty())
            }));
        }
    }

    #[test]
    fn sites_that_share_are_linked_both_ways_and_with_their_hosts() {
        assert!(offered_on("codecanyon.net", "account.envato.com"));
        assert!(offered_on("envato.com", "codecanyon.net"));
        assert!(!offered_on("envato.com", "example.com"));
        // The end of a name is not a name it is under.
        assert!(!offered_on("notenvato.com", "codecanyon.net"));
    }

    #[test]
    fn a_site_that_moved_gives_its_logins_one_way() {
        assert!(offered_on("6play.fr", "www.m6.fr"));
        assert!(!offered_on("m6.fr", "6play.fr"));
        assert!(one_account("m6.fr", "6play.fr"));
    }

    #[test]
    fn sites_that_shared_before_are_one_account_and_offered_nothing() {
        assert!(one_account("aa.com", "americanairlines.com"));
        assert!(!offered_on("aa.com", "americanairlines.com"));
    }
}
