//! Tracking parameters: what a link carries to say who followed it.
//!
//! A link in a mailing, an ad or a social network often has, after its `?`,
//! a name and a value that the page it leads to does not need in order to be
//! shown. They tell the site, and whoever measures for it, which click or
//! which person arrives. [`Tracking::clean`] gives the address without them.
//!
//! The names are a mod's to give. Those the browser comes with, in its
//! mod `clean-links`, come from two public lists. Most are taken from
//! the rules AdGuard's URL Tracking filter applies on every site
//! (`TrackParamFilter/sections/general_url.txt` in
//! <https://github.com/AdguardTeam/AdguardFilters>, GPL-3.0), and `igshid`
//! from the rule it has for Instagram. Only the widely seen ones were kept:
//! the list is short on purpose, since a parameter taken out by mistake
//! breaks a page and the user cannot tell why. The `utm_` prefix is how the
//! global rules of ClearURLs (<https://github.com/ClearURLs/Rules>,
//! LGPL-3.0) take out what Google Analytics reads, where AdGuard names each
//! parameter.

use crate::address;
use std::collections::BTreeSet;

/// The shortest start of names that takes out whatever follows it: a
/// shorter one would take out parameters pages need.
const PREFIX_LENGTH: usize = 3;

/// Why `pattern` names no tracking parameter, as a mod writes one: a name,
/// or the start of names followed by `*`. `None` when it does.
pub fn problem_with(pattern: &str) -> Option<String> {
    let (name, is_start) = match pattern.strip_suffix('*') {
        Some(start) => (start, true),
        None => (pattern, false),
    };
    let written = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '[' | ']');
    if name.is_empty() || !name.chars().all(written) {
        return Some(
            "a name is made of letters, digits, `_`, `-`, `.`, `[` and `]`, with `*` at its end only"
                .into(),
        );
    }
    if is_start && name.len() < PREFIX_LENGTH {
        return Some(format!(
            "at least {PREFIX_LENGTH} characters must come before the `*`"
        ));
    }
    None
}

/// The tracking parameters taken out of links.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tracking {
    /// Taken out by their exact name. Letter case counts.
    names: BTreeSet<String>,
    /// Taken out whatever follows these letters in their name.
    prefixes: Vec<String>,
}

impl Tracking {
    /// The parameters these patterns name: each a name, or the start of
    /// names followed by `*`. One that names nothing is left out.
    pub fn of(patterns: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut tracking = Self::default();
        for pattern in patterns {
            let pattern = pattern.as_ref();
            if problem_with(pattern).is_some() {
                continue;
            }
            match pattern.strip_suffix('*') {
                Some(start) if !tracking.prefixes.iter().any(|had| had == start) => {
                    tracking.prefixes.push(start.to_string());
                }
                Some(_) => {}
                None => {
                    tracking.names.insert(pattern.to_string());
                }
            }
        }
        tracking
    }

    /// No parameter is taken out of any link.
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.prefixes.is_empty()
    }

    /// The address to go to in place of `address`: the same one without its
    /// tracking parameters. `None` when there is nothing to take out, so always
    /// for an address this function gave.
    ///
    /// `from` is the address of the page the link was on, empty when it is not
    /// known. A link that stays on the site it is on is left alone: the
    /// parameters matter when they pass from one site to another, and a site is
    /// free to use the same names in its own pages.
    ///
    /// Everything else in the address stays as it was written: the order of the
    /// other parameters, how they are encoded, and what follows the `#`. A
    /// parameter without a value says nothing about anybody and stays too. So
    /// does the whole address when it is not one of the web, and when it is a
    /// link to unsubscribe, which needs to say who unsubscribes.
    pub fn clean(&self, address: &str, from: &str) -> Option<String> {
        if !is_web(address) {
            return None;
        }
        let (before_fragment, fragment) = match address.find('#') {
            Some(at) => address.split_at(at),
            None => (address, ""),
        };
        let (before_query, query) = before_fragment.split_once('?')?;
        if !query
            .split('&')
            .any(|parameter| self.is_tracking(parameter))
        {
            return None;
        }
        if !from.is_empty() && address::site_of(from) == address::site_of(address) {
            return None;
        }
        if before_fragment.to_ascii_lowercase().contains("unsubscribe") {
            return None;
        }
        let kept: Vec<&str> = query
            .split('&')
            .filter(|parameter| !self.is_tracking(parameter))
            .collect();
        let mut cleaned = String::with_capacity(address.len());
        cleaned.push_str(before_query);
        if kept.iter().any(|parameter| !parameter.is_empty()) {
            cleaned.push('?');
            cleaned.push_str(&kept.join("&"));
        }
        cleaned.push_str(fragment);
        Some(cleaned)
    }

    /// Whether one `name=value` of a query is a tracking parameter that names
    /// something.
    fn is_tracking(&self, parameter: &str) -> bool {
        let Some((name, value)) = parameter.split_once('=') else {
            return false;
        };
        !value.is_empty()
            && (self.names.contains(name)
                || self.prefixes.iter().any(|prefix| name.starts_with(prefix)))
    }
}

