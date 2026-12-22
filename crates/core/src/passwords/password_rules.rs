//! What a site asks of a password: the rules a field gives in its
//! `passwordrules` attribute, in the format Apple made for it
//! (<https://developer.apple.com/password-rules/>), or those Apple lists for
//! the sites that do not say it in their pages.
//!
//! The rules are read as Apple's own parser reads them
//! (`tools/PasswordRulesParser` of its password-manager-resources): of a
//! length said twice the narrowest holds; what is required is allowed too;
//! and with nothing said of what is allowed, everything printable is. One
//! difference: rules that cannot be read to their end keep what was read
//! before, where Apple's parser drops them all. What was read is still what
//! the site asks.

use std::{collections::HashMap, sync::LazyLock};

/// The list Apple keeps, as it is: see its `README.md`.
const LISTED: &str =
    include_str!("../../../../vendor/password-manager-resources/password-rules.json");

/// A set of the characters of ASCII that can be typed, space included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Characters(u128);

impl Characters {
    pub const LOWER: Self = Self::between(b'a', b'z');
    pub const UPPER: Self = Self::between(b'A', b'Z');
    pub const DIGIT: Self = Self::between(b'0', b'9');
    pub const PRINTABLE: Self = Self::between(b' ', b'~');
    pub const SPECIAL: Self =
        Self(Self::PRINTABLE.0 & !(Self::LOWER.0 | Self::UPPER.0 | Self::DIGIT.0));

    const fn between(first: u8, last: u8) -> Self {
        let mut set = 0u128;
        let mut at = first;
        while at <= last {
            set |= 1 << at;
            at += 1;
        }
        Self(set)
    }

    pub fn of(characters: &str) -> Self {
        characters
            .bytes()
            .filter(|byte| (b' '..=b'~').contains(byte))
            .fold(Self::default(), |set, byte| Self(set.0 | 1 << byte))
    }

    pub fn contains(self, character: char) -> bool {
        character.is_ascii() && self.0 & (1 << (character as u32)) != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn and(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    pub fn or(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    pub fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn list(self) -> Vec<char> {
        (b' '..=b'~')
            .map(char::from)
            .filter(|character| self.contains(*character))
            .collect()
    }
}

/// What a site asks of a password.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PasswordRules {
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    /// How many times in a row a character may stand.
    pub max_consecutive: Option<usize>,
    /// One character at least of each of these.
    pub required: Vec<Characters>,
    /// What else may be in it, as the site said: `None` when it did not.
    allowed: Option<Characters>,
}

impl PasswordRules {
    /// Reads rules in Apple's format. What is not known of it is passed
    /// over.
    pub fn parse(rules: &str) -> Self {
        let mut read = Self::default();
        let mut rest = rules.trim_start();
        while let Some((name, after)) = rest.split_once(':') {
            let (value, next) = until_semicolon(after);
            read.take(name.trim(), value);
            rest = next.trim_start();
        }
        read
    }

    fn take(&mut self, name: &str, value: &str) {
        let number = value.trim().parse::<usize>().ok().filter(|n| *n > 0);
        let narrowest = |had: Option<usize>| match (had, number) {
            (Some(had), Some(new)) => Some(had.min(new)),
            (had, new) => had.or(new),
        };
        match name.to_ascii_lowercase().as_str() {
            "minlength" => self.min_length = self.min_length.max(number),
            "maxlength" => self.max_length = narrowest(self.max_length),
            "max-consecutive" | "max-repeating" => {
                self.max_consecutive = narrowest(self.max_consecutive);
            }
            "required" => {
                let set = characters(value);
                if !set.is_empty() {
                    self.required.push(set);
                }
            }
            "allowed" => {
                let set = characters(value);
                if !set.is_empty() {
                    self.allowed = Some(self.allowed.unwrap_or_default().or(set));
                }
            }
            _ => {}
        }
    }

    /// Every character a password may have.
    pub fn allowed(&self) -> Characters {
        let required = self
            .required
            .iter()
            .fold(Characters::default(), |all, set| all.or(*set));
        match self.allowed {
            Some(allowed) => allowed.or(required),
            None if required.is_empty() => Characters::PRINTABLE,
            None => required,
        }
    }

    /// Narrows the lengths to those the field itself takes (`minlength`,
    /// `maxlength`): a longer password would be cut as it is written.
    pub fn within(mut self, min: Option<usize>, max: Option<usize>) -> Self {
        self.min_length = self.min_length.max(min.filter(|min| *min > 0));
        if let Some(max) = max.filter(|max| *max > 0) {
            self.max_length = Some(self.max_length.map_or(max, |had| had.min(max)));
        }
        self
    }

    /// Whether `password` is one the rules take.
    pub fn accept(&self, password: &str) -> bool {
        let length = password.chars().count();
        let allowed = self.allowed();
        self.min_length.is_none_or(|min| length >= min)
            && self.max_length.is_none_or(|max| length <= max)
            && password
                .chars()
                .all(|character| allowed.contains(character))
            && self
                .required
                .iter()
                .all(|set| password.chars().any(|character| set.contains(character)))
            && self
                .max_consecutive
                .is_none_or(|most| longest_run(password) <= most)
    }

    /// The rules Apple lists for the site at `host`: its own, or those of
    /// the nearest domain it is part of.
    pub fn listed_for(host: &str) -> Option<Self> {
        static LIST: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
            #[derive(serde::Deserialize)]
            struct Site {
                #[serde(rename = "password-rules")]
                rules: String,
            }
            let sites: HashMap<String, Site> = serde_json::from_str(LISTED).unwrap_or_else(|why| {
                log::error!("the list of what sites ask of a password is not read: {why}");
                HashMap::new()
            });
            sites
                .into_iter()
                .map(|(host, site)| (host, site.rules))
                .collect()
        });
        let host = host.to_ascii_lowercase();
        let mut domain = host.as_str();
        loop {
            if let Some(rules) = LIST.get(domain) {
                return Some(Self::parse(rules));
            }
            domain = domain.split_once('.')?.1;
        }
    }

