//! The passwords the browser keeps for its user: their saved logins.
//!
//! A [`SavedLogin`] is a name and a password the user had the browser keep
//! for the origin of a page (see [`origin`]). The [`PasswordStore`] holds
//! them, with the sites the user said never to offer saving on, and keeps
//! them in a file of the profile that is encrypted under a key the system
//! keeps (see [`vault`]). What it offers is small: offer to save, save,
//! find for an origin, update, remove, list and search, import and export.
//! How the file is written stays behind it.
//!
//! Logins can also come from the user's own password manager, through its
//! command-line tool: [`cli`] reads what those tools answer.
//!
//! Nothing here knows of pages or windows. Mods never reach any of it.

pub mod cli;
pub mod exchange;
pub mod origin;
pub mod source;
pub mod vault;

use anyhow::{Context as _, Result, bail};
pub use origin::LoginOrigin;
use origin::Match;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fmt, fs, io,
    path::{Path, PathBuf},
};
use vault::{KeyKeeper, StoreKey};
use zeroize::Zeroize as _;

/// The name of the store's file in the profile.
pub const FILE: &str = "passwords.vault";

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
    /// in, the file it is exported to, the user who asked to see it.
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

/// Names a saved login while the store runs. Kept with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LoginId(pub u64);

/// A name and a password kept for the origin of a page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLogin {
    pub id: LoginId,
    pub origin: LoginOrigin,
    /// The name the user signs in with: an email, a user name, or nothing
    /// for a page that asks for a password alone.
    pub username: String,
    pub password: Secret,
    /// When it was saved, and when its password last changed, in seconds
    /// since 1970.
    pub created: u64,
    pub changed: u64,
}

/// The logins offered on a page.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Found<'a> {
    /// Those kept for the page's origin, by name.
    pub exact: Vec<&'a SavedLogin>,
    /// Those kept for other hosts of the same site, by host then name:
    /// offered apart, and filled only when the user chooses one.
    pub same_site: Vec<&'a SavedLogin>,
}

impl Found<'_> {
    pub fn is_empty(&self) -> bool {
        self.exact.is_empty() && self.same_site.is_empty()
    }
}

/// What the browser offers when a page was signed in to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offer {
    /// To save the login.
    Save,
    /// To give the login saved under the same name the new password.
    Update(LoginId),
    /// Nothing: the login is saved as it is, or the user said never to
    /// save on this origin.
    Nothing,
}

/// What [`PasswordStore::save`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Added(LoginId),
    Updated(LoginId),
    /// The same login was saved already.
    Unchanged(LoginId),
}

/// How the store stands after it was opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// The file was read, or there was none yet.
    Opened,
    /// The file could not be decrypted. It was moved to `kept_at`, left as
    /// it was, and the store started empty: nothing in it was overwritten.
    SetAside { kept_at: PathBuf, why: String },
    /// The system could not be asked for the key. Nothing was read or
    /// written, and nothing will be this run: the file stays as it is.
    Unavailable(String),
}

/// What the file holds, once decrypted.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Kept {
    logins: Vec<SavedLogin>,
    /// The origins the user said never to offer saving on.
    never_saved: BTreeSet<LoginOrigin>,
    /// The id the next login is given.
    next_id: u64,
}

pub struct PasswordStore {
    /// Where the store is written, and the key it is sealed under. `None`
    /// for a store that writes nowhere.
    file: Option<(PathBuf, StoreKey)>,
    kept: Kept,
    /// The store could not be opened: it refuses every change.
    unavailable: bool,
}

