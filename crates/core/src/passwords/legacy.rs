//! The logins older versions kept in the profile, read to be moved into the
//! user's password manager, then deleted. Nothing here writes the file.
//!
//! The file, `passwords.vault`, is a short header, a random nonce and what
//! XChaCha20-Poly1305 made of the logins written as JSON, under a key of 256
//! random bits that the system keeps: the Credential Manager of the user's
//! account on Windows, their keychain on macOS, under [`SERVICE`] and the
//! profile's folder. The cipher authenticates what it decrypts: a file
//! changed by a single bit, or sealed under another key, is refused whole,
//! never read in part.
//!
//! A file those versions could not read was kept beside it, under a name of
//! its own (`passwords.vault.unreadable-…`): [`copies_set_aside`] finds them,
//! for the user to delete.

use super::{
    LoginOrigin, Secret,
    manager::{Entry, Manager, NewLogin, Problem},
};
use chacha20poly1305::{
    KeyInit as _, XChaCha20Poly1305, XNonce,
    aead::{Aead as _, Payload},
};
use serde::Deserialize;
use std::{
    fmt,
    path::{Path, PathBuf},
};
use zeroize::{Zeroize, Zeroizing};

/// The name of the file in the profile.
pub const FILE: &str = "passwords.vault";
/// The name the system keeps the key under.
pub const SERVICE: &str = "Navi password store";
/// The name it keeps the key of a profile for trying under.
pub const SERVICE_FOR_TRYING: &str = "Navi password store (profile for trying)";

/// What every file starts with: the format's name and its version.
const HEADER: &[u8; 8] = b"NAVIPW\x00\x01";
const NONCE: usize = 24;
/// What the cipher adds to what it seals, to authenticate it.
const TAG: usize = 16;

/// The key the logins were sealed under. Wiped from memory when dropped,
/// and never written out by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct StoreKey([u8; 32]);

impl StoreKey {
    /// The key as the system keeps it, 64 hexadecimal digits, or `None`
    /// for text that is not one.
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

/// What the file sealed under `key`, or why it cannot be had.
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

/// Why the file cannot be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// It is not a file of this format, or of a version this one reads.
    NotAStore,
    /// It was sealed under another key, or changed since it was written.
    Damaged,
    /// The system keeps no key for it.
    NoKey,
}

impl fmt::Display for Unreadable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Unreadable::NotAStore => "it is not a file of saved logins this version reads",
            Unreadable::Damaged => {
                "it was encrypted with another key than the one the system keeps, or it was changed"
            }
            Unreadable::NoKey => "the system no longer keeps the key it was encrypted with",
        })
    }
}

impl std::error::Error for Unreadable {}

/// A login the file kept.
#[derive(Debug, Deserialize)]
pub struct OldLogin {
    pub origin: LoginOrigin,
    #[serde(default)]
    pub username: String,
    pub password: Secret,
}

/// What the file kept.
#[derive(Debug, Default, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct OldStore {
    pub logins: Vec<OldLogin>,
    /// The origins the user said never to offer saving on.
    pub never_saved: Vec<LoginOrigin>,
}

/// Reads the file, sealed under the key the system keeps as `key`.
pub fn read(file: &[u8], key: Option<&str>) -> Result<OldStore, Unreadable> {
    let key = key.and_then(StoreKey::from_text).ok_or(Unreadable::NoKey)?;
    let plain = open(&key, file)?;
    serde_json::from_slice(&plain).map_err(|_| Unreadable::NotAStore)
}

/// The copies of the file older versions set aside in `profile`, unread.
pub fn copies_set_aside(profile: &Path) -> Vec<PathBuf> {
    let start = format!("{FILE}.unreadable-");
    let Ok(listed) = std::fs::read_dir(profile) else {
        return Vec::new();
    };
    let mut copies: Vec<PathBuf> = listed
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&start))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.path())
        .collect();
    copies.sort();
    copies
}

/// What moving the old logins came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// Saved in the manager.
    pub moved: usize,
    /// The manager had them already, with the same password.
    pub there_already: usize,
    /// Those that could not be saved, by site, and why.
    pub failed: Vec<(String, Problem)>,
}

