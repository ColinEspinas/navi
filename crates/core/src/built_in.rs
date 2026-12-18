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
    /// The tabs that were closed, to bring one back.
    Archive,
    /// The logins the browser saved.
    Passwords,
    /// The addresses and cards the browser saved.
    Autofill,
    /// The mods: the user's, and the ones the browser comes with.
    Mods,
    /// What the blocker kept out.
    PrivacyReport,
    /// Every file the user downloaded, in full.
    Downloads,
    /// The sites installed as apps.
    Apps,
    /// The tabs saved under a name, to open again.
    Sessions,
    /// What a new profile opens on: bringing tabs from another browser,
    /// the default browser, the layout. Shown again by its command.
    Welcome,
    /// A view of a mod shown as a page: its address names the mod and the
    /// view, as [`mod_page`] reads it.
    ModPage,
}

/// Where the addresses of the pages of mods start: `about:mod/<mod>/<view>`.
pub const MOD_PAGE: &str = "about:mod/";

/// The mod and the view the page at `url` shows, if it is a mod's page.
pub fn mod_page(url: &str) -> Option<(&str, &str)> {
    let url = url.trim();
    let start = url.get(..MOD_PAGE.len())?;
    if !start.eq_ignore_ascii_case(MOD_PAGE) {
        return None;
    }
    let (id, view) = url[MOD_PAGE.len()..].split_once('/')?;
    let named = |name: &str| crate::layouts::is_name(name);
    (named(id) && named(view)).then_some((id, view))
}

impl BuiltIn {
    const ALL: [BuiltIn; 12] = [
        BuiltIn::NewTab,
        BuiltIn::Settings,
        BuiltIn::History,
        BuiltIn::Archive,
        BuiltIn::Passwords,
        BuiltIn::Autofill,
        BuiltIn::Mods,
        BuiltIn::PrivacyReport,
        BuiltIn::Downloads,
        BuiltIn::Apps,
        BuiltIn::Sessions,
        BuiltIn::Welcome,
    ];

    /// The built-in page at `url`, if it is the address of one.
    pub fn of(url: &str) -> Option<Self> {
        if mod_page(url).is_some() {
            return Some(BuiltIn::ModPage);
        }
        Self::ALL
            .into_iter()
            .find(|page| page.url().eq_ignore_ascii_case(url.trim()))
    }

    pub fn url(self) -> &'static str {
        match self {
            BuiltIn::NewTab => "about:newtab",
            BuiltIn::Settings => "about:settings",
            BuiltIn::History => "about:history",
            BuiltIn::Archive => "about:archive",
            BuiltIn::Passwords => "about:passwords",
            BuiltIn::Autofill => "about:autofill",
            BuiltIn::Mods => "about:mods",
            BuiltIn::PrivacyReport => "about:privacy-report",
            BuiltIn::Downloads => "about:downloads",
            BuiltIn::Apps => "about:apps",
            BuiltIn::Sessions => "about:sessions",
            BuiltIn::Welcome => "about:welcome",
            // Each has its own, after this.
            BuiltIn::ModPage => MOD_PAGE,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            BuiltIn::NewTab => "New tab",
            BuiltIn::Settings => "Settings",
            BuiltIn::History => "History",
            BuiltIn::Archive => "Archived tabs",
            BuiltIn::Passwords => "Passwords",
            BuiltIn::Autofill => "Addresses and cards",
            BuiltIn::Mods => "Mods",
            BuiltIn::PrivacyReport => "Privacy report",
            BuiltIn::Downloads => "Downloads",
            BuiltIn::Apps => "Apps",
            BuiltIn::Sessions => "Saved sessions",
            BuiltIn::Welcome => "Welcome",
            BuiltIn::ModPage => "Mod",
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
        assert_eq!(BuiltIn::of("about:archive"), Some(BuiltIn::Archive));
        assert_eq!(BuiltIn::of(BuiltIn::NewTab.url()), Some(BuiltIn::NewTab));
    }

    #[test]
    fn the_pages_taken_out_of_the_settings_have_addresses_of_their_own() {
        assert_eq!(BuiltIn::of("about:passwords"), Some(BuiltIn::Passwords));
        assert_eq!(BuiltIn::of("about:mods"), Some(BuiltIn::Mods));
        assert_eq!(BuiltIn::of("about:autofill"), Some(BuiltIn::Autofill));
        assert_eq!(BuiltIn::of("about:downloads"), Some(BuiltIn::Downloads));
        assert_eq!(BuiltIn::of("about:apps"), Some(BuiltIn::Apps));
        assert_eq!(BuiltIn::of("about:sessions"), Some(BuiltIn::Sessions));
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
    fn the_page_of_a_mod_names_the_mod_and_its_view() {
        let url = "about:mod/focus-timer/summary";
        assert_eq!(BuiltIn::of(url), Some(BuiltIn::ModPage));
        assert_eq!(mod_page(url), Some(("focus-timer", "summary")));
        assert_eq!(mod_page("about:mod/focus-timer"), None);
        assert_eq!(mod_page("about:mod/Focus Timer/summary"), None);
        assert_eq!(BuiltIn::of("about:mod/"), None);
    }

    #[test]
    fn other_addresses_are_not_built_in() {
        assert_eq!(BuiltIn::of("about:blank"), None);
        assert_eq!(BuiltIn::of("https://example.com/about:settings"), None);
        assert_eq!(BuiltIn::of(""), None);
    }
}
