//! The user's Anthropic API key, for the chat's way in without Claude
//! Code. The system keeps it: the Credential Manager of the user's account
//! on Windows, their keychain on macOS, as the key of the password store.
//! It is never written in the profile's files, nor in the log; the browser
//! reads it when a message goes to Anthropic and keeps no copy.
//!
//! A profile for trying keeps it in its own folder instead, and never asks
//! the system: see [`crate::kept_for_trying`].

use crate::{kept_for_trying, profile::Profile};
use std::{cell::Cell, path::PathBuf};
use zeroize::Zeroizing;

/// The name the key is kept under.
const SERVICE: &str = "Navi Claude API key";
/// The file a profile for trying keeps the key in.
const FILE_FOR_TRYING: &str = "Claude API key";

/// Where the key of one profile is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ApiKeyStore {
    service: &'static str,
    /// The profile, by its folder: each profile has a key of its own.
    account: String,
    /// The file it is kept in instead, for a profile for trying.
    file_for_trying: Option<PathBuf>,
}

thread_local! {
    /// Whether the store of the profile that runs holds a key, as last
    /// known: asked of the system once, then followed as the user keeps
    /// and removes it.
    static KEPT: Cell<Option<bool>> = const { Cell::new(None) };
}

/// What a key looks like before it is kept: one word, as the Claude
/// Console gives it.
pub fn looks_like_a_key(key: &str) -> Result<&str, &'static str> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Paste the API key first.");
    }
    if !key.starts_with("sk-ant-") || key.chars().any(char::is_whitespace) || key.len() < 20 {
        return Err("That isn't an Anthropic API key. It starts with sk-ant-.");
    }
    Ok(key)
}

impl ApiKeyStore {
    pub fn of(profile: &Profile) -> Self {
        Self {
            service: SERVICE,
            account: profile.directory().display().to_string(),
            file_for_trying: profile
                .is_for_trying()
                .then(|| kept_for_trying::file(profile.directory(), FILE_FOR_TRYING)),
        }
    }

    fn entry(&self) -> Result<keyring::Entry, String> {
        keyring::Entry::new(self.service, &self.account)
            .map_err(|_| "The system's keeper of secrets can't be reached.".to_string())
    }

    /// The key kept, if there is one.
    pub fn read(&self) -> Result<Option<Zeroizing<String>>, String> {
        if let Some(file) = &self.file_for_trying {
            return kept_for_trying::read(file).map_err(|error| {
                log::warn!("chat: the API key couldn't be read: {error}");
                "The API key couldn't be read.".to_string()
            });
        }
        match self.entry()?.get_password() {
            Ok(key) => Ok(Some(Zeroizing::new(key))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => {
                log::warn!("chat: the API key couldn't be read: {error}");
                Err("The system didn't give the API key.".into())
            }
        }
    }

    /// Keeps `key`, in the place of the one kept before.
    pub fn keep(&self, key: &str) -> Result<(), String> {
        let key = looks_like_a_key(key)?;
        if let Some(file) = &self.file_for_trying {
            kept_for_trying::write(file, key).map_err(|error| {
                log::warn!("chat: the API key couldn't be kept: {error}");
                "The API key couldn't be kept.".to_string()
            })?;
        } else {
            self.entry()?.set_password(key).map_err(|error| {
                log::warn!("chat: the API key couldn't be kept: {error}");
                "The system didn't keep the API key.".to_string()
            })?;
        }
        log::info!("chat: an API key is kept");
        KEPT.set(Some(true));
        Ok(())
    }

    /// Removes the key kept.
    pub fn forget(&self) -> Result<(), String> {
        if let Some(file) = &self.file_for_trying {
            return kept_for_trying::delete(file)
                .map(|()| {
                    log::info!("chat: the API key is removed");
                    KEPT.set(Some(false));
                })
                .map_err(|error| {
                    log::warn!("chat: the API key couldn't be removed: {error}");
                    "The API key couldn't be removed.".to_string()
                });
        }
        match self.entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {
                log::info!("chat: the API key is removed");
                KEPT.set(Some(false));
                Ok(())
            }
            Err(error) => {
                log::warn!("chat: the API key couldn't be removed: {error}");
                Err("The system didn't remove the API key.".into())
            }
        }
    }

    /// Whether a key is kept, asked of the system the first time only.
    pub fn is_kept(&self) -> bool {
        if let Some(kept) = KEPT.get() {
            return kept;
        }
        let kept = matches!(self.read(), Ok(Some(_)));
        KEPT.set(Some(kept));
        kept
    }
}

/// Where the system keeps the key, as the user knows it.
pub fn kept_where() -> &'static str {
    if cfg!(target_os = "macos") {
        "your keychain"
    } else if cfg!(windows) {
        "Windows Credential Manager"
    } else {
        "the system's keyring"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_looks_like_a_key_is_kept() {
        assert!(looks_like_a_key("").is_err());
        assert!(looks_like_a_key("hello").is_err());
        assert!(looks_like_a_key("sk-ant-api03 with space").is_err());
        assert_eq!(
            looks_like_a_key("  sk-ant-api03-abcdefghijkl  "),
            Ok("sk-ant-api03-abcdefghijkl")
        );
    }
}
