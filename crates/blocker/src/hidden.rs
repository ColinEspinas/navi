//! What the blocker hides inside a page.
//!
//! Refusing a request keeps an ad from loading, not the place the page made
//! for it from showing, and some ads and notices are written in the page
//! itself. Filter lists name those too, as CSS selectors. A [`Hidden`] is
//! what they name in one page, and the stylesheet that stops the page from
//! displaying it.
//!
//! Most of these rules are made for all sites, and there are tens of
//! thousands of them: far too many for one stylesheet. Nearly all name a
//! class or an id, so they are looked up for the classes and ids a page
//! turns out to have, a few at a time, as the page tells them.

use crate::Part;
use adblock::url_parser;
use browser_core::blocking::Categories;
use std::collections::{BTreeSet, HashSet};

/// What ends each rule of a stylesheet that hides.
const NOT_DISPLAYED: &str = " { display: none !important; }\n";

/// The address of a page no rule is made for: the names under `.invalid`
/// are set aside never to be used. What a part hides there is what its
/// rules for all sites hide in any page, before the page tells what it has.
const NOWHERE: &str = "https://nowhere.invalid/";

/// What the filter lists say to hide in one page. It is kept as long as the
/// page is, and grows as the page tells the classes and ids it has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    selectors: BTreeSet<String>,
    /// What the lists except on the page: it is not hidden there, whichever
    /// rule names it.
    excepted: HashSet<String>,
    /// The categories whose rules for all sites are followed on the page:
    /// none where the lists turn those rules off.
    generic: Categories,
}

impl Hidden {
    /// What `parts` hide in the page at `page_url`, before anything is known
    /// of what the page has.
    pub(crate) fn of<'a>(parts: impl IntoIterator<Item = &'a Part>, page_url: &str) -> Self {
        let mut hidden = Self::default();
        if url_parser::parse_url(page_url).is_none() {
            return hidden;
        }
        let found: Vec<_> = parts
            .into_iter()
            .map(|part| (part, part.engine.url_cosmetic_resources(page_url)))
            .collect();
        let turned_off = found.iter().any(|(_, found)| found.generichide);
        for (part, mut found) in found {
            if turned_off && !found.generichide {
                // The lists of another category turn the rules for all
                // sites off here, and this part gave its own with the
                // page's: the engine does not tell them apart.
                let anywhere = part.engine.url_cosmetic_resources(NOWHERE).hide_selectors;
                found
                    .hide_selectors
                    .retain(|selector| !anywhere.contains(selector));
            }
            hidden.selectors.extend(found.hide_selectors);
            hidden.excepted.extend(found.exceptions);
            if !turned_off {
                hidden.generic = hidden.generic.with(part.category, true);
            }
        }
        hidden
            .selectors
            .retain(|selector| !hidden.excepted.contains(selector));
        hidden
    }

    /// Looks up what the rules of `parts` for all sites hide of elements
    /// with these classes and ids, keeps it, and gives the stylesheet of
    /// what is new.
    pub(crate) fn look_up<'a>(
        &mut self,
        parts: impl IntoIterator<Item = &'a Part>,
        classes: &[impl AsRef<str>],
        ids: &[impl AsRef<str>],
    ) -> String {
        let mut added = BTreeSet::new();
        for part in parts {
            if !self.generic.contains(part.category) {
                continue;
            }
            let found = part
                .engine
                .hidden_class_id_selectors(classes, ids, &self.excepted);
            added.extend(
                found
                    .into_iter()
                    .filter(|selector| !self.selectors.contains(selector)),
            );
        }
        let stylesheet = stylesheet(&added);
        self.selectors.extend(added);
        stylesheet
    }

    /// The selectors of what is hidden, each once, in the order of the
    /// alphabet.
    pub fn selectors(&self) -> impl Iterator<Item = &str> {
        self.selectors.iter().map(String::as_str)
    }

    /// A stylesheet that stops the page from displaying all of it. Empty
    /// when nothing is hidden.
    ///
    /// Each selector has a rule of its own, on its own line: one that the
    /// web engine does not know loses its rule and no other.
    pub fn stylesheet(&self) -> String {
        stylesheet(&self.selectors)
    }

    /// Whether the classes and ids the page has are worth telling
    /// [`Blocker::hides_named`](crate::Blocker::hides_named). They are not
    /// where the lists turn their rules for all sites off, nor in a page
    /// nothing was looked up for: one with no category wanted, or with an
    /// address the blocker cannot make sense of.
    pub fn wants_names(&self) -> bool {
        !self.generic.is_empty()
    }
}

