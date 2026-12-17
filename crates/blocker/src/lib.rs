//! The blocker: what refuses the requests a page makes for ads, trackers and
//! annoyances, and says what of them to hide in the page itself.
//!
//! A [`Blocker`] follows filter lists, the lists of rules that projects such
//! as EasyList publish. Each list is for one [`Category`]. The blocker
//! answers two questions, from any thread. [`Blocker::blocks`]: whether a
//! request is to be refused, and for which category. [`Blocker::hides`]:
//! what a page is not to display, a [`Hidden`]. The [`Library`] is where
//! the lists are kept on the user's machine between runs, and where a
//! blocker that follows them comes from. A [`Ledger`] counts what was
//! refused.
//!
//! This crate knows nothing of the web engine nor of where the lists are
//! fetched from the network: it is given their text, and what it says to
//! hide is for the web engine to put in the page.

mod hidden;
mod library;
mod tally;

pub use browser_core::blocking::{Categories, Category, Region};
pub use hidden::Hidden;
pub use library::{FilterList, LISTS, Library, Selection};
pub use tally::{Counts, Day, Ledger, Tally};

use adblock::{Engine, FilterSet, lists::ParseOptions, url_parser};
use anyhow::{Context as _, Result};
use std::{fmt, fs, path::Path};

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

/// A request the lists say to refuse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// What the list that names the request is for.
    pub category: Category,
    /// Who the request was for: the domain, without the names that stand
    /// before it. `stats.tracker.example` is `tracker.example`.
    pub host: String,
}

pub struct Blocker {
    /// One for each category the blocker follows lists of, in the order of
    /// the categories.
    parts: Vec<Part>,
}

/// The rules of one category. Each category is followed apart from the
/// others, which is what tells a refusal's category.
pub(crate) struct Part {
    category: Category,
    engine: Engine,
}

impl Part {
    /// The rules about requests are kept, and those that hide parts of a
    /// page. Those that run a script in a page are read and never followed.
    pub(crate) fn following(category: Category, lists: impl IntoIterator<Item = String>) -> Self {
        let mut rules = FilterSet::new(false);
        for list in lists {
            rules.add_filter_list(list, ParseOptions::default());
        }
        Self {
            category,
            engine: Engine::new_with_filter_set(rules),
        }
    }

    /// The part in a form that [`Part::from_bytes`] reads back much faster
    /// than the lists are read.
    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        self.engine.serialize()
    }

    /// Reads a part back. Fails for bytes that are not a part's, which
    /// includes those written by a version whose format differs.
    pub(crate) fn from_bytes(category: Category, bytes: &[u8]) -> Result<Self, Unreadable> {
        let mut engine = Engine::default();
        engine.deserialize(bytes).map_err(|_| Unreadable)?;
        Ok(Self { category, engine })
    }
}

impl Blocker {
    /// A blocker that follows the rules of `lists`: each the text of a
    /// filter list, with what the list is for.
    pub fn following(lists: impl IntoIterator<Item = (Category, String)>) -> Self {
        let lists: Vec<(Category, String)> = lists.into_iter().collect();
        let parts = Category::ALL
            .into_iter()
            .filter(|category| lists.iter().any(|(of, _)| of == category))
            .map(|category| {
                let of_category = lists
                    .iter()
                    .filter(|(of, _)| *of == category)
                    .map(|(_, list)| list.clone());
                Part::following(category, of_category)
            })
            .collect();
        Self { parts }
    }

    pub(crate) fn of(mut parts: Vec<Part>) -> Self {
        parts.sort_by_key(|part| part.category);
        Self { parts }
    }

    /// The categories the blocker follows lists of.
    pub fn categories(&self) -> Categories {
        self.parts.iter().map(|part| part.category).collect()
    }

