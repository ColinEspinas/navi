//! What the user's mods add to the pages of the sites they name: styles,
//! CSS a page takes in addition to its own, and scripts, run in a page
//! beside its own.
//!
//! A mod names a site by its host. The host stands for itself and for every
//! host under it: `github.com` is also `gist.github.com`, and
//! `news.ycombinator.com` is that one alone.

use std::sync::Arc;

/// The longest host read, in characters, as the name system allows.
const HOST_LENGTH: usize = 253;

/// What is wrong with `host` as the name of a site a mod adds to, if
/// anything.
pub fn problem_with(host: &str) -> Option<String> {
    if host.is_empty() {
        return Some("no site given".into());
    }
    if host.len() > HOST_LENGTH {
        return Some(format!("a site's name is at most {HOST_LENGTH} characters"));
    }
    if host.contains("://") || host.contains('/') {
        return Some("name only the site, such as github.com, without a scheme or path".into());
    }
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.';
    if !host.chars().all(allowed) {
        return Some(
            "a site's name can only have lowercase letters, digits, dots and dashes".into(),
        );
    }
    if host.split('.').any(str::is_empty) {
        return Some("a site's name can't have empty parts between dots".into());
    }
    None
}

/// The host of `url`, in lower case: `None` for an address with none.
pub fn host_of(url: &str) -> Option<String> {
    let (_, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host_and_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if host_and_port.starts_with('[') {
        // An IPv6 address, brackets and all: no mod names one.
        host_and_port.split_inclusive(']').next()?
    } else {
        host_and_port.split(':').next()?
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    (!host.is_empty()).then_some(host)
}

/// Whether `site`, as a mod names it, stands for `host`.
fn stands_for(site: &str, host: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|before| before.ends_with('.'))
}

/// A script a mod runs in the pages of a site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteScript {
    /// Where it comes from, as the page's console tells it: the mod's
    /// folder and the file, as `quieter/quiet.js`.
    pub name: String,
    pub text: Arc<str>,
}

/// One kind of addition of all the mods in force, in their order: the CSS
/// of their styles, or their scripts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SiteAdditions<A = Arc<str>> {
    /// A site, and what is added to its pages.
    additions: Vec<(String, A)>,
}

impl<A> Default for SiteAdditions<A> {
    fn default() -> Self {
        Self {
            additions: Vec::new(),
        }
    }
}

impl<A: Clone> SiteAdditions<A> {
    /// The additions of `sites`, a later one after an earlier one.
    pub fn of(sites: impl IntoIterator<Item = (String, A)>) -> Self {
        Self {
            additions: sites.into_iter().collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.additions.is_empty()
    }

    /// What the document at `url` takes: the addition of every site that
    /// stands for its host, in order. None when no site does.
    pub fn for_url(&self, url: &str) -> Vec<A> {
        let Some(host) = host_of(url) else {
            return Vec::new();
        };
        self.additions
            .iter()
            .filter(|(site, _)| stands_for(site, &host))
            .map(|(_, addition)| addition.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn additions(sites: &[(&str, &str)]) -> SiteAdditions {
        let sites: Vec<(String, Arc<str>)> = sites
            .iter()
            .map(|(site, text)| (site.to_string(), Arc::from(*text)))
            .collect();
        SiteAdditions::of(sites)
    }

    /// What the document at `url` takes, joined.
    fn for_url(additions: &SiteAdditions, url: &str) -> String {
        additions.for_url(url).join("|")
    }

    #[test]
    fn a_site_stands_for_itself_and_the_hosts_under_it() {
        let styles = additions(&[("github.com", "a{}"), ("news.ycombinator.com", "b{}")]);
        assert_eq!(for_url(&styles, "https://github.com/rust-lang"), "a{}");
        assert_eq!(for_url(&styles, "https://gist.github.com/x"), "a{}");
        assert_eq!(for_url(&styles, "https://GitHub.com./"), "a{}");
        assert_eq!(for_url(&styles, "https://user@github.com:8443/"), "a{}");
        assert_eq!(for_url(&styles, "https://notgithub.com/"), "");
        assert_eq!(for_url(&styles, "https://github.com.evil.example/"), "");
        assert_eq!(for_url(&styles, "https://news.ycombinator.com/item"), "b{}");
        assert_eq!(for_url(&styles, "https://ycombinator.com/"), "");
        assert_eq!(for_url(&styles, "about:blank"), "");
    }

    #[test]
    fn the_additions_for_one_site_come_in_order() {
        let styles = additions(&[("example.org", "first{}"), ("www.example.org", "second{}")]);
        assert_eq!(
            for_url(&styles, "https://www.example.org/"),
            "first{}|second{}"
        );
        assert_eq!(for_url(&styles, "https://example.org/"), "first{}");
    }

    #[test]
    fn a_site_is_named_by_its_host_alone() {
        for good in [
            "github.com",
            "news.ycombinator.com",
            "localhost",
            "a-b.example",
        ] {
            assert_eq!(problem_with(good), None, "{good}");
        }
        for bad in [
            "",
            "https://github.com",
            "github.com/rust",
            "GitHub.com",
            "*.github.com",
            "github..com",
            ".github.com",
        ] {
            assert!(problem_with(bad).is_some(), "{bad}");
        }
    }

    #[test]
    fn hosts_are_read_from_addresses() {
        assert_eq!(
            host_of("https://a.example/b?c#d").as_deref(),
            Some("a.example")
        );
        assert_eq!(host_of("http://[::1]:8080/").as_deref(), Some("[::1]"));
        assert_eq!(host_of("file:///C:/x.html"), None);
        assert_eq!(host_of("not an address"), None);
    }
}
