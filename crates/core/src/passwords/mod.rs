//! The passwords of the browser's user: kept on this device, in a sealed
//! file of the profile, or in their password manager, 1Password or
//! Bitwarden, reached through the tool each publishes for the command line
//! (`op`, `bw`). The browser lists what each has for a page, without
//! passwords, asks for the one the user chose as it fills it, and saves a
//! new login where the user says.
//!
//! [`manager`] is the seam: one [`manager::Manager`] interface for all
//! three, over a [`manager::Runner`] that runs the tools, which the
//! application gives and tests replace. [`local`] keeps the logins on this
//! device. [`sign_in`] signs in through a tool, which asks for codes on
//! the way. [`one_password`] and [`bitwarden`] are the two managers.
//!
//! Nothing here knows of pages or windows. Mods never reach any of it.

pub mod bitwarden;
pub mod change_password;
pub mod exchange;
pub mod generator;
pub mod health;
pub mod linked;
pub mod local;
pub mod manager;
pub mod one_password;
pub mod one_time;
pub mod origin;
pub mod password_rules;
pub mod sign_in;

pub use origin::LoginOrigin;
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::Zeroize as _;

/// A password, or any secret: wiped from memory when dropped, and never
/// written out by `Debug`.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// The secret itself, for what has to have it: the field it is filled
    /// in, the manager it is saved to.
    pub fn expose(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl From<&str> for Secret {
    fn from(secret: &str) -> Self {
        Self::new(secret)
    }
}

/// What the browser remembers of the logins it filled, to know them when
/// the user signs in with them and offer nothing: a hash of each password,
/// salted with what was drawn for this run, never the password.
pub struct Filled {
    salt: [u8; 32],
    /// The last ones filled, the latest last.
    filled: Vec<([u8; 32], manager::Entry)>,
}

impl Filled {
    /// How many are remembered.
    const KEPT: usize = 32;

    pub fn new() -> Self {
        let mut salt = [0u8; 32];
        if let Err(error) = getrandom::fill(&mut salt) {
            // Unsalted, a hash is still not the password.
            log::warn!("no randomness to salt what is remembered of a fill: {error}");
        }
        Self {
            salt,
            filled: Vec::new(),
        }
    }

    fn hash(&self, origin: &LoginOrigin, username: &str, password: &str) -> [u8; 32] {
        use sha2::Digest as _;
        let mut hash = sha2::Sha256::new();
        hash.update(self.salt);
        for part in [origin.as_str(), username, password] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        hash.finalize().into()
    }

    /// `entry` was filled on a page at `origin` with `username` and
    /// `password`.
    pub fn remember(
        &mut self,
        entry: &manager::Entry,
        origin: &LoginOrigin,
        username: &str,
        password: &Secret,
    ) {
        let hash = self.hash(origin, username, password.expose());
        self.filled.retain(|(kept, _)| *kept != hash);
        self.filled.push((hash, entry.clone()));
        if self.filled.len() > Self::KEPT {
            self.filled.remove(0);
        }
    }

    /// The login filled with just these, if one was.
    pub fn find(
        &self,
        origin: &LoginOrigin,
        username: &str,
        password: &str,
    ) -> Option<&manager::Entry> {
        let hash = self.hash(origin, username, password);
        self.filled
            .iter()
            .rev()
            .find(|(kept, _)| *kept == hash)
            .map(|(_, entry)| entry)
    }

    /// The login last filled on a page at `origin`: who signs in there with
    /// a password alone, or changes it, is most likely that one.
    pub fn last_on(&self, origin: &LoginOrigin) -> Option<&manager::Entry> {
        let mut filled = self.filled.iter().rev().map(|(_, entry)| entry);
        filled.find(|entry| entry.matching(origin) != origin::Match::None)
    }

    /// Forgets the logins of `manager`: it was turned off, or locked.
    pub fn forget(&mut self, manager: manager::ManagerId) {
        self.filled.retain(|(_, entry)| entry.manager != manager);
    }
}

impl Default for Filled {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_is_never_written_out_by_debug() {
        assert_eq!(format!("{:?}", Secret::new("hunter2")), "Secret(..)");
    }

    #[test]
    fn a_login_filled_is_known_by_its_name_and_password_on_its_origin() {
        let entry = manager::Entry {
            manager: manager::ManagerId::Bitwarden,
            id: "a".into(),
            vault: None,
            title: String::new(),
            username: "ada".into(),
            origins: Vec::new(),
        };
        let origin = LoginOrigin::of("https://example.com").expect("origin");
        let mut filled = Filled::new();
        filled.remember(&entry, &origin, "ada", &"pw".into());
        assert_eq!(
            filled
                .find(&origin, "ada", "pw")
                .map(|entry| entry.id.as_str()),
            Some("a")
        );
        assert!(filled.find(&origin, "ada", "other").is_none());
        assert!(filled.find(&origin, "adapw", "").is_none());
        let other = LoginOrigin::of("https://example.org").expect("origin");
        assert!(filled.find(&other, "ada", "pw").is_none());
        filled.forget(manager::ManagerId::Bitwarden);
        assert!(filled.find(&origin, "ada", "pw").is_none());
    }
}
