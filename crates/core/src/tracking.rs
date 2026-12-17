//! Tracking parameters: what a link carries to say who followed it.
//!
//! A link in a mailing, an ad or a social network often has, after its `?`,
//! a name and a value that the page it leads to does not need in order to be
//! shown. They tell the site, and whoever measures for it, which click or
//! which person arrives. [`clean`] gives the address without them.
//!
//! The names come from two public lists. Those in [`NAMES`] are taken from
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

/// The parameters taken out, by their exact name. Letter case counts.
const NAMES: &[&str] = &[
    // HubSpot.
    "__hsfp",
    "__hssc",
    "__hstc",
    "_hsenc",
    "_hsmi",
    "hsCtaTracking",
    // Google: Analytics' link between two sites, ads and shopping clicks.
    "_ga",
    "_gl",
    "dclid",
    "gad_campaignid",
    "gad_source",
    "gbraid",
    "gclid",
    "gclsrc",
    "srsltid",
    "wbraid",
    // Meta.
    "fb_action_ids",
    "fb_action_types",
    "fb_ref",
    "fb_source",
    "fbclid",
    "igshid",
    // Yandex.
    "_openstat",
    "yclid",
    "ysclid",
    // Other ad networks: Microsoft, TikTok, X, Impact, Rockerbox, Adobe.
    "msclkid",
    "ttclid",
    "twclid",
    "irclickid",
    "rb_clickid",
    "s_cid",
    // Mailings: Mailchimp, Marketo, MailerLite, Omeda, Vero, Wicked Reports.
    "mc_cid",
    "mc_eid",
    "mkt_tok",
    "ml_subscriber",
    "ml_subscriber_hash",
    "oly_anon_id",
    "oly_enc_id",
    "vero_conv",
    "vero_id",
    "wickedid",
];

/// The parameters taken out whatever follows these letters in their name.
const PREFIXES: &[&str] = &["utm_"];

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
pub fn clean(address: &str, from: &str) -> Option<String> {
    if !is_web(address) {
        return None;
    }
    let (before_fragment, fragment) = match address.find('#') {
        Some(at) => address.split_at(at),
        None => (address, ""),
    };
    let (before_query, query) = before_fragment.split_once('?')?;
    if !query.split('&').any(is_tracking) {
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
        .filter(|parameter| !is_tracking(parameter))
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

fn is_web(address: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        address
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

/// Whether one `name=value` of a query is a tracking parameter that names
/// something.
fn is_tracking(parameter: &str) -> bool {
    let Some((name, value)) = parameter.split_once('=') else {
        return false;
    };
    !value.is_empty()
        && (NAMES.contains(&name) || PREFIXES.iter().any(|prefix| name.starts_with(prefix)))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        for name in NAMES {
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
    fn no_name_is_listed_twice() {
        let mut names = NAMES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), NAMES.len());
        for name in NAMES {
            assert!(
                !PREFIXES.iter().any(|prefix| name.starts_with(prefix)),
                "{name} is already taken out by its first letters"
            );
        }
    }
}
