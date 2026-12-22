//! The logins the browser keeps itself, on this device: a manager like
//! 1Password and Bitwarden to the rest of the browser, kept in a sealed file
//! of the profile (see [`crate::sealed`]) under a key the system keeps.
//!
//! The file is the one older versions kept their logins in, read as they
//! wrote it: the logins saved then are here. A file that could not be read
//! was set aside beside it, under a name of its own
//! (`passwords.vault.unreadable-…`): [`copies_set_aside`] finds them, for
//! the user to delete.
//!
//! A login holds the websites it is for, a note, and the passwords it had
//! before ([`Local::history`]). One deleted stays [`TRASH_DAYS`] days, to be
//! restored ([`Local::trash`]). A password made for a form that was not sent
//! yet is a [`Draft`]: kept as it is made, so that it is not lost if the
//! page goes, and let go once a login is saved with it.
//!
//! Every change is made on a copy, written, and only then taken in: one
//! that could not be written changes nothing.

use super::{
    LoginOrigin, Secret,
    exchange::{self, Imported},
    health::{self, Finding, Flaw, Question},
    manager::{Entry, Manager, ManagerId, NewLogin, Problem, Revealed},
    one_time::OneTimeKey,
};
use crate::sealed::{self, Key, KeyKeeper, Opening};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The file, in the profile.
pub const FILE: &str = "passwords.vault";
/// The name the system keeps the key under.
pub const SERVICE: &str = "Navi password store";
/// How many days a deleted login can be restored.
pub const TRASH_DAYS: u64 = 30;
/// How many days a password made and not saved with a login is kept.
pub const DRAFT_DAYS: u64 = 30;
/// How many earlier passwords a login keeps, the latest first.
pub const HISTORY_KEPT: usize = 20;
const DAY: u64 = 24 * 60 * 60;
const HEADER: &[u8; sealed::HEADER_LENGTH] = b"NAVIPW\x00\x01";

/// A login as the file keeps it. Times are in seconds since 1970; a login
/// older versions kept has none.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Login {
    /// Older versions gave none: one is drawn as the file is read.
    #[serde(default)]
    id: String,
    /// What the user called it: empty for one known by its site.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    title: String,
    /// The website it was saved on. It stays apart from the others, as
    /// older versions wrote it.
    origin: LoginOrigin,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    other_origins: Vec<LoginOrigin>,
    #[serde(default)]
    username: String,
    password: Secret,
    /// The key of its one-time codes, as the user or the file gave it:
    /// checked with [`OneTimeKey::parse`] before it is kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    one_time: Option<Secret>,
    #[serde(default, skip_serializing_if = "Secret::is_empty")]
    note: Secret,
    /// The passwords it had before, the latest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    history: Vec<Earlier>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    created: Option<u64>,
    /// When it was last filled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    used: Option<u64>,
    /// What was last answered about its password, for the password it has
    /// now: a new one is asked about anew.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    breach: Option<Breach>,
    /// What the user said to leave as it is, for the password it has now.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dismissed: Vec<Flaw>,
    /// When it was deleted, for one that can still be restored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    deleted: Option<u64>,
}

impl Login {
    fn new(origin: LoginOrigin, username: String, password: Secret, now: u64) -> Self {
        Self {
            id: new_id(),
            title: String::new(),
            origin,
            other_origins: Vec::new(),
            username,
            password,
            one_time: None,
            note: Secret::default(),
            history: Vec::new(),
            created: Some(now),
            used: None,
            breach: None,
            dismissed: Vec::new(),
            deleted: None,
        }
    }

    fn origins(&self) -> Vec<LoginOrigin> {
        let mut origins = vec![self.origin.clone()];
        origins.extend(self.other_origins.iter().cloned());
        origins
    }

    fn entry(&self) -> Entry {
        Entry {
            manager: ManagerId::Local,
            id: self.id.clone(),
            vault: None,
            title: if self.title.is_empty() {
                self.origin.site()
            } else {
                self.title.clone()
            },
            username: self.username.clone(),
            origins: self.origins(),
        }
    }

