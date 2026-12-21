//! Where a saved login belongs: the origin of the page it was saved on.
//!
//! A login is kept under the exact origin the browser saw the page at, as
//! its scheme, its host and its port: `https://accounts.example.com`. It is
//! never kept under what a page says of itself. It is offered on that
//! origin, and, as a second group the user chooses from and that is never
//! filled by itself, on the other hosts of the same site: those that share
//! the registrable domain the public suffix list gives, as
//! `www.example.com` and `accounts.example.com` share `example.com`. So are
//! the sites of one account under two names, both encrypted: see
//! [`super::linked`].

use serde::{Deserialize, Serialize};
use std::fmt;

/// The origin of a page that a login is kept for: `https://example.com`, or
/// `http://localhost:8080`. Only the pages of the web have one: an address
/// of another scheme, a file, a document written in its address, has none.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LoginOrigin(String);

impl LoginOrigin {
    /// The origin of the page at `address`, or `None` for an address that
    /// is not a page of the web. An address without its scheme, as other
    /// managers sometimes keep them, is read as one of `https`.
    pub fn of(address: &str) -> Option<Self> {
        let address = address.trim();
        let parsed = match url::Url::parse(address) {
            Ok(parsed) => parsed,
            // `example.com/login`: no scheme at all.
            Err(url::ParseError::RelativeUrlWithoutBase) => {
                url::Url::parse(&format!("https://{address}")).ok()?
            }
            Err(_) => return None,
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return None;
        }
        parsed.host_str().filter(|host| !host.is_empty())?;
        match parsed.origin() {
            origin @ url::Origin::Tuple(..) => Some(Self(origin.ascii_serialization())),
            url::Origin::Opaque(_) => None,
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the page is reached without encryption.
    pub fn is_plain_http(&self) -> bool {
        self.0.starts_with("http://")
    }

    /// The host, as the address writes it: `accounts.example.com`, or
    /// `[::1]` for an address of IPv6.
    pub fn host(&self) -> &str {
        let rest = self
            .0
            .split_once("://")
            .map_or(self.0.as_str(), |(_, rest)| rest);
        match rest.strip_prefix('[') {
            // `[::1]:8080`: the port follows the bracket.
            Some(_) => rest.split_inclusive(']').next().unwrap_or(rest),
            None => rest.split(':').next().unwrap_or(rest),
        }
    }

    /// What the user knows the origin by: its host without a leading
    /// `www.`, with its port when it has one other than its scheme's.
    pub fn site(&self) -> String {
        let rest = self
            .0
            .split_once("://")
            .map_or(self.0.as_str(), |(_, rest)| rest);
        rest.strip_prefix("www.").unwrap_or(rest).to_string()
    }

    /// The registrable domain of the host, as the public suffix list has
    /// it: `example.com` for `accounts.example.com`, `example.co.uk` for
    /// `www.example.co.uk`. `None` for an address of IP, or for a host that
    /// is a public suffix itself or has a single label, as `localhost`:
    /// such a host shares its logins with no other.
    pub fn registrable_domain(&self) -> Option<&str> {
        let host = self.host();
        if host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok() {
            return None;
        }
        let domain = psl::domain_str(host)?;
        // A host the list knows nothing of is a suffix of one label: its
        // "domain" would be two labels of it, which is right for a name of
        // the web and says nothing of a name of the local network alone.
        (domain.contains('.')).then_some(domain)
    }

    /// How a login kept for `self` stands to a page at `page`.
    pub fn matching(&self, page: &LoginOrigin) -> Match {
        if self == page {
            return Match::Exact;
        }
        let same_domain = match (self.registrable_domain(), page.registrable_domain()) {
            (Some(ours), Some(theirs)) => ours == theirs,
            _ => false,
        };
        // A login of an encrypted page is never offered to a page that is
        // not: what is typed there travels where others can read it. The
        // other way round is offered, as for a site that moved to `https`.
        let scheme_fits = self.is_plain_http() == page.is_plain_http() || self.is_plain_http();
        let linked = || {
            !self.is_plain_http()
                && !page.is_plain_http()
                && super::linked::offered_on(self.host(), page.host())
        };
        if (same_domain && scheme_fits) || linked() {
            Match::SameSite
        } else {
            Match::None
        }
    }
}

/// How a login stands to the page it might be offered on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// It was kept for the origin of the page: it is offered first, and
    /// filled when chosen.
    Exact,
    /// It was kept for another host of the same site, or for a site of the
    /// same account: it is offered apart,
    /// as such, and only ever filled when the user chooses it.
    SameSite,
    /// It is not offered.
    None,
}

impl fmt::Display for LoginOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<LoginOrigin> for String {
    fn from(origin: LoginOrigin) -> Self {
        origin.0
    }
}

impl TryFrom<String> for LoginOrigin {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        match LoginOrigin::of(&text) {
            Some(origin) if origin.0 == text => Ok(origin),
            _ => Err(format!("{text} is not the origin of a page")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(address: &str) -> LoginOrigin {
        LoginOrigin::of(address).expect("an origin")
    }

    #[test]
    fn an_origin_is_the_scheme_the_host_and_a_port_other_than_the_scheme_s() {
        assert_eq!(
            origin("https://Accounts.Example.com/login?next=/").as_str(),
            "https://accounts.example.com"
        );
        assert_eq!(
            origin("http://localhost:8080/x").as_str(),
            "http://localhost:8080"
        );
        assert_eq!(
            origin("https://example.com:443/").as_str(),
            "https://example.com"
        );
        assert_eq!(origin("example.com/login").as_str(), "https://example.com");
    }

    #[test]
    fn what_is_not_a_page_of_the_web_has_no_origin() {
        for address in [
            "file:///C:/page.html",
            "data:text/html,<form>",
            "about:blank",
            "android://com.example.app",
            "chrome://settings",
            "",
            "javascript:alert(1)",
        ] {
            assert_eq!(LoginOrigin::of(address), None, "{address}");
        }
    }

    #[test]
    fn the_site_is_the_host_without_www_and_with_its_port() {
        assert_eq!(origin("https://www.example.com/").site(), "example.com");
        assert_eq!(origin("http://127.0.0.1:8000/").site(), "127.0.0.1:8000");
        assert_eq!(origin("https://[::1]:8443/").host(), "[::1]");
    }

    #[test]
    fn the_same_origin_matches_exactly() {
        let page = origin("https://example.com/login");
        assert_eq!(origin("https://example.com").matching(&page), Match::Exact);
    }

    #[test]
    fn other_hosts_of_the_same_site_match_as_such() {
        let page = origin("https://accounts.example.com/");
        assert_eq!(
            origin("https://www.example.com").matching(&page),
            Match::SameSite
        );
        assert_eq!(
            origin("https://example.com").matching(&page),
            Match::SameSite
        );
        // The public suffix list knows that these are two sites.
        let page = origin("https://alice.github.io/");
        assert_eq!(origin("https://bob.github.io").matching(&page), Match::None);
        let page = origin("https://shop.example.co.uk/");
        assert_eq!(
            origin("https://www.example.co.uk").matching(&page),
            Match::SameSite
        );
        assert_eq!(
            origin("https://www.other.co.uk").matching(&page),
            Match::None
        );
    }

    #[test]
    fn a_login_of_an_encrypted_page_is_not_offered_to_a_plain_one() {
        let plain = origin("http://www.example.com/");
        assert_eq!(origin("https://example.com").matching(&plain), Match::None);
        let encrypted = origin("https://www.example.com/");
        assert_eq!(
            origin("http://example.com").matching(&encrypted),
            Match::SameSite
        );
        // The same host over the other scheme is another origin.
        assert_eq!(
            origin("http://www.example.com").matching(&encrypted),
            Match::SameSite
        );
    }

    #[test]
    fn a_linked_site_matches_as_the_same_site_when_both_are_encrypted() {
        let page = origin("https://account.envato.com/");
        assert_eq!(
            origin("https://codecanyon.net").matching(&page),
            Match::SameSite
        );
        assert_eq!(origin("http://codecanyon.net").matching(&page), Match::None);
    }

    #[test]
    fn addresses_of_ip_and_local_names_share_with_no_other() {
        let page = origin("http://127.0.0.1:8000/");
        assert_eq!(origin("http://127.0.0.1:9000").matching(&page), Match::None);
        let page = origin("http://localhost:8000/");
        assert_eq!(origin("http://localhost:9000").matching(&page), Match::None);
        assert_eq!(
            origin("http://localhost:8000").matching(&page),
            Match::Exact
        );
    }

    #[test]
    fn an_origin_is_kept_as_text_and_read_back_only_as_one() {
        let kept = serde_json::to_string(&origin("https://example.com")).expect("json");
        assert_eq!(kept, "\"https://example.com\"");
        assert!(serde_json::from_str::<LoginOrigin>("\"https://example.com/path\"").is_err());
        assert!(serde_json::from_str::<LoginOrigin>("\"file:///x\"").is_err());
    }
}
