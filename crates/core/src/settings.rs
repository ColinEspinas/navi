//! What the user chose about how the browser looks and behaves.
//!
//! Settings are kept in the profile. A setting missing from the saved file
//! takes its default, so a file written by an older version still loads.

use crate::address::{self, SearchEngine};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub appearance: Appearance,
    pub motion: Motion,
    /// The bang of the engine a plain search goes to.
    search: String,
    /// Where the sidebar stands in the window.
    pub layout: Layout,
    /// Whether the browser starts with the tabs of the last time.
    pub restore_tabs: bool,
    /// Whether the blocker keeps ads and trackers out of pages.
    pub blocking: bool,
    /// The sites the blocker leaves alone, as [`address::site_of`] names them.
    exempt_sites: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            appearance: Appearance::default(),
            motion: Motion::default(),
            search: address::DEFAULT_SEARCH.bang.to_string(),
            layout: Layout::default(),
            restore_tabs: true,
            blocking: true,
            exempt_sites: BTreeSet::new(),
        }
    }
}

impl Settings {
    /// The engine a plain search goes to. The default one when the saved
    /// choice names an engine this version does not know.
    pub fn search_engine(&self) -> &'static SearchEngine {
        address::search_engine(&self.search).unwrap_or(address::DEFAULT_SEARCH)
    }

    pub fn set_search_engine(&mut self, engine: &SearchEngine) {
        self.search = engine.bang.to_string();
    }

    /// The sites the blocker leaves alone, in the order of the alphabet.
    pub fn exempt_sites(&self) -> impl Iterator<Item = &str> {
        self.exempt_sites.iter().map(String::as_str)
    }

    /// Whether the blocker leaves the site of `url` alone.
    pub fn exempts(&self, url: &str) -> bool {
        self.exempt_sites.contains(address::site_of(url))
    }

    /// Has the blocker leave the site of `url` alone, or no longer.
    pub fn set_exempt(&mut self, url: &str, exempt: bool) {
        let site = address::site_of(url);
        if exempt {
            self.exempt_sites.insert(site.to_string());
        } else {
            self.exempt_sites.remove(site);
        }
    }
}

/// Whether the browser is light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Appearance {
    /// As the system is.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    pub fn label(self) -> &'static str {
        match self {
            Appearance::System => "System",
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
        }
    }
}

/// How the window is laid out: where the sidebar stands beside the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Layout {
    #[default]
    SidebarLeft,
    SidebarRight,
}

impl Layout {
    pub const ALL: [Layout; 2] = [Layout::SidebarLeft, Layout::SidebarRight];

    pub fn label(self) -> &'static str {
        match self {
            Layout::SidebarLeft => "Sidebar left",
            Layout::SidebarRight => "Sidebar right",
        }
    }

    /// What the layout is, in a few words.
    pub fn hint(self) -> &'static str {
        match self {
            Layout::SidebarLeft => "Tabs before the page.",
            Layout::SidebarRight => "Tabs after the page.",
        }
    }
}

/// How much the shell moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    /// As the system asks.
    #[default]
    System,
    Full,
    /// Things fade but do not travel.
    Reduced,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::System, Motion::Full, Motion::Reduced];

    pub fn label(self) -> &'static str {
        match self {
            Motion::System => "System",
            Motion::Full => "Full",
            Motion::Reduced => "Reduced",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_from_an_older_version_takes_defaults_for_what_it_lacks() {
        let settings: Settings =
            serde_json::from_str(r#"{ "appearance": "dark" }"#).expect("settings that load");
        assert_eq!(
            settings,
            Settings {
                appearance: Appearance::Dark,
                ..Settings::default()
            }
        );
    }

    #[test]
    fn settings_come_back_as_they_were_saved() {
        let mut settings = Settings {
            motion: Motion::Reduced,
            layout: Layout::SidebarRight,
            restore_tabs: false,
            ..Settings::default()
        };
        settings.set_search_engine(address::search_engine("w").expect("a known engine"));
        let saved = serde_json::to_string(&settings).expect("settings that save");
        assert_eq!(
            serde_json::from_str::<Settings>(&saved).ok(),
            Some(settings)
        );
    }

    #[test]
    fn a_site_is_exempt_whatever_its_page() {
        let mut settings = Settings::default();
        assert!(
            settings.blocking,
            "ads are blocked unless the user says otherwise"
        );
        settings.set_exempt("https://www.example.com/shop?item=1", true);
        assert!(settings.exempts("https://example.com/"));
        assert!(!settings.exempts("https://other.example/"));
        assert_eq!(settings.exempt_sites().collect::<Vec<_>>(), ["example.com"]);

        settings.set_exempt("https://example.com/about", false);
        assert!(!settings.exempts("https://example.com/"));
    }

    #[test]
    fn an_unknown_search_engine_falls_back_to_the_default() {
        let settings: Settings =
            serde_json::from_str(r#"{ "search": "gone" }"#).expect("settings that load");
        assert_eq!(settings.search_engine(), address::DEFAULT_SEARCH);
    }
}