impl PasswordStore {
    /// Opens the store kept at `path`, with the key `keeper` keeps, which it
    /// draws and has kept the first time. A file that cannot be decrypted is
    /// set aside, never overwritten: see [`Opening`].
    pub fn open(path: &Path, keeper: &dyn KeyKeeper) -> (Self, Opening) {
        let unavailable = |why: String| {
            log::error!("the password store is not available: {why}");
            let mut store = Self::in_memory();
            store.unavailable = true;
            (store, Opening::Unavailable(why))
        };
        let file = match fs::read(path) {
            Ok(file) => Some(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                return unavailable(format!("{} cannot be read: {error}", path.display()));
            }
        };
        let kept_key = match keeper.key() {
            Ok(key) => key,
            Err(error) => return unavailable(format!("{error:#}")),
        };
        let mut opening = Opening::Opened;
        let mut kept = Kept::default();
        match (file, &kept_key) {
            (None, _) => {}
            (Some(file), Some(key)) => match vault::open(key, &file).map_err(|why| why.to_string())
            {
                Ok(plain) => match serde_json::from_slice::<Kept>(&plain) {
                    Ok(read) => kept = read,
                    Err(error) => {
                        opening = set_aside(path, format!("what it holds cannot be read: {error}"))
                    }
                },
                Err(why) => opening = set_aside(path, why),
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
            None => match vault::key_from(keeper) {
                Ok((key, _)) => key,
                Err(error) => return unavailable(format!("{error:#}")),
            },
        };
        let store = Self {
            file: Some((path.to_path_buf(), key)),
            kept,
            unavailable: false,
        };
        (store, opening)
    }

    /// A store that keeps its logins in memory alone.
    pub fn in_memory() -> Self {
        Self {
            file: None,
            kept: Kept::default(),
            unavailable: false,
        }
    }

    /// Whether the store can be changed: it opened, or keeps to memory.
    pub fn is_available(&self) -> bool {
        !self.unavailable
    }

    /// Writes the store to its file, in one step: a crash while writing
    /// leaves the file before, never half of the new one.
    fn write(&self) -> Result<()> {
        if self.unavailable {
            bail!("the password store is not available");
        }
        let Some((path, key)) = &self.file else {
            return Ok(());
        };
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(&self.kept)?);
        let sealed = vault::seal(key, &plain)?;
        crate::store::write_whole(path, &sealed)
            .with_context(|| format!("writing the logins to {}", path.display()))
    }

    /// What to offer the user who signed in to a page at `origin` with
    /// `username` and `password`.
    pub fn offer(&self, origin: &LoginOrigin, username: &str, password: &str) -> Offer {
        if self.unavailable || password.is_empty() || self.kept.never_saved.contains(origin) {
            return Offer::Nothing;
        }
        match self.saved_as(origin, username) {
            Some(login) if login.password.expose() == password => Offer::Nothing,
            Some(login) => Offer::Update(login.id),
            None => Offer::Save,
        }
    }

    fn saved_as(&self, origin: &LoginOrigin, username: &str) -> Option<&SavedLogin> {
        self.kept
            .logins
            .iter()
            .find(|login| login.origin == *origin && login.username == username)
    }

    /// Saves a login, or gives the one saved under the same name on the same
    /// origin the new password. `now` is in seconds since 1970.
    pub fn save(
        &mut self,
        origin: &LoginOrigin,
        username: &str,
        password: Secret,
        now: u64,
    ) -> Result<Saved> {
        if password.is_empty() {
            bail!("a login without a password is not saved");
        }
        let saved = match self
            .kept
            .logins
            .iter_mut()
            .find(|login| login.origin == *origin && login.username == username)
        {
            Some(login) if login.password == password => return Ok(Saved::Unchanged(login.id)),
            Some(login) => {
                login.password = password;
                login.changed = now;
                Saved::Updated(login.id)
            }
            None => {
                let id = self.next_id();
                self.kept.logins.push(SavedLogin {
                    id,
                    origin: origin.clone(),
                    username: username.to_string(),
                    password,
                    created: now,
                    changed: now,
                });
                Saved::Added(id)
            }
        };
        self.write()?;
        Ok(saved)
    }

    fn next_id(&mut self) -> LoginId {
        // A file from elsewhere may hold ids past the count.
        let past = self.kept.logins.iter().map(|login| login.id.0 + 1).max();
        let id = self.kept.next_id.max(past.unwrap_or(0));
        self.kept.next_id = id + 1;
        LoginId(id)
    }

