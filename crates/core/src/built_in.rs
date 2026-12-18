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
    /// What changed in each version, newest first: shown from the notice
    /// an update brings, and by its command.
    WhatsNew,
    /// A view of a mod shown as a page: its address names the mod and the
    /// view, as [`mod_page`] reads it.
    ModPage,
    /// What an `about:` address that names none of these shows, in place
    /// of a blank page from the engine: that there is no such page, and
    /// the ones there are.
    NoSuchPage,
}

/// The `about:` pages that are the engine's: a blank page, and the
/// document of a frame given its source in the frame's tag. Pages report
/// these addresses themselves; any other `about:` address is the browser's.
const ENGINE_PAGES: &[&str] = &["blank", "srcdoc"];

/// What follows `about:` in `url`, without what follows a `?` or a `#`
/// and without the slashes at its end: `settings/privacy` for
/// ` About:settings/privacy/ `. `None` for an address that is not an
/// `about:` one.
pub(crate) fn path_of(url: &str) -> Option<&str> {
    const ABOUT: &str = "about:";
    let url = url.trim();
    let start = url.get(..ABOUT.len())?;
    if !start.eq_ignore_ascii_case(ABOUT) {
        return None;
    }
    let rest = &url[ABOUT.len()..];
    let path = rest.split(['?', '#']).next().unwrap_or(rest);
    Some(path.trim_end_matches('/'))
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

/// The Chrome pages the browser has a page of its own for, by the name of
/// their host. The engine shows none of them: in a browser that draws its
/// own pages, it refuses them, and the tab stays as it was.
const CHROME_PAGES: &[(&str, BuiltIn)] = &[
    ("settings", BuiltIn::Settings),
    ("history", BuiltIn::History),
    ("downloads", BuiltIn::Downloads),
    ("password-manager", BuiltIn::Passwords),
    ("apps", BuiltIn::Apps),
    ("newtab", BuiltIn::NewTab),
];

/// The address of the browser's own page for the Chrome page at `url`,
/// as `about:history` for `chrome://history/`: typed by hand, a Chrome
/// address leads where Chrome's would. A section of Chrome's settings
/// that the browser's settings have too is kept. `None` for any other
/// address, which goes to the engine as it is.
pub fn of_chrome(url: &str) -> Option<String> {
    const CHROME: &str = "chrome://";
    let url = url.trim();
    if !url.get(..CHROME.len())?.eq_ignore_ascii_case(CHROME) {
        return None;
    }
    let rest = &url[CHROME.len()..];
    let path = rest.split(['?', '#']).next().unwrap_or(rest);
    let path = path.trim_end_matches('/');
    let (host, under) = path.split_once('/').unwrap_or((path, ""));
    let (_, page) = CHROME_PAGES
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(host))?;
    let section = (*page == BuiltIn::Settings && !under.is_empty())
        .then(|| format!("{}/{under}", page.url()))
        .filter(|url| crate::settings_sections::Section::of_url(url).is_some());
    Some(section.unwrap_or_else(|| page.url().to_string()))
}

impl BuiltIn {
    const ALL: [BuiltIn; 13] = [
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
        BuiltIn::WhatsNew,
    ];

    /// The built-in page at `url`, if it is the address of one, whatever
    /// its case and with or without a slash at its end. A section of the
    /// settings is at an address of its own: see
    /// [`crate::settings_sections::Section::of_url`]. Any other `about:`
    /// address but the engine's own is [`BuiltIn::NoSuchPage`]: it never
    /// goes to the engine, which would show a blank page.
    pub fn of(url: &str) -> Option<Self> {
        if mod_page(url).is_some() {
            return Some(BuiltIn::ModPage);
        }
        let path = path_of(url)?;
        let named = Self::ALL.into_iter().find(|page| {
            page.url()
                .strip_prefix("about:")
                .is_some_and(|name| name.eq_ignore_ascii_case(path))
        });
        if named.is_some() {
            return named;
        }
        if crate::settings_sections::Section::of_url(url).is_some() {
            return Some(BuiltIn::Settings);
        }
        let name = path.split('/').next().unwrap_or(path);
        if ENGINE_PAGES
            .iter()
            .any(|engine| engine.eq_ignore_ascii_case(name))
        {
            return None;
        }
        Some(BuiltIn::NoSuchPage)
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
            BuiltIn::WhatsNew => "about:whats-new",
            // Each has its own, after this.
            BuiltIn::ModPage => MOD_PAGE,
            // It is at every address that names no page.
            BuiltIn::NoSuchPage => "about:",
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
            BuiltIn::WhatsNew => "What's new",
            BuiltIn::ModPage => "Mod",
            BuiltIn::NoSuchPage => "No such page",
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
        assert_eq!(BuiltIn::of("About:Whats-New/"), Some(BuiltIn::WhatsNew));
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
        assert_eq!(BuiltIn::of("about:mod/"), Some(BuiltIn::NoSuchPage));
    }

