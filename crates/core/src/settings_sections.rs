//! The sections of the settings page, each at an address of its own, and
//! what the command bar finds in them.
//!
//! `about:settings` is the general section; `about:settings/<section>` is
//! another, as [`Section::of_url`] reads it. The settings that can be found
//! by name are listed once, in [`PLACES`]: each says the section and the
//! card it is in, and the words it is found by.

use crate::built_in::{self, BuiltIn};

/// What the settings are sorted by, in the list beside them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Section {
    #[default]
    General,
    Search,
    Appearance,
    Privacy,
    Agents,
    Shortcuts,
}

impl Section {
    /// In the order they are listed.
    pub const ALL: [Section; 6] = [
        Section::General,
        Section::Search,
        Section::Appearance,
        Section::Privacy,
        Section::Agents,
        Section::Shortcuts,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Search => "Search",
            Section::Appearance => "Appearance",
            Section::Privacy => "Privacy",
            Section::Agents => "Agents",
            Section::Shortcuts => "Shortcuts",
        }
    }

    /// What the section is called in its address, after `about:settings/`.
    fn name(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Search => "search",
            Section::Appearance => "appearance",
            Section::Privacy => "privacy",
            Section::Agents => "agents",
            Section::Shortcuts => "shortcuts",
        }
    }

    /// The address of the section. The general one is the settings' own,
    /// which tabs kept from before the sections had addresses are on.
    pub fn url(self) -> String {
        match self {
            Section::General => BuiltIn::Settings.url().to_string(),
            section => format!("{}/{}", BuiltIn::Settings.url(), section.name()),
        }
    }

    /// The section the settings at `url` show: `None` when `url` is not an
    /// address of the settings. Read as [`BuiltIn::of`] reads addresses:
    /// whatever the case, with or without a slash at the end.
    pub fn of_url(url: &str) -> Option<Section> {
        let path = built_in::path_of(url)?;
        let rest = strip_prefix_ignoring_case(path, "settings")?;
        match rest {
            "" => Some(Section::General),
            rest => {
                let name = rest.strip_prefix('/')?;
                Section::ALL
                    .into_iter()
                    .find(|section| section.name().eq_ignore_ascii_case(name))
            }
        }
    }
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let start = text.get(..prefix.len())?;
    start
        .eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// A setting, or a whole section, as the command bar finds it.
#[derive(Debug, PartialEq, Eq)]
pub struct Place {
    pub section: Section,
    /// The title of the card it is in, which the page scrolls to: `None`
    /// for the section itself.
    pub card: Option<&'static str>,
    /// What the row of the command bar says.
    pub name: &'static str,
    /// What else it is found by, besides its name.
    pub words: &'static [&'static str],
}

impl Place {
    /// Whether every word of `query` starts a word of the place's name or
    /// of the words it is found by. The words "settings" and "setting"
    /// are left out of the query: they name every place.
    pub fn answers(&self, query: &str) -> bool {
        let typed = typed_words(query);
        !typed.is_empty()
            && typed.iter().all(|typed| {
                std::iter::once(self.name)
                    .chain(self.words.iter().copied())
                    .flat_map(str::split_whitespace)
                    .any(|word| word.to_lowercase().starts_with(typed.as_str()))
            })
    }

    /// Whether the place's name alone answers `query`: it is offered
    /// before those found by their other words.
    fn named(&self, query: &str) -> bool {
        let typed = typed_words(query);
        let name = self.name.to_lowercase();
        !typed.is_empty()
            && typed.iter().all(|typed| {
                name.split_whitespace()
                    .any(|word| word.starts_with(typed.as_str()))
            })
    }
}

fn typed_words(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|word| word != "settings" && word != "setting")
        .collect()
}

/// The places that answer `query`, at most `limit` of them: those named by
/// it first, then those found by their other words, each in the order of
/// [`PLACES`]. None for a query with nothing but "settings" in it.
pub fn find(query: &str, limit: usize) -> Vec<&'static Place> {
    let (named, found): (Vec<&'static Place>, Vec<&'static Place>) = PLACES
        .iter()
        .filter(|place| place.answers(query))
        .partition(|place| place.named(query));
    named.into_iter().chain(found).take(limit).collect()
}