    /// Gives it `password`, and keeps the one it had.
    fn change_password(&mut self, password: Secret, now: u64) {
        if self.password == password {
            return;
        }
        let password = std::mem::replace(&mut self.password, password);
        self.history.insert(
            0,
            Earlier {
                password,
                until: now,
            },
        );
        self.history.truncate(HISTORY_KEPT);
        self.breach = None;
        self.dismissed.clear();
    }

    fn is_for(&self, origin: &LoginOrigin) -> bool {
        self.origin == *origin || self.other_origins.contains(origin)
    }
}

/// What the service of breaches answered about a password.
#[derive(Clone, Copy, Serialize, Deserialize)]
struct Breach {
    found: bool,
    /// When it answered, in seconds since 1970.
    asked: u64,
}

/// A password a login had before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Earlier {
    pub password: Secret,
    /// When another took its place, in seconds since 1970.
    pub until: u64,
}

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

/// A login deleted, that can be restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deleted {
    pub entry: Entry,
    /// The whole days left to restore it: 1 on the last.
    pub days_left: u64,
}

/// Everything a login holds that the user reads and changes, but for its
/// earlier passwords: what a form of the page is filled with, and gives back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Whole {
    /// What the user called it: empty for one known by its site.
    pub title: String,
    pub username: String,
    pub password: Secret,
    /// The websites it is for, the first the one it is shown under.
    pub origins: Vec<LoginOrigin>,
    /// The key of its one-time codes, as the site gave it.
    pub one_time: Option<Secret>,
    pub note: Secret,
}

impl Whole {
    /// What it is shown as: its name, or its site without one.
    pub fn shown_title(&self) -> String {
        if self.title.is_empty() {
            self.origins
                .first()
                .map(LoginOrigin::site)
                .unwrap_or_default()
        } else {
            self.title.clone()
        }
    }

    /// Takes the room off the ends of what was typed, and refuses what
    /// cannot be kept, saying why.
    fn checked(mut self) -> Result<Self, Problem> {
        let refused = |why: &str| Err(Problem::Refused(why.into()));
        if self.password.is_empty() {
            return refused("Enter a password.");
        }
        let mut origins: Vec<LoginOrigin> = Vec::new();
        for origin in self.origins {
            if !origins.contains(&origin) {
                origins.push(origin);
            }
        }
        if origins.is_empty() {
            return refused("Enter a website.");
        }
        self.origins = origins;
        self.one_time = self
            .one_time
            .map(|key| Secret::new(key.expose().trim()))
            .filter(|key| !key.is_empty());
        if let Some(key) = &self.one_time {
            OneTimeKey::parse(key.expose()).map_err(|why| Problem::Refused(why.to_string()))?;
        }
        self.username = self.username.trim().to_string();
        self.title = self.title.trim().to_string();
        // A login called as its site is one with no name of its own.
        if self.title == self.origins[0].site() {
            self.title.clear();
        }
        if self.note.expose().trim().is_empty() {
            self.note = Secret::default();
        }
        Ok(self)
    }
}

/// What the file keeps.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Kept {
    /// The deleted ones among them: see [`Login::deleted`].
    logins: Vec<Login>,
    /// The origins older versions were told never to offer saving on: kept
    /// as they were.
    never_saved: Vec<LoginOrigin>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    drafts: Vec<KeptDraft>,
}

impl Kept {
    fn live(&self) -> impl Iterator<Item = &Login> {
        self.logins.iter().filter(|login| login.deleted.is_none())
    }

    fn find(&self, entry: &Entry) -> Result<&Login, Problem> {
        self.live()
            .find(|login| login.id == entry.id)
            .ok_or_else(gone)
    }

    fn find_mut(&mut self, entry: &Entry) -> Result<&mut Login, Problem> {
        self.logins
            .iter_mut()
            .find(|login| login.id == entry.id && login.deleted.is_none())
            .ok_or_else(gone)
    }

