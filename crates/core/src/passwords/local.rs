//! The logins the browser keeps itself, on this device: a manager like
//! 1Password and Bitwarden to the rest of the browser, kept in a sealed file
//! of the profile (see [`crate::sealed`]) under a key the system keeps.
//!
//! The file is the one older versions kept their logins in, read as they
//! wrote it: the logins saved then are here. A file that could not be read
//! was set aside beside it, under a name of its own
//! (`passwords.vault.unreadable-…`): [`copies_set_aside`] finds them, for
//! the user to delete.

use super::{
    LoginOrigin, Secret,
    exchange::{self, Imported},
    manager::{Entry, Manager, ManagerId, NewLogin, Problem, Revealed},
};
use crate::sealed::{self, Key, KeyKeeper, Opening};
use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The file, in the profile.
pub const FILE: &str = "passwords.vault";
/// The name the system keeps the key under.
pub const SERVICE: &str = "Navi password store";
/// The name the key of a profile for trying is kept under: apart from the
/// user's own.
pub const SERVICE_FOR_TRYING: &str = "Navi password store (profile for trying)";
const HEADER: &[u8; sealed::HEADER_LENGTH] = b"NAVIPW\x00\x01";

/// A login as the file keeps it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Login {
    /// Older versions gave none: one is drawn as the file is read.
    #[serde(default)]
    id: String,
    origin: LoginOrigin,
    #[serde(default)]
    username: String,
    password: Secret,
}

impl Login {
    fn entry(&self) -> Entry {
        Entry {
            manager: ManagerId::Local,
            id: self.id.clone(),
            vault: None,
            title: self.origin.site(),
            username: self.username.clone(),
            origins: vec![self.origin.clone()],
        }
    }
}

/// What the file keeps.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Kept {
    logins: Vec<Login>,
    /// The origins older versions were told never to offer saving on: kept
    /// as they were.
    never_saved: Vec<LoginOrigin>,
}

/// The logins kept on this device.
pub struct Local {
    /// Where it is written, and with what key; `None` when the system
    /// could not give the key, and nothing may be written.
    file: Option<(PathBuf, Key)>,
    kept: Mutex<Kept>,
}

impl Local {
    /// Opens the logins kept at `path`, with the key `keeper` keeps, which
    /// it draws and has kept the first time. A file that cannot be
    /// decrypted is set aside, never overwritten: see [`Opening`].
    pub fn open(path: &Path, keeper: &dyn KeyKeeper) -> (Self, Opening) {
        let (key, mut kept, opening) = sealed::read::<Kept>(path, HEADER, keeper);
        if let Opening::Unavailable(why) = &opening {
            log::error!("the logins on this device are not available: {why}");
        }
        for login in &mut kept.logins {
            if login.id.is_empty() {
                login.id = new_id();
            }
        }
        let local = Self {
            file: key.map(|key| (path.to_path_buf(), key)),
            kept: Mutex::new(kept),
        };
        (local, opening)
    }

    /// Deletes the login `entry` names.
    pub fn delete(&self, entry: &Entry) -> Result<(), Problem> {
        let mut kept = self.kept();
        let Some(at) = kept.logins.iter().position(|login| login.id == entry.id) else {
            return Ok(());
        };
        let removed = kept.logins.remove(at);
        if let Err(problem) = self.write(&kept) {
            kept.logins.insert(at, removed);
            return Err(problem);
        }
        Ok(())
    }

    /// Adds the logins of a file another browser or password manager
    /// exported. A login kept already under the same name on the same
    /// origin is left as it is: see [`Imported`].
    pub fn import(&self, csv: &str) -> anyhow::Result<Imported> {
        let rows = exchange::read(csv)?;
        let mut imported = Imported {
            flavour: rows.flavour,
            refused: rows.refused,
            ..Imported::default()
        };
        let mut kept = self.kept();
        let before = kept.logins.len();
        for row in rows.logins {
            let saved = kept
                .logins
                .iter()
                .find(|login| login.origin == row.origin && login.username == row.username);
            match saved {
                Some(saved) if saved.password == row.password => imported.already_saved += 1,
                Some(_) => imported.differing += 1,
                None => {
                    kept.logins.push(Login {
                        id: new_id(),
                        origin: row.origin,
                        username: row.username,
                        password: row.password,
                    });
                    imported.added += 1;
                }
            }
        }
        if imported.added > 0
            && let Err(problem) = self.write(&kept)
        {
            kept.logins.truncate(before);
            anyhow::bail!("{problem}");
        }
        Ok(imported)
    }