/// Moves the logins of `old` into `manager`, whose logins are `entries`,
/// tagged `tag` where it has tags. One the manager has for the same origin
/// and name, with the same password, is left out: moving again after a
/// failure moves only what is left.
pub fn move_into(manager: &dyn Manager, old: &OldStore, entries: &[Entry], tag: &str) -> Moved {
    let mut moved = Moved::default();
    for login in &old.logins {
        let same = entries.iter().filter(|entry| {
            entry.username == login.username && entry.origins.contains(&login.origin)
        });
        let mut there = false;
        for entry in same {
            match manager.reveal(entry) {
                Ok(revealed) if revealed.password == login.password => {
                    there = true;
                    break;
                }
                Ok(_) => {}
                Err(problem) => {
                    log::warn!("a login could not be compared before it was moved: {problem}");
                }
            }
        }
        if there {
            moved.there_already += 1;
            continue;
        }
        let new = NewLogin {
            origin: login.origin.clone(),
            username: login.username.clone(),
            password: login.password.clone(),
            tags: vec![tag.to_string()],
        };
        match manager.create(&new) {
            Ok(_) => moved.moved += 1,
            Err(problem) => {
                // Locked or gone: the rest would fail the same way.
                let stop = matches!(
                    problem,
                    Problem::Locked
                        | Problem::NotInstalled
                        | Problem::AppClosed
                        | Problem::SignedOut
                );
                moved.failed.push((login.origin.site(), problem));
                if stop {
                    break;
                }
            }
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passwords::{bitwarden::Bitwarden, manager::fake::Fake};
    use std::sync::Arc;

    impl StoreKey {
        fn random() -> Self {
            let mut key = [0u8; 32];
            getrandom::fill(&mut key).expect("randomness");
            Self(key)
        }

        fn to_text(&self) -> String {
            self.0.iter().map(|byte| format!("{byte:02x}")).collect()
        }
    }

    /// What older versions wrote: `plain` sealed under `key`.
    fn seal(key: &StoreKey, plain: &[u8]) -> Vec<u8> {
        let mut nonce = [0u8; NONCE];
        getrandom::fill(&mut nonce).expect("randomness");
        let cipher = XChaCha20Poly1305::new((&key.0).into());
        let sealed = cipher
            .encrypt(
                XNonce::from_slice(&nonce),
                Payload {
                    msg: plain,
                    aad: HEADER,
                },
            )
            .expect("sealed");
        [&HEADER[..], &nonce, &sealed].concat()
    }

    /// A file as older versions wrote it.
    const KEPT: &str = r#"{"logins":[
        {"id":0,"origin":"https://example.com","username":"ada","password":"pw-a","created":1,"changed":1},
        {"id":1,"origin":"https://accounts.example.org","username":"","password":"pw-b","created":1,"changed":2}
      ],"never-saved":["https://bank.example"],"next-id":2}"#;

    #[test]
    fn the_file_older_versions_wrote_is_read_with_the_key_the_system_keeps() {
        let key = StoreKey::random();
        let file = seal(&key, KEPT.as_bytes());
        let old = read(&file, Some(&key.to_text())).expect("read");
        assert_eq!(old.logins.len(), 2);
        assert_eq!(old.logins[0].username, "ada");
        assert_eq!(old.logins[0].password.expose(), "pw-a");
        assert_eq!(
            old.logins[1].origin.as_str(),
            "https://accounts.example.org"
        );
        assert_eq!(old.never_saved[0].as_str(), "https://bank.example");
    }

    #[test]
    fn a_file_without_its_key_or_changed_is_not_read() {
        let key = StoreKey::random();
        let mut file = seal(&key, KEPT.as_bytes());
        assert_eq!(read(&file, None).map(drop), Err(Unreadable::NoKey));
        assert_eq!(
            read(&file, Some(&StoreKey::random().to_text())).map(drop),
            Err(Unreadable::Damaged)
        );
        assert_eq!(
            read(&file, Some("not a key")).map(drop),
            Err(Unreadable::NoKey)
        );
        let last = file.len() - 1;
        file[last] ^= 1;
        assert_eq!(
            read(&file, Some(&key.to_text())).map(drop),
            Err(Unreadable::Damaged)
        );
        assert_eq!(
            read(b"{}", Some(&key.to_text())).map(drop),
            Err(Unreadable::NotAStore)
        );
        assert_eq!(
            read(HEADER, Some(&key.to_text())).map(drop),
            Err(Unreadable::Damaged)
        );
    }

    #[test]
    fn a_key_is_read_from_its_text() {
        let key = StoreKey::random();
        assert_eq!(StoreKey::from_text(&key.to_text()), Some(key));
        assert_eq!(StoreKey::from_text(&"g".repeat(64)), None);
        assert_eq!(format!("{:?}", StoreKey::random()), "StoreKey(..)");
    }

    #[test]
    fn the_copies_set_aside_are_found() -> std::io::Result<()> {
        let profile = tempfile::tempdir()?;
        std::fs::write(profile.path().join(FILE), b"x")?;
        std::fs::write(
            profile.path().join("passwords.vault.unreadable-17000"),
            b"x",
        )?;
        std::fs::write(profile.path().join("settings.json"), b"{}")?;
        let copies = copies_set_aside(profile.path());
        assert_eq!(copies.len(), 1);
        assert!(copies[0].ends_with("passwords.vault.unreadable-17000"));
        Ok(())
    }

    #[test]
    fn logins_are_moved_and_those_there_already_left_out() {
        let key = StoreKey::random();
        let old = read(&seal(&key, KEPT.as_bytes()), Some(&key.to_text())).expect("read");
        let fake = Arc::new(
            Fake::default()
                .answer(
                    &["get", "item", "same-id"],
                    r#"{"type":1,"reprompt":0,"login":{"username":"ada","password":"pw-a"}}"#,
                )
                .answer(&["create", "item"], r#"{"id":"new-id"}"#),
        );
        let bitwarden = Bitwarden::new(fake.clone(), Some(Arc::new("KEY".into())), None);
        let entries = [Entry {
            manager: crate::passwords::manager::ManagerId::Bitwarden,
            id: "same-id".into(),
            vault: None,
            title: "example.com".into(),
            username: "ada".into(),
            origins: vec![LoginOrigin::of("https://example.com").expect("origin")],
        }];
        let moved = move_into(&bitwarden, &old, &entries, "Navi");
        assert_eq!(
            moved,
            Moved {
                moved: 1,
                there_already: 1,
                failed: Vec::new()
            }
        );
        let created = fake.asked();
        assert_eq!(created.len(), 2);
        assert_eq!(created[1].arguments[..2], ["create", "item"]);
    }

    #[test]
    fn moving_stops_at_a_locked_manager() {
        let key = StoreKey::random();
        let old = read(&seal(&key, KEPT.as_bytes()), Some(&key.to_text())).expect("read");
        let fake = Arc::new(Fake::default().fail(&["create", "item"], "Vault is locked."));
        let bitwarden = Bitwarden::new(fake.clone(), None, None);
        let moved = move_into(&bitwarden, &old, &[], "Navi");
        assert_eq!(moved.moved, 0);
        assert_eq!(moved.failed, [("example.com".to_string(), Problem::Locked)]);
        assert_eq!(fake.asked().len(), 1);
    }
}