    /// Lets go what was kept long enough by `now`. Says whether anything
    /// went.
    fn sweep(&mut self, now: u64) -> bool {
        let before = (self.logins.len(), self.drafts.len());
        self.logins.retain(|login| {
            login
                .deleted
                .is_none_or(|at| now.saturating_sub(at) < TRASH_DAYS * DAY)
        });
        self.drafts
            .retain(|draft| now.saturating_sub(draft.made) < DRAFT_DAYS * DAY);
        before != (self.logins.len(), self.drafts.len())
    }

    /// A login was saved for `origin` with `password`: the draft of it, if
    /// it was one, has done its work.
    fn settle(&mut self, origin: &LoginOrigin, password: &Secret) {
        self.drafts
            .retain(|draft| draft.origin != *origin || draft.password != *password);
    }
}

fn gone() -> Problem {
    Problem::Refused("This login is no longer on this device.".into())
}

/// Now, in seconds since 1970.
fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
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
        let swept = kept.sweep(now());
        let local = Self {
            file: key.map(|key| (path.to_path_buf(), key)),
            kept: Mutex::new(kept),
        };
        if swept && let Err(problem) = local.write(&local.kept()) {
            log::warn!("the logins deleted long ago are still in the file: {problem}");
        }
        (local, opening)
    }

    /// Makes `change` on a copy of what is kept, writes it, and takes it in
    /// once written.
    fn change<T>(
        &self,
        change: impl FnOnce(&mut Kept, u64) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let mut kept = self.kept();
        let mut changed = kept.clone();
        let now = now();
        changed.sweep(now);
        let made = change(&mut changed, now)?;
        self.write(&changed)?;
        *kept = changed;
        Ok(made)
    }

    /// Deletes the login `entry` names: it goes to the trash, for
    /// [`TRASH_DAYS`] days.
    pub fn delete(&self, entry: &Entry) -> Result<(), Problem> {
        self.change(|kept, now| {
            if let Ok(login) = kept.find_mut(entry) {
                login.deleted = Some(now);
            }
            Ok(())
        })
    }

    /// The logins deleted, the last first.
    pub fn trash(&self) -> Vec<Deleted> {
        let now = now();
        let kept = self.kept();
        let mut deleted: Vec<(u64, Deleted)> = kept
            .logins
            .iter()
            .filter_map(|login| {
                let at = login.deleted?;
                let left = (TRASH_DAYS * DAY).checked_sub(now.saturating_sub(at))?;
                (left > 0).then(|| {
                    let deleted = Deleted {
                        entry: login.entry(),
                        days_left: left.div_ceil(DAY),
                    };
                    (at, deleted)
                })
            })
            .collect();
        deleted.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
        deleted.into_iter().map(|(_, deleted)| deleted).collect()
    }

    /// Brings `entry` back from the trash.
    pub fn restore(&self, entry: &Entry) -> Result<Entry, Problem> {
        self.change(|kept, _| {
            let login = kept
                .logins
                .iter_mut()
                .find(|login| login.id == entry.id)
                .ok_or_else(gone)?;
            login.deleted = None;
            Ok(login.entry())
        })
    }

    /// Takes the logins of `entries` that are in the trash out of the file,
    /// for good.
    pub fn delete_for_good(&self, entries: &[Entry]) -> Result<(), Problem> {
        self.change(|kept, _| {
            kept.logins.retain(|login| {
                login.deleted.is_none() || entries.iter().all(|entry| entry.id != login.id)
            });
            Ok(())
        })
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
        let adding = |kept: &mut Kept, now: u64| {
            for row in rows.logins {
                let saved = kept.live().find(|login| {
                    login.username == row.username
                        && row.origins.iter().any(|origin| login.is_for(origin))
                });
                match saved {
                    Some(saved) if saved.password == row.password => imported.already_saved += 1,
                    Some(_) => imported.differing += 1,
                    None => {
                        let mut origins = row.origins.into_iter();
                        let Some(origin) = origins.next() else {
                            continue;
                        };
                        let login = Login {
                            title: row.title,
                            other_origins: origins.collect(),
                            one_time: row.one_time,
                            note: row.note,
                            ..Login::new(origin, row.username, row.password, now)
                        };
                        kept.logins.push(login);
                        imported.added += 1;
                    }
                }
            }
            Ok(())
        };
        self.change(adding)
            .map_err(|problem| anyhow::anyhow!("{problem}"))?;
        Ok(imported)
    }

    /// Saves a login the user typed whole.
    pub fn add(&self, login: Whole) -> Result<Entry, Problem> {
        let login = login.checked()?;
        self.change(|kept, now| {
            let taken = kept.live().any(|saved| {
                saved.username == login.username
                    && login.origins.iter().any(|origin| saved.is_for(origin))
            });
            if taken {
                return Err(Problem::Refused(
                    "There is already a login with this username for this website.".into(),
                ));
            }
            let mut origins = login.origins.into_iter();
            // Checked to have one.
            let origin = origins.next().ok_or_else(gone)?;
            kept.settle(&origin, &login.password);
            let added = Login {
                title: login.title,
                other_origins: origins.collect(),
                one_time: login.one_time,
                note: login.note,
                ..Login::new(origin, login.username, login.password, now)
            };
            let entry = added.entry();
            kept.logins.push(added);
            Ok(entry)
        })
    }

    /// Everything `entry` holds, its password among it.
    pub fn whole(&self, entry: &Entry) -> Result<Whole, Problem> {
        let kept = self.kept();
        let login = kept.find(entry)?;
        Ok(Whole {
            title: login.title.clone(),
            username: login.username.clone(),
            password: login.password.clone(),
            origins: login.origins(),
            one_time: login.one_time.clone(),
            note: login.note.clone(),
        })
    }

    /// Changes all of `entry` together, and gives it as it is then. A new
    /// password sends the one before to [`Local::history`]. A key of codes
    /// is checked first: one codes cannot be made with is refused, and
    /// nothing is changed.
    pub fn edit(&self, entry: &Entry, to: Whole) -> Result<Entry, Problem> {
        let to = to.checked()?;
        self.change(|kept, now| {
            kept.settle(&to.origins[0], &to.password);
            let login = kept.find_mut(entry)?;
            login.change_password(to.password, now);
            login.title = to.title;
            login.username = to.username;
            login.one_time = to.one_time;
            login.note = to.note;
            let mut origins = to.origins.into_iter();
            login.origin = origins.next().ok_or_else(gone)?;
            login.other_origins = origins.collect();
            Ok(login.entry())
        })
    }

    /// The passwords `entry` had before, the latest first.
    pub fn history(&self, entry: &Entry) -> Vec<Earlier> {
        self.kept()
            .find(entry)
            .map(|login| login.history.clone())
            .unwrap_or_default()
    }

    /// Keeps `password`, made for a form of a page at `origin` that was not
    /// sent yet, with the name typed there by then. Made again for the same
    /// draft (`replacing`), it takes its place. The draft goes once a login
    /// is saved for the origin with that password ([`Manager::create`],
    /// [`Manager::set_password`], [`Local::add`]), or after [`DRAFT_DAYS`]
    /// days.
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
        self.change(|kept, now| {
            let draft = KeptDraft {
                id: replacing.map_or_else(new_id, str::to_string),
                origin: origin.clone(),
                username: username.trim().to_string(),
                password: password.clone(),
                made: now,
            };
            kept.drafts.retain(|other| other.id != draft.id);
            kept.settle(origin, password);
            let shown = draft.shown();
            kept.drafts.push(draft);
            Ok(shown)
        })
    }

    /// The passwords made and not saved with a login, the latest first.
    pub fn drafts(&self) -> Vec<Draft> {
        let kept = self.kept();
        kept.drafts.iter().rev().map(KeptDraft::shown).collect()
    }

    /// The password of the draft `id`.
    pub fn draft_password(&self, id: &str) -> Option<Secret> {
        let kept = self.kept();
        let draft = kept.drafts.iter().find(|draft| draft.id == id)?;
        Some(draft.password.clone())
    }

    /// Lets the draft `id` go.
    pub fn forget_draft(&self, id: &str) -> Result<(), Problem> {
        self.change(|kept, _| {
            kept.drafts.retain(|draft| draft.id != id);
            Ok(())
        })
    }

    /// What is wrong with the passwords kept here, by kind, then by site
    /// and name. Takes a while for many logins: called away from the window.
    pub fn health(&self) -> Vec<Finding> {
        let logins: Vec<Login> = self.kept().live().cloned().collect();
        let mut by_password: HashMap<&str, Vec<&Login>> = HashMap::new();
        for login in &logins {
            by_password
                .entry(login.password.expose())
                .or_default()
                .push(login);
        }
        let mut findings = Vec::new();
        for login in &logins {
            let origins = login.origins();
            let others = by_password[login.password.expose()]
                .iter()
                .filter(|other| {
                    other.id != login.id && !health::one_account(&origins, &other.origins())
                })
                .count();
            let has = |flaw| match flaw {
                Flaw::Breached => login.breach.is_some_and(|breach| breach.found),
                Flaw::Reused => others > 0,
                Flaw::Weak => health::is_weak(&login.password, &login.username, &login.origin),
            };
            for flaw in Flaw::ALL.into_iter().filter(|flaw| has(*flaw)) {
                findings.push(Finding {
                    entry: login.entry(),
                    flaw,
                    others: if flaw == Flaw::Reused { others } else { 0 },
                    dismissed: login.dismissed.contains(&flaw),
                });
            }
        }
        findings.sort_by_cached_key(|finding| {
            let entry = &finding.entry;
            (
                finding.flaw,
                entry.title.to_lowercase(),
                entry.username.to_lowercase(),
            )
        });
        findings
    }

    /// Leaves `flaw` of `entry` as it is, or not any more, until its
    /// password changes.
    pub fn dismiss(&self, entry: &Entry, flaw: Flaw, dismissed: bool) -> Result<(), Problem> {
        self.change(|kept, _| {
            let login = kept.find_mut(entry)?;
            login.dismissed.retain(|other| *other != flaw);
            if dismissed {
                login.dismissed.push(flaw);
            }
            Ok(())
        })
    }

    /// What to ask the service of breaches: about the passwords it was not
    /// asked about for [`health::ASKED_EVERY`].
    pub fn breach_questions(&self) -> Vec<Question> {
        let now = now();
        self.kept()
            .live()
            .filter(|login| {
                login
                    .breach
                    .is_none_or(|breach| now.saturating_sub(breach.asked) >= health::ASKED_EVERY)
            })
            .map(|login| Question::of(&login.id, &login.password))
            .collect()
    }

    /// Keeps what was answered to `questions`: whether each password was
    /// found. One that changed since is let be.
    pub fn answer_breaches(&self, answers: &[(Question, bool)]) -> Result<(), Problem> {
        if answers.is_empty() {
            return Ok(());
        }
        self.change(|kept, now| {
            for (question, found) in answers {
                let about = kept
                    .logins
                    .iter_mut()
                    .find(|login| login.id == question.id && question.is_about(&login.password));
                if let Some(login) = about {
                    login.breach = Some(Breach {
                        found: *found,
                        asked: now,
                    });
                }
            }
            Ok(())
        })
    }

    /// `entry` was filled now.
    pub fn mark_used(&self, entry: &Entry) -> Result<(), Problem> {
        self.change(|kept, now| {
            kept.find_mut(entry)?.used = Some(now);
            Ok(())
        })
    }

    /// When each login was last filled, by id, in seconds since 1970; one
    /// never filled is known by when it was saved.
    pub fn used(&self) -> HashMap<String, u64> {
        self.kept()
            .live()
            .filter_map(|login| Some((login.id.clone(), login.used.or(login.created)?)))
            .collect()
    }

    /// Whether `entry` has a key of one-time codes.
    pub fn has_one_time(&self, entry: &Entry) -> bool {
        self.kept()
            .find(entry)
            .is_ok_and(|login| login.one_time.is_some())
    }

    /// The key of one-time codes of `entry`, as it was given: shown to the
    /// user who changes it.
    pub fn one_time_key(&self, entry: &Entry) -> Option<Secret> {
        self.kept().find(entry).ok()?.one_time.clone()
    }

    /// Every login on this device, as a file other browsers and password
    /// managers import: see [`exchange::write`]. It holds the passwords in
    /// the clear.
    pub fn export(&self) -> zeroize::Zeroizing<String> {
        let kept = self.kept();
        let mut logins: Vec<&Login> = kept.live().collect();
        logins.sort_by_key(|login| (login.origin.site(), login.username.to_lowercase()));
        exchange::write(logins.into_iter().map(|login| exchange::Written {
            title: &login.title,
            origin: &login.origin,
            username: &login.username,
            password: &login.password,
            note: &login.note,
            one_time: login.one_time.as_ref(),
        }))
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
        Ok(self.kept().live().map(Login::entry).collect())
    }

    fn reveal(&self, entry: &Entry) -> Result<Revealed, Problem> {
        let kept = self.kept();
        let login = kept.find(entry)?;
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
        self.change(|kept, now| {
            kept.settle(&login.origin, &login.password);
            let saved = Login::new(
                login.origin.clone(),
                login.username.clone(),
                login.password.clone(),
                now,
            );
            let entry = saved.entry();
            kept.logins.push(saved);
            Ok(entry)
        })
    }

    fn set_password(&self, entry: &Entry, password: &Secret) -> Result<(), Problem> {
        self.change(|kept, now| {
            let login = kept.find_mut(entry)?;
            login.change_password(password.clone(), now);
            for origin in login.origins() {
                kept.settle(&origin, password);
            }
            Ok(())
        })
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

    fn whole(username: &str, password: &str, one_time: Secret) -> Whole {
        Whole {
            username: username.into(),
            password: Secret::new(password),
            origins: vec![LoginOrigin::of("https://example.com").expect("an origin")],
            one_time: Some(one_time),
            ..Whole::default()
        }
    }

    fn opened() -> (tempfile::TempDir, MemoryKeeper, Local) {
        let folder = tempfile::tempdir().expect("a folder");
        let keeper = MemoryKeeper::default();
        let (local, _) = Local::open(&folder.path().join(FILE), &keeper);
        (folder, keeper, local)
    }

    #[test]
    fn a_password_changed_goes_to_the_history_the_latest_first() {
        let (folder, keeper, local) = opened();
        let entry = local.create(&login("ada", "first")).expect("saved");
        for password in ["second", "second", "third"] {
            local
                .set_password(&entry, &Secret::new(password))
                .expect("changed");
        }
        let (again, _) = Local::open(&folder.path().join(FILE), &keeper);
        let history = again.history(&entry);
        let earlier: Vec<&str> = history
            .iter()
            .map(|earlier| earlier.password.expose())
            .collect();
        assert_eq!(earlier, ["second", "first"]);
        assert!(history.iter().all(|earlier| earlier.until > 0));

        for number in 0..HISTORY_KEPT + 5 {
            again
                .set_password(&entry, &Secret::new(format!("pw{number}")))
                .expect("changed");
        }
        assert_eq!(again.history(&entry).len(), HISTORY_KEPT);
    }

    #[test]
    fn a_login_deleted_can_be_restored_until_its_days_are_over() {
        let (folder, keeper, local) = opened();
        let path = folder.path().join(FILE);
        let entry = local.create(&login("ada", "pw")).expect("saved");
        local.delete(&entry).expect("deleted");
        assert!(local.list().expect("listed").is_empty());
        assert!(local.reveal(&entry).is_err());
        assert!(!local.export().contains("pw"));
        let trash = local.trash();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].days_left, TRASH_DAYS);

        let (again, _) = Local::open(&path, &keeper);
        again.restore(&trash[0].entry).expect("restored");
        assert_eq!(again.reveal(&entry).expect("revealed").username, "ada");
        assert!(again.trash().is_empty());

        // Its days over, it leaves the file as it is opened.
        again.delete(&entry).expect("deleted");
        again
            .change(|kept, now| {
                kept.logins[0].deleted = Some(now - TRASH_DAYS * DAY);
                Ok(())
            })
            .expect("changed");
        let (last, _) = Local::open(&path, &keeper);
        assert!(last.kept().logins.is_empty());
    }

    #[test]
    fn deleting_for_good_touches_the_trash_alone() {
        let (_folder, _keeper, local) = opened();
        let ada = local.create(&login("ada", "pw")).expect("saved");
        let bob = local.create(&login("bob", "pw")).expect("saved");
        local.delete(&ada).expect("deleted");
        local
            .delete_for_good(&[ada.clone(), bob.clone()])
            .expect("deleted");
        assert!(local.trash().is_empty());
        assert!(local.restore(&ada).is_err());
        assert_eq!(local.list().expect("listed"), [bob]);
    }

    #[test]
    fn a_draft_is_kept_until_a_login_is_saved_with_it() {
        let (folder, keeper, local) = opened();
        let origin = LoginOrigin::of("https://example.com").expect("an origin");
        let made = local
            .keep_draft(None, &origin, "", &Secret::new("made"))
            .expect("kept");
        let again = local
            .keep_draft(Some(&made.id), &origin, " ada ", &Secret::new("made again"))
            .expect("kept");
        assert_eq!(made.id, again.id);
        assert_eq!(again.username, "ada");

        let (local, _) = Local::open(&folder.path().join(FILE), &keeper);
        assert_eq!(local.drafts(), std::slice::from_ref(&again));
        assert_eq!(
            local.draft_password(&again.id),
            Some(Secret::new("made again"))
        );
        // It is no login: nothing offers it.
        assert!(local.list().expect("listed").is_empty());

        local.create(&login("ada", "another")).expect("saved");
        assert_eq!(local.drafts().len(), 1);
        local.create(&login("eve", "made again")).expect("saved");
        assert!(local.drafts().is_empty());

        let made = local
            .keep_draft(None, &origin, "", &Secret::new("x"))
            .expect("kept");
        local.forget_draft(&made.id).expect("forgotten");
        assert!(local.drafts().is_empty());
    }

    #[test]
    fn a_login_added_whole_is_kept_whole_and_once() {
        let (folder, keeper, local) = opened();
        let origin = |address: &str| LoginOrigin::of(address).expect("an origin");
        let typed = Whole {
            title: " Work ".into(),
            username: " ada ".into(),
            password: Secret::new("pw"),
            origins: vec![
                origin("https://example.com"),
                origin("https://example.net"),
                origin("https://example.com"),
            ],
            one_time: Some(Secret::new(" ")),
            note: Secret::new("a note\nof two lines"),
        };
        let entry = local.add(typed.clone()).expect("added");
        assert_eq!(entry.title, "Work");
        assert_eq!(entry.origins.len(), 2);
        let (again, _) = Local::open(&folder.path().join(FILE), &keeper);
        let kept = again.whole(&entry).expect("kept");
        assert_eq!(kept.note, typed.note);
        assert_eq!((kept.username.as_str(), kept.one_time), ("ada", None));

        assert!(matches!(again.add(typed), Err(Problem::Refused(_))));
        let nothing = Whole {
            password: Secret::new("pw"),
            ..Whole::default()
        };
        assert!(matches!(again.add(nothing), Err(Problem::Refused(_))));
        // Called as its site, it has no name of its own.
        let named = Whole {
            title: "example.org".into(),
            password: Secret::new("pw"),
            origins: vec![origin("https://www.example.org")],
            ..Whole::default()
        };
        let entry = again.add(named).expect("added");
        assert_eq!(again.whole(&entry).expect("kept").title, "");
    }

    #[test]
    fn the_flaws_of_the_passwords_are_found_and_dismissed_until_they_change() {
        let (folder, keeper, local) = opened();
        let strong = "xifbeg-4unrid-Kovwaq";
        let save = |address: &str, password: &str| {
            local
                .create(&NewLogin {
                    origin: LoginOrigin::of(address).expect("an origin"),
                    username: "ada".into(),
                    password: Secret::new(password),
                    tags: Vec::new(),
                })
                .expect("saved")
        };
        let one = save("https://one.example.com", strong);
        // Another host of the site, and a site of the same account: one login.
        save("https://two.example.com", strong);
        save("https://envato.com", "tezqim-9oxhul-Bavrod");
        save("https://codecanyon.net", "tezqim-9oxhul-Bavrod");
        assert!(local.health().is_empty());

        let org = save("https://example.org", strong);
        let weak = save("https://example.net", "azerty123");
        let shown = |local: &Local| -> Vec<(Flaw, String, usize, bool)> {
            local
                .health()
                .into_iter()
                .map(|found| (found.flaw, found.entry.title, found.others, found.dismissed))
                .collect()
        };
        assert_eq!(
            shown(&local),
            [
                (Flaw::Reused, "example.org".into(), 2, false),
                (Flaw::Reused, "one.example.com".into(), 1, false),
                (Flaw::Reused, "two.example.com".into(), 1, false),
                (Flaw::Weak, "example.net".into(), 0, false),
            ]
        );

        let questions = local.breach_questions();
        assert_eq!(questions.len(), 6);
        let answers: Vec<_> = questions
            .into_iter()
            .map(|question| {
                let found = question.id == weak.id;
                (question, found)
            })
            .collect();
        // Changed while it was asked about: the answer is not its own.
        local
            .set_password(&org, &Secret::new("another of its own 4729"))
            .expect("changed");
        local.answer_breaches(&answers).expect("answered");
        let left: Vec<String> = local
            .breach_questions()
            .into_iter()
            .map(|question| question.id)
            .collect();
        assert_eq!(left, [org.id]);
        local.dismiss(&weak, Flaw::Weak, true).expect("dismissed");

        let (again, _) = Local::open(&folder.path().join(FILE), &keeper);
        assert_eq!(
            shown(&again),
            [
                (Flaw::Breached, "example.net".into(), 0, false),
                (Flaw::Weak, "example.net".into(), 0, true),
            ]
        );
        again.dismiss(&weak, Flaw::Weak, false).expect("restored");
        assert!(!again.health()[1].dismissed);
        again.dismiss(&weak, Flaw::Weak, true).expect("dismissed");
        again
            .set_password(&weak, &Secret::new("azerty1234"))
            .expect("changed");
        assert_eq!(
            shown(&again),
            [(Flaw::Weak, "example.net".into(), 0, false)]
        );
        assert_eq!(again.reveal(&one).expect("revealed").username, "ada");
    }

    #[test]
    fn a_login_filled_is_known_by_when() {
        let (_folder, _keeper, local) = opened();
        let entry = local.create(&login("ada", "pw")).expect("saved");
        local
            .change(|kept, _| {
                kept.logins[0].created = Some(5);
                Ok(())
            })
            .expect("changed");
        assert_eq!(local.used()[&entry.id], 5);
        local.mark_used(&entry).expect("marked");
        assert!(local.used()[&entry.id] > 5);
    }

    #[test]
    fn a_change_that_cannot_be_written_changes_nothing() {
        let (folder, _keeper, local) = opened();
        let entry = local.create(&login("ada", "pw")).expect("saved");
        // A file where its folder was: nothing can be written there.
        let place = folder.path().to_path_buf();
        folder.close().expect("the folder goes");
        std::fs::write(&place, b"").expect("written");
        assert!(local.set_password(&entry, &Secret::new("new")).is_err());
        assert!(local.delete(&entry).is_err());
        assert_eq!(
            local.reveal(&entry).expect("revealed").password,
            Secret::new("pw")
        );
        assert!(local.history(&entry).is_empty());
        std::fs::remove_file(&place).expect("removed");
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
        let refused = local.edit(&entry, whole("ada", "new", Secret::new("no key!")));
        assert!(matches!(refused, Err(Problem::Refused(_))));
        assert_eq!(
            local.reveal(&entry).expect("revealed").password.expose(),
            "old"
        );

        let key = Secret::new(" JBSWY3DPEHPK3PXP ");
        let edited = local
            .edit(&entry, whole(" ada@example.com ", "new", key.clone()))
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
            .edit(&entry, whole("ada", "new", Secret::new(" ")))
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
            .edit(&entry, whole("ada", "pw", Secret::new("JBSWY3DPEHPK3PXP")))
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
}