    /// What the site at `host` asks of the password of a field that gives
    /// `attribute` as its rules, `pattern` as those its pattern comes to,
    /// and takes from `min` to `max` characters. What the site says itself
    /// comes first, then what Apple lists for it, and the pattern last: it
    /// was only tried, and not read.
    pub fn of_field(
        host: &str,
        attribute: &str,
        pattern: &str,
        min: Option<usize>,
        max: Option<usize>,
    ) -> Self {
        let said = Self::parse(attribute);
        let rules = if said != Self::default() {
            said
        } else {
            Self::listed_for(host).unwrap_or_else(|| Self::parse(pattern))
        };
        rules.within(min, max)
    }
}

/// Splits `text` at the first `;` that is not in a class (`[…]`), where it
/// is a character as another.
fn until_semicolon(text: &str) -> (&str, &str) {
    let mut at = 0;
    while at < text.len() {
        match text.as_bytes()[at] {
            b';' => return (&text[..at], &text[at + 1..]),
            b'[' => at += class_length(&text[at..]),
            _ => at += 1,
        }
    }
    (text, "")
}

/// How long the class `text` starts with is, its brackets included. A `]`
/// is one of its characters when another follows it at once.
fn class_length(text: &str) -> usize {
    match text[1..].find(']') {
        Some(end) if text[1 + end + 1..].starts_with(']') => end + 3,
        Some(end) => end + 2,
        None => text.len(),
    }
}

/// The characters a value names: classes by their names (`lower`, `digit`)
/// and characters in brackets, with commas between.
fn characters(value: &str) -> Characters {
    let mut set = Characters::default();
    let mut rest = value.trim_start();
    while !rest.is_empty() {
        if rest.starts_with('[') {
            let (class, after) = rest.split_at(class_length(rest));
            let inner = class.strip_prefix('[').unwrap_or(class);
            set = set.or(Characters::of(inner.strip_suffix(']').unwrap_or(inner)));
            rest = after;
        } else {
            let end = rest.find([',', '[']).unwrap_or(rest.len());
            let (name, after) = rest.split_at(end);
            set = set.or(match name.trim().to_ascii_lowercase().as_str() {
                "lower" => Characters::LOWER,
                "upper" => Characters::UPPER,
                "digit" => Characters::DIGIT,
                "special" => Characters::SPECIAL,
                "ascii-printable" | "unicode" => Characters::PRINTABLE,
                _ => Characters::default(),
            });
            rest = after;
        }
        rest = rest.trim_start_matches([',', ' ', '\t', '\n', '\r']);
    }
    set
}

