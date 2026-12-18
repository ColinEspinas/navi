//! Translating pages on the user's machine: which language a page is in,
//! whether to offer translating it and into what, and what the user said
//! about each language on each site.
//!
//! The text of a page never leaves the machine for it. The translations are
//! made by Mozilla's Bergamot engine, run in a page of the browser's own,
//! with models of one pair of languages each, which the browser downloads
//! the first time the user translates from that language (see
//! [`listing`] and [`store`], and `docs/adr/0004-translation-on-device.md`).

pub mod detect;
pub mod listing;
pub mod store;

use crate::address;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The language models go through when there is none between two others:
/// French to German is French to English, then English to German.
pub const PIVOT: &str = "en";

/// The languages there are models for, by the code the models use, with
/// their names in English. Simplified and traditional Chinese have models
/// of their own.
pub const LANGUAGES: [(&str, &str); 58] = [
    ("af", "Afrikaans"),
    ("ar", "Arabic"),
    ("az", "Azerbaijani"),
    ("be", "Belarusian"),
    ("bg", "Bulgarian"),
    ("bn", "Bengali"),
    ("bs", "Bosnian"),
    ("ca", "Catalan"),
    ("cs", "Czech"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("eu", "Basque"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fr", "French"),
    ("gl", "Galician"),
    ("gu", "Gujarati"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("id", "Indonesian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    ("ja", "Japanese"),
    ("kn", "Kannada"),
    ("ko", "Korean"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("ml", "Malayalam"),
    ("mr", "Marathi"),
    ("ms", "Malay"),
    ("nb", "Norwegian"),
    ("nl", "Dutch"),
    ("nn", "Norwegian Nynorsk"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sq", "Albanian"),
    ("sr", "Serbian"),
    ("sv", "Swedish"),
    ("ta", "Tamil"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("tl", "Tagalog"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("vi", "Vietnamese"),
    ("zh-Hans", "Chinese"),
    ("zh-Hant", "Chinese (Traditional)"),
];

/// The name of a language the models know, in English: `None` for a code
/// they do not use.
pub fn name_of(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| *name)
}

/// The language a tag names, as the models write it: `fr` for `fr-CA`,
/// `zh-Hant` for `zh-TW`, `nb` for `no`. `None` for a tag that names no
/// language, or one there are no models for.
pub fn model_language(tag: &str) -> Option<&'static str> {
    let tag = tag.trim().replace('_', "-");
    let mut parts = tag.split('-');
    let language = parts.next()?.to_ascii_lowercase();
    let code = match language.as_str() {
        "zh" => {
            let rest: Vec<String> = parts.map(str::to_ascii_lowercase).collect();
            let traditional = rest
                .iter()
                .any(|part| matches!(part.as_str(), "hant" | "tw" | "hk" | "mo"));
            if traditional { "zh-Hant" } else { "zh-Hans" }
        }
        // Older names, and the macrolanguage of Norwegian.
        "no" => "nb",
        "iw" => "he",
        "in" => "id",
        "fil" => "tl",
        other => other,
    };
    LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(known, _)| *known)
}

/// The language pages are translated into: the first of the user's that
/// there are models for, as the settings tell them to sites. English when
/// none is.
pub fn target_language<Tag: AsRef<str>>(languages: &[Tag]) -> &'static str {
    languages
        .iter()
        .find_map(|tag| model_language(tag.as_ref()))
        .unwrap_or(PIVOT)
}

/// What the user said about one language on one site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SiteChoice {
    /// Its pages in that language are translated as they load.
    Always,
    /// Its pages in that language are not offered translating.
    Never,
}

/// What the user chose about translating pages: kept in the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct TranslationSettings {
    /// Whether a page in a language the user does not read offers to be
    /// translated, in the address field.
    pub offer: bool,
    /// What the user said about translating each language, by site, then by
    /// language as the models write it.
    sites: BTreeMap<String, BTreeMap<String, SiteChoice>>,
}

impl Default for TranslationSettings {
    fn default() -> Self {
        Self {
            offer: true,
            sites: BTreeMap::new(),
        }
    }
}

impl TranslationSettings {
    /// What the user said about pages in `language` on the site of `url`.
    pub fn choice(&self, url: &str, language: &str) -> Option<SiteChoice> {
        self.sites
            .get(address::site_of(url))
            .and_then(|languages| languages.get(language))
            .copied()
    }

    /// Keeps what the user says about pages in `language` on the site of
    /// `url`, or forgets it with `None`.
    pub fn set_choice(&mut self, url: &str, language: &str, choice: Option<SiteChoice>) {
        let site = address::site_of(url).to_string();
        if site.is_empty() {
            return;
        }
        match choice {
            Some(choice) => {
                self.sites
                    .entry(site)
                    .or_default()
                    .insert(language.to_string(), choice);
            }
            None => {
                if let Some(languages) = self.sites.get_mut(&site) {
                    languages.remove(language);
                    if languages.is_empty() {
                        self.sites.remove(&site);
                    }
                }
            }
        }
    }

    /// Every choice kept: the site, the language and what was said, by site
    /// in the order of the alphabet.
    pub fn choices(&self) -> impl Iterator<Item = (&str, &str, SiteChoice)> {
        self.sites.iter().flat_map(|(site, languages)| {
            languages
                .iter()
                .map(move |(language, choice)| (site.as_str(), language.as_str(), *choice))
        })
    }

    /// Forgets what was said about `language` on `site`, as
    /// [`TranslationSettings::choices`] names them.
    pub fn forget(&mut self, site: &str, language: &str) {
        if let Some(languages) = self.sites.get_mut(site) {
            languages.remove(language);
            if languages.is_empty() {
                self.sites.remove(site);
            }
        }
    }
}

/// One way between two languages that the models go: from one to the
/// other directly.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pair {
    pub from: String,
    pub to: String,
}

impl Pair {
    pub fn new(from: &str, to: &str) -> Self {
        Self {
            from: from.to_string(),
            to: to.to_string(),
        }
    }

    /// How the pair is written in the names of folders: `fr-en`.
    pub fn key(&self) -> String {
        format!("{}-{}", self.from, self.to)
    }

    /// The pair a folder is named for, as [`Pair::key`] writes it. The
    /// codes of Chinese hold a dash themselves.
    pub fn of_key(key: &str) -> Option<Self> {
        LANGUAGES.iter().find_map(|(from, _)| {
            let to = key.strip_prefix(from)?.strip_prefix('-')?;
            name_of(to).map(|_| Pair::new(from, to))
        })
    }

    /// The pair in words: "French to English".
    pub fn named(&self) -> String {
        format!(
            "{} to {}",
            name_of(&self.from).unwrap_or(&self.from),
            name_of(&self.to).unwrap_or(&self.to)
        )
    }
}

/// The pairs of models that take a page from `from` to `to`: one when
/// either is English, two through English otherwise.
pub fn route(from: &str, to: &str) -> Vec<Pair> {
    if from == to {
        Vec::new()
    } else if from == PIVOT || to == PIVOT {
        vec![Pair::new(from, to)]
    } else {
        vec![Pair::new(from, PIVOT), Pair::new(PIVOT, to)]
    }
}

/// Whether to offer translating a page, and what to do with it as it loads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    /// Nothing to offer: the page is in a language the user reads, in one
    /// there are no models for, in one they never want translated on its
    /// site, or offering is off.
    Nothing,
    /// The address field offers translating the page from `from` to `to`.
    Offered {
        from: &'static str,
        to: &'static str,
    },
    /// The page is translated as it loads: the user always wants its
    /// language translated on its site.
    Automatic {
        from: &'static str,
        to: &'static str,
    },
}

