//! The languages the user reads and writes: what sites are told of them, and
//! what spelling is checked in.
//!
//! The system knows them, as the user listed them there. A site told them
//! answers in the user's language where it has it, and a word is checked
//! against the languages they write in. They are also one more thing a site
//! knows about its visitor, so the user may have every site told English
//! instead: see [`crate::settings::Languages`].

/// What sites are told the user reads, and what spelling is checked in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Languages {
    /// The languages sites are told, the preferred first, as HTTP writes
    /// them: a regional form (`fr-FR`), then the language alone (`fr`).
    pub told: Vec<String>,
    /// The languages spelling is checked in, written the same way: one form
    /// for each language.
    pub spelled: Vec<String>,
}

/// The language told last when no English is among the user's: it is what
/// most sites have when they have none of the others.
const FALLBACK: [&str; 2] = ["en-US", "en"];

impl Languages {
    /// English and nothing else: what a browser tells that knows nothing of
    /// its user.
    pub fn english() -> Self {
        Self {
            told: FALLBACK.map(String::from).to_vec(),
            spelled: vec![FALLBACK[0].to_string()],
        }
    }

    /// The languages of a user whose system lists `tags`, the preferred
    /// first. A tag is read as systems write them (`fr-FR`, `fr_FR.UTF-8`,
    /// `zh-Hans-CN`); one that names no language is left out. With none
    /// left, English.
    ///
    /// Sites are told each regional form and, after the last form of its
    /// language, the language alone, which is what a site with one version
    /// per language looks for. English comes last when it is not there
    /// already. Spelling is checked in the first form of each language.
    pub fn of_system<Tag: AsRef<str>>(tags: &[Tag]) -> Self {
        let mut read: Vec<Read> = Vec::new();
        for tag in tags {
            if let Some(tag) = Read::of(tag.as_ref())
                && !read.contains(&tag)
            {
                read.push(tag);
            }
        }
        if read.is_empty() {
            return Self::english();
        }

        let mut told = Vec::new();
        for (place, tag) in read.iter().enumerate() {
            if tag.region.is_some() {
                told.push(tag.written());
            }
            // The language alone, once its last form is told. A tag without
            // a region is that already.
            let last_of_its_language = read[place + 1..]
                .iter()
                .all(|later| later.language != tag.language);
            if last_of_its_language {
                told.push(tag.language.clone());
            }
        }
        if read.iter().all(|tag| tag.language != "en") {
            told.extend(FALLBACK.map(String::from));
        }

        let mut spelled: Vec<&Read> = Vec::new();
        for tag in &read {
            if spelled.iter().all(|kept| kept.language != tag.language) {
                spelled.push(tag);
            }
        }
        Self {
            told,
            spelled: spelled.into_iter().map(Read::written).collect(),
        }
    }
}

/// A language tag, read: the language, and the region when one is named.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Read {
    /// Two or three small letters.
    language: String,
    /// Two capital letters, or three digits.
    region: Option<String>,
}

impl Read {
    /// Reads a tag. `None` for one that names no language: `C`, `POSIX`,
    /// nothing.
    fn of(tag: &str) -> Option<Self> {
        // What follows a point or an at sign says how text is encoded, or
        // names a variant: `fr_FR.UTF-8`, `ca_ES@valencia`.
        let tag = tag.split(['.', '@']).next()?.trim();
        let mut parts = tag.split(['-', '_']);
        let language = parts.next()?;
        let letters = language.chars().all(|letter| letter.is_ascii_alphabetic());
        if !letters || !(2..=3).contains(&language.len()) {
            return None;
        }
        // A script (`Hans`) or a variant may stand before or after the
        // region: the region is told by its length.
        let region = parts.find_map(|part| {
            let letters =
                part.len() == 2 && part.chars().all(|letter| letter.is_ascii_alphabetic());
            let digits = part.len() == 3 && part.chars().all(|digit| digit.is_ascii_digit());
            (letters || digits).then(|| part.to_ascii_uppercase())
        });
        Some(Self {
            language: language.to_ascii_lowercase(),
            region,
        })
    }

    fn written(&self) -> String {
        match &self.region {
            Some(region) => format!("{}-{region}", self.language),
            None => self.language.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(tags: &[&str]) -> Languages {
        Languages::of_system(tags)
    }

    #[test]
    fn sites_are_told_each_form_then_the_language_alone_and_english_last() {
        let languages = of(&["fr-FR"]);
        assert_eq!(languages.told, ["fr-FR", "fr", "en-US", "en"]);
        assert_eq!(languages.spelled, ["fr-FR"]);
    }

    #[test]
    fn the_order_of_the_system_is_kept() {
        let languages = of(&["fr-FR", "en-GB", "de-DE"]);
        assert_eq!(
            languages.told,
            ["fr-FR", "fr", "en-GB", "en", "de-DE", "de"]
        );
        assert_eq!(languages.spelled, ["fr-FR", "en-GB", "de-DE"]);
    }

    #[test]
    fn a_language_alone_comes_after_the_last_of_its_forms() {
        let languages = of(&["fr-CA", "en-US", "fr-FR"]);
        assert_eq!(languages.told, ["fr-CA", "en-US", "en", "fr-FR", "fr"]);
        // Spelling is checked in one form of a language: the preferred one.
        assert_eq!(languages.spelled, ["fr-CA", "en-US"]);
    }

    #[test]
    fn tags_are_read_as_systems_write_them() {
        let languages = of(&[
            "fr_FR.UTF-8",
            "zh-Hans-CN",
            "es-419",
            "ca_ES@valencia",
            "PT-br",
        ]);
        assert_eq!(
            languages.told,
            [
                "fr-FR", "fr", "zh-CN", "zh", "es-419", "es", "ca-ES", "ca", "pt-BR", "pt",
                "en-US", "en"
            ]
        );
    }

    #[test]
    fn a_language_without_a_region_is_told_once() {
        let languages = of(&["fr", "fr-FR", "fr"]);
        assert_eq!(languages.told, ["fr-FR", "fr", "en-US", "en"]);
        assert_eq!(languages.spelled, ["fr"]);
    }

    #[test]
    fn a_system_that_names_no_language_is_taken_as_english() {
        for tags in [&[][..], &["C"], &["POSIX", ""], &["x", "12", "français"]] {
            assert_eq!(of(tags), Languages::english(), "{tags:?}");
        }
        assert_eq!(Languages::english().told, ["en-US", "en"]);
        assert_eq!(Languages::english().spelled, ["en-US"]);
    }

    #[test]
    fn english_is_not_added_to_a_user_who_has_it() {
        assert_eq!(of(&["en-GB"]).told, ["en-GB", "en"]);
        assert_eq!(of(&["de-DE", "en"]).told, ["de-DE", "de", "en"]);
    }
}