    /// Whether the lists of the `wanted` categories say to refuse `request`,
    /// and if so the first category that does. A request the blocker cannot
    /// make sense of, such as one without a host, is let through.
    ///
    /// The categories are followed as one set of rules: an exception made
    /// by the lists of one spares the request from the lists of the others,
    /// unless a rule marked as important names it.
    pub fn blocks(&self, request: &Request, wanted: Categories) -> Option<Refusal> {
        // The method is not known here. Rules that depend on it are rare, and
        // without one they do not apply.
        let asked = adblock::request::Request::new(
            request.url,
            request.page_url,
            request.kind.in_rules(),
            "",
        )
        .ok()?;
        let wanted: Vec<&Part> = self.wanted(wanted).collect();
        let mut naming: Option<usize> = None;
        let mut important = None;
        let mut excepted = false;
        for (place, part) in wanted.iter().enumerate() {
            // Once a rule names the request, the parts that follow are only
            // asked for what overrides it.
            let found = part
                .engine
                .check_network_request_subset(&asked, naming.is_some(), false);
            if found.important {
                important = Some(place);
                break;
            }
            if naming.is_none() && found.filter.is_some() {
                naming = Some(place);
            }
            excepted |= found.exception.is_some();
        }
        let place = match (important, naming) {
            (Some(place), _) => place,
            (None, Some(place)) => {
                // The parts asked before a rule named the request were not
                // asked for their exceptions.
                let excepted = excepted
                    || wanted[..place].iter().any(|part| {
                        part.engine
                            .check_network_request_subset(&asked, true, false)
                            .exception
                            .is_some()
                    });
                if excepted {
                    return None;
                }
                place
            }
            (None, None) => return None,
        };
        let part = wanted[place];
        let host = url_parser::parse_url(request.url)
            .map(|url| url.domain().to_string())
            .filter(|domain| !domain.is_empty())
            .unwrap_or_else(|| asked.hostname.clone());
        Some(Refusal {
            category: part.category,
            host,
        })
    }

    /// What the lists of the `wanted` categories say to hide in the page at
    /// `page_url`: the place left by a refused ad, a notice the page carries
    /// itself. A page whose address the blocker cannot make sense of, such
    /// as `about:blank`, has nothing hidden.
    ///
    /// The categories are followed as one set of rules: what the lists of
    /// one except on the page is not hidden by the others, and where those
    /// of one turn the rules made for all sites off, no category's are
    /// followed.
    ///
    /// Only hiding is followed. The rules that run a script in the page,
    /// change its styles, or choose what to hide by more than a CSS selector
    /// are not.
    pub fn hides(&self, page_url: &str, wanted: Categories) -> Hidden {
        Hidden::of(self.wanted(wanted), page_url)
    }

    /// What more to hide in a page, now that it has elements with these
    /// classes and ids: what the rules made for all sites name of them, as
    /// a stylesheet to add to the page. `hidden` is the page's, as
    /// [`Blocker::hides`] gave it. It keeps what is added, and nothing it
    /// already holds is given again.
    ///
    /// Nothing is given for a page whose [`Hidden::wants_names`] is false.
    pub fn hides_named(
        &self,
        hidden: &mut Hidden,
        classes: &[impl AsRef<str>],
        ids: &[impl AsRef<str>],
    ) -> String {
        hidden.look_up(&self.parts, classes, ids)
    }

    /// The parts of the `wanted` categories, in the order of the categories.
    fn wanted(&self, wanted: Categories) -> impl Iterator<Item = &Part> {
        self.parts
            .iter()
            .filter(move |part| wanted.contains(part.category))
    }
}

impl fmt::Debug for Blocker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Blocker")
            .field("categories", &self.categories())
            .finish_non_exhaustive()
    }
}

/// The bytes are not a blocker's this version can read.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a blocker this version can read")
    }
}

impl std::error::Error for Unreadable {}

