//! Files of the profile kept encrypted, and authenticated, under a key the
//! system keeps for the user's account: what the browser keeps that no one
//! with a copy of the profile alone should read.
//!
//! A file is a short header naming its format, a random nonce and what
//! XChaCha20-Poly1305 makes of its content, under a key of 256 random bits
//! that the system keeps (see [`KeyKeeper`]) and that is never written to
//! the profile. The cipher authenticates what it decrypts: a file changed by
//! a single bit, or sealed under another key, is refused whole, never read
//! in part. The header is authenticated with it.
//!
//! A new nonce is drawn for each writing. Nonces of 192 bits drawn at
//! random do not repeat under one key in any number of writings a profile
//! will see.
//!
//! [`read`] opens such a file as a store does when the browser starts: a
//! file that cannot be read is set aside, never written over.

use anyhow::{Context as _, Result, anyhow};
use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305, XNonce,
    aead::{Aead as _, Payload},
};
use serde::de::DeserializeOwned;
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

/// How long every header is: the format's name and its version.
pub const HEADER_LENGTH: usize = 8;
const NONCE: usize = 24;
/// What the cipher adds to what it seals, to authenticate it.
const TAG: usize = 16;

/// The key a file is sealed under: 256 bits, drawn at random the first time
/// and kept by the system from then on. Wiped from memory when dropped, and
/// never written out by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct Key([u8; 32]);

impl Key {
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

    /// The key [`Key::to_text`] wrote, or `None` for text that is not one.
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

impl Drop for Key {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(..)")
    }
}

/// Where the key of a file is kept: by the system, out of the profile. On
/// Windows, the Credential Manager of the user's account; on macOS, their
/// keychain.
pub trait KeyKeeper {
    /// The key kept, `Ok(None)` when none is kept yet, and an error when
    /// the system could not be asked: that is not the same as no key.
    fn key(&self) -> Result<Option<Key>>;
    /// Keeps `key` in place of any other.
    fn keep(&self, key: &Key) -> Result<()>;
}

/// `plain` sealed under `key`, as the file holds it, after `header`.
pub fn seal(key: &Key, header: &[u8; HEADER_LENGTH], plain: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE];
    getrandom::fill(&mut nonce).map_err(|error| anyhow!("no randomness for a nonce: {error}"))?;
    let cipher = XChaCha20Poly1305::new((&key.0).into());
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: header,
            },
        )
        .map_err(|_| anyhow!("the file could not be encrypted"))?;
    let mut file = Vec::with_capacity(HEADER_LENGTH + NONCE + sealed.len());
    file.extend_from_slice(header);
    file.extend_from_slice(&nonce);
    file.extend_from_slice(&sealed);
    Ok(file)
}

/// What [`seal`] sealed under `key` after `header`, or why it cannot be had.
pub fn open(
    key: &Key,
    header: &[u8; HEADER_LENGTH],
    file: &[u8],
) -> Result<Zeroizing<Vec<u8>>, Unreadable> {
    let rest = file
        .strip_prefix(header)
        .ok_or(Unreadable::NotOfTheFormat)?;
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
                aad: header,
            },
        )
        .map(Zeroizing::new)
        // The cipher does not say which: both read the same to it.
        .map_err(|_| Unreadable::Damaged)
}

/// Why a sealed file cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It is not a file of this format, or of a version this one reads.
    NotOfTheFormat,
    /// It was sealed under another key, or changed since it was written.
    Damaged,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unreadable::NotOfTheFormat => "it is not a file of a format this version reads",
            Unreadable::Damaged => {
                "it was encrypted with another key than the one the system keeps, or it was changed"
            }
        })
    }
}

impl std::error::Error for Unreadable {}

/// Reads a key from `keeper`, or draws and keeps one when it keeps none.
pub fn key_from(keeper: &dyn KeyKeeper) -> Result<Key> {
    if let Some(key) = keeper.key().context("asking the system for the key")? {
        return Ok(key);
    }
    let key = Key::random()?;
    keeper
        .keep(&key)
        .context("giving the system the new key to keep")?;
    Ok(key)
}

