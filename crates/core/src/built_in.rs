//! The pages the browser draws itself instead of loading them.
//!
//! A built-in page has an address like any other, so a tab can be on one, be
//! restored on one, and be sent to one from the command bar. The engine never
//! sees these addresses.

/// A page of the browser's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltIn {
    /// Where a new tab starts.
    NewTab,
    Settings,
    /// The pages the user visited.
    History,
    /// The logins the browser saved.
    Passwords,
    /// The mods: the user's, and the ones the browser comes with.
    Mods,
    /// What the blocker kept out.
    PrivacyReport,
    /// Every file the user downloaded, in full.
    Downloads,
}

impl BuiltIn {
    const ALL: [BuiltIn; 7] = [
        BuiltIn::NewTab,
        BuiltIn::Settings,
        BuiltIn::History,
        BuiltIn::Passwords,
        BuiltIn::Mods,
        BuiltIn::PrivacyReport,
        BuiltIn::Downloads,
    ];

    /// The built-in page at `url`, if it is the address of one.
    pub fn of(url: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|page| page.url().eq_ignore_ascii_case(url.trim()))
    }

    pub fn url(self) -> &'static str {
        match self {
            BuiltIn::NewTab => "about:newtab",
            BuiltIn::Settings => "about:settings",
            BuiltIn::History => "about:history",
            BuiltIn::Passwords => "about:passwords",
            BuiltIn::Mods => "about:mods",
            BuiltIn::PrivacyReport => "about:privacy-report",
            BuiltIn::Downloads => "about:downloads",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            BuiltIn::NewTab => "New tab",
            BuiltIn::Settings => "Settings",
            BuiltIn::History => "History",
            BuiltIn::Passwords => "Passwords",
            BuiltIn::Mods => "Mods",
            BuiltIn::PrivacyReport => "Privacy report",
            BuiltIn::Downloads => "Downloads",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_in_page_is_found_by_its_address() {
        assert_eq!(BuiltIn::of("about:settings"), Some(BuiltIn::Settings));
        assert_eq!(BuiltIn::of(" About:NewTab "), Some(BuiltIn::NewTab));
        assert_eq!(BuiltIn::of("about:history"), Some(BuiltIn::History));
        assert_eq!(BuiltIn::of(BuiltIn::NewTab.url()), Some(BuiltIn::NewTab));
    }

    #[test]
    fn the_pages_taken_out_of_the_settings_have_addresses_of_their_own() {
        assert_eq!(BuiltIn::of("about:passwords"), Some(BuiltIn::Passwords));
        assert_eq!(BuiltIn::of("about:mods"), Some(BuiltIn::Mods));
        assert_eq!(BuiltIn::of("about:downloads"), Some(BuiltIn::Downloads));
        assert_eq!(
            BuiltIn::of(" About:Privacy-Report "),
            Some(BuiltIn::PrivacyReport)
        );
    }

    #[test]
    fn every_page_is_found_by_its_own_address_and_named() {
        for page in BuiltIn::ALL {
            assert_eq!(BuiltIn::of(page.url()), Some(page));
            assert!(!page.title().is_empty());
        }
    }

    #[test]
    fn other_addresses_are_not_built_in() {
        assert_eq!(BuiltIn::of("about:blank"), None);
        assert_eq!(BuiltIn::of("https://example.com/about:settings"), None);
        assert_eq!(BuiltIn::of(""), None);
    }
}
