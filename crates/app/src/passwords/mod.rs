//! The passwords of the browser, as its windows use them: the store of the
//! profile, opened with the key the system keeps, and the password managers
//! the user turned on, read through their tools. Every window offers what
//! they have through one seam, [`PasswordSource`].
//!
//! Mods never reach any of it: nothing here is given to them.

pub mod key_keeper;
pub mod managers;
pub mod user_check;

use anyhow::Result;
use browser_core::{
    passwords::{
        LoginId, LoginOrigin, Offer, Opening, PasswordStore, Saved, SavedLogin, Secret,
        exchange::Imported,
        source::{Giving, Offered, PasswordSource, SourceId},
    },
    settings::PasswordManagers,
    store::seconds_now,
};
use gpui::{Context, Task};
use key_keeper::SystemKeeper;
use managers::{Manager, Standing};
use std::path::Path;

pub struct Passwords {
    store: PasswordStore,
    /// How the store stood when it was opened: the settings say when its
    /// file was set aside, or when it could not be opened.
    opening: Opening,
    bitwarden: Manager,
    one_password: Manager,
}

impl Passwords {
    /// Opens the store of the profile in `profile`.
    pub fn open(
        profile: &Path,
        for_trying: bool,
        managers: PasswordManagers,
        cx: &mut Context<Self>,
    ) -> Self {
        let keeper = SystemKeeper::new(profile, for_trying);
        let (store, opening) =
            PasswordStore::open(&profile.join(browser_core::passwords::FILE), &keeper);
        match &opening {
            Opening::Opened => log::info!("the password store holds {} logins", store.len()),
            Opening::SetAside { kept_at, why } => log::error!(
                "the password store could not be read ({why}): it was kept at {} and a new one started",
                kept_at.display()
            ),
            Opening::Unavailable(_) => {}
        }
        let mut passwords = Self {
            store,
            opening,
            bitwarden: Manager::new(SourceId::Bitwarden),
            one_password: Manager::new(SourceId::OnePassword),
        };
        passwords.follow(managers, cx);
        passwords
    }

    pub fn store(&self) -> &PasswordStore {
        &self.store
    }

    pub fn opening(&self) -> &Opening {
        &self.opening
    }

    pub fn manager(&self, id: SourceId) -> Option<&Manager> {
        match id {
            SourceId::Bitwarden => Some(&self.bitwarden),
            SourceId::OnePassword => Some(&self.one_password),
            SourceId::Navi => None,
        }
    }

    fn manager_mut(&mut self, id: SourceId) -> Option<&mut Manager> {
        match id {
            SourceId::Bitwarden => Some(&mut self.bitwarden),
            SourceId::OnePassword => Some(&mut self.one_password),
            SourceId::Navi => None,
        }
    }

    /// The sources that are on: the store, then the managers read.
    fn sources(&self) -> impl Iterator<Item = &dyn PasswordSource> {
        let managers = [&self.bitwarden, &self.one_password]
            .into_iter()
            .filter_map(|manager| manager.listed.as_ref())
            .map(|listed| listed as &dyn PasswordSource);
        std::iter::once(&self.store as &dyn PasswordSource).chain(managers)
    }

    /// What every source on has for a page at `page`: those kept for its
    /// origin first, then those kept for the rest of its site.
    pub fn offered(&self, page: &LoginOrigin) -> Vec<Offered> {
        let all: Vec<Offered> = self
            .sources()
            .flat_map(|source| source.offered(page))
            .collect();
        let (exact, same_site): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|offered| !offered.same_site);
        exact.into_iter().chain(same_site).collect()
    }

    /// The name and password of `offered`, for a page at `page`.
    pub fn give(&self, offered: &Offered, page: &LoginOrigin) -> Giving {
        match self.sources().find(|source| source.id() == offered.source) {
            Some(source) => source.give(&offered.key, page),
            None => Giving::Now(Err(anyhow::anyhow!(
                "{} is no longer read",
                offered.source.name()
            ))),
        }
    }

    pub fn offer(&self, origin: &LoginOrigin, username: &str, password: &str) -> Offer {
        self.store.offer(origin, username, password)
    }

    pub fn save(
        &mut self,
        origin: &LoginOrigin,
        username: &str,
        password: Secret,
        cx: &mut Context<Self>,
    ) -> Result<Saved> {
        let saved = self.store.save(origin, username, password, seconds_now());
        cx.notify();
        saved
    }

    pub fn update(
        &mut self,
        id: LoginId,
        username: &str,
        password: Secret,
        cx: &mut Context<Self>,
    ) -> Result<bool> {
        let updated = self.store.update(id, username, password, seconds_now());
        cx.notify();
        updated
    }

    pub fn remove(&mut self, id: LoginId, cx: &mut Context<Self>) -> Result<Option<SavedLogin>> {
        let removed = self.store.remove(id);
        cx.notify();
        removed
    }

    pub fn set_never_saved(
        &mut self,
        origin: &LoginOrigin,
        never: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let set = self.store.set_never_saved(origin, never);
        cx.notify();
        set
    }

    pub fn import(&mut self, csv: &str, cx: &mut Context<Self>) -> Result<Imported> {
        let imported = self.store.import(csv, seconds_now());
        cx.notify();
        imported
    }

    /// Turns the managers on and off as `managers` says, and reads those
    /// turned on.
    pub fn follow(&mut self, managers: PasswordManagers, cx: &mut Context<Self>) {
        for (id, on) in [
            (SourceId::Bitwarden, managers.bitwarden),
            (SourceId::OnePassword, managers.one_password),
        ] {
            let Some(manager) = self.manager_mut(id) else {
                continue;
            };
            let was_on = manager.listed.is_some()
                || !matches!(manager.standing, Standing::Off | Standing::NotInstalled);
            if on && !was_on {
                self.read(id, cx);
            } else if !on {
                manager.turn_off();
            }
        }
        cx.notify();
    }

    /// The session `bw unlock` printed, which the user gave: kept in memory
    /// alone. Bitwarden is read again with it.
    pub fn set_bitwarden_session(&mut self, session: Secret, cx: &mut Context<Self>) {
        self.bitwarden.set_session(Some(session));
        self.read(SourceId::Bitwarden, cx);
    }

    /// Reads a manager again, away from the window.
    pub fn read(&mut self, id: SourceId, cx: &mut Context<Self>) {
        let Some(manager) = self.manager_mut(id) else {
            return;
        };
        let Some(reading) = manager.reading() else {
            return;
        };
        manager.standing = Standing::Reading;
        cx.notify();
        let read = cx.background_executor().spawn(async move { reading() });
        cx.spawn(async move |passwords, cx| {
            let read = read.await;
            let _ = passwords.update(cx, |passwords, cx| {
                let Some(manager) = passwords.manager_mut(id) else {
                    return;
                };
                // Turned off while it was read.
                if manager.standing != Standing::Reading {
                    return;
                }
                match read {
                    Ok(listed) => {
                        manager.standing = Standing::Read(listed.logins.len());
                        manager.listed = Some(listed);
                    }
                    Err(standing) => {
                        if let Standing::Failed(why) = &standing {
                            log::warn!("{} could not be read: {why}", id.name());
                        }
                        manager.standing = standing;
                        manager.listed = None;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Has a source give the password of `offered`, away from the window when
/// it takes time.
pub fn given(giving: Giving, cx: &mut gpui::App) -> Task<Result<(String, Secret)>> {
    match giving {
        Giving::Now(given) => Task::ready(given),
        Giving::Later(ask) => cx.background_executor().spawn(async move { ask() }),
    }
}
