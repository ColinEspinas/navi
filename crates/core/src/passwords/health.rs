//! What is wrong with the passwords kept on this device: found in a
//! breach, reused on several sites, easy to guess.
//!
//! Breaches are asked of Have I Been Pwned
//! (<https://haveibeenpwned.com/API/v3#PwnedPasswords>) without saying which
//! password is asked about: only the first five characters of its SHA-1 go
//! to the service, which answers with the rest of each it knows that starts
//! so, hundreds of them, and this computer looks for its own among them. The
//! answer is padded to hide its size too: its lines of padding count zero.
//! Nothing here asks: the application does, and gives the answer back.
//!
//! How easy a password is to guess is an estimate of the guesses it would
//! take (zxcvbn), not rules on its characters: two or less on its scale of
//! four is weak, as in Chrome and Bitwarden.

use super::{LoginOrigin, Secret, linked, manager::Entry};
use serde::{Deserialize, Serialize};
use sha1::{Digest as _, Sha1};

/// Asks for the end of every breached password whose SHA-1 starts with what
/// follows it.
pub const RANGE: &str = "https://api.pwnedpasswords.com/range/";
/// How long the answer about a password holds: it is asked again after.
pub const ASKED_EVERY: u64 = 7 * 24 * 60 * 60;
/// How much of a password is estimated: a longer one is strong by then, and
/// the estimate slows with its length.
const ESTIMATED: usize = 40;

/// What can be wrong with a password, the most pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Flaw {
    Breached,
    Reused,
    Weak,
}

impl Flaw {
    pub const ALL: [Flaw; 3] = [Flaw::Breached, Flaw::Reused, Flaw::Weak];
}

/// A login with a password to change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub entry: Entry,
    pub flaw: Flaw,
    /// How many other logins have the same password, for one reused.
    pub others: usize,
    /// The user said to leave it: listed apart.
    pub dismissed: bool,
}

/// What is asked about one password: see the module.
#[derive(Clone, Debug)]
pub struct Question {
    /// The login it is of.
    pub id: String,
    /// The first five characters of its SHA-1: all that leaves the
    /// computer.
    pub prefix: String,
    /// The rest, to look for in the answer.
    rest: Secret,
}

impl Question {
    pub fn of(id: &str, password: &Secret) -> Self {
        let hash: [u8; 20] = Sha1::digest(password.expose().as_bytes()).into();
        let hash: String = hash.iter().map(|byte| format!("{byte:02X}")).collect();
        let (prefix, rest) = hash.split_at(5);
        Self {
            id: id.into(),
            prefix: prefix.into(),
            rest: Secret::new(rest),
        }
    }

    /// Whether the password is among those `answer` lists.
    pub fn is_in(&self, answer: &str) -> bool {
        answer.lines().any(|line| {
            line.trim().split_once(':').is_some_and(|(rest, count)| {
                rest.eq_ignore_ascii_case(self.rest.expose())
                    && count.trim().parse::<u64>().is_ok_and(|count| count > 0)
            })
        })
    }

    /// Whether it is about `password`: it may have changed since.
    pub fn is_about(&self, password: &Secret) -> bool {
        let now = Self::of(&self.id, password);
        now.prefix == self.prefix && now.rest == self.rest
    }
}

/// Whether `password` is easy to guess, more so for one made from the
/// login's own `username` or its site.
pub fn is_weak(password: &Secret, username: &str, origin: &LoginOrigin) -> bool {
    let start: zeroize::Zeroizing<String> =
        zeroize::Zeroizing::new(password.expose().chars().take(ESTIMATED).collect());
    let known: Vec<&str> = [username, origin.host()]
        .into_iter()
        .chain(username.split('@'))
        .chain(origin.host().split('.'))
        .filter(|word| !word.is_empty())
        .collect();
    zxcvbn::zxcvbn(&start, &known).score() <= zxcvbn::Score::Two
}

/// Whether the logins kept for `ones` and for `others` are of one account,
/// whose password is not reused by being kept twice.
pub fn one_account(ones: &[LoginOrigin], others: &[LoginOrigin]) -> bool {
    let site = |origin: &LoginOrigin| {
        origin
            .registrable_domain()
            .unwrap_or(origin.host())
            .to_string()
    };
    ones.iter().any(|one| {
        others
            .iter()
            .any(|other| site(one) == site(other) || linked::one_account(one.host(), other.host()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn origin(address: &str) -> LoginOrigin {
        LoginOrigin::of(address).expect("an origin")
    }

    #[test]
    fn five_characters_of_the_hash_are_asked_about() {
        // The SHA-1 of "password" is 5BAA61E4C9B93F3F0682250B6CF8331B7EE68FD8.
        let asked = Question::of("a", &Secret::new("password"));
        assert_eq!(asked.prefix, "5BAA6");
        assert!(asked.is_in(
            "003D68EB55068C33ACE09247EE4C639306B:3\r\n\
             1E4C9B93F3F0682250B6CF8331B7EE68FD8:9659365\r\n"
        ));
        // A line of padding counts zero.
        assert!(!asked.is_in("1E4C9B93F3F0682250B6CF8331B7EE68FD8:0\r\n"));
        assert!(!asked.is_in(""));
        assert!(asked.is_about(&Secret::new("password")));
        assert!(!asked.is_about(&Secret::new("another")));
        assert!(!format!("{asked:?}").contains("1E4C9"));
    }

    #[test]
    fn a_password_easy_to_guess_is_weak() {
        let site = origin("https://harbourbikes.com");
        for weak in ["password", "azerty123", "harbourbikes1", "ada.lovelace2"] {
            assert!(
                is_weak(&Secret::new(weak), "ada.lovelace@example.com", &site),
                "{weak}"
            );
        }
        for strong in ["xifbeg-4unrid-Kovwaq", "correct horse battery staple"] {
            assert!(!is_weak(&Secret::new(strong), "ada", &site), "{strong}");
        }
        assert!(!is_weak(
            &Secret::new("xifbeg-4unrid-Kovwaq".repeat(200)),
            "ada",
            &site
        ));
    }

    #[test]
    fn one_account_is_a_site_or_sites_linked() {
        let one = [origin("https://accounts.example.com")];
        assert!(one_account(&one, &[origin("https://www.example.com")]));
        assert!(!one_account(&one, &[origin("https://example.org")]));
        assert!(one_account(
            &[origin("https://envato.com")],
            &[origin("https://codecanyon.net")]
        ));
    }
}
