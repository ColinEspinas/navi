//! The system keeps the key of the addresses and cards: the Credential
//! Manager of the user's account on Windows, their keychain on macOS. The
//! key is never written in the profile, so a copy of the profile alone does
//! not open them. It is a key of its own, apart from the passwords'.

use anyhow::{Context as _, Result};
use browser_core::sealed::{Key, KeyKeeper};
use std::path::Path;

/// The name the key is kept under.
const SERVICE: &str = "Navi addresses and cards";
/// The name the key of a profile for trying is kept under: apart from the
/// user's own.
const SERVICE_FOR_TRYING: &str = "Navi addresses and cards (profile for trying)";

/// The key of the addresses and cards of one profile, kept by the system.
pub struct SystemKeeper {
    service: &'static str,
    /// The profile, by its folder: each profile has a key of its own.
    account: String,
}

impl SystemKeeper {
    pub fn new(profile: &Path, for_trying: bool) -> Self {
        Self {
            service: if for_trying {
                SERVICE_FOR_TRYING
            } else {
                SERVICE
            },
            account: profile.display().to_string(),
        }
    }

    fn entry(&self) -> Result<keyring::Entry> {
        keyring::Entry::new(self.service, &self.account)
            .context("the system's keeper of secrets cannot be reached")
    }
}

impl KeyKeeper for SystemKeeper {
    fn key(&self) -> Result<Option<Key>> {
        match self.entry()?.get_password() {
            Ok(text) => {
                let text = zeroize::Zeroizing::new(text);
                Key::from_text(&text)
                    .map(Some)
                    .context("what the system keeps for the addresses and cards is not a key")
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(error).context("the system did not give the key"),
        }
    }

    fn keep(&self, key: &Key) -> Result<()> {
        self.entry()?
            .set_password(&key.to_text())
            .context("the system did not keep the key")
    }
}
