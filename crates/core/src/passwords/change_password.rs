//! Where the user changes their password on a site.
//!
//! A site that follows the standard sends `/.well-known/change-password` to
//! its own page (<https://w3c.github.io/webappsec-change-password-url/>).
//! One that does not may still answer it, as some answer every address:
//! whether its answers mean anything is told by asking for one that should
//! not exist. As in Chrome, the standard's address is taken only when it is
//! answered and the other is not found. Failing that, Apple's list of such
//! pages (`vendor/password-manager-resources`) is looked in, then the site
//! itself is opened.

use super::LoginOrigin;
use std::{collections::HashMap, sync::LazyLock};

static LISTED: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../vendor/password-manager-resources/change-password-URLs.json"
    ))
    .unwrap_or_else(|error| {
        log::error!("the list of pages to change passwords on cannot be read: {error}");
        HashMap::new()
    })
});

/// The address the standard gives.
pub fn well_known(origin: &LoginOrigin) -> String {
    format!("{origin}/.well-known/change-password")
}

/// The address the standard says no site has.
pub fn missing(origin: &LoginOrigin) -> String {
    format!(
        "{origin}/.well-known/resource-that-should-not-exist-whose-status-code-should-not-be-200"
    )
}

/// The page to open for `origin`, by the statuses [`well_known`] and
/// [`missing`] were answered with after their redirects, `None` for one
/// that was not answered.
pub fn page(origin: &LoginOrigin, well_known: Option<u16>, missing: Option<u16>) -> String {
    let follows = well_known.is_some_and(|status| (200..300).contains(&status));
    if follows && missing == Some(404) {
        return self::well_known(origin);
    }
    listed(origin).unwrap_or(origin.as_str()).to_string()
}

fn listed(origin: &LoginOrigin) -> Option<&'static str> {
    std::iter::successors(Some(origin.host()), |name| Some(name.split_once('.')?.1))
        .find_map(|name| LISTED.get(name))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_standard_s_address_is_taken_when_the_site_s_answers_mean_something() {
        let origin = LoginOrigin::of("https://example.com").expect("an origin");
        let standard = "https://example.com/.well-known/change-password";
        assert_eq!(page(&origin, Some(200), Some(404)), standard);
        for (asked, missing) in [
            (Some(200), Some(200)),
            (Some(404), Some(404)),
            (None, None),
            (Some(200), None),
        ] {
            assert_eq!(page(&origin, asked, missing), "https://example.com");
        }
    }

    #[test]
    fn a_site_apple_lists_is_opened_at_its_page() {
        let origin = LoginOrigin::of("https://www.500px.com").expect("an origin");
        assert!(page(&origin, None, None).starts_with("https://web.500px.com/"));
        assert!(LISTED.values().all(|page| page.starts_with("http")));
    }
}
