//! What the user chose for a site beyond its permissions: whether its pages
//! run JavaScript, open pop-ups by themselves, start playing by themselves,
//! whether its tabs are put to sleep, and whether the unread count their
//! titles tell shows.
//!
//! A site the user chose nothing for has the defaults: JavaScript runs,
//! pop-ups a page opens by itself are blocked, what plays by itself does so
//! without sound, its tabs sleep as the others do, and the unread count
//! shows. Only what differs from that is kept, in the profile.

use crate::address;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// What may start playing in a site's pages before the user did anything
/// in them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Autoplay {
    /// Video and sound start muted: sound waits for the user to interact,
    /// as Chromium has it.
    #[default]
    BlockSound,
    /// Nothing starts by itself, muted or not.
    Block,
}

impl Autoplay {
    pub const ALL: [Autoplay; 2] = [Autoplay::BlockSound, Autoplay::Block];

    pub fn label(self) -> &'static str {
        match self {
            Autoplay::BlockSound => "Block sound",
            Autoplay::Block => "Block",
        }
    }
}

/// What the user chose for one site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct SiteChoices {
    /// Its pages run JavaScript.
    pub javascript: bool,
    /// Its pages may open pop-ups by themselves.
    pub popups: bool,
    pub autoplay: Autoplay,
    /// Its tabs never go to sleep by themselves, however long they go
    /// unseen. The user may still put one to sleep.
    pub keep_awake: bool,
    /// The count of unread things its pages' titles tell shows on its
    /// pinned tabs and favorites: see [`crate::unread`].
    pub unread_count: bool,
}

impl Default for SiteChoices {
    fn default() -> Self {
        Self {
            javascript: true,
            popups: false,
            autoplay: Autoplay::default(),
            keep_awake: false,
            unread_count: true,
        }
    }
}

impl SiteChoices {
    /// What differs from the defaults, in one line: `JavaScript off ·
    /// Pop-ups allowed`. Empty when nothing does.
    pub fn summary(&self) -> String {
        let mut said = Vec::new();
        if !self.javascript {
            said.push("JavaScript off");
        }
        if self.popups {
            said.push("Pop-ups allowed");
        }
        if self.autoplay == Autoplay::Block {
            said.push("Autoplay blocked");
        }
        if self.keep_awake {
            said.push("Kept awake");
        }
        if !self.unread_count {
            said.push("Unread count hidden");
        }
        said.join(" · ")
    }

    /// Whether going from these choices to `to` changes what a page loaded
    /// already follows only once it loads again: JavaScript, pop-ups and
    /// autoplay do; keeping the site awake and its unread count, the
    /// shell's alone, do not.
    pub fn reload_for(&self, to: &SiteChoices) -> bool {
        (self.javascript, self.popups, self.autoplay) != (to.javascript, to.popups, to.autoplay)
    }
}

/// The user's choices, site by site.
///
/// Every method that takes a `url` takes a site as well, as
/// [`SiteSettings::sites`] lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct SiteSettings {
    /// By site as [`address::site_of`] names them; never the defaults.
    sites: BTreeMap<String, SiteChoices>,
}

impl SiteSettings {
    /// What holds for the site of `url`.
    pub fn choices(&self, url: &str) -> SiteChoices {
        self.sites
            .get(address::site_of(url))
            .copied()
            .unwrap_or_default()
    }

    /// Makes `choices` what holds for the site of `url`. Nothing is kept
    /// for an empty `url`, nor for the defaults.
    pub fn set(&mut self, url: &str, choices: SiteChoices) {
        let site = address::site_of(url);
        if site.is_empty() {
            return;
        }
        if choices == SiteChoices::default() {
            self.sites.remove(site);
        } else {
            self.sites.insert(site.to_string(), choices);
        }
    }

    /// Gives `site` the defaults again.
    pub fn forget_site(&mut self, site: &str) {
        self.sites.remove(site);
    }

    /// The sites with choices of their own, in the order of the alphabet.
    pub fn sites(&self) -> impl Iterator<Item = &str> {
        self.sites.keys().map(String::as_str)
    }

    /// Whether the tabs of the site of `url` are kept awake.
    pub fn kept_awake(&self, url: &str) -> bool {
        self.choices(url).keep_awake
    }

