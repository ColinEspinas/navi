//! Styles the user's mods give sites: CSS a page takes in addition to its
//! own, for the sites a mod names.
//!
//! A mod names a site by its host. The host stands for itself and for every
//! host under it: `github.com` is also `gist.github.com`, and
//! `news.ycombinator.com` is that one alone.

use std::sync::Arc;

/// The longest host read, in characters, as the name system allows.
const HOST_LENGTH: usize = 253;

/// What is wrong with `host` as the name of a site a mod styles, if
/// anything.
pub fn problem_with(host: &str) -> Option<String> {
    if host.is_empty() {
        return Some("no site is named".into());
    }
    if host.len() > HOST_LENGTH {
        return Some(format!("a site's name is at most {HOST_LENGTH} characters"));
    }
    if host.contains("://") || host.contains('/') {
        return Some("name the site alone, as github.com, without a scheme or a path".into());
    }
    let allowed = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '.';
    if !host.chars().all(allowed) {
        return Some("a site's name has lower-case letters, digits, dots and dashes only".into());
    }
    if host.split('.').any(str::is_empty) {
        return Some("a site's name has no empty part between its dots".into());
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

/// The styles of all the mods in force, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteStyles {
    /// A site, and the CSS for it.
    styles: Vec<(String, Arc<str>)>,
}

impl SiteStyles {
    /// The styles of `sites`, a later one after an earlier one.
    pub fn of<'a>(sites: impl IntoIterator<Item = &'a (String, Arc<str>)>) -> Self {
        Self {
            styles: sites.into_iter().cloned().collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    /// The CSS for the document at `url`: that of every site that stands
    /// for its host, in order. Empty when none does.
    pub fn for_url(&self, url: &str) -> String {
        let Some(host) = host_of(url) else {
            return String::new();
        };
        let mut css = String::new();
        for (site, style) in &self.styles {
            if stands_for(site, &host) {
                if !css.is_empty() {
                    css.push('\n');
                }
                css.push_str(style);
            }
        }
        css
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn styles(sites: &[(&str, &str)]) -> SiteStyles {
        let sites: Vec<(String, Arc<str>)> = sites
            .iter()
            .map(|(site, css)| (site.to_string(), Arc::from(*css)))
            .collect();
        SiteStyles::of(&sites)
    }

    #[test]
    fn a_site_stands_for_itself_and_the_hosts_under_it() {
        let styles = styles(&[("github.com", "a{}"), ("news.ycombinator.com", "b{}")]);
        assert_eq!(styles.for_url("https://github.com/rust-lang"), "a{}");
        assert_eq!(styles.for_url("https://gist.github.com/x"), "a{}");
        assert_eq!(styles.for_url("https://GitHub.com./"), "a{}");
        assert_eq!(styles.for_url("https://user@github.com:8443/"), "a{}");
        assert_eq!(styles.for_url("https://notgithub.com/"), "");
        assert_eq!(styles.for_url("https://github.com.evil.example/"), "");
        assert_eq!(styles.for_url("https://news.ycombinator.com/item"), "b{}");
        assert_eq!(styles.for_url("https://ycombinator.com/"), "");
        assert_eq!(styles.for_url("about:blank"), "");
    }

    #[test]
    fn the_styles_for_one_site_come_in_order() {
        let styles = styles(&[("example.org", "first{}"), ("www.example.org", "second{}")]);
        assert_eq!(
            styles.for_url("https://www.example.org/"),
            "first{}\nsecond{}"
        );
        assert_eq!(styles.for_url("https://example.org/"), "first{}");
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