    /// The logins to offer on a page at `origin`.
    pub fn find(&self, origin: &LoginOrigin) -> Found<'_> {
        let mut found = Found::default();
        for login in &self.kept.logins {
            match login.origin.matching(origin) {
                Match::Exact => found.exact.push(login),
                Match::SameSite => found.same_site.push(login),
                Match::None => {}
            }
        }
        found.exact.sort_by(|a, b| a.username.cmp(&b.username));
        found
            .same_site
            .sort_by(|a, b| (a.origin.site(), &a.username).cmp(&(b.origin.site(), &b.username)));
        found
    }

    pub fn get(&self, id: LoginId) -> Option<&SavedLogin> {
        self.kept.logins.iter().find(|login| login.id == id)
    }

    /// Changes the name and the password of a saved login. `false` when
    /// there is no such login, or another one is saved under that name on
    /// its origin.
    pub fn update(
        &mut self,
        id: LoginId,
        username: &str,
        password: Secret,
        now: u64,
    ) -> Result<bool> {
        if password.is_empty() {
            bail!("a login without a password is not saved");
        }
        let Some(at) = self.kept.logins.iter().position(|login| login.id == id) else {
            return Ok(false);
        };
        let origin = self.kept.logins[at].origin.clone();
        let taken =
            self.kept.logins.iter().any(|login| {
                login.id != id && login.origin == origin && login.username == username
            });
        if taken {
            return Ok(false);
        }
        let login = &mut self.kept.logins[at];
        if login.password != password {
            login.changed = now;
        }
        login.username = username.to_string();
        login.password = password;
        self.write()?;
        Ok(true)
    }

    /// Forgets a saved login.
    pub fn remove(&mut self, id: LoginId) -> Result<Option<SavedLogin>> {
        let Some(at) = self.kept.logins.iter().position(|login| login.id == id) else {
            return Ok(None);
        };
        let removed = self.kept.logins.remove(at);
        self.write()?;
        Ok(Some(removed))
    }

    /// Every saved login, by site, then by name.
    pub fn list(&self) -> Vec<&SavedLogin> {
        let mut logins: Vec<&SavedLogin> = self.kept.logins.iter().collect();
        logins.sort_by(|a, b| {
            (a.origin.site(), &a.username, &a.origin).cmp(&(
                b.origin.site(),
                &b.username,
                &b.origin,
            ))
        });
        logins
    }

    /// The saved logins whose site or name holds `text`, letter case aside,
    /// in the order of [`PasswordStore::list`]. Every one for no text.
    pub fn search(&self, text: &str) -> Vec<&SavedLogin> {
        let text = text.trim().to_lowercase();
        self.list()
            .into_iter()
            .filter(|login| {
                text.is_empty()
                    || login.origin.as_str().to_lowercase().contains(&text)
                    || login.username.to_lowercase().contains(&text)
            })
            .collect()
    }

    pub fn len(&self) -> usize {
        self.kept.logins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.kept.logins.is_empty()
    }

    /// The logins of a file another browser or password manager exported,
    /// added to those saved. A login saved already under the same name on
    /// the same origin is left as it is: see [`exchange::Imported`].
    pub fn import(&mut self, csv: &str, now: u64) -> Result<exchange::Imported> {
        let rows = exchange::read(csv)?;
        let mut imported = exchange::Imported {
            flavour: rows.flavour,
            refused: rows.refused,
            ..exchange::Imported::default()
        };
        for row in rows.logins {
            if let Some(saved) = self.saved_as(&row.origin, &row.username) {
                if saved.password == row.password {
                    imported.already_saved += 1;
                } else {
                    imported.differing += 1;
                }
                continue;
            }
            let id = self.next_id();
            self.kept.logins.push(SavedLogin {
                id,
                origin: row.origin,
                username: row.username,
                password: row.password,
                created: now,
                changed: now,
            });
            imported.added += 1;
        }
        if imported.added > 0 {
            self.write()?;
        }
        Ok(imported)
    }

    /// Every saved login, as the file other browsers and managers import:
    /// see [`exchange::write`]. The file is not encrypted.
    pub fn export(&self) -> Result<zeroize::Zeroizing<String>> {
        exchange::write(&self.list())
    }

    /// Whether the user said never to offer saving on `origin`.
    pub fn is_never_saved(&self, origin: &LoginOrigin) -> bool {
        self.kept.never_saved.contains(origin)
    }

    /// Never offer saving on `origin` again, or offer it again.
    pub fn set_never_saved(&mut self, origin: &LoginOrigin, never: bool) -> Result<()> {
        let changed = if never {
            self.kept.never_saved.insert(origin.clone())
        } else {
            self.kept.never_saved.remove(origin)
        };
        if changed {
            self.write()?;
        }
        Ok(())
    }

    /// The origins the user said never to offer saving on, in order.
    pub fn never_saved(&self) -> impl Iterator<Item = &LoginOrigin> {
        self.kept.never_saved.iter()
    }
}