    /// The sites where nothing plays by itself.
    pub fn autoplay_blocked(&self) -> impl Iterator<Item = &str> {
        self.sites
            .iter()
            .filter(|(_, choices)| choices.autoplay == Autoplay::Block)
            .map(|(site, _)| site.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_chosen_nothing_for_has_the_defaults() {
        let settings = SiteSettings::default();
        let choices = settings.choices("https://example.com/");
        assert!(choices.javascript);
        assert!(!choices.popups);
        assert_eq!(choices.autoplay, Autoplay::BlockSound);
        assert_eq!(choices.summary(), "");
    }

    #[test]
    fn a_choice_holds_for_the_site_whatever_its_page() {
        let mut settings = SiteSettings::default();
        let choices = SiteChoices {
            javascript: false,
            ..SiteChoices::default()
        };
        settings.set("https://www.example.com/a?b", choices);
        assert_eq!(settings.choices("http://example.com/c"), choices);
        assert_eq!(settings.choices("example.com"), choices);
        assert_eq!(
            settings.choices("https://other.example/"),
            SiteChoices::default()
        );
        assert_eq!(settings.sites().collect::<Vec<_>>(), ["example.com"]);
    }

    #[test]
    fn going_back_to_the_defaults_forgets_the_site() {
        let mut settings = SiteSettings::default();
        let mut choices = SiteChoices {
            popups: true,
            ..SiteChoices::default()
        };
        settings.set("https://example.com/", choices);
        choices.popups = false;
        settings.set("https://example.com/", choices);
        assert_eq!(settings, SiteSettings::default());
        // Nothing is kept for nobody.
        settings.set(
            "",
            SiteChoices {
                popups: true,
                ..choices
            },
        );
        assert_eq!(settings, SiteSettings::default());
    }

    #[test]
    fn what_differs_is_told_in_one_line() {
        let choices = SiteChoices {
            javascript: false,
            popups: true,
            autoplay: Autoplay::Block,
            keep_awake: true,
            unread_count: false,
        };
        assert_eq!(
            choices.summary(),
            "JavaScript off · Pop-ups allowed · Autoplay blocked · Kept awake · Unread count hidden"
        );
    }

    #[test]
    fn keeping_a_site_awake_needs_no_reload_and_the_other_choices_do() {
        let before = SiteChoices::default();
        let awake = SiteChoices {
            keep_awake: true,
            ..before
        };
        assert!(!before.reload_for(&awake));
        assert!(!awake.reload_for(&before));
        for changed in [
            SiteChoices {
                javascript: false,
                ..awake
            },
            SiteChoices {
                popups: true,
                ..awake
            },
            SiteChoices {
                autoplay: Autoplay::Block,
                ..awake
            },
        ] {
            assert!(awake.reload_for(&changed), "{changed:?}");
        }
    }

    #[test]
    fn a_site_is_kept_awake_whatever_its_page() {
        let mut settings = SiteSettings::default();
        settings.set(
            "https://www.example.com/inbox",
            SiteChoices {
                keep_awake: true,
                ..SiteChoices::default()
            },
        );
        assert!(settings.kept_awake("https://example.com/sent"));
        assert!(!settings.kept_awake("https://other.example/"));
        assert_eq!(settings.sites().collect::<Vec<_>>(), ["example.com"]);
    }

    #[test]
    fn hiding_the_unread_count_does_not_load_the_page_again() {
        let was = SiteChoices::default();
        let hidden = SiteChoices {
            unread_count: false,
            ..was
        };
        assert!(!was.reload_for(&hidden));
        assert!(!hidden.reload_for(&was));
        let no_script = SiteChoices {
            javascript: false,
            ..hidden
        };
        assert!(was.reload_for(&no_script));
    }

    #[test]
    fn the_sites_where_nothing_plays_by_itself_are_listed() {
        let mut settings = SiteSettings::default();
        let block = SiteChoices {
            autoplay: Autoplay::Block,
            ..SiteChoices::default()
        };
        settings.set("https://video.example/", block);
        settings.set(
            "https://other.example/",
            SiteChoices {
                popups: true,
                ..SiteChoices::default()
            },
        );
        assert_eq!(
            settings.autoplay_blocked().collect::<Vec<_>>(),
            ["video.example"]
        );
        settings.forget_site("video.example");
        assert_eq!(settings.autoplay_blocked().count(), 0);
    }

    #[test]
    fn choices_come_back_as_they_were_saved() {
        let mut settings = SiteSettings::default();
        settings.set(
            "https://example.com/",
            SiteChoices {
                javascript: false,
                popups: true,
                autoplay: Autoplay::Block,
                keep_awake: true,
                unread_count: false,
            },
        );
        let saved = serde_json::to_string(&settings).expect("choices that save");
        assert_eq!(
            saved,
            r#"{"sites":{"example.com":{"javascript":false,"popups":true,"autoplay":"block","keep-awake":true,"unread-count":false}}}"#
        );
        assert_eq!(
            serde_json::from_str::<SiteSettings>(&saved).ok(),
            Some(settings)
        );
        // What a file leaves out is the default.
        let read: SiteSettings =
            serde_json::from_str(r#"{"sites":{"a.example":{"popups":true}}}"#).expect("loads");
        assert!(read.choices("a.example").javascript);
        assert!(!read.kept_awake("a.example"));
        assert!(read.choices("a.example").unread_count);
    }
}
