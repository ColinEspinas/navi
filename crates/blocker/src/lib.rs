//! The blocker: what refuses the requests a page makes for ads and trackers.
//!
//! A [`Blocker`] follows filter lists, the lists of rules that projects such
//! as EasyList publish. It answers one question, [`Blocker::blocks`], from
//! any thread. The [`Library`] is where the lists are kept on the user's
//! machine between runs, and where a blocker that follows them comes from.
//!
//! This crate knows nothing of the web engine nor of where the lists are
//! fetched from the network: it is given their text.

mod library;

pub use library::{DEFAULT_LISTS, FilterList, Library};

use adblock::{
    Engine, FilterSet,
    lists::{ParseOptions, RuleTypes},
};
use std::fmt;

/// What a page asks the network for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request<'a> {
    pub url: &'a str,
    /// The address of the page the request is made for: the one the user
    /// sees, also when the request comes from a frame inside it.
    pub page_url: &'a str,
    pub kind: Kind,
}

/// What a request is for. Rules may apply to some kinds only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The page itself.
    Document,
    /// A page inside the page.
    Frame,
    Stylesheet,
    Script,
    Image,
    Font,
    Media,
    Object,
    /// Data a script asks for.
    Fetch,
    /// A report sent without expecting an answer.
    Ping,
    Other,
}

impl Kind {
    /// The kind as filter lists name it.
    fn in_rules(self) -> &'static str {
        match self {
            Kind::Document => "document",
            Kind::Frame => "subdocument",
            Kind::Stylesheet => "stylesheet",
            Kind::Script => "script",
            Kind::Image => "image",
            Kind::Font => "font",
            Kind::Media => "media",
            Kind::Object => "object",
            Kind::Fetch => "xmlhttprequest",
            Kind::Ping => "ping",
            Kind::Other => "other",
        }
    }
}

pub struct Blocker {
    engine: Engine,
}

impl Blocker {
    /// A blocker that follows the rules of `lists`, each the text of a
    /// filter list. Only the rules about requests are kept: those that hide
    /// parts of a page are not followed yet.
    pub fn following(lists: impl IntoIterator<Item = String>) -> Self {
        let mut rules = FilterSet::new(false);
        for list in lists {
            rules.add_filter_list(
                list,
                ParseOptions {
                    rule_types: RuleTypes::NetworkOnly,
                    ..ParseOptions::default()
                },
            );
        }
        Self {
            engine: Engine::new_with_filter_set(rules),
        }
    }

    /// Whether the lists say to refuse `request`. A request the blocker
    /// cannot make sense of, such as one without a host, is let through.
    pub fn blocks(&self, request: &Request) -> bool {
        // The method is not known here. Rules that depend on it are rare, and
        // without one they do not apply.
        let Ok(request) = adblock::request::Request::new(
            request.url,
            request.page_url,
            request.kind.in_rules(),
            "",
        ) else {
            return false;
        };
        self.engine.check_network_request(&request).should_block()
    }

    /// The blocker in a form that [`Blocker::from_bytes`] reads back much
    /// faster than the lists are read.
    pub fn to_bytes(&self) -> Vec<u8> {
        self.engine.serialize()
    }

    /// Reads a blocker back. Fails for bytes that are not a blocker's, which
    /// includes those written by a version whose format differs.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Unreadable> {
        let mut engine = Engine::default();
        engine.deserialize(bytes).map_err(|_| Unreadable)?;
        Ok(Self { engine })
    }
}

impl fmt::Debug for Blocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Blocker").finish_non_exhaustive()
    }
}

/// The bytes are not a blocker this version can read.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a blocker this version can read")
    }
}

impl std::error::Error for Unreadable {}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: &str = "\
[Adblock Plus 2.0]
! Title: Rules for tests
||ads.example^
||tracker.example^$third-party
/banner/*$image
@@||ads.example/allowed^
example.org##.advert
";

    fn blocker() -> Blocker {
        Blocker::following([RULES.to_string()])
    }

    fn request<'a>(url: &'a str, page_url: &'a str, kind: Kind) -> Request<'a> {
        Request {
            url,
            page_url,
            kind,
        }
    }

    #[test]
    fn a_request_the_lists_name_is_refused() {
        let blocker = blocker();
        assert!(blocker.blocks(&request(
            "https://ads.example/show.js",
            "https://news.example/",
            Kind::Script
        )));
        assert!(!blocker.blocks(&request(
            "https://cdn.example/app.js",
            "https://news.example/",
            Kind::Script
        )));
    }

    #[test]
    fn an_exception_lets_the_request_through() {
        assert!(!blocker().blocks(&request(
            "https://ads.example/allowed",
            "https://news.example/",
            Kind::Script
        )));
    }

    #[test]
    fn a_rule_for_third_parties_spares_the_site_itself() {
        let blocker = blocker();
        let pixel = "https://tracker.example/pixel.gif";
        assert!(blocker.blocks(&request(pixel, "https://news.example/", Kind::Image)));
        assert!(!blocker.blocks(&request(pixel, "https://www.tracker.example/", Kind::Image)));
    }

    #[test]
    fn a_rule_for_a_kind_spares_the_others() {
        let blocker = blocker();
        let url = "https://cdn.example/banner/top";
        assert!(blocker.blocks(&request(url, "https://news.example/", Kind::Image)));
        assert!(!blocker.blocks(&request(url, "https://news.example/", Kind::Script)));
    }

    #[test]
    fn what_cannot_be_read_as_a_request_is_let_through() {
        assert!(!blocker().blocks(&request(
            "data:text/plain,ads.example",
            "https://news.example/",
            Kind::Other
        )));
    }

    #[test]
    fn a_blocker_comes_back_from_its_bytes() {
        let read = Blocker::from_bytes(&blocker().to_bytes()).expect("a blocker's own bytes");
        assert!(read.blocks(&request(
            "https://ads.example/show.js",
            "https://news.example/",
            Kind::Script
        )));
        assert!(!read.blocks(&request(
            "https://cdn.example/app.js",
            "https://news.example/",
            Kind::Script
        )));
    }

    #[test]
    fn other_bytes_are_not_a_blocker() {
        assert_eq!(
            Blocker::from_bytes(b"not a blocker").err(),
            Some(Unreadable)
        );
    }

    #[test]
    fn a_blocker_is_asked_from_any_thread() {
        fn shared<T: Send + Sync>() {}
        shared::<Blocker>();
    }
}