/// Every place the command bar finds: each section, then the settings in
/// it that people look for by name. A card is named by its title, as the
/// settings page writes it.
pub const PLACES: &[Place] = &[
    Place {
        section: Section::General,
        card: None,
        name: "General",
        words: &["preferences", "options"],
    },
    Place {
        section: Section::General,
        card: Some("Startup"),
        name: "Reopen tabs",
        words: &["startup", "restore session", "last session"],
    },
    Place {
        section: Section::General,
        card: Some("Startup"),
        name: "Default browser",
        words: &["make default"],
    },
    Place {
        section: Section::General,
        card: Some("Startup"),
        name: "Links from other apps",
        words: &["mini window", "external links"],
    },
    Place {
        section: Section::General,
        card: Some("Tabs"),
        name: "Put tabs to sleep",
        words: &["sleeping tabs", "memory", "unload", "keep awake"],
    },
    Place {
        section: Section::General,
        card: Some("Tabs"),
        name: "Picture in picture on leave",
        words: &["video", "pip"],
    },
    Place {
        section: Section::General,
        card: Some("Tabs"),
        name: "Archive tabs after",
        words: &["close old tabs"],
    },
    Place {
        section: Section::General,
        card: Some("Updates"),
        name: "Updates",
        words: &["version", "automatic updates", "upgrade"],
    },
    Place {
        section: Section::General,
        card: Some("Language"),
        name: "Preferred languages",
        words: &["spelling", "spell check"],
    },
    Place {
        section: Section::General,
        card: Some("Translation"),
        name: "Translation",
        words: &["translate"],
    },
    Place {
        section: Section::Search,
        card: None,
        name: "Search",
        words: &[],
    },
    Place {
        section: Section::Search,
        card: Some("Search"),
        name: "Default search engine",
        words: &["google", "duckduckgo", "bing"],
    },
    Place {
        section: Section::Search,
        card: Some("Search"),
        name: "Default engine for images",
        words: &[
            "search by image",
            "google lens",
            "reverse",
            "picture",
            "photo",
        ],
    },
    Place {
        section: Section::Search,
        card: Some("Search"),
        name: "Search suggestions",
        words: &[],
    },
    Place {
        section: Section::Search,
        card: Some("Engines"),
        name: "Add a search engine",
        words: &["custom", "site search", "kagi"],
    },
    Place {
        section: Section::Search,
        card: Some("Engines"),
        name: "Bangs",
        words: &["keywords"],
    },
    Place {
        section: Section::Appearance,
        card: None,
        name: "Appearance",
        words: &["look"],
    },
    Place {
        section: Section::Appearance,
        card: Some("Appearance"),
        name: "Theme",
        words: &["dark mode", "light mode", "colors"],
    },
    Place {
        section: Section::Appearance,
        card: Some("Appearance"),
        name: "Motion",
        words: &["animations", "reduce motion"],
    },
    Place {
        section: Section::Appearance,
        card: Some("Appearance"),
        name: "Translucent window",
        words: &[
            "transparency",
            "transparent",
            "blur",
            "frosted glass",
            "tint",
        ],
    },
    Place {
        section: Section::Appearance,
        card: Some("Window"),
        name: "Layout",
        words: &["sidebar", "tabs on top", "vertical tabs", "top bar"],
    },
    Place {
        section: Section::Privacy,
        card: None,
        name: "Privacy",
        words: &["security"],
    },
    Place {
        section: Section::Privacy,
        card: Some("Blocker"),
        name: "Block ads and trackers",
        words: &["ad blocker", "adblock", "filter lists"],
    },
    Place {
        section: Section::Privacy,
        card: Some("Cookies"),
        name: "Third-party cookies",
        words: &["cookies"],
    },
    Place {
        section: Section::Privacy,
        card: Some("Connections"),
        name: "Always use HTTPS",
        words: &["https only"],
    },
    Place {
        section: Section::Privacy,
        card: Some("Connections"),
        name: "Secure DNS",
        words: &["dns over https", "doh"],
    },
    Place {
        section: Section::Privacy,
        card: Some("Site settings"),
        name: "Site permissions",
        words: &["camera", "microphone", "location", "notifications"],
    },
    Place {
        section: Section::Privacy,
        card: Some("App links"),
        name: "App links",
        words: &["open apps", "protocols"],
    },
    Place {
        section: Section::Privacy,
        card: Some("Browsing data"),
        name: "Clear on quit",
        words: &["clear history on quit", "clear cookies on quit"],
    },
    Place {
        section: Section::Agents,
        card: None,
        name: "Agents",
        words: &["ai", "claude", "assistant"],
    },
    Place {
        section: Section::Agents,
        card: Some("Chat"),
        name: "Chat agent",
        words: &[
            "claude code",
            "gemini",
            "cursor",
            "opencode",
            "codex",
            "api key",
            "model",
        ],
    },
    Place {
        section: Section::Agents,
        card: Some("Saved prompts"),
        name: "Saved prompts",
        words: &["prompts"],
    },
    Place {
        section: Section::Agents,
        card: Some("Helpers"),
        name: "Helpers",
        words: &[
            "claude helpers",
            "tidy tab titles",
            "download names",
            "summarize links",
        ],
    },
    Place {
        section: Section::Agents,
        card: Some("Browser control"),
        name: "Browser control",
        words: &["mcp", "ai tools", "outside apps", "claude desktop"],
    },
    Place {
        section: Section::Shortcuts,
        card: None,
        name: "Shortcuts",
        words: &["keyboard", "keys", "hotkeys", "key bindings", "chords"],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_section_has_an_address_read_back_as_it() {
        for section in Section::ALL {
            assert_eq!(Section::of_url(&section.url()), Some(section));
            assert_eq!(BuiltIn::of(&section.url()), Some(BuiltIn::Settings));
        }
        assert_eq!(Section::General.url(), "about:settings");
        assert_eq!(Section::Shortcuts.url(), "about:settings/shortcuts");
    }

    #[test]
    fn a_section_is_read_whatever_the_case_and_the_slash_at_the_end() {
        assert_eq!(
            Section::of_url("about:settings/shortcuts"),
            Some(Section::Shortcuts)
        );
        assert_eq!(
            Section::of_url(" About:Settings/Privacy/ "),
            Some(Section::Privacy)
        );
        assert_eq!(
            Section::of_url("about:settings/general"),
            Some(Section::General)
        );
        assert_eq!(Section::of_url("about:settings/"), Some(Section::General));
        assert_eq!(Section::of_url("ABOUT:SETTINGS"), Some(Section::General));
    }

    #[test]
    fn other_addresses_name_no_section() {
        assert_eq!(Section::of_url("about:settings/nothing"), None);
        assert_eq!(Section::of_url("about:settings/privacy/more"), None);
        assert_eq!(Section::of_url("about:settingsx"), None);
        assert_eq!(Section::of_url("about:history"), None);
        assert_eq!(Section::of_url("https://example.com/settings"), None);
    }

    #[test]
    fn every_section_can_be_found_by_its_name() {
        for section in Section::ALL {
            let found = find(section.label(), 1);
            assert_eq!(found[0].section, section);
            assert_eq!(found[0].card, None, "{section:?}");
        }
    }

    /// What people type, and where it leads first.
    #[test]
    fn a_setting_is_found_by_its_name_or_its_words() {
        let first = |query: &str| {
            let place = find(query, 1)
                .into_iter()
                .next()
                .unwrap_or_else(|| panic!("nothing found for {query:?}"));
            (place.section, place.card)
        };
        assert_eq!(first("shortcuts"), (Section::Shortcuts, None));
        assert_eq!(first("keyboard"), (Section::Shortcuts, None));
        assert_eq!(first("Theme"), (Section::Appearance, Some("Appearance")));
        assert_eq!(
            first("dark mode"),
            (Section::Appearance, Some("Appearance"))
        );
        assert_eq!(
            first("clear on quit"),
            (Section::Privacy, Some("Browsing data"))
        );
        assert_eq!(
            first("default browser"),
            (Section::General, Some("Startup"))
        );
        assert_eq!(first("claude helpers"), (Section::Agents, Some("Helpers")));
        assert_eq!(first("api key"), (Section::Agents, Some("Chat")));
        assert_eq!(first("search"), (Section::Search, None));
        assert_eq!(first("bangs"), (Section::Search, Some("Engines")));
        assert_eq!(first("mcp"), (Section::Agents, Some("Browser control")));
        assert_eq!(first("agents"), (Section::Agents, None));
        assert_eq!(first("dns"), (Section::Privacy, Some("Connections")));
        assert_eq!(first("shortcuts settings"), (Section::Shortcuts, None));
    }

    #[test]
    fn a_place_named_by_the_query_comes_before_one_found_by_its_words() {
        // "Privacy" is the section's name, and none of the words of the
        // others.
        let found = find("privacy", 8);
        assert_eq!(found[0].name, "Privacy");
        // "Clear on quit" is named; nothing else is about clearing.
        let found = find("clear", 8);
        assert_eq!(found[0].name, "Clear on quit");
    }

    #[test]
    fn nothing_is_found_for_settings_alone_or_for_what_no_setting_is() {
        assert!(find("settings", 8).is_empty());
        assert!(find("", 8).is_empty());
        assert!(find("   ", 8).is_empty());
        assert!(find("zebra", 8).is_empty());
        assert_eq!(find("tabs", 2).len(), 2, "at most as many as asked for");
    }

    #[test]
    fn every_place_is_named_and_each_section_is_listed_once() {
        for place in PLACES {
            assert!(!place.name.is_empty());
            assert!(!place.name.ends_with('.'), "{}", place.name);
            // Found by what it is called.
            assert!(place.answers(place.name), "{}", place.name);
        }
        for section in Section::ALL {
            let alone = PLACES
                .iter()
                .filter(|place| place.section == section && place.card.is_none())
                .count();
            assert_eq!(alone, 1, "{section:?}");
        }
        let mut names: Vec<_> = PLACES.iter().map(|place| place.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PLACES.len(), "a name is not given twice");
    }
}
