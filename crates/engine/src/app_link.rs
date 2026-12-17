//! App links: addresses the engine does not load, because they are for
//! another program of the system, as `mailto:` is for the mail program.
//!
//! The engine opens none of them. It tells the application that a page
//! followed one, and leaves the page where it is.

/// The schemes of the addresses the engine loads itself, or keeps to
/// itself.
const LOADED: &[&str] = &[
    "http",
    "https",
    "file",
    "about",
    "data",
    "blob",
    "filesystem",
    "javascript",
    "view-source",
    "ws",
    "wss",
    "chrome",
    "chrome-error",
    "chrome-extension",
    "chrome-untrusted",
    "devtools",
];

/// Whether `url` is an app link: an address with a scheme that the engine
/// does not load. An address with no scheme is the engine's to make sense
/// of.
pub fn is_app_link(url: &str) -> bool {
    let Some((scheme, _)) = url.split_once(':') else {
        return false;
    };
    !scheme.is_empty()
        && !LOADED
            .iter()
            .any(|loaded| scheme.eq_ignore_ascii_case(loaded))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_for_another_program_is_an_app_link() {
        assert!(is_app_link("mailto:someone@example.org"));
        assert!(is_app_link("tel:+33123456789"));
        assert!(is_app_link("zoommtg://zoom.us/join?confno=1"));
        assert!(is_app_link("ftp://example.org/file"));
    }

    #[test]
    fn what_the_engine_loads_is_not_an_app_link() {
        assert!(!is_app_link("https://example.org/a:b"));
        assert!(!is_app_link("HTTP://example.org"));
        assert!(!is_app_link("about:blank"));
        assert!(!is_app_link("data:text/plain,mailto:someone"));
        assert!(!is_app_link("chrome-error://chromewebdata/"));
        assert!(!is_app_link("view-source:https://example.org"));
    }

    #[test]
    fn an_address_without_a_scheme_is_not_an_app_link() {
        assert!(!is_app_link(""));
        assert!(!is_app_link("example.org/page"));
        assert!(!is_app_link(":nothing"));
    }
}