fn longest_run(text: &str) -> usize {
    let (mut longest, mut run, mut last) = (0, 0, None);
    for character in text.chars() {
        run = if last == Some(character) { run + 1 } else { 1 };
        last = Some(character);
        longest = longest.max(run);
    }
    longest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_read_as_apple_writes_them() {
        let rules = PasswordRules::parse(
            "minlength: 8; maxlength: 16; max-consecutive: 2; required: lower, upper; \
             required: digit; allowed: [-!;];",
        );
        assert_eq!(rules.min_length, Some(8));
        assert_eq!(rules.max_length, Some(16));
        assert_eq!(rules.max_consecutive, Some(2));
        assert_eq!(rules.required.len(), 2);
        assert!(rules.accept("abcdef1-;"));
        assert!(!rules.accept("abcdefg-"), "no digit");
        assert!(!rules.accept("abcdeee1"), "three in a row");
        assert!(!rules.accept("abcdef1?"), "not allowed");
        assert!(!rules.accept("abcde1"), "too short");
    }

    #[test]
    fn a_class_may_hold_brackets_and_what_ends_a_rule() {
        let rules = PasswordRules::parse("allowed: [ab;,]]; required: digit");
        for held in ['a', 'b', ';', ',', ']', '7'] {
            assert!(rules.allowed().contains(held), "{held}");
        }
        assert!(!rules.allowed().contains('c'));
    }

    #[test]
    fn what_is_required_alone_is_all_that_is_allowed() {
        let rules = PasswordRules::parse("required: lower; required: digit");
        assert!(!rules.allowed().contains('-'));
        assert_eq!(
            PasswordRules::parse("minlength: 8").allowed(),
            Characters::PRINTABLE
        );
        assert_eq!(PasswordRules::parse("").allowed(), Characters::PRINTABLE);
    }

    #[test]
    fn of_a_length_said_twice_the_narrowest_holds() {
        let rules =
            PasswordRules::parse("minlength: 6; minlength: 9; maxlength: 30; maxlength: 20");
        assert_eq!((rules.min_length, rules.max_length), (Some(9), Some(20)));
        let rules = rules.within(Some(4), Some(12));
        assert_eq!((rules.min_length, rules.max_length), (Some(9), Some(12)));
    }

    #[test]
    fn nonsense_asks_for_nothing() {
        for nonsense in [
            "",
            ";;;",
            "hello",
            "required: ;",
            "minlength: many",
            "[",
            "allowed: [",
        ] {
            assert_eq!(
                PasswordRules::parse(nonsense),
                PasswordRules::default(),
                "{nonsense}"
            );
        }
    }

    #[test]
    fn a_site_is_found_by_the_nearest_domain_listed() {
        let listed = PasswordRules::listed_for("163.com").expect("listed");
        assert_eq!((listed.min_length, listed.max_length), (Some(6), Some(16)));
        assert_eq!(PasswordRules::listed_for("mail.163.com"), Some(listed));
        assert_eq!(PasswordRules::listed_for("not163.com"), None);
        assert_eq!(PasswordRules::listed_for("localhost"), None);
    }

    #[test]
    fn what_the_page_says_comes_before_the_list_and_the_pattern_last() {
        let of = |host, attribute, pattern| {
            PasswordRules::of_field(host, attribute, pattern, None, None).max_length
        };
        assert_eq!(of("163.com", "maxlength: 30", "maxlength: 9"), Some(30));
        assert_eq!(of("163.com", "", "maxlength: 9"), Some(16));
        assert_eq!(of("example.com", "", "maxlength: 9"), Some(9));
    }

    /// Every rule Apple lists is read whole.
    #[test]
    fn every_listed_rule_says_something() {
        let sites: HashMap<String, serde_json::Value> =
            serde_json::from_str(LISTED).expect("the list");
        assert!(sites.len() > 400);
        for (host, site) in sites {
            let written = site["password-rules"].as_str().expect("rules");
            let rules = PasswordRules::parse(written);
            assert_ne!(rules, PasswordRules::default(), "{host}: {written}");
            let count = |name: &str| written.matches(name).count();
            assert_eq!(
                rules.required.len(),
                count("required:"),
                "{host}: {written}"
            );
            assert_eq!(
                rules.min_length.is_some(),
                count("minlength:") > 0,
                "{host}"
            );
            assert_eq!(
                rules.max_length.is_some(),
                count("maxlength:") > 0,
                "{host}"
            );
        }
    }
}