/// How a sealed file stood when it was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// The file was read, or there was none yet.
    Opened,
    /// The file could not be decrypted. It was moved to `kept_at`, left as
    /// it was, and its store started empty: nothing in it was overwritten.
    SetAside { kept_at: PathBuf, why: String },
    /// The system could not be asked for the key. Nothing was read, and
    /// nothing is to be written this run: the file stays as it is.
    Unavailable(String),
}

/// Reads the file sealed at `path` after `header`, with the key `keeper`
/// keeps, which is drawn and given to it the first time. Gives the key to
/// write the file with from then on, or `None` when [`Opening::Unavailable`]
/// says nothing may be written; what the file held, or `T::default()` when
/// there was none or it was set aside; and how it went.
pub fn read<T: DeserializeOwned + Default>(
    path: &Path,
    header: &[u8; HEADER_LENGTH],
    keeper: &dyn KeyKeeper,
) -> (Option<Key>, T, Opening) {
    let unavailable = |why: String| (None, T::default(), Opening::Unavailable(why));
    let file = match fs::read(path) {
        Ok(file) => Some(Zeroizing::new(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return unavailable(format!("{} cannot be read: {error}", path.display())),
    };
    let kept_key = match keeper.key() {
        Ok(key) => key,
        Err(error) => return unavailable(format!("{error:#}")),
    };
    let mut opening = Opening::Opened;
    let mut kept = T::default();
    match (file, &kept_key) {
        (None, _) => {}
        (Some(file), Some(key)) => match open(key, header, &file) {
            Ok(plain) => match serde_json::from_slice::<T>(&plain) {
                Ok(read) => kept = read,
                Err(error) => {
                    opening = set_aside(path, format!("what it holds cannot be read: {error}"));
                }
            },
            Err(why) => opening = set_aside(path, why.to_string()),
        },
        // The key is gone, as when the profile was copied to another
        // account or machine: the file can never be read here.
        (Some(_), None) => {
            opening = set_aside(
                path,
                "the system no longer keeps the key it was encrypted with".to_string(),
            );
        }
    }
    if let Opening::Unavailable(why) = opening {
        return unavailable(why);
    }
    let key = match kept_key {
        Some(key) => key,
        None => match key_from(keeper) {
            Ok(key) => key,
            Err(error) => return unavailable(format!("{error:#}")),
        },
    };
    (Some(key), kept, opening)
}

/// Moves a file that cannot be read out of the way, beside where it was,
/// under a name of its own: it is kept, for the user to look into, and its
/// store starts anew without writing over it.
fn set_aside(path: &Path, why: String) -> Opening {
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".unreadable-{}", crate::store::seconds_now()));
    let aside = PathBuf::from(aside);
    match fs::rename(path, &aside) {
        Ok(()) => {
            log::error!(
                "{} could not be read ({why}): it was kept at {}",
                path.display(),
                aside.display()
            );
            Opening::SetAside {
                kept_at: aside,
                why,
            }
        }
        // Left where it is, it would be written over: nothing is.
        Err(error) => Opening::Unavailable(format!(
            "{} cannot be read ({why}) and could not be set aside: {error}",
            path.display()
        )),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use anyhow::bail;
    use std::cell::RefCell;

    const HEADER: &[u8; HEADER_LENGTH] = b"NAVITS\x00\x01";

    /// A keeper of keys in memory, as the system's would be. One that
    /// fails answers nothing.
    #[derive(Default)]
    pub(crate) struct MemoryKeeper {
        pub(crate) key: RefCell<Option<Key>>,
        pub(crate) fails: bool,
    }

    impl KeyKeeper for MemoryKeeper {
        fn key(&self) -> Result<Option<Key>> {
            if self.fails {
                bail!("the system did not answer");
            }
            Ok(self.key.borrow().clone())
        }

        fn keep(&self, key: &Key) -> Result<()> {
            *self.key.borrow_mut() = Some(key.clone());
            Ok(())
        }
    }

    #[test]
    fn what_is_sealed_is_opened_with_the_same_key() -> Result<()> {
        let key = Key::random()?;
        let file = seal(&key, HEADER, b"{\"cards\":[]}")?;
        assert!(file.starts_with(HEADER));
        assert!(!file.windows(5).any(|part| part == b"cards"));
        assert_eq!(
            open(&key, HEADER, &file).as_deref().map(Vec::as_slice),
            Ok(&b"{\"cards\":[]}"[..])
        );
        Ok(())
    }

    #[test]
    fn another_key_or_header_opens_nothing() -> Result<()> {
        let key = Key::random()?;
        let file = seal(&key, HEADER, b"secret")?;
        assert_eq!(
            open(&Key::random()?, HEADER, &file).map(|_| ()),
            Err(Unreadable::Damaged)
        );
        assert_eq!(
            open(&key, b"NAVIXX\x00\x01", &file).map(|_| ()),
            Err(Unreadable::NotOfTheFormat)
        );
        Ok(())
    }

    #[test]
    fn a_changed_bit_opens_nothing() -> Result<()> {
        let key = Key::random()?;
        let mut file = seal(&key, HEADER, b"secret")?;
        let last = file.len() - 1;
        file[last] ^= 1;
        assert_eq!(
            open(&key, HEADER, &file).map(|_| ()),
            Err(Unreadable::Damaged)
        );
        assert_eq!(
            open(&key, HEADER, HEADER).map(|_| ()),
            Err(Unreadable::Damaged)
        );
        Ok(())
    }

    #[test]
    fn each_sealing_draws_another_nonce() -> Result<()> {
        let key = Key::random()?;
        assert_ne!(seal(&key, HEADER, b"same")?, seal(&key, HEADER, b"same")?);
        Ok(())
    }

    #[test]
    fn a_key_is_kept_as_text_and_read_back() -> Result<()> {
        let key = Key::random()?;
        let text = key.to_text();
        assert_eq!(text.len(), 64);
        assert_eq!(Key::from_text(&text), Some(key));
        assert_eq!(Key::from_text("not a key"), None);
        assert_eq!(Key::from_text(&"g".repeat(64)), None);
        assert_eq!(format!("{:?}", Key::random()?), "Key(..)");
        Ok(())
    }

    #[test]
    fn a_first_reading_draws_a_key_and_has_it_kept() {
        let directory = tempfile::tempdir().expect("a folder for the test");
        let keeper = MemoryKeeper::default();
        let (key, kept, opening): (_, Vec<u32>, _) =
            read(&directory.path().join("x.vault"), HEADER, &keeper);
        assert_eq!(opening, Opening::Opened);
        assert!(kept.is_empty());
        assert_eq!(key, keeper.key.borrow().clone());
        assert!(key.is_some());
    }

    #[test]
    fn a_file_the_key_does_not_open_is_set_aside() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("x.vault");
        fs::write(&path, seal(&Key::random()?, HEADER, b"[1]")?)?;
        let keeper = MemoryKeeper::default();
        *keeper.key.borrow_mut() = Some(Key::random()?);
        let (key, kept, opening): (_, Vec<u32>, _) = read(&path, HEADER, &keeper);
        assert!(key.is_some());
        assert!(kept.is_empty());
        let Opening::SetAside { kept_at, .. } = opening else {
            panic!("the file is set aside: {opening:?}");
        };
        assert!(kept_at.exists());
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    fn a_keeper_that_does_not_answer_leaves_the_file_alone() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("x.vault");
        fs::write(&path, b"anything")?;
        let keeper = MemoryKeeper {
            fails: true,
            ..MemoryKeeper::default()
        };
        let (key, _, opening): (_, Vec<u32>, _) = read(&path, HEADER, &keeper);
        assert!(key.is_none());
        assert!(matches!(opening, Opening::Unavailable(_)));
        assert_eq!(fs::read(&path)?, b"anything");
        Ok(())
    }
}