/// Writes a file in one step: a crash while writing leaves the previous file.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let unfinished = path.with_extension("tmp");
    fs::write(&unfinished, bytes).with_context(|| format!("writing {}", unfinished.display()))?;
    fs::rename(&unfinished, path).with_context(|| format!("replacing {}", path.display()))
}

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
    const TRACKERS: &str = "[Adblock Plus 2.0]\n||stats.example^\n||ads.example^\n";

    fn blocker() -> Blocker {
        Blocker::following([
            (Category::Ads, RULES.to_string()),
            (Category::Trackers, TRACKERS.to_string()),
        ])
    }

    fn all() -> Categories {
        Category::ALL.into_iter().collect()
    }

    fn request<'a>(url: &'a str, page_url: &'a str, kind: Kind) -> Request<'a> {
        Request {
            url,
            page_url,
            kind,
        }
    }

    fn blocks(blocker: &Blocker, url: &str, page_url: &str, kind: Kind) -> bool {
        blocker
            .blocks(&request(url, page_url, kind), all())
            .is_some()
    }

    #[test]
    fn a_request_the_lists_name_is_refused() {
        let blocker = blocker();
        assert!(blocks(
            &blocker,
            "https://ads.example/show.js",
            "https://news.example/",
            Kind::Script
        ));
        assert!(!blocks(
            &blocker,
            "https://cdn.example/app.js",
            "https://news.example/",
            Kind::Script
        ));
    }

    #[test]
    fn a_refusal_tells_its_category_and_the_domain_refused() {
        let blocker = blocker();
        let refusal =
            |url| blocker.blocks(&request(url, "https://news.example/", Kind::Script), all());
        assert_eq!(
            refusal("https://eu.stats.example/collect"),
            Some(Refusal {
                category: Category::Trackers,
                host: "stats.example".to_string(),
            })
        );
        // Named by two categories: told as the first.
        assert_eq!(
            refusal("https://ads.example/show.js").map(|refusal| refusal.category),
            Some(Category::Ads)
        );
    }

    #[test]
    fn only_the_wanted_categories_are_followed() {
        let blocker = blocker();
        let ad = request(
            "https://ads.example/show.js",
            "https://news.example/",
            Kind::Script,
        );
        let trackers = Categories::NONE.with(Category::Trackers, true);
        assert_eq!(
            blocker
                .blocks(&ad, trackers)
                .map(|refusal| refusal.category),
            Some(Category::Trackers)
        );
        let statistics = request(
            "https://stats.example/collect",
            "https://news.example/",
            Kind::Fetch,
        );
        assert_eq!(
            blocker.blocks(&statistics, Categories::NONE.with(Category::Ads, true)),
            None
        );
        assert_eq!(blocker.blocks(&ad, Categories::NONE), None);
        assert_eq!(
            blocker.categories().iter().collect::<Vec<_>>(),
            [Category::Ads, Category::Trackers]
        );
    }

    #[test]
    fn an_exception_of_one_category_spares_the_request_from_the_others() {
        // The trackers' list names all of ads.example; the ads' excepts this.
        let excepting_last = Blocker::following([
            (Category::Ads, TRACKERS.to_string()),
            (Category::Trackers, RULES.to_string()),
        ]);
        for blocker in [blocker(), excepting_last] {
            assert!(!blocks(
                &blocker,
                "https://ads.example/allowed",
                "https://news.example/",
                Kind::Script
            ));
        }
    }

    #[test]
    fn an_important_rule_is_followed_whatever_the_exceptions() {
        let blocker = Blocker::following([
            (Category::Ads, RULES.to_string()),
            (
                Category::Trackers,
                "[Adblock Plus 2.0]\n||ads.example^$important\n".to_string(),
            ),
        ]);
        let refusal = blocker.blocks(
            &request(
                "https://ads.example/allowed",
                "https://news.example/",
                Kind::Script,
            ),
            all(),
        );
        assert_eq!(
            refusal.map(|refusal| refusal.category),
            Some(Category::Trackers)
        );
    }

    #[test]
    fn an_exception_lets_the_request_through() {
        assert!(!blocks(
            &blocker(),
            "https://ads.example/allowed",
            "https://news.example/",
            Kind::Script
        ));
    }

    #[test]
    fn a_rule_for_third_parties_spares_the_site_itself() {
        let blocker = blocker();
        let pixel = "https://tracker.example/pixel.gif";
        assert!(blocks(
            &blocker,
            pixel,
            "https://news.example/",
            Kind::Image
        ));
        assert!(!blocks(
            &blocker,
            pixel,
            "https://www.tracker.example/",
            Kind::Image
        ));
    }

    #[test]
    fn a_rule_for_a_kind_spares_the_others() {
        let blocker = blocker();
        let url = "https://cdn.example/banner/top";
        assert!(blocks(&blocker, url, "https://news.example/", Kind::Image));
        assert!(!blocks(
            &blocker,
            url,
            "https://news.example/",
            Kind::Script
        ));
    }

    #[test]
    fn what_cannot_be_read_as_a_request_is_let_through() {
        assert!(!blocks(
            &blocker(),
            "data:text/plain,ads.example",
            "https://news.example/",
            Kind::Other
        ));
    }

    #[test]
    fn a_part_comes_back_from_its_bytes() {
        let part = Part::following(Category::Ads, [RULES.to_string()]);
        let read = Part::from_bytes(Category::Ads, &part.to_bytes()).expect("a part's own bytes");
        let blocker = Blocker::of(vec![read]);
        assert!(blocks(
            &blocker,
            "https://ads.example/show.js",
            "https://news.example/",
            Kind::Script
        ));
        assert!(!blocks(
            &blocker,
            "https://cdn.example/app.js",
            "https://news.example/",
            Kind::Script
        ));
        assert!(
            blocker
                .hides("https://example.org/", all())
                .selectors()
                .eq([".advert"])
        );
    }

    #[test]
    fn other_bytes_are_not_a_part() {
        assert_eq!(
            Part::from_bytes(Category::Ads, b"not a blocker").err(),
            Some(Unreadable)
        );
    }

    #[test]
    fn a_blocker_is_asked_from_any_thread() {
        fn shared<T: Send + Sync>() {}
        shared::<Blocker>();
    }
}
