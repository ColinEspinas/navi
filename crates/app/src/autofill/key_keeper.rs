//! The system keeps the keys of the sealed files of a profile, the addresses
//! and cards and the logins on this device: the Credential Manager of the
//! user's account on Windows, their keychain on macOS. A key is never
//! written in the profile, so a copy of the profile alone does not open
//! them. Each file has a key of its own.
//!
//! A profile for trying keeps them in its own folder instead, and never
//! asks the system: see [`crate::kept_for_trying`].

use crate::kept_for_trying;
use anyhow::{Context as _, Result};
use browser_core::sealed::{Key, KeyKeeper};
use std::path::{Path, PathBuf};

/// The name the key is kept under.
const SERVICE: &str = "Navi addresses and cards";
/// The file a profile for trying keeps the key in.
const FILE_FOR_TRYING: &str = "addresses and cards";

/// The key of one sealed file of one profile, kept by the system.
pub struct SystemKeeper {
    service: &'static str,
    /// The profile, by its folder: each profile has a key of its own.
    account: String,
    /// The file it is kept in instead, for a profile for trying.
    file_for_trying: Option<PathBuf>,
}

impl SystemKeeper {
    /// The key of the addresses and cards.
    pub fn new(profile: &Path, for_trying: bool) -> Self {
        Self::of(SERVICE, FILE_FOR_TRYING, profile, for_trying)
    }

    /// The key kept under `service` for `profile`, or for a profile for
    /// trying in its file called `file_for_trying`.
    pub fn of(
        service: &'static str,
        file_for_trying: &str,
        profile: &Path,
        for_trying: bool,
    ) -> Self {
        Self {
            service,
            account: profile.display().to_string(),
            file_for_trying: for_trying.then(|| kept_for_trying::file(profile, file_for_trying)),
        }
    }

    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new(self.service, &self.account)
            .context("the system's keeper of secrets cannot be reached")
    }
}

impl KeyKeeper for SystemKeeper {
    fn key(&self) -> Result<Option<Key>> {
        if let Some(file) = &self.file_for_trying {
            let Some(text) = kept_for_trying::read(file).context("the key could not be read")?
            else {
                return Ok(None);
            };
            return Key::from_text(&text)
                .map(Some)
                .context("what the profile keeps is not a key");
        }
        match self.entry()?.get_password() {
            Ok(text) => {
                let text = zeroize::Zeroizing::new(text);
                Key::from_text(&text)
                    .map(Some)
                    .context("what the system keeps is not a key")
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error).context("the system did not give the key"),
        }
    }

    fn keep(&self, key: &Key) -> Result<()> {
        if let Some(file) = &self.file_for_trying {
            return kept_for_trying::write(file, &key.to_text())
                .context("the profile did not keep the key");
        }
        self.entry()?
            .set_password(&key.to_text())
            .context("the system did not keep the key")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_for_trying_keeps_its_key_in_its_folder() {
        let profile = tempfile::tempdir().expect("a folder");
        let keeper = SystemKeeper::new(profile.path(), true);
        assert!(keeper.key().expect("nothing kept yet").is_none());
        let key = Key::random().expect("a key");
        keeper.keep(&key).expect("kept");
        let read = keeper.key().expect("read").expect("a key");
        assert_eq!(read.to_text().as_str(), key.to_text().as_str());
        assert!(kept_for_trying::file(profile.path(), FILE_FOR_TRYING).exists());
    }
}