fn is_web(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parameters the browser comes with.
    fn shipped() -> Tracking {
        crate::mods::Mods::shipped().tracking()
    }

    fn clean(address: &str, from: &str) -> Option<String> {
        shipped().clean(address, from)
    }

    /// A link followed from a page of another site.
    fn cleaned(address: &str) -> Option<String> {
        clean(address, "https://elsewhere.example/page")
    }

    #[test]
    fn a_tracking_parameter_is_taken_out_and_the_rest_keeps_its_order() {
        assert_eq!(
            cleaned("https://shop.example/item?id=7&fbclid=AbC123&colour=red&gclid=x1").as_deref(),
            Some("https://shop.example/item?id=7&colour=red")
        );
        assert_eq!(
            cleaned("https://shop.example/item?mc_eid=1&id=7").as_deref(),
            Some("https://shop.example/item?id=7")
        );
    }

    #[test]
    fn every_name_the_list_has_is_taken_out() {
        let shipped = shipped();
        assert!(shipped.names.len() > 30);
        for name in &shipped.names {
            let address = format!("https://shop.example/?a=1&{name}=x&b=2");
            assert_eq!(
                cleaned(&address).as_deref(),
                Some("https://shop.example/?a=1&b=2"),
                "{name}"
            );
        }
    }

    #[test]
    fn whatever_begins_with_utm_goes() {
        assert_eq!(
            cleaned(
                "https://news.example/story?utm_source=mail&utm_medium=email&utm_whatever-next=1&page=2"
            )
            .as_deref(),
            Some("https://news.example/story?page=2")
        );
    }

    #[test]
    fn an_address_left_without_parameters_loses_its_question_mark() {
        assert_eq!(
            cleaned("https://news.example/story?utm_source=mail&fbclid=1").as_deref(),
            Some("https://news.example/story")
        );
        assert_eq!(
            cleaned("https://news.example/?fbclid=1").as_deref(),
            Some("https://news.example/")
        );
    }

    #[test]
    fn what_follows_the_hash_stays() {
        assert_eq!(
            cleaned("https://news.example/story?fbclid=1&p=2#comments").as_deref(),
            Some("https://news.example/story?p=2#comments")
        );
        assert_eq!(
            cleaned("https://news.example/story?fbclid=1#comments").as_deref(),
            Some("https://news.example/story#comments")
        );
    }

    #[test]
    fn a_question_mark_after_the_hash_starts_no_parameters() {
        assert_eq!(cleaned("https://app.example/#/inbox?fbclid=1"), None);
        assert_eq!(
            cleaned("https://app.example/?gclid=1#/inbox?fbclid=1").as_deref(),
            Some("https://app.example/#/inbox?fbclid=1")
        );
    }

    #[test]
    fn every_one_of_a_repeated_parameter_goes() {
        assert_eq!(
            cleaned("https://shop.example/?fbclid=1&tag=a&fbclid=2&tag=b&fbclid=3").as_deref(),
            Some("https://shop.example/?tag=a&tag=b")
        );
    }

    #[test]
    fn a_parameter_without_a_value_stays() {
        assert_eq!(
            cleaned("https://shop.example/?fbclid&utm_source=&id=7"),
            None
        );
        assert_eq!(
            cleaned("https://shop.example/?fbclid&gclid=1&print&id=").as_deref(),
            Some("https://shop.example/?fbclid&print&id=")
        );
    }

    #[test]
    fn nothing_else_is_written_again() {
        assert_eq!(
            cleaned(
                "https://Search.example:8443/a%20b/?q=caf%C3%A9+au%2Blait&fbclid=1&next=https%3A%2F%2Fb.example%2F%3Futm_source%3Dx&e=a=b"
            )
            .as_deref(),
            Some(
                "https://Search.example:8443/a%20b/?q=caf%C3%A9+au%2Blait&next=https%3A%2F%2Fb.example%2F%3Futm_source%3Dx&e=a=b"
            )
        );
    }

    #[test]
    fn a_name_that_only_looks_like_one_stays() {
        assert_eq!(
            cleaned("https://shop.example/?xfbclid=1&fbclid_2=2&FBCLID=3&utm=4&autm_source=5"),
            None
        );
    }

    #[test]
    fn an_address_without_tracking_parameters_gives_nothing() {
        assert_eq!(cleaned("https://shop.example/"), None);
        assert_eq!(
            cleaned("https://shop.example/item?id=7&colour=red#top"),
            None
        );
        assert_eq!(cleaned("https://shop.example/item?"), None);
        assert_eq!(cleaned(""), None);
    }

    #[test]
    fn what_was_cleaned_is_not_cleaned_again() {
        for address in [
            "https://shop.example/item?id=7&fbclid=AbC123&utm_source=x#a",
            "https://shop.example/?fbclid=1",
            "https://shop.example/?&fbclid=1&",
            "https://shop.example/?fbclid=1&&gclid=2&a",
            "https://shop.example/?fbclid=a=b&x=fbclid=1",
        ] {
            let once = cleaned(address).expect(address);
            assert_eq!(cleaned(&once), None, "{address} gave {once}");
        }
    }

    #[test]
    fn a_link_that_stays_on_its_site_is_left_alone() {
        let address = "https://www.shop.example/basket?utm_source=banner&id=7";
        assert_eq!(clean(address, "https://shop.example/item?id=7"), None);
        assert_eq!(
            clean(address, "https://mail.example/inbox").as_deref(),
            Some("https://www.shop.example/basket?id=7")
        );
        // Where the link was is not always known: a typed or pasted address.
        assert_eq!(
            clean(address, "").as_deref(),
            Some("https://www.shop.example/basket?id=7")
        );
    }

    #[test]
    fn a_link_to_unsubscribe_is_left_alone() {
        assert_eq!(
            cleaned("https://mail.example/Unsubscribe?mkt_tok=abc&list=3"),
            None
        );
        assert_eq!(
            cleaned("https://mail.example/prefs?action=unsubscribe&mc_eid=abc"),
            None
        );
    }

    #[test]
    fn only_addresses_of_the_web_are_cleaned() {
        assert_eq!(cleaned("file:///C:/pages/a.html?fbclid=1"), None);
        assert_eq!(cleaned("about:blank?fbclid=1"), None);
        assert_eq!(cleaned("data:text/html,<a href='?fbclid=1'>"), None);
        assert_eq!(cleaned("view-source:https://shop.example/?fbclid=1"), None);
        assert_eq!(
            cleaned("HTTP://shop.example/?fbclid=1").as_deref(),
            Some("HTTP://shop.example/")
        );
    }

    #[test]
    fn nothing_is_taken_out_when_no_mod_names_a_parameter() {
        let none = Tracking::default();
        assert!(none.is_empty());
        assert_eq!(
            none.clean(
                "https://shop.example/?fbclid=x",
                "https://elsewhere.example/"
            ),
            None
        );
    }

    #[test]
    fn a_pattern_is_a_name_or_the_start_of_names() {
        for pattern in ["fbclid", "utm_*", "hsCtaTracking", "a.b-c_d", "pk[0]"] {
            assert_eq!(problem_with(pattern), None, "{pattern}");
        }
        for pattern in ["", "*", "ab*", "a*b", "a b", "a=b", "a&b", "*utm"] {
            assert!(problem_with(pattern).is_some(), "{pattern}");
        }
        // One that names nothing is left out of what is taken out.
        let tracking = Tracking::of(["ref", "*", "pk_*", "pk_*"]);
        assert_eq!(tracking.names.len(), 1);
        assert_eq!(tracking.prefixes, ["pk_"]);
    }
}