/// Moves a file that cannot be read out of the way, beside where it was,
/// under a name of its own: it is kept, for the user to look into, and the
/// store starts anew without writing over it.
fn set_aside(path: &Path, why: String) -> Opening {
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".unreadable-{}", crate::store::seconds_now()));
    let aside = PathBuf::from(aside);
    match fs::rename(path, &aside) {
        Ok(()) => {
            log::error!(
                "the saved logins could not be read ({why}): the file was kept at {}",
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
mod tests {
    use super::*;
    use std::cell::RefCell;

    /// A keeper of keys in memory, as the system's would be.
    #[derive(Default)]
    struct Kept(RefCell<Option<StoreKey>>, bool);

    impl KeyKeeper for Kept {
        fn key(&self) -> Result<Option<StoreKey>> {
            if self.1 {
                bail!("the system did not answer");
            }
            Ok(self.0.borrow().clone())
        }

        fn keep(&self, key: &StoreKey) -> Result<()> {
            *self.0.borrow_mut() = Some(key.clone());
            Ok(())
        }
    }

    fn origin(address: &str) -> LoginOrigin {
        LoginOrigin::of(address).expect("an origin")
    }

    #[test]
    fn saved_logins_are_read_back_from_their_encrypted_file() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(FILE);
        let keeper = Kept::default();
        let (mut store, opening) = PasswordStore::open(&path, &keeper);
        assert_eq!(opening, Opening::Opened);
        let site = origin("https://example.com");
        store.save(&site, "ada", "correct horse".into(), 1)?;
        store.set_never_saved(&origin("https://never.example.org"), true)?;

        let file = fs::read(&path)?;
        let text = String::from_utf8_lossy(&file);
        assert!(!text.contains("correct horse") && !text.contains("ada"));

        let (store, opening) = PasswordStore::open(&path, &keeper);
        assert_eq!(opening, Opening::Opened);
        let found = store.find(&site);
        assert_eq!(found.exact.len(), 1);
        assert_eq!(found.exact[0].username, "ada");
        assert_eq!(found.exact[0].password.expose(), "correct horse");
        assert!(store.is_never_saved(&origin("https://never.example.org")));
        Ok(())
    }

    #[test]
    fn a_file_another_key_sealed_is_kept_aside_and_never_written_over() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(FILE);
        let (mut store, _) = PasswordStore::open(&path, &Kept::default());
        store.save(&origin("https://example.com"), "ada", "secret".into(), 1)?;
        let written = fs::read(&path)?;

        // Another key: the one kept was replaced.
        let other = Kept::default();
        other.keep(&StoreKey::random()?)?;
        let (mut store, opening) = PasswordStore::open(&path, &other);
        let Opening::SetAside { kept_at, .. } = opening else {
            panic!("the file is set aside, not {opening:?}");
        };
        assert_eq!(fs::read(&kept_at)?, written);
        assert!(store.is_empty());
        // The new store writes its own file, beside the one kept.
        store.save(&origin("https://example.com"), "bob", "other".into(), 2)?;
        assert_eq!(fs::read(&kept_at)?, written);
        assert!(path.exists());
        Ok(())
    }

    #[test]
    fn a_file_whose_key_is_gone_is_kept_aside() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(FILE);
        let (mut store, _) = PasswordStore::open(&path, &Kept::default());
        store.save(&origin("https://example.com"), "ada", "secret".into(), 1)?;
        let (_, opening) = PasswordStore::open(&path, &Kept::default());
        assert!(matches!(opening, Opening::SetAside { .. }), "{opening:?}");
        Ok(())
    }

    #[test]
    fn a_system_that_does_not_answer_leaves_the_file_alone() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join(FILE);
        let keeper = Kept::default();
        let (mut store, _) = PasswordStore::open(&path, &keeper);
        store.save(&origin("https://example.com"), "ada", "secret".into(), 1)?;
        let written = fs::read(&path)?;

        let silent = Kept(RefCell::new(keeper.0.borrow().clone()), true);
        let (mut store, opening) = PasswordStore::open(&path, &silent);
        assert!(matches!(opening, Opening::Unavailable(_)), "{opening:?}");
        assert!(!store.is_available());
        assert!(
            store
                .save(&origin("https://example.com"), "bob", "x".into(), 2)
                .is_err()
        );
        assert_eq!(fs::read(&path)?, written);
        Ok(())
    }

    #[test]
    fn a_login_is_offered_to_save_then_to_update_then_not_at_all() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        let site = origin("https://example.com");
        assert_eq!(store.offer(&site, "ada", "one"), Offer::Save);
        let Saved::Added(id) = store.save(&site, "ada", "one".into(), 1)? else {
            panic!("added");
        };
        assert_eq!(store.offer(&site, "ada", "one"), Offer::Nothing);
        assert_eq!(store.offer(&site, "ada", "two"), Offer::Update(id));
        assert_eq!(store.offer(&site, "bob", "one"), Offer::Save);
        assert_eq!(
            store.save(&site, "ada", "two".into(), 2)?,
            Saved::Updated(id)
        );
        assert_eq!(store.get(id).map(|login| login.changed), Some(2));
        assert_eq!(store.offer(&site, "ada", ""), Offer::Nothing);
        Ok(())
    }

    #[test]
    fn a_site_never_saved_on_is_offered_nothing() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        let site = origin("https://example.com");
        store.set_never_saved(&site, true)?;
        assert_eq!(store.offer(&site, "ada", "one"), Offer::Nothing);
        assert_eq!(
            store.offer(&origin("https://www.example.com"), "ada", "one"),
            Offer::Save
        );
        store.set_never_saved(&site, false)?;
        assert_eq!(store.offer(&site, "ada", "one"), Offer::Save);
        Ok(())
    }

    #[test]
    fn logins_of_other_hosts_of_the_site_are_found_apart() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        store.save(&origin("https://example.com"), "ada", "a".into(), 1)?;
        store.save(
            &origin("https://accounts.example.com"),
            "bob",
            "b".into(),
            1,
        )?;
        store.save(&origin("https://example.org"), "eve", "e".into(), 1)?;
        let found = store.find(&origin("https://accounts.example.com/login"));
        let names = |logins: &[&SavedLogin]| -> Vec<String> {
            logins.iter().map(|login| login.username.clone()).collect()
        };
        assert_eq!(names(&found.exact), ["bob"]);
        assert_eq!(names(&found.same_site), ["ada"]);
        assert!(store.find(&origin("https://example.net")).is_empty());
        Ok(())
    }

    #[test]
    fn a_login_is_updated_and_removed() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        let site = origin("https://example.com");
        let Saved::Added(ada) = store.save(&site, "ada", "a".into(), 1)? else {
            panic!("added");
        };
        store.save(&site, "bob", "b".into(), 1)?;
        // Another login has that name already.
        assert!(!store.update(ada, "bob", "x".into(), 2)?);
        assert!(store.update(ada, "ada@example.com", "new".into(), 3)?);
        let login = store.get(ada).expect("kept");
        assert_eq!(
            (
                login.username.as_str(),
                login.password.expose(),
                login.changed
            ),
            ("ada@example.com", "new", 3)
        );
        assert!(store.remove(ada)?.is_some());
        assert!(store.get(ada).is_none());
        assert!(store.remove(ada)?.is_none());
        Ok(())
    }

    #[test]
    fn logins_are_listed_by_site_and_searched_by_site_or_name() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        store.save(&origin("https://www.zebra.org"), "zed", "z".into(), 1)?;
        store.save(&origin("https://apple.com"), "Tim", "t".into(), 1)?;
        store.save(&origin("https://apple.com"), "ada", "a".into(), 1)?;
        let sites: Vec<(String, &str)> = store
            .list()
            .iter()
            .map(|login| (login.origin.site(), login.username.as_str()))
            .collect();
        assert_eq!(
            sites,
            [
                ("apple.com".to_string(), "Tim"),
                ("apple.com".to_string(), "ada"),
                ("zebra.org".to_string(), "zed")
            ]
        );
        assert_eq!(store.search("TIM").len(), 1);
        assert_eq!(store.search("zebra").len(), 1);
        assert_eq!(store.search("").len(), 3);
        Ok(())
    }

    #[test]
    fn a_password_is_never_written_out_by_debug() {
        let secret = Secret::new("hunter2");
        assert_eq!(format!("{secret:?}"), "Secret(..)");
        let login = SavedLogin {
            id: LoginId(1),
            origin: origin("https://example.com"),
            username: "ada".into(),
            password: secret,
            created: 0,
            changed: 0,
        };
        assert!(!format!("{login:?}").contains("hunter2"));
    }
}
