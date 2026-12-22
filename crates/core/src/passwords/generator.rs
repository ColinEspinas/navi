//! Makes strong passwords, in the form Safari gives them:
//! `xifbeg-4unrid-Kovwaq`.
//!
//! Three groups of six letters that can be said (consonant, vowel,
//! consonant, twice), one of them a capital, and a digit at the end of a
//! group: 20 characters, for 71 bits. Apple gives the same figures in its
//! platform security guide. It is chosen over Chrome's fifteen characters
//! at random because it is as strong as an account of the web needs, meets
//! what most sites ask (a capital, a digit, a sign), and can be read off one
//! screen and typed on another.
//!
//! A site that does not take that form is given what its rules allow: the
//! same without hyphens, and failing that characters at random, as many as
//! it takes up to twenty.

use super::{
    Secret,
    password_rules::{Characters, PasswordRules},
};

const VOWELS: &[u8] = b"aeiouy";
/// Without `l`, which reads as `1` and `I`.
const CONSONANTS: &[u8] = b"bcdfghjkmnpqrstvwxz";
const GROUPS: usize = 3;
const GROUP: usize = 6;
/// How long a password at random is, where the site takes as many.
const LENGTH: usize = 20;
/// The most a site can have asked for: one that says more is not heard.
const LONGEST: usize = 128;
/// How many are drawn before the rules are taken to be ones no password
/// meets.
const TRIES: usize = 200;
/// Read one for the other in many typefaces: left out where there is
/// enough without them.
const ALIKE: &str = "lI1O0o|";
/// The signs taken first where a site allows them: those sites seldom
/// refuse.
const USUAL_SIGNS: &str = "-!?@#$%&*+=_.";

/// A new password that `rules` take. Rules no password meets are left
/// aside. `None` when the system gives no randomness: nothing is made then,
/// rather than a password that could be guessed.
pub fn strong_password(rules: &PasswordRules) -> Option<Secret> {
    for shape in [Some("-"), Some(""), None] {
        for _ in 0..TRIES {
            let password = match shape {
                Some(between) => sayable(between)?,
                None => at_random(rules)?,
            };
            if rules.accept(&password) {
                return Some(Secret::new(password));
            }
            // The first form always has the same characters and length: what
            // refuses it once refuses it again, but for a run of letters.
            if shape.is_some() && rules.max_consecutive.is_none() {
                break;
            }
        }
    }
    sayable("-").map(Secret::new)
}

fn sayable(between: &str) -> Option<String> {
    let mut letters = Vec::with_capacity(GROUPS * GROUP);
    for _ in 0..GROUPS * 2 {
        for from in [CONSONANTS, VOWELS, CONSONANTS] {
            letters.push(*one_of(from)?);
        }
    }
    // The digit takes an end of a group, where the groups can still be
    // said, but never the first place: some sites refuse a password that
    // starts with one.
    let ends: Vec<usize> = (0..GROUPS)
        .flat_map(|group| [group * GROUP, group * GROUP + GROUP - 1])
        .filter(|at| *at > 0)
        .collect();
    let digit_at = *one_of(&ends)?;
    letters[digit_at] = *one_of(b"0123456789")?;
    // A capital O would read as a zero.
    let capitals: Vec<usize> = (0..letters.len())
        .filter(|at| *at != digit_at && letters[*at] != b'o')
        .collect();
    let capital_at = *one_of(&capitals)?;
    letters[capital_at].make_ascii_uppercase();
    let groups: Vec<String> = letters
        .chunks(GROUP)
        .map(|group| group.iter().copied().map(char::from).collect())
        .collect();
    Some(groups.join(between))
}

fn at_random(rules: &PasswordRules) -> Option<String> {
    let max = rules.max_length.unwrap_or(LONGEST).min(LONGEST);
    let length = LENGTH.max(rules.min_length.unwrap_or(0)).min(max);
    // One of each kind asked for, then any, then all of it in any order.
    let any = readable(rules.allowed());
    let mut password = Vec::with_capacity(length);
    for set in rules.required.iter().take(length) {
        password.push(*one_of(&readable(*set).list())?);
    }
    let any = any.list();
    while password.len() < length {
        password.push(*one_of(&any)?);
    }
    for at in (1..password.len()).rev() {
        password.swap(at, below(at + 1)?);
    }
    Some(password.into_iter().collect())
}