fn stylesheet(selectors: &BTreeSet<String>) -> String {
    let mut text = String::with_capacity(
        selectors
            .iter()
            .map(|selector| selector.len() + NOT_DISPLAYED.len())
            .sum(),
    );
    for selector in selectors {
        text.push_str(selector);
        text.push_str(NOT_DISPLAYED);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Blocker, Category};

    const ADS: &str = r#"[Adblock Plus 2.0]
||ads.example^
news.example##.sponsored
live.news.example#@#.sponsored
shop.example##.sponsored-row
##a[href^="https://ads.example/"]
quiet.example#@#a[href^="https://ads.example/"]
##.advert
##.advert-wide > img
###top-banner
quiet.example#@#.advert
@@||plain.example^$generichide
plain.example##.house-advert
"#;
    const ANNOYANCES: &str = "\
[Adblock Plus 2.0]
news.example##.cookie-notice
shop.example#@#.sponsored-row
shop.example#@#.advert
##.newsletter-prompt
";
    const LINK: &str = r#"a[href^="https://ads.example/"]"#;
    const NOTHING: [&str; 0] = [];

    fn blocker() -> Blocker {
        Blocker::following([
            (Category::Ads, ADS.to_string()),
            (Category::Annoyances, ANNOYANCES.to_string()),
        ])
    }

    fn all() -> Categories {
        Category::ALL.into_iter().collect()
    }

    fn only(category: Category) -> Categories {
        Categories::NONE.with(category, true)
    }

    /// What the blocker of the lists above hides in a page before the page
    /// tells what it has.
    fn hidden_at(page_url: &str, wanted: Categories) -> Vec<String> {
        blocker()
            .hides(page_url, wanted)
            .selectors()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn a_rule_for_a_site_hides_on_that_site_and_not_elsewhere() {
        assert_eq!(
            hidden_at("https://news.example/today", only(Category::Ads)),
            [".sponsored", LINK]
        );
        // The names that stand before the site's are the site too.
        assert_eq!(
            hidden_at("https://www.news.example/", only(Category::Ads)),
            [".sponsored", LINK]
        );
        assert_eq!(
            hidden_at("https://other.example/", only(Category::Ads)),
            [LINK]
        );
    }

    #[test]
    fn an_exception_spares_what_it_names_on_its_site() {
        // From a rule for the site, and from one for all sites.
        assert_eq!(
            hidden_at("https://live.news.example/", only(Category::Ads)),
            [LINK]
        );
        assert_eq!(
            hidden_at("https://quiet.example/", only(Category::Ads)),
            NOTHING
        );
    }

    #[test]
    fn a_category_that_is_not_wanted_hides_nothing() {
        assert_eq!(
            hidden_at("https://news.example/", all()),
            [".cookie-notice", ".sponsored", LINK]
        );
        assert_eq!(
            hidden_at("https://news.example/", only(Category::Annoyances)),
            [".cookie-notice"]
        );
        assert_eq!(
            hidden_at("https://news.example/", only(Category::Trackers)),
            NOTHING
        );

        let blocker = blocker();
        let mut hidden = blocker.hides("https://news.example/", only(Category::Annoyances));
        assert_eq!(blocker.hides_named(&mut hidden, &["advert"], &NOTHING), "");
        let mut hidden = blocker.hides("https://news.example/", Categories::NONE);
        assert!(!hidden.wants_names());
        assert_eq!(blocker.hides_named(&mut hidden, &["advert"], &NOTHING), "");
    }

    #[test]
    fn an_exception_of_one_category_spares_from_the_others() {
        assert_eq!(
            hidden_at("https://shop.example/", only(Category::Ads)),
            [".sponsored-row", LINK]
        );
        assert_eq!(hidden_at("https://shop.example/", all()), [LINK]);

        let blocker = blocker();
        let mut hidden = blocker.hides("https://shop.example/", all());
        assert_eq!(
            blocker.hides_named(&mut hidden, &["advert", "advert-wide"], &NOTHING),
            ".advert-wide > img { display: none !important; }\n"
        );
    }

    #[test]
    fn a_rule_for_all_sites_hides_once_the_page_has_what_it_names() {
        let blocker = blocker();
        let mut hidden = blocker.hides("https://news.example/", all());
        assert!(hidden.wants_names());
        assert_eq!(
            blocker.hides_named(
                &mut hidden,
                &["article", "advert", "advert-wide"],
                &["main", "top-banner"]
            ),
            "\
#top-banner { display: none !important; }
.advert { display: none !important; }
.advert-wide > img { display: none !important; }
"
        );
        assert_eq!(
            hidden.selectors().collect::<Vec<_>>(),
            [
                "#top-banner",
                ".advert",
                ".advert-wide > img",
                ".cookie-notice",
                ".sponsored",
                LINK
            ]
        );
    }

    #[test]
    fn what_is_already_hidden_is_not_given_again() {
        let blocker = Blocker::following([(
            Category::Ads,
            "news.example##.advert\n##.advert\n##.banner\n".to_string(),
        )]);
        let mut hidden = blocker.hides("https://news.example/", all());
        assert_eq!(
            blocker.hides_named(&mut hidden, &["advert", "banner"], &NOTHING),
            ".banner { display: none !important; }\n"
        );
        assert_eq!(
            blocker.hides_named(&mut hidden, &["advert", "banner"], &NOTHING),
            ""
        );
        assert_eq!(
            hidden.selectors().collect::<Vec<_>>(),
            [".advert", ".banner"]
        );
    }

    #[test]
    fn an_exception_spares_what_the_page_turns_out_to_have() {
        let blocker = blocker();
        let mut hidden = blocker.hides("https://quiet.example/", all());
        assert_eq!(
            blocker.hides_named(&mut hidden, &["advert"], &["top-banner"]),
            "#top-banner { display: none !important; }\n"
        );
    }

    #[test]
    fn a_site_the_lists_spare_from_the_rules_for_all_sites_keeps_its_own() {
        let blocker = blocker();
        let mut hidden = blocker.hides("https://plain.example/", only(Category::Ads));
        assert_eq!(hidden.selectors().collect::<Vec<_>>(), [".house-advert"]);
        assert!(!hidden.wants_names());
        assert_eq!(
            blocker.hides_named(&mut hidden, &["advert"], &["top-banner"]),
            ""
        );
    }

    #[test]
    fn a_site_one_category_spares_is_spared_by_the_others() {
        // The lists of the ads spare the site. Those of the annoyances do
        // not: they have rules for all sites, and one for the site.
        let blocker = Blocker::following([
            (
                Category::Ads,
                "@@||plain.example^$generichide\n##[data-advert]\nplain.example##.house-advert\n"
                    .to_string(),
            ),
            (
                Category::Annoyances,
                "##[data-notice]\n##.newsletter-prompt\nplain.example##.cookie-wall\n".to_string(),
            ),
        ]);
        let mut hidden = blocker.hides("https://plain.example/", all());
        assert_eq!(
            hidden.selectors().collect::<Vec<_>>(),
            [".cookie-wall", ".house-advert"]
        );
        assert!(!hidden.wants_names());
        assert_eq!(
            blocker.hides_named(&mut hidden, &["newsletter-prompt"], &NOTHING),
            ""
        );

        // Not when the ads are let through there.
        let mut hidden = blocker.hides("https://plain.example/", only(Category::Annoyances));
        assert_eq!(
            hidden.selectors().collect::<Vec<_>>(),
            [".cookie-wall", "[data-notice]"]
        );
        assert!(hidden.wants_names());
        assert_eq!(
            blocker.hides_named(&mut hidden, &["newsletter-prompt"], &NOTHING),
            ".newsletter-prompt { display: none !important; }\n"
        );

        // Nor on another site.
        let elsewhere = blocker.hides("https://other.example/", all());
        assert_eq!(
            elsewhere.selectors().collect::<Vec<_>>(),
            ["[data-advert]", "[data-notice]"]
        );
    }

    #[test]
    fn the_stylesheet_has_a_rule_for_each_selector() {
        let hidden = blocker().hides("https://news.example/", all());
        assert_eq!(
            hidden.stylesheet(),
            r#".cookie-notice { display: none !important; }
.sponsored { display: none !important; }
a[href^="https://ads.example/"] { display: none !important; }
"#
        );
        assert_eq!(Hidden::default().stylesheet(), "");
    }

    #[test]
    fn what_does_not_read_as_a_selector_is_not_hidden() {
        let blocker = Blocker::following([(
            Category::Ads,
            "\
news.example##.advert
news.example##.banner { } body { background: url(https://ads.example/seen)
news.example##div[class
news.example##.promoted, .sponsored
"
            .to_string(),
        )]);
        let hidden = blocker.hides("https://news.example/", all());
        assert_eq!(
            hidden.stylesheet(),
            "\
.advert { display: none !important; }
.promoted, .sponsored { display: none !important; }
"
        );
    }

    #[test]
    fn rules_that_do_more_than_hide_are_not_followed() {
        let blocker = Blocker::following([(
            Category::Annoyances,
            "\
news.example##+js(abort-on-property-read, adsBlocked)
news.example##body:style(overflow: auto !important)
news.example##.overlay:remove()
news.example##article:has-text(Sponsored)
"
            .to_string(),
        )]);
        let hidden = blocker.hides("https://news.example/", all());
        assert_eq!(hidden.selectors().collect::<Vec<_>>(), NOTHING);
    }

    #[test]
    fn nothing_is_hidden_in_a_page_without_an_address_to_go_by() {
        let blocker = blocker();
        for page_url in ["about:blank", "data:text/html,<p class=advert>", ""] {
            let mut hidden = blocker.hides(page_url, all());
            assert_eq!(hidden, Hidden::default());
            assert!(!hidden.wants_names());
            assert_eq!(blocker.hides_named(&mut hidden, &["advert"], &NOTHING), "");
        }
    }
}
