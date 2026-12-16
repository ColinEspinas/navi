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
}

impl BuiltIn {
    /// The built-in page at `url`, if it is the address of one.
    pub fn of(url: &str) -> Option<Self> {
        [BuiltIn::NewTab, BuiltIn::Settings, BuiltIn::History]
            .into_iter()
            .find(|page| page.url().eq_ignore_ascii_case(url.trim()))
    }

    pub fn url(self) -> &'static str {
        match self {
            BuiltIn::NewTab => "about:newtab",
            BuiltIn::Settings => "about:settings",
            BuiltIn::History => "about:history",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            BuiltIn::NewTab => "New tab",
            BuiltIn::Settings => "Settings",
            BuiltIn::History => "History",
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
    fn other_addresses_are_not_built_in() {
        assert_eq!(BuiltIn::of("about:blank"), None);
        assert_eq!(BuiltIn::of("https://example.com/about:settings"), None);
        assert_eq!(BuiltIn::of(""), None);
    }
}