/// What to offer for the page at `url`, in `language` as the models write
/// it, to a user who reads `readers` (the languages the settings tell sites,
/// the preferred first).
pub fn offer<Tag: AsRef<str>>(
    language: Option<&str>,
    readers: &[Tag],
    settings: &TranslationSettings,
    url: &str,
) -> Offer {
    let Some(from) = language.and_then(model_language) else {
        return Offer::Nothing;
    };
    let reads = readers
        .iter()
        .any(|tag| model_language(tag.as_ref()) == Some(from));
    if reads {
        return Offer::Nothing;
    }
    let to = target_language(readers);
    if from == to {
        return Offer::Nothing;
    }
    match settings.choice(url, from) {
        Some(SiteChoice::Never) => Offer::Nothing,
        Some(SiteChoice::Always) => Offer::Automatic { from, to },
        None if settings.offer => Offer::Offered { from, to },
        None => Offer::Nothing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_read_as_the_models_write_languages() {
        assert_eq!(model_language("fr-CA"), Some("fr"));
        assert_eq!(model_language("DE"), Some("de"));
        assert_eq!(model_language("pt_BR"), Some("pt"));
        assert_eq!(model_language("zh-TW"), Some("zh-Hant"));
        assert_eq!(model_language("zh-Hant-HK"), Some("zh-Hant"));
        assert_eq!(model_language("zh-CN"), Some("zh-Hans"));
        assert_eq!(model_language("zh"), Some("zh-Hans"));
        assert_eq!(model_language("no"), Some("nb"));
        assert_eq!(model_language("iw"), Some("he"));
        assert_eq!(model_language("x-klingon"), None);
        assert_eq!(model_language(""), None);
        assert_eq!(model_language("yi"), None);
    }

    #[test]
    fn pages_are_translated_into_the_first_language_the_user_reads() {
        assert_eq!(target_language(&["fr-FR", "fr", "en-US", "en"]), "fr");
        assert_eq!(target_language(&["en-GB", "en"]), "en");
        // One there are no models for is passed over.
        assert_eq!(target_language(&["yi", "de"]), "de");
        assert_eq!(target_language::<&str>(&[]), "en");
    }

    #[test]
    fn a_page_in_a_language_the_user_reads_offers_nothing() {
        let settings = TranslationSettings::default();
        let readers = ["fr-FR", "fr", "en-US", "en"];
        let url = "https://de.wikipedia.org/wiki/Berlin";
        assert_eq!(offer(Some("en"), &readers, &settings, url), Offer::Nothing);
        assert_eq!(
            offer(Some("fr-CA"), &readers, &settings, url),
            Offer::Nothing
        );
        assert_eq!(
            offer(Some("de"), &readers, &settings, url),
            Offer::Offered {
                from: "de",
                to: "fr"
            }
        );
        // No language, or one without models.
        assert_eq!(offer(None, &readers, &settings, url), Offer::Nothing);
        assert_eq!(offer(Some("yi"), &readers, &settings, url), Offer::Nothing);
    }

    #[test]
    fn what_the_user_said_about_a_site_holds_for_that_language_there() {
        let mut settings = TranslationSettings::default();
        let readers = ["en-US", "en"];
        let url = "https://www.lemonde.fr/article";
        settings.set_choice(url, "fr", Some(SiteChoice::Always));
        assert_eq!(
            offer(Some("fr"), &readers, &settings, "https://lemonde.fr/"),
            Offer::Automatic {
                from: "fr",
                to: "en"
            }
        );
        // Another language on the site, and the language on another site.
        assert_eq!(
            offer(Some("de"), &readers, &settings, url),
            Offer::Offered {
                from: "de",
                to: "en"
            }
        );
        assert_eq!(
            offer(Some("fr"), &readers, &settings, "https://fr.wikipedia.org/"),
            Offer::Offered {
                from: "fr",
                to: "en"
            }
        );
        settings.set_choice(url, "fr", Some(SiteChoice::Never));
        assert_eq!(offer(Some("fr"), &readers, &settings, url), Offer::Nothing);
        assert_eq!(
            settings.choices().collect::<Vec<_>>(),
            [("lemonde.fr", "fr", SiteChoice::Never)]
        );
        settings.set_choice(url, "fr", None);
        assert_eq!(settings.choices().count(), 0);
        settings.set_choice(url, "fr", Some(SiteChoice::Always));
        settings.forget("lemonde.fr", "fr");
        assert_eq!(settings, TranslationSettings::default());
    }

    #[test]
    fn with_offering_off_only_what_is_always_translated_is() {
        let mut settings = TranslationSettings {
            offer: false,
            ..TranslationSettings::default()
        };
        let url = "https://www.spiegel.de/";
        assert_eq!(offer(Some("de"), &["en"], &settings, url), Offer::Nothing);
        settings.set_choice(url, "de", Some(SiteChoice::Always));
        assert_eq!(
            offer(Some("de"), &["en"], &settings, url),
            Offer::Automatic {
                from: "de",
                to: "en"
            }
        );
    }

    #[test]
    fn languages_go_through_english_when_neither_is_english() {
        assert_eq!(route("fr", "en"), [Pair::new("fr", "en")]);
        assert_eq!(route("en", "de"), [Pair::new("en", "de")]);
        assert_eq!(
            route("fr", "de"),
            [Pair::new("fr", "en"), Pair::new("en", "de")]
        );
        assert!(route("fr", "fr").is_empty());
    }

    #[test]
    fn a_pair_is_named_and_read_back_from_its_folder() {
        let pair = Pair::new("zh-Hant", "en");
        assert_eq!(pair.key(), "zh-Hant-en");
        assert_eq!(Pair::of_key("zh-Hant-en"), Some(pair));
        assert_eq!(Pair::of_key("en-zh-Hans"), Some(Pair::new("en", "zh-Hans")));
        assert_eq!(Pair::of_key("fr-en"), Some(Pair::new("fr", "en")));
        assert_eq!(Pair::of_key("fr-xx"), None);
        assert_eq!(Pair::of_key("../x"), None);
        assert_eq!(Pair::new("fr", "en").named(), "French to English");
    }

    #[test]
    fn settings_without_translation_load_with_offering_on() {
        let settings: TranslationSettings = serde_json::from_str("{}").expect("loads");
        assert!(settings.offer);
        let mut settings = TranslationSettings::default();
        settings.set_choice("https://a.example/", "fr", Some(SiteChoice::Never));
        let written = serde_json::to_string(&settings).expect("writes");
        assert_eq!(
            written,
            r#"{"offer":true,"sites":{"a.example":{"fr":"never"}}}"#
        );
    }
}