/// `set` without the characters read for one another, and with the usual
/// signs alone, of each kind that still has some then. A space is never
/// taken by itself: sites cut it off the ends.
fn readable(set: Characters) -> Characters {
    let alike = Characters::of(ALIKE);
    let signs = set.and(Characters::SPECIAL);
    let usual = signs.and(Characters::of(USUAL_SIGNS));
    let signs = if usual.is_empty() { signs } else { usual };
    let mut readable = signs;
    for kind in [Characters::LOWER, Characters::UPPER, Characters::DIGIT] {
        let of_kind = set.and(kind);
        let clear = of_kind.without(alike);
        readable = readable.or(if clear.is_empty() { of_kind } else { clear });
    }
    readable
}

fn one_of<T>(from: &[T]) -> Option<&T> {
    from.get(below(from.len())?)
}

/// A number below `end`, each as likely as the others: a draw past the last
/// whole multiple of `end` is drawn again.
fn below(end: usize) -> Option<usize> {
    let end = u32::try_from(end).ok().filter(|end| *end > 0)?;
    let whole = u32::MAX - u32::MAX % end;
    loop {
        let drawn = getrandom::u32()
            .inspect_err(|error| log::error!("no randomness for a password: {error}"))
            .ok()?;
        if drawn < whole {
            return Some((drawn % end) as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn made(rules: &str) -> String {
        let rules = PasswordRules::parse(rules);
        let password = strong_password(&rules).expect("randomness");
        assert!(rules.accept(password.expose()), "{rules:?}");
        password.expose().to_string()
    }

    #[test]
    fn a_password_has_the_form_and_the_figures_apple_gives() {
        for _ in 0..500 {
            let password = made("");
            assert_eq!(password.len(), 20);
            let groups: Vec<&str> = password.split('-').collect();
            assert_eq!(
                groups.iter().map(|g| g.len()).collect::<Vec<_>>(),
                [6, 6, 6]
            );
            let count = |kind: fn(&char) -> bool| password.chars().filter(kind).count();
            assert_eq!(count(char::is_ascii_uppercase), 1);
            assert_eq!(count(char::is_ascii_digit), 1);
            assert_eq!(count(char::is_ascii_lowercase), 16);
            assert!(!password.starts_with(|c: char| c.is_ascii_digit()));
            assert!(!password.contains(['l', 'O']));
        }
    }

    #[test]
    fn it_is_worth_71_bits() {
        // Eleven consonants and six vowels, a digit in one of five places,
        // a capital in about sixteen.
        let bits = 11. * (CONSONANTS.len() as f64).log2()
            + 6. * (VOWELS.len() as f64).log2()
            + (5f64 * 10.).log2()
            + 16f64.log2();
        assert!((71. ..73.).contains(&bits), "{bits}");
    }

    #[test]
    fn no_two_are_the_same() {
        let made: HashSet<String> = (0..500).map(|_| made("")).collect();
        assert_eq!(made.len(), 500);
    }

    #[test]
    fn a_site_that_takes_no_hyphen_gets_the_letters_alone() {
        let password = made("required: lower; required: upper; required: digit");
        assert_eq!(password.len(), 18);
        assert!(password.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn a_short_field_gets_as_many_characters_as_it_takes() {
        for _ in 0..100 {
            assert_eq!(made("maxlength: 12").len(), 12);
            assert_eq!(
                made("minlength: 8; maxlength: 8; required: [@#]; required: digit").len(),
                8
            );
        }
        assert_eq!(made("minlength: 32").len(), 32);
        assert!(
            made("maxlength: 6; allowed: digit")
                .chars()
                .all(|c| c.is_ascii_digit())
        );
    }

    #[test]
    fn rules_no_password_meets_are_left_aside() {
        let rules = PasswordRules::parse("minlength: 12; maxlength: 4");
        let password = strong_password(&rules).expect("randomness");
        assert_eq!(password.expose().len(), 20);
    }

    #[test]
    fn a_draw_stays_in_its_bounds() {
        assert_eq!(below(0), None);
        assert_eq!(below(1), Some(0));
        let drawn: HashSet<usize> = (0..400).filter_map(|_| below(5)).collect();
        assert_eq!(drawn, (0..5).collect());
    }

    /// Every site Apple lists gets a password its rules take.
    #[test]
    fn every_listed_site_gets_a_password_it_takes() {
        let list =
            include_str!("../../../../vendor/password-manager-resources/password-rules.json");
        let sites: std::collections::HashMap<String, serde_json::Value> =
            serde_json::from_str(list).expect("the list");
        for (host, site) in sites {
            let rules = PasswordRules::listed_for(&host).expect("listed");
            for _ in 0..10 {
                let password = strong_password(&rules).expect("randomness");
                assert!(rules.accept(password.expose()), "{host}: {site}");
            }
        }
    }
}
