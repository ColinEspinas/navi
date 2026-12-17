//! The file the saved logins are kept in: encrypted, and authenticated.
//!
//! The file is a short header, a random nonce and what XChaCha20-Poly1305
//! makes of the logins written as JSON, under a key of 256 random bits that
//! the system keeps (see [`KeyKeeper`]) and that is never written to the
//! profile. The cipher authenticates what it decrypts: a file changed by a
//! single bit, or sealed under another key, is refused whole, never read in
//! part. The header is authenticated with it.
//!
//! A new nonce is drawn for each writing. Nonces of 192 bits drawn at
//! random do not repeat under one key in any number of writings a profile
//! will see.

use anyhow::{Context as _, Result, anyhow};
use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305, XNonce,
    aead::{Aead as _, Payload},
};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

/// What every file starts with: the format's name and its version.
const HEADER: &[u8; 8] = b"NAVIPW\x00\x01";
const NONCE: usize = 24;
/// What the cipher adds to what it seals, to authenticate it.
const TAG: usize = 16;

/// The key the logins are sealed under: 256 bits, drawn at random the first
/// time and kept by the system from then on. Wiped from memory when
/// dropped, and never written out by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct StoreKey([u8; 32]);

impl StoreKey {
    /// A key drawn from the system's source of randomness.
    pub fn random() -> Result<Self> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|error| anyhow!("no randomness for a key: {error}"))?;
        Ok(Self(key))
    }

    /// The key as text, for a keeper that keeps text: 64 hexadecimal digits.
    pub fn to_text(&self) -> Zeroizing<String> {
        let mut text = Zeroizing::new(String::with_capacity(64));
        for byte in self.0 {
            text.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
            text.push(char::from_digit(u32::from(byte & 0xf), 16).unwrap_or('0'));
        }
        text
    }

    /// The key [`StoreKey::to_text`] wrote, or `None` for text that is not
    /// one.
    pub fn from_text(text: &str) -> Option<Self> {
        let digits = text.trim().as_bytes();
        if digits.len() != 64 {
            return None;
        }
        let mut key = [0u8; 32];
        for (byte, pair) in key.iter_mut().zip(digits.chunks(2)) {
            let digit = |digit: u8| char::from(digit).to_digit(16);
            *byte = u8::try_from(digit(pair[0])? << 4 | digit(pair[1])?).ok()?;
        }
        Some(Self(key))
    }
}

impl Drop for StoreKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for StoreKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StoreKey(..)")
    }
}

/// Where the key of the store is kept: by the system, out of the profile.
/// On Windows, the Credential Manager of the user's account; on macOS,
/// their keychain.
pub trait KeyKeeper {
    /// The key kept, `Ok(None)` when none is kept yet, and an error when
    /// the system could not be asked: that is not the same as no key.
    fn key(&self) -> Result<Option<StoreKey>>;
    /// Keeps `key` in place of any other.
    fn keep(&self, key: &StoreKey) -> Result<()>;
}

/// `plain` sealed under `key`, as the file holds it.
pub fn seal(key: &StoreKey, plain: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE];
    getrandom::fill(&mut nonce).map_err(|error| anyhow!("no randomness for a nonce: {error}"))?;
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: HEADER,
            },
        )
        .map_err(|_| anyhow!("the logins could not be encrypted"))?;
    let mut file = Vec::with_capacity(HEADER.len() + NONCE + sealed.len());
    file.extend_from_slice(HEADER);
    file.extend_from_slice(&nonce);
    file.extend_from_slice(&sealed);
    Ok(file)
}

/// What [`seal`] sealed under `key`, or why it cannot be had.
pub fn open(key: &StoreKey, file: &[u8]) -> Result<Zeroizing<Vec<u8>>, Unreadable> {
    let rest = file.strip_prefix(HEADER).ok_or(Unreadable::NotAStore)?;
    if rest.len() < NONCE + TAG {
        return Err(Unreadable::Damaged);
    }
    let (nonce, sealed) = rest.split_at(NONCE);
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: sealed,
                aad: HEADER,
            },
        )
        .map(Zeroizing::new)
        // The cipher does not say which: both read the same to it.
        .map_err(|_| Unreadable::Damaged)
}

/// Why a file of logins cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It is not a file of this format, or of a version this one reads.
    NotAStore,
    /// It was sealed under another key, or changed since it was written.
    Damaged,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unreadable::NotAStore => "it is not a file of saved logins this version reads",
            Unreadable::Damaged => {
                "it was encrypted with another key than the one the system keeps, or it was changed"
            }
        })
    }
}

impl std::error::Error for Unreadable {}

/// Reads a key from `keeper`, or draws and keeps one when it keeps none.
pub fn key_from(keeper: &dyn KeyKeeper) -> Result<(StoreKey, bool)> {
    if let Some(key) = keeper.key().context("asking the system for the key")? {
        return Ok((key, false));
    }
    let key = StoreKey::random()?;
    keeper
        .keep(&key)
        .context("giving the system the new key to keep")?;
    Ok((key, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_sealed_is_opened_with_the_same_key() -> Result<()> {
        let key = StoreKey::random()?;
        let file = seal(&key, b"{\"logins\":[]}")?;
        assert!(file.starts_with(HEADER));
        assert!(!file.windows(6).any(|part| part == b"logins"));
        assert_eq!(
            open(&key, &file).as_deref().map(Vec::as_slice),
            Ok(&b"{\"logins\":[]}"[..])
        );
        Ok(())
    }

    #[test]
    fn another_key_opens_nothing() -> Result<()> {
        let file = seal(&StoreKey::random()?, b"secret")?;
        assert_eq!(
            open(&StoreKey::random()?, &file).map(|_| ()),
            Err(Unreadable::Damaged)
        );
        Ok(())
    }

    #[test]
    fn a_changed_bit_opens_nothing() -> Result<()> {
        let key = StoreKey::random()?;
        let mut file = seal(&key, b"secret")?;
        let last = file.len() - 1;
        file[last] ^= 1;
        assert_eq!(open(&key, &file).map(|_| ()), Err(Unreadable::Damaged));
        Ok(())
    }

    #[test]
    fn what_is_not_a_store_is_said_to_be_so() -> Result<()> {
        let key = StoreKey::random()?;
        assert_eq!(open(&key, b"{}").map(|_| ()), Err(Unreadable::NotAStore));
        assert_eq!(open(&key, HEADER).map(|_| ()), Err(Unreadable::Damaged));
        Ok(())
    }

    #[test]
    fn each_sealing_draws_another_nonce() -> Result<()> {
        let key = StoreKey::random()?;
        assert_ne!(seal(&key, b"same")?, seal(&key, b"same")?);
        Ok(())
    }

    #[test]
    fn a_key_is_kept_as_text_and_read_back() -> Result<()> {
        let key = StoreKey::random()?;
        let text = key.to_text();
        assert_eq!(text.len(), 64);
        assert_eq!(StoreKey::from_text(&text), Some(key));
        assert_eq!(StoreKey::from_text("not a key"), None);
        assert_eq!(StoreKey::from_text(&"g".repeat(64)), None);
        assert_eq!(format!("{:?}", StoreKey::random()?), "StoreKey(..)");
        Ok(())
    }
}
