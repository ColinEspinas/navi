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
    one_time::OneTimeKey,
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
    /// The key of its one-time codes, as the user or the file gave it:
    /// checked with [`OneTimeKey::parse`] before it is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    one_time: Option<Secret>,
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

/// How many days a password made and not saved with a login is kept.
pub const DRAFT_DAYS: u64 = 30;
const DAY: u64 = 24 * 60 * 60;

/// A password made for a form that was not sent yet, as the file keeps it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct KeptDraft {
    id: String,
    origin: LoginOrigin,
    #[serde(default)]
    username: String,
    password: Secret,
    made: u64,
}

impl KeptDraft {
    fn shown(&self) -> Draft {
        Draft {
            id: self.id.clone(),
            origin: self.origin.clone(),
            username: self.username.clone(),
            made: self.made,
        }
    }
}

/// A password made for a form that was not sent yet, without the password:
/// see [`Local::keep_draft`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub id: String,
    pub origin: LoginOrigin,
    /// The name typed in the form by then, if any.
    pub username: String,
    /// When it was made, in seconds since 1970.
    pub made: u64,
}

/// Now, in seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// What the file keeps.
#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Kept {
    logins: Vec<Login>,
    /// The origins older versions were told never to offer saving on: kept
    /// as they were.
    never_saved: Vec<LoginOrigin>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drafts: Vec<KeptDraft>,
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
                        one_time: row.one_time,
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

    /// Changes the name, the password and the key of one-time codes of
    /// `entry` together, and gives it as it is then. A key is checked
    /// first: one Navi cannot make codes with is refused, and nothing is
    /// changed. `None` takes the key away.
    pub fn edit(
        &self,
        entry: &Entry,
        username: &str,
        password: &Secret,
        one_time: Option<&Secret>,
    ) -> Result<Entry, Problem> {
        if password.is_empty() {
            return Err(Problem::Refused("Enter a password.".into()));
        }
        let one_time = one_time.filter(|key| !key.expose().trim().is_empty());
        if let Some(key) = one_time {
            OneTimeKey::parse(key.expose()).map_err(|why| Problem::Refused(why.to_string()))?;
        }
        let mut kept = self.kept();
        let at = self.position(&kept, entry)?;
        let login = &mut kept.logins[at];
        let before = (
            std::mem::replace(&mut login.username, username.trim().to_string()),
            std::mem::replace(&mut login.password, password.clone()),
            std::mem::replace(
                &mut login.one_time,
                one_time.map(|key| Secret::new(key.expose().trim())),
            ),
        );
        if let Err(problem) = self.write(&kept) {
            let login = &mut kept.logins[at];
            (login.username, login.password, login.one_time) = before;
            return Err(problem);
        }
        Ok(kept.logins[at].entry())
    }

    /// Keeps `password`, made for a form of a page at `origin` that was not
    /// sent yet, with the name typed there by then. Made again for the same
    /// draft (`replacing`), it takes its place. The draft goes once let go
    /// ([`Local::forget_draft`]), or after [`DRAFT_DAYS`] days.
    pub fn keep_draft(
        &self,
        replacing: Option<&str>,
        origin: &LoginOrigin,
        username: &str,
        password: &Secret,
    ) -> Result<Draft, Problem> {
        if password.is_empty() {
            return Err(Problem::Refused("Enter a password.".into()));
        }
        let draft = KeptDraft {
            id: replacing.map_or_else(new_id, str::to_string),
            origin: origin.clone(),
            username: username.trim().to_string(),
            password: password.clone(),
            made: now(),
        };
        let shown = draft.shown();
        self.change_drafts(|drafts| {
            drafts.retain(|other| {
                other.id != draft.id
                    && draft.made.saturating_sub(other.made) < DRAFT_DAYS * DAY
                    && (other.origin != draft.origin || other.password != draft.password)
            });
            drafts.push(draft);
        })?;
        Ok(shown)
    }

    /// The passwords made and not saved with a login, the latest first.
    pub fn drafts(&self) -> Vec<Draft> {
        let now = now();
        let kept = self.kept();
        kept.drafts
            .iter()
            .rev()
            .filter(|draft| now.saturating_sub(draft.made) < DRAFT_DAYS * DAY)
            .map(KeptDraft::shown)
            .collect()
    }

    /// The password of the draft `id`.
    pub fn draft_password(&self, id: &str) -> Option<Secret> {
        let kept = self.kept();
        let draft = kept.drafts.iter().find(|draft| draft.id == id)?;
        Some(draft.password.clone())
    }

    /// Lets the draft `id` go.
    pub fn forget_draft(&self, id: &str) -> Result<(), Problem> {
        self.change_drafts(|drafts| drafts.retain(|draft| draft.id != id))
    }

    fn change_drafts(&self, change: impl FnOnce(&mut Vec<KeptDraft>)) -> Result<(), Problem> {
        let mut kept = self.kept();
        let before = kept.drafts.clone();
        change(&mut kept.drafts);
        if let Err(problem) = self.write(&kept) {
            kept.drafts = before;
            return Err(problem);
        }
        Ok(())
    }

    /// Whether `entry` has a key of one-time codes.
    pub fn has_one_time(&self, entry: &Entry) -> bool {
        self.kept()
            .logins
            .iter()
            .any(|login| login.id == entry.id && login.one_time.is_some())
    }

    /// The key of one-time codes of `entry`, as it was given: shown to the
    /// user who changes it.
    pub fn one_time_key(&self, entry: &Entry) -> Option<Secret> {
        let kept = self.kept();
        let login = kept.logins.iter().find(|login| login.id == entry.id)?;
        login.one_time.clone()
    }

    /// Every login on this device, as a file other browsers and password
    /// managers import: see [`exchange::write`]. It holds the passwords in
    /// the clear.
    pub fn export(&self) -> zeroize::Zeroizing<String> {
        let kept = self.kept();
        let mut logins: Vec<&Login> = kept.logins.iter().collect();
        logins.sort_by_key(|login| (login.origin.site(), login.username.to_lowercase()));
        exchange::write(logins.into_iter().map(|login| exchange::Written {
            origin: &login.origin,
            username: &login.username,
            password: &login.password,
            one_time: login.one_time.as_ref(),
        }))
    }

    fn position(&self, kept: &Kept, entry: &Entry) -> Result<usize, Problem> {
        kept.logins
            .iter()
            .position(|login| login.id == entry.id)
            .ok_or_else(|| Problem::Refused("This login is no longer on this device.".into()))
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

    fn one_time_code(&self, entry: &Entry) -> Result<Secret, Problem> {
        let key = self
            .one_time_key(entry)
            .ok_or_else(|| Problem::Refused("This login has no one-time code.".into()))?;
        let key =
            OneTimeKey::parse(key.expose()).map_err(|why| Problem::Failed(why.to_string()))?;
        Ok(key.code_now().0)
    }

    fn create(&self, login: &NewLogin) -> Result<Entry, Problem> {
        let mut kept = self.kept();
        kept.logins.push(Login {
            id: new_id(),
            origin: login.origin.clone(),
            username: login.username.clone(),
            password: login.password.clone(),
            one_time: None,
        });
        if let Err(problem) = self.write(&kept) {
            kept.logins.pop();
            return Err(problem);
        }
        Ok(kept.logins.last().map(Login::entry).expect("just pushed"))
    }

    fn set_password(&self, entry: &Entry, password: &Secret) -> Result<(), Problem> {
        let mut kept = self.kept();
        let at = self.position(&kept, entry)?;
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

    #[test]
    fn a_login_is_changed_whole_with_its_key_of_codes() {
        let keeper = MemoryKeeper::default();
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let (local, _) = Local::open(&path, &keeper);
        let entry = local.create(&login("ada", "old")).expect("saved");
        assert!(!local.has_one_time(&entry));
        assert!(local.one_time_code(&entry).is_err());

        // A key Navi cannot use changes nothing.
        let refused = local.edit(
            &entry,
            "ada",
            &Secret::new("new"),
            Some(&Secret::new("no key!")),
        );
        assert!(matches!(refused, Err(Problem::Refused(_))));
        assert_eq!(
            local.reveal(&entry).expect("revealed").password.expose(),
            "old"
        );

        let key = Secret::new(" JBSWY3DPEHPK3PXP ");
        let edited = local
            .edit(&entry, " ada@example.com ", &Secret::new("new"), Some(&key))
            .expect("edited");
        assert_eq!(edited.username, "ada@example.com");
        assert!(local.has_one_time(&entry));
        assert_eq!(
            local.one_time_code(&entry).expect("a code").expose().len(),
            6
        );

        // Read again from the file, it is as it was left.
        let (again, _) = Local::open(&path, &keeper);
        let revealed = again.reveal(&entry).expect("revealed");
        assert_eq!(
            (revealed.username.as_str(), revealed.password.expose()),
            ("ada@example.com", "new")
        );
        assert_eq!(
            again.one_time_key(&entry).expect("a key").expose(),
            "JBSWY3DPEHPK3PXP"
        );

        // An empty key takes it away.
        again
            .edit(&entry, "ada", &Secret::new("new"), Some(&Secret::new(" ")))
            .expect("edited");
        assert!(!again.has_one_time(&entry));
    }

    #[test]
    fn the_logins_exported_are_imported_again_whole() {
        let keeper = MemoryKeeper::default();
        let folder = tempfile::tempdir().expect("a folder");
        let (local, _) = Local::open(&folder.path().join(FILE), &keeper);
        let entry = local.create(&login("ada", "pw")).expect("saved");
        local
            .edit(
                &entry,
                "ada",
                &Secret::new("pw"),
                Some(&Secret::new("JBSWY3DPEHPK3PXP")),
            )
            .expect("edited");
        local.create(&login("bob", "other")).expect("saved");
        let file = local.export();

        let elsewhere = tempfile::tempdir().expect("a folder");
        let (other, _) = Local::open(&elsewhere.path().join(FILE), &MemoryKeeper::default());
        let imported = other.import(&file).expect("imported");
        assert_eq!(imported.added, 2);
        assert_eq!(imported.flavour, exchange::Flavour::Navi);
        let ada = other
            .list()
            .expect("listed")
            .into_iter()
            .find(|entry| entry.username == "ada")
            .expect("ada");
        assert!(other.has_one_time(&ada));
    }

    #[test]
    fn a_password_made_for_a_form_is_kept_until_it_is_let_go() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(FILE);
        let keeper = MemoryKeeper::default();
        let origin = LoginOrigin::of("https://example.com").expect("an origin");
        let (local, _) = Local::open(&path, &keeper);
        let draft = local
            .keep_draft(None, &origin, " ada ", &Secret::new("one"))
            .expect("kept");
        assert_eq!(draft.username, "ada");
        let again = local
            .keep_draft(Some(&draft.id), &origin, "ada", &Secret::new("two"))
            .expect("kept again");
        assert_eq!(again.id, draft.id);
        assert!(
            local.list().expect("a list").is_empty(),
            "it is no login yet"
        );

        let (local, _) = Local::open(&path, &keeper);
        assert_eq!(local.drafts(), vec![again]);
        assert_eq!(local.draft_password(&draft.id), Some(Secret::new("two")));
        local.forget_draft(&draft.id).expect("let go");
        let (local, _) = Local::open(&path, &keeper);
        assert!(local.drafts().is_empty());
    }
}