    #[test]
    fn other_addresses_are_not_built_in() {
        assert_eq!(BuiltIn::of("about:blank"), None);
        assert_eq!(BuiltIn::of("https://example.com/about:settings"), None);
        assert_eq!(BuiltIn::of("https://example.com/"), None);
        assert_eq!(BuiltIn::of("chrome://version"), None);
        assert_eq!(BuiltIn::of(""), None);
    }

    #[test]
    fn a_page_is_found_whatever_the_case_and_the_slash_at_the_end() {
        assert_eq!(BuiltIn::of("about:history/"), Some(BuiltIn::History));
        assert_eq!(BuiltIn::of("ABOUT:DOWNLOADS//"), Some(BuiltIn::Downloads));
        assert_eq!(BuiltIn::of("about:settings/"), Some(BuiltIn::Settings));
        assert_eq!(BuiltIn::of("about:apps?from=menu"), Some(BuiltIn::Apps));
    }

    #[test]
    fn each_section_of_the_settings_is_the_settings() {
        for url in [
            "about:settings/general",
            "about:settings/appearance",
            "about:settings/privacy",
            "About:Settings/Shortcuts/",
        ] {
            assert_eq!(BuiltIn::of(url), Some(BuiltIn::Settings), "{url}");
        }
        assert_eq!(
            BuiltIn::of("about:settings/nothing"),
            Some(BuiltIn::NoSuchPage)
        );
    }

    #[test]
    fn an_about_address_that_names_no_page_is_said_to_be_none() {
        for url in [
            "about:nothing",
            "About:Nothing/",
            "about:settingsx",
            "about:history/old",
            "about:mod/Focus Timer/summary",
            "about:mod/",
            "about:version",
            "about:",
        ] {
            assert_eq!(BuiltIn::of(url), Some(BuiltIn::NoSuchPage), "{url}");
        }
    }

    #[test]
    fn a_chrome_page_the_browser_has_its_own_of_leads_there() {
        assert_eq!(
            of_chrome("chrome://settings").as_deref(),
            Some("about:settings")
        );
        assert_eq!(
            of_chrome("chrome://settings/privacy").as_deref(),
            Some("about:settings/privacy")
        );
        // Chrome's settings have sections the browser's have not.
        assert_eq!(
            of_chrome("Chrome://Settings/autofill/").as_deref(),
            Some("about:settings")
        );
        assert_eq!(
            of_chrome("chrome://history/").as_deref(),
            Some("about:history")
        );
        assert_eq!(
            of_chrome("chrome://password-manager/passwords").as_deref(),
            Some("about:passwords")
        );
        // The engine's own pages, and every other one, are the engine's.
        assert_eq!(of_chrome("chrome://version"), None);
        assert_eq!(of_chrome("chrome://nothing"), None);
        assert_eq!(of_chrome("https://settings.example/"), None);
        assert_eq!(of_chrome("about:settings"), None);
    }

    #[test]
    fn the_engine_s_own_about_pages_stay_the_engine_s() {
        for url in [
            "about:blank",
            "About:Blank",
            "about:blank#blocked",
            "about:blank?x",
            "about:srcdoc",
        ] {
            assert_eq!(BuiltIn::of(url), None, "{url}");
        }
    }
}