    /// The origins older versions were told never to offer saving on.
    pub fn never_saved(&self) -> Vec<LoginOrigin> {
        self.kept().never_saved.clone()
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        // A thread that panicked while holding it left what it had: the
        // logins are still whole, as each change is one step.
        self.kept
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Writes `kept` to the file, in one step.
    fn write(&self, kept: &Kept) -> Result<(), Problem> {
        let Some((path, key)) = &self.file else {
            return Err(Problem::Refused(
                "The logins on this device can't be opened now.".into(),
            ));
        };
        let failed = |error: &dyn std::fmt::Display| Problem::Failed(error.to_string());
        let plain = zeroize::Zeroizing::new(serde_json::to_vec(kept).map_err(|e| failed(&e))?);
        let sealed = sealed::seal(key, HEADER, &plain).map_err(|e| failed(&e))?;
        crate::store::write_whole(path, &sealed).map_err(|e| failed(&e))
    }
}

/// The copies of the file set aside in `profile`, as it could not be read.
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

/// An id of 128 random bits, as hexadecimal digits.
fn new_id() -> String {
    let mut bytes = [0u8; 16];
    // Without randomness, the clock: ids need only differ within a file.
    if getrandom::fill(&mut bytes).is_err() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        bytes = now.to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

impl Manager for Local {
    fn id(&self) -> ManagerId {
        ManagerId::Local
    }

    fn list(&self) -> Result<Vec<Entry>, Problem> {
        Ok(self.kept().logins.iter().map(Login::entry).collect())
    }

    fn reveal(&self, entry: &Entry) -> Result<Revealed, Problem> {
        let kept = self.kept();
        let login = kept
            .logins
            .iter()
            .find(|login| login.id == entry.id)
            .ok_or_else(|| Problem::Refused("This login is no longer on this device.".into()))?;
        Ok(Revealed {
            username: login.username.clone(),
            password: login.password.clone(),
        })
    }

    fn one_time_code(&self, _entry: &Entry) -> Result<Secret, Problem> {
        Err(Problem::Refused(
            "No one-time codes are kept on this device.".into(),
        ))
    }

    fn create(&self, login: &NewLogin) -> Result<Entry, Problem> {
        let mut kept = self.kept();
        kept.logins.push(Login {
            id: new_id(),
            origin: login.origin.clone(),
            username: login.username.clone(),
            password: login.password.clone(),
        });
        if let Err(problem) = self.write(&kept) {
            kept.logins.pop();
            return Err(problem);
        }
        Ok(kept.logins.last().map(Login::entry).expect("just pushed"))
    }

    fn set_password(&self, entry: &Entry, password: &Secret) -> Result<(), Problem> {
        let mut kept = self.kept();
        let at = kept
            .logins
            .iter()
            .position(|login| login.id == entry.id)
            .ok_or_else(|| Problem::Refused("This login is no longer on this device.".into()))?;
        let before = std::mem::replace(&mut kept.logins[at].password, password.clone());
        if let Err(problem) = self.write(&kept) {
            kept.logins[at].password = before;
            return Err(problem);
        }
        Ok(())
    }

    fn link(&self, _entry: &Entry) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sealed::tests::MemoryKeeper;

    fn login(username: &str, password: &str) -> NewLogin {
        NewLogin {
            origin: LoginOrigin::of("https://example.com/login").expect("an origin"),
            username: username.into(),
            password: Secret::new(password),
            tags: Vec::new(),
        }
    }

    #[test]
    fn importing_adds_what_is_new_and_keeps_what_is_saved() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let keeper = MemoryKeeper::default();
        let (local, _) = Local::open(&path, &keeper);
        local.create(&login("ada", "kept")).expect("saved");
        local.create(&login("bob", "same")).expect("saved");
        let imported = local
            .import(
                "name,url,username,password,note\n\
                 a,https://example.com,ada,other,\n\
                 b,https://example.com,bob,same,\n\
                 c,https://example.com,eve,new,\n\
                 d,,nobody,pw,\n",
            )
            .expect("imported");
        assert_eq!(
            imported,
            Imported {
                flavour: exchange::Flavour::Chrome,
                added: 1,
                already_saved: 1,
                differing: 1,
                refused: 1,
            }
        );
        assert!(imported.says().starts_with("Imported 1 login from Chrome."));
        let (again, _) = Local::open(&path, &keeper);
        let listed = again.list().expect("listed");
        assert_eq!(listed.len(), 3);
        let ada = listed
            .iter()
            .find(|entry| entry.username == "ada")
            .expect("ada");
        assert_eq!(
            again.reveal(ada).expect("revealed").password,
            Secret::new("kept")
        );
    }

    #[test]
    fn a_login_saved_is_listed_revealed_and_read_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let keeper = MemoryKeeper::default();
        let (local, _) = Local::open(&path, &keeper);
        let entry = local.create(&login("ada", "first")).expect("saved");
        assert_eq!(entry.manager, ManagerId::Local);
        assert_eq!(entry.title, "example.com");
        local
            .set_password(&entry, &Secret::new("second"))
            .expect("changed");

        let (again, opening) = Local::open(&path, &keeper);
        assert!(matches!(opening, Opening::Opened));
        let listed = again.list().expect("listed");
        assert_eq!(listed.len(), 1);
        let revealed = again.reveal(&listed[0]).expect("revealed");
        assert_eq!(revealed.username, "ada");
        assert_eq!(revealed.password, Secret::new("second"));

        again.delete(&listed[0]).expect("deleted");
        let (last, _) = Local::open(&path, &keeper);
        assert!(last.list().expect("listed").is_empty());
    }

    #[test]
    fn the_file_of_older_versions_is_read_and_its_logins_given_ids() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let keeper = MemoryKeeper::default();
        let key = sealed::key_from(&keeper).expect("a key");
        let older = br#"{"logins":[{"origin":"https://example.com","username":"ada","password":"pw"}],"never-saved":[]}"#;
        std::fs::write(&path, sealed::seal(&key, HEADER, older).expect("sealed")).expect("written");

        let (local, _) = Local::open(&path, &keeper);
        let listed = local.list().expect("listed");
        assert_eq!(listed.len(), 1);
        assert!(!listed[0].id.is_empty());
        assert_eq!(
            local.reveal(&listed[0]).expect("revealed").password,
            Secret::new("pw")
        );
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
    fn nothing_is_saved_without_the_key() {
        let folder = tempfile::tempdir().expect("a folder");
        let local = Local {
            file: None,
            kept: Mutex::new(Kept::default()),
        };
        let _ = folder;
        assert!(matches!(
            local.create(&login("ada", "pw")),
            Err(Problem::Refused(_))
        ));
        assert!(local.list().expect("listed").is_empty());
    }
}
