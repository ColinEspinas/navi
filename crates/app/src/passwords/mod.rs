//! The passwords of the browser, as its windows use them: those of the
//! password managers the user connected, 1Password and Bitwarden, through
//! their tools (see [`browser_core::passwords`]). The browser keeps no
//! password: in memory it keeps what each manager listed, without
//! passwords, and asks for the one the user chose as it fills it.
//!
//! Nothing runs as the browser starts. A manager is asked the first time
//! the user goes into a login field, or opens the passwords page: 1Password
//! then has its app ask the user to approve the browser. Bitwarden is
//! unlocked with the master password on the passwords page; the session
//! key it gives is kept in memory until the user locks it or quits, and
//! Bitwarden is fetched from its server again every few minutes meanwhile.
//!
//! Mods never reach any of it: nothing here is given to them.

pub mod old_key;
pub mod runner;

use browser_core::{
    passwords::{
        Filled, LoginOrigin, Secret,
        bitwarden::{self, Bitwarden, Status},
        legacy::{self, Moved, OldStore, Unreadable},
        manager::{
            self, Entry, Manager, ManagerId, NewLogin, Offered, Problem, Revealed, Runner, Vault,
        },
        one_password::{Account, OnePassword},
    },
    settings::PasswordManagers,
};
use gpui::{AsyncApp, Context, EventEmitter, Task, WeakEntity};
use old_key::OldKey;
use runner::SystemRunner;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// How often Bitwarden is fetched from its server again, while unlocked.
const SYNC_EVERY: Duration = Duration::from_secs(10 * 60);
/// The tag of the logins moved from older versions, in 1Password.
const MOVED_TAG: &str = "Navi";

/// Where a manager stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// The user has not connected it.
    Off,
    /// Connected, and not asked yet.
    Waiting,
    /// Being asked.
    Busy,
    /// Its logins are listed.
    Ready,
    /// It did not answer, for this.
    Problem(Problem),
}

/// A manager, as the browser has it.
pub struct Side {
    pub state: State,
    /// What it listed, without passwords: kept while it is asked again.
    pub entries: Vec<Entry>,
    /// Counts what it was asked: an answer to an older ask is let go.
    asked: u64,
}

impl Side {
    fn new(connected: bool) -> Self {
        Self {
            state: if connected {
                State::Waiting
            } else {
                State::Off
            },
            entries: Vec::new(),
            asked: 0,
        }
    }

    /// Whether it is locked, or its approval ran out: the user unlocks it.
    pub fn is_locked(&self) -> bool {
        matches!(
            self.state,
            State::Problem(Problem::Locked | Problem::SignedOut | Problem::AppClosed)
        )
    }
}

/// Something asked of the tools for the passwords page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Loading<T> {
    NotAsked,
    Asking,
    Ready(T),
    Failed(Problem),
}

/// Where the logins of older versions stand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LegacyState {
    /// There is no file of them.
    None,
    /// There is one, not read yet.
    Unread,
    Reading,
    /// Read: its logins can be moved.
    Readable,
    /// It cannot be read: it can only be deleted.
    Unreadable(Unreadable),
    /// Its logins are being moved to this manager.
    Moving(ManagerId),
    /// It was deleted, after its logins were moved or not.
    Deleted,
}

/// The logins of older versions, and the copies of their file set aside.
pub struct Legacy {
    pub state: LegacyState,
    old: Option<Arc<OldStore>>,
    /// What the last move came to, and where.
    pub moved: Option<(ManagerId, Moved)>,
    pub set_aside: Vec<PathBuf>,
}

impl Legacy {
    /// How many logins the file holds, once read.
    pub fn count(&self) -> usize {
        self.old.as_ref().map_or(0, |old| old.logins.len())
    }
}

/// What to offer the user who signed in to a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Offer {
    Nothing,
    /// To save the login, in one of these.
    Save(Vec<ManagerId>),
    /// To give the login kept under the same name the new password.
    Update(Entry),
}

/// What the browser is asked to change in the settings.
pub enum PasswordsEvent {
    /// Never offer saving on these origins: older versions kept them.
    NeverSave(Vec<LoginOrigin>),
}

pub struct Passwords {
    runner: Arc<dyn Runner>,
    profile: PathBuf,
    for_trying: bool,
    /// The managers the user connected, as the settings say.
    chosen: PasswordManagers,
    one_password: Side,
    bitwarden: Side,
    /// The accounts of the 1Password app, and the vaults of each.
    accounts: Loading<Vec<Account>>,
    vaults: HashMap<String, Loading<Vec<Vault>>>,
    /// Bitwarden's session key: in memory alone.
    session: Option<Arc<Secret>>,
    /// Bitwarden's account, as it last said.
    bitwarden_account: Option<bitwarden::Standing>,
    filled: Filled,
    legacy: Legacy,
    /// Fetches Bitwarden again now and then, while it is unlocked.
    syncing: Option<Task<()>>,
}

impl EventEmitter<PasswordsEvent> for Passwords {}

impl Passwords {
    /// The passwords of the profile in `profile`, with the managers
    /// `managers` connected. Nothing is run yet.
    pub fn open(profile: &Path, for_trying: bool, managers: PasswordManagers) -> Self {
        let legacy_file = profile.join(legacy::FILE);
        Self {
            runner: Arc::new(SystemRunner),
            profile: profile.to_path_buf(),
            for_trying,
            one_password: Side::new(managers.one_password.is_some()),
            bitwarden: Side::new(managers.bitwarden),
            chosen: managers,
            accounts: Loading::NotAsked,
            vaults: HashMap::new(),
            session: None,
            bitwarden_account: None,
            filled: Filled::new(),
            legacy: Legacy {
                state: if legacy_file.is_file() {
                    LegacyState::Unread
                } else {
                    LegacyState::None
                },
                old: None,
                moved: None,
                set_aside: legacy::copies_set_aside(profile),
            },
            syncing: None,
        }
    }

    pub fn side(&self, id: ManagerId) -> &Side {
        match id {
            ManagerId::OnePassword => &self.one_password,
            ManagerId::Bitwarden => &self.bitwarden,
        }
    }

    fn side_mut(&mut self, id: ManagerId) -> &mut Side {
        match id {
            ManagerId::OnePassword => &mut self.one_password,
            ManagerId::Bitwarden => &mut self.bitwarden,
        }
    }

    pub fn is_connected(&self, id: ManagerId) -> bool {
        match id {
            ManagerId::OnePassword => self.chosen.one_password.is_some(),
            ManagerId::Bitwarden => self.chosen.bitwarden,
        }
    }

    pub fn accounts(&self) -> &Loading<Vec<Account>> {
        &self.accounts
    }

    pub fn vaults(&self, account: &str) -> &Loading<Vec<Vault>> {
        self.vaults.get(account).unwrap_or(&Loading::NotAsked)
    }

    pub fn bitwarden_account(&self) -> Option<&bitwarden::Standing> {
        self.bitwarden_account.as_ref()
    }

    pub fn legacy(&self) -> &Legacy {
        &self.legacy
    }

    /// The manager `id`, as it can be asked now: `None` for 1Password
    /// before an account is chosen.
    fn manager(&self, id: ManagerId) -> Option<Arc<dyn Manager>> {
        match id {
            ManagerId::OnePassword => {
                let place = self.chosen.one_password.as_ref()?;
                Some(Arc::new(OnePassword::new(
                    self.runner.clone(),
                    &place.account,
                    &place.vault,
                )))
            }
            ManagerId::Bitwarden => Some(Arc::new(self.bitwarden_with(self.session.clone()))),
        }
    }

    fn bitwarden_with(&self, session: Option<Arc<Secret>>) -> Bitwarden {
        let server = self
            .bitwarden_account
            .as_ref()
            .and_then(|account| account.server.clone());
        Bitwarden::new(self.runner.clone(), session, server)
    }

    /// Where `id` saves, as the user knows it: `1Password · Private`.
    pub fn destination(&self, id: ManagerId) -> String {
        let vault = match (id, &self.chosen.one_password) {
            (ManagerId::OnePassword, Some(place)) => self.vault_name(&place.account, &place.vault),
            _ => None,
        };
        match vault {
            Some(vault) => format!("{} · {vault}", id.name()),
            None => id.name().to_string(),
        }
    }

    fn vault_name(&self, account: &str, vault: &str) -> Option<String> {
        let listed = match self.vaults(account) {
            Loading::Ready(vaults) => vaults.iter().find(|listed| listed.id == vault),
            _ => None,
        };
        let named = listed.or_else(|| {
            self.one_password
                .entries
                .iter()
                .filter_map(|entry| entry.vault.as_ref())
                .find(|listed| listed.id == vault)
        });
        named
            .map(|vault| vault.name.clone())
            .filter(|name| !name.is_empty())
    }

    /// Takes in the managers the settings connect, and asks those newly
    /// connected.
    pub fn follow(&mut self, managers: PasswordManagers, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.chosen, managers);
        if before.one_password != self.chosen.one_password {
            self.one_password = Side {
                asked: self.one_password.asked + 1,
                ..Side::new(self.chosen.one_password.is_some())
            };
            self.filled.forget(ManagerId::OnePassword);
            self.ask(ManagerId::OnePassword, cx);
        }
        if before.bitwarden != self.chosen.bitwarden {
            if !self.chosen.bitwarden {
                self.lock_bitwarden(cx);
            }
            self.bitwarden = Side {
                asked: self.bitwarden.asked + 1,
                ..Side::new(self.chosen.bitwarden)
            };
            self.ask(ManagerId::Bitwarden, cx);
        }
        cx.notify();
    }

    /// Asks the managers connected and not asked yet: the user went into a
    /// login field, or opened the passwords page.
    pub fn wake(&mut self, cx: &mut Context<Self>) {
        for id in ManagerId::ALL {
            if self.side(id).state == State::Waiting {
                self.ask(id, cx);
            }
        }
    }

    /// Asks `id` again: what the user does to unlock it, or to retry.
    pub fn ask(&mut self, id: ManagerId, cx: &mut Context<Self>) {
        if !self.is_connected(id) {
            return;
        }
        match id {
            ManagerId::OnePassword => {
                let Some(manager) = self.manager(id) else {
                    return;
                };
                self.answer(id, cx, move || (manager.list(), None));
            }
            ManagerId::Bitwarden => {
                let bitwarden = self.bitwarden_with(self.session.clone());
                self.answer(id, cx, move || {
                    let standing = match bitwarden.status() {
                        Ok(standing) => standing,
                        Err(problem) => return (Err(problem), None),
                    };
                    let listed = match standing.status {
                        Status::SignedOut => Err(Problem::SignedOut),
                        Status::Locked => Err(Problem::Locked),
                        Status::Unlocked => bitwarden.list(),
                    };
                    (listed, Some(standing))
                });
            }
        }
    }

    /// Runs `asking` away from the window, and takes in what it listed.
    fn answer(
        &mut self,
        id: ManagerId,
        cx: &mut Context<Self>,
        asking: impl FnOnce() -> (Result<Vec<Entry>, Problem>, Option<bitwarden::Standing>)
        + Send
        + 'static,
    ) {
        let side = self.side_mut(id);
        side.asked += 1;
        side.state = State::Busy;
        let asked = side.asked;
        cx.notify();
        let answer = cx.background_executor().spawn(async move { asking() });
        cx.spawn(async move |passwords, cx| {
            let (listed, standing) = answer.await;
            let _ = passwords.update(cx, |passwords, cx| {
                if passwords.side(id).asked != asked {
                    return;
                }
                if standing.is_some() {
                    passwords.bitwarden_account = standing;
                }
                passwords.listed(id, listed, cx);
            });
        })
        .detach();
    }

    /// Takes in what `id` listed, or why it did not.
    fn listed(
        &mut self,
        id: ManagerId,
        listed: Result<Vec<Entry>, Problem>,
        cx: &mut Context<Self>,
    ) {
        match listed {
            Ok(entries) => {
                log::info!("{} listed {} logins", id.name(), entries.len());
                let side = self.side_mut(id);
                side.entries = entries;
                side.state = State::Ready;
            }
            Err(problem) => {
                log::info!("{} did not list its logins: {problem}", id.name());
                self.failed(id, problem);
            }
        }
        cx.notify();
    }

    /// `id` answered `problem`: a manager locked again forgets what it
    /// listed, and Bitwarden its session.
    fn failed(&mut self, id: ManagerId, problem: Problem) {
        let locked = matches!(
            problem,
            Problem::Locked | Problem::SignedOut | Problem::NotInstalled | Problem::NotSetUp
        );
        if locked {
            if id == ManagerId::Bitwarden {
                self.session = None;
                self.syncing = None;
            }
            self.filled.forget(id);
            self.side_mut(id).entries.clear();
        }
        let side = self.side_mut(id);
        side.state = State::Problem(problem);
    }

    /// Unlocks Bitwarden with the master password, or signs in to the
    /// account of `email` with it. It is wiped once the tool has it.
    pub fn unlock_bitwarden(
        &mut self,
        email: Option<String>,
        password: Secret,
        cx: &mut Context<Self>,
    ) {
        if !self.chosen.bitwarden {
            return;
        }
        let bitwarden = self.bitwarden_with(None);
        let runner = self.runner.clone();
        let side = &mut self.bitwarden;
        side.asked += 1;
        side.state = State::Busy;
        let asked = side.asked;
        cx.notify();
        let unlocking = cx.background_executor().spawn(async move {
            let session = match &email {
                Some(email) => bitwarden.sign_in(email, password)?,
                None => bitwarden.unlock(password)?,
            };
            let session = Arc::new(session);
            let standing = bitwarden.status().ok();
            let server = standing
                .as_ref()
                .and_then(|standing| standing.server.clone());
            let unlocked = Bitwarden::new(runner, Some(session.clone()), server);
            if let Err(problem) = unlocked.sync() {
                log::warn!("Bitwarden could not be fetched from its server: {problem}");
            }
            let entries = unlocked.list();
            Ok::<_, Problem>((session, standing, entries))
        });
        cx.spawn(async move |passwords, cx| {
            let unlocked = unlocking.await;
            let _ = passwords.update(cx, |passwords, cx| {
                if passwords.bitwarden.asked != asked {
                    return;
                }
                match unlocked {
                    Ok((session, standing, entries)) => {
                        passwords.session = Some(session);
                        if standing.is_some() {
                            passwords.bitwarden_account = standing;
                        }
                        passwords.keep_syncing(cx);
                        passwords.listed(ManagerId::Bitwarden, entries, cx);
                    }
                    Err(problem) => {
                        log::info!("Bitwarden was not unlocked: {problem}");
                        passwords.failed(ManagerId::Bitwarden, problem);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Fetches Bitwarden from its server again now and then, and lists it
    /// again, while it stays unlocked.
    fn keep_syncing(&mut self, cx: &mut Context<Self>) {
        self.syncing = Some(cx.spawn(async move |passwords, cx| {
            loop {
                cx.background_executor().timer(SYNC_EVERY).await;
                let synced = passwords.update(cx, |passwords, cx| {
                    let session = passwords.session.clone()?;
                    let bitwarden = passwords.bitwarden_with(Some(session));
                    if passwords.bitwarden.state != State::Ready {
                        return Some(());
                    }
                    passwords.answer(ManagerId::Bitwarden, cx, move || {
                        if let Err(problem) = bitwarden.sync() {
                            log::warn!("Bitwarden could not be fetched from its server: {problem}");
                        }
                        (bitwarden.list(), None)
                    });
                    Some(())
                });
                if !matches!(synced, Ok(Some(()))) {
                    break;
                }
            }
        }));
    }

    /// Locks Bitwarden: its session is forgotten, and the tool told.
    pub fn lock_bitwarden(&mut self, cx: &mut Context<Self>) {
        self.syncing = None;
        self.filled.forget(ManagerId::Bitwarden);
        let Some(session) = self.session.take() else {
            return;
        };
        let bitwarden = self.bitwarden_with(Some(session));
        cx.background_executor()
            .spawn(async move {
                if let Err(problem) = bitwarden.lock() {
                    log::warn!("Bitwarden could not be locked: {problem}");
                }
            })
            .detach();
        if self.chosen.bitwarden {
            self.bitwarden.entries.clear();
            self.bitwarden.asked += 1;
            self.bitwarden.state = State::Problem(Problem::Locked);
        }
        cx.notify();
    }

    /// Lists the accounts of the 1Password app, for the user to choose.
    pub fn load_accounts(&mut self, cx: &mut Context<Self>) {
        self.accounts = Loading::Asking;
        cx.notify();
        let runner = self.runner.clone();
        let task = cx
            .background_executor()
            .spawn(async move { OnePassword::accounts(runner.as_ref()) });
        cx.spawn(async move |passwords, cx| {
            let accounts = task.await;
            let _ = passwords.update(cx, |passwords, cx| {
                passwords.accounts = match accounts {
                    Ok(accounts) if accounts.is_empty() => Loading::Failed(Problem::NotSetUp),
                    Ok(accounts) => Loading::Ready(accounts),
                    Err(problem) => Loading::Failed(problem),
                };
                cx.notify();
            });
        })
        .detach();
    }

    /// Lists the vaults of `account`: the 1Password app asks the user to
    /// approve the browser.
    pub fn load_vaults(&mut self, account: &str, cx: &mut Context<Self>) {
        self.vaults.insert(account.to_string(), Loading::Asking);
        cx.notify();
        let runner = self.runner.clone();
        let account = account.to_string();
        let asked = account.clone();
        let task = cx
            .background_executor()
            .spawn(async move { OnePassword::vaults(runner.as_ref(), &asked) });
        cx.spawn(async move |passwords, cx| {
            let vaults = task.await;
            let _ = passwords.update(cx, |passwords, cx| {
                let loaded = match vaults {
                    Ok(vaults) => Loading::Ready(vaults),
                    Err(problem) => Loading::Failed(problem),
                };
                passwords.vaults.insert(account, loaded);
                cx.notify();
            });
        })
        .detach();
    }

    /// The logins listed, of every manager, by site and name.
    pub fn entries(&self) -> Vec<&Entry> {
        let mut entries: Vec<&Entry> = ManagerId::ALL
            .iter()
            .flat_map(|id| &self.side(*id).entries)
            .collect();
        entries.sort_by_cached_key(|entry| (entry.site(), entry.username.to_lowercase()));
        entries
    }

    /// What the managers have for a page at `page`, and those of them that
    /// are locked, for the user to unlock.
    pub fn offered(&self, page: &LoginOrigin) -> (Vec<Offered>, Vec<ManagerId>) {
        let offered = manager::offered(
            ManagerId::ALL.iter().flat_map(|id| &self.side(*id).entries),
            page,
        );
        let locked = ManagerId::ALL
            .into_iter()
            .filter(|id| self.is_connected(*id) && self.side(*id).is_locked())
            .collect();
        (offered, locked)
    }

    /// The address that opens `entry` in its manager.
    pub fn link(&self, entry: &Entry) -> Option<String> {
        self.manager(entry.manager)?.link(entry)
    }

    /// Asks the manager of `entry` for its name and password, away from the
    /// window.
    pub fn reveal(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Task<Result<Revealed, Problem>> {
        let Some(manager) = self.manager(entry.manager) else {
            return Task::ready(Err(Problem::Failed("1Password is not connected".into())));
        };
        let id = entry.manager;
        let entry = entry.clone();
        let task = cx
            .background_executor()
            .spawn(async move { manager.reveal(&entry) });
        self.heard(id, task, cx)
    }

    /// Takes in what `task` answers of `id`: a manager that says it is
    /// locked is shown so.
    fn heard<T: 'static>(
        &self,
        id: ManagerId,
        task: Task<Result<T, Problem>>,
        cx: &mut Context<Self>,
    ) -> Task<Result<T, Problem>> {
        cx.spawn(
            async move |passwords: WeakEntity<Self>, cx: &mut AsyncApp| {
                let answer = task.await;
                if let Err(problem) = &answer
                    && matches!(
                        problem,
                        Problem::Locked | Problem::SignedOut | Problem::AppClosed
                    )
                {
                    let problem = problem.clone();
                    let _ = passwords.update(cx, |passwords, cx| {
                        passwords.failed(id, problem);
                        cx.notify();
                    });
                }
                answer
            },
        )
    }

    /// `entry` was filled on a page at `origin` with these: the user who
    /// signs in with them is offered nothing.
    pub fn remember_filled(
        &mut self,
        entry: &Entry,
        origin: &LoginOrigin,
        username: &str,
        password: &Secret,
    ) {
        self.filled.remember(entry, origin, username, password);
    }

    /// What to offer the user who signed in to a page at `origin` with
    /// `username` and `password`. A manager that has a login under that
    /// name is asked for its password, to tell whether it changed: the
    /// browser compares, and drops it.
    pub fn offer(
        &mut self,
        origin: &LoginOrigin,
        username: &str,
        password: Secret,
        cx: &mut Context<Self>,
    ) -> Task<Offer> {
        let destinations: Vec<ManagerId> = ManagerId::ALL
            .into_iter()
            .filter(|id| self.is_connected(*id))
            .filter(|id| {
                !matches!(
                    self.side(*id).state,
                    State::Problem(Problem::NotInstalled | Problem::NotSetUp)
                )
            })
            .collect();
        if destinations.is_empty()
            || password.is_empty()
            || self
                .filled
                .find(origin, username, password.expose())
                .is_some()
        {
            return Task::ready(Offer::Nothing);
        }
        let kept = ManagerId::ALL
            .iter()
            .flat_map(|id| &self.side(*id).entries)
            .find(|entry| {
                entry.username == username
                    && entry.matching(origin) == browser_core::passwords::origin::Match::Exact
            })
            .cloned();
        let Some(kept) = kept else {
            return Task::ready(Offer::Save(destinations));
        };
        let revealing = self.reveal(&kept, cx);
        cx.spawn(async move |_, _| {
            match revealing.await {
                Ok(revealed) if revealed.password == password => Offer::Nothing,
                Ok(_) => Offer::Update(kept),
                // It cannot be told whether the password changed: nothing
                // is offered rather than a second login under the name.
                Err(problem) => {
                    log::info!("a login was not compared with the one signed in with: {problem}");
                    Offer::Nothing
                }
            }
        })
    }

    /// Saves a login in `to`, away from the window.
    pub fn save(
        &mut self,
        to: ManagerId,
        origin: &LoginOrigin,
        username: &str,
        password: Secret,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Problem>> {
        let Some(manager) = self.manager(to) else {
            return Task::ready(Err(Problem::Failed(format!(
                "{} is not connected",
                to.name()
            ))));
        };
        let login = NewLogin {
            origin: origin.clone(),
            username: username.to_string(),
            password,
            tags: Vec::new(),
        };
        let task = cx
            .background_executor()
            .spawn(async move { manager.create(&login) });
        let created = self.heard(to, task, cx);
        cx.spawn(async move |passwords, cx| {
            let entry = created.await?;
            let _ = passwords.update(cx, |passwords, cx| {
                passwords.side_mut(to).entries.push(entry);
                cx.notify();
            });
            Ok(())
        })
    }

    /// Gives `entry` the new `password`, away from the window.
    pub fn update(
        &mut self,
        entry: &Entry,
        password: Secret,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Problem>> {
        let Some(manager) = self.manager(entry.manager) else {
            return Task::ready(Err(Problem::Failed(format!(
                "{} is not connected",
                entry.manager.name()
            ))));
        };
        let entry = entry.clone();
        let id = entry.manager;
        let task = cx
            .background_executor()
            .spawn(async move { manager.set_password(&entry, &password) });
        self.heard(id, task, cx)
    }

    /// Reads the logins of older versions, away from the window, if there
    /// is a file of them not read yet.
    pub fn read_legacy(&mut self, cx: &mut Context<Self>) {
        if self.legacy.state != LegacyState::Unread {
            return;
        }
        self.legacy.state = LegacyState::Reading;
        let file = self.profile.join(legacy::FILE);
        let key = OldKey::new(&self.profile, self.for_trying);
        let task = cx.background_executor().spawn(async move {
            let read = std::fs::read(&file).map_err(|_| Unreadable::NotAStore)?;
            let key = key.read();
            legacy::read(&read, key.as_ref().map(|key| key.as_str()))
        });
        cx.spawn(async move |passwords, cx| {
            let read = task.await;
            let _ = passwords.update(cx, |passwords, cx| {
                match read {
                    Ok(old) => {
                        log::info!("older versions kept {} logins", old.logins.len());
                        passwords.legacy.old = Some(Arc::new(old));
                        passwords.legacy.state = LegacyState::Readable;
                    }
                    Err(why) => {
                        log::warn!("the logins of older versions cannot be read: {why}");
                        passwords.legacy.state = LegacyState::Unreadable(why);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Moves the logins of older versions into `to`, which must have listed
    /// its own. Once every one is there, their file is deleted, and the key
    /// the system kept for it.
    pub fn move_legacy(&mut self, to: ManagerId, cx: &mut Context<Self>) {
        let Some(old) = self.legacy.old.clone() else {
            return;
        };
        let (Some(manager), State::Ready) = (self.manager(to), &self.side(to).state) else {
            return;
        };
        self.legacy.state = LegacyState::Moving(to);
        cx.notify();
        let entries = self.side(to).entries.clone();
        let task = cx
            .background_executor()
            .spawn(async move { legacy::move_into(manager.as_ref(), &old, &entries, MOVED_TAG) });
        cx.spawn(async move |passwords, cx| {
            let moved = task.await;
            let _ = passwords.update(cx, |passwords, cx| {
                log::info!(
                    "{} logins moved to {}, {} there already, {} failed",
                    moved.moved,
                    to.name(),
                    moved.there_already,
                    moved.failed.len()
                );
                let done = moved.failed.is_empty();
                passwords.legacy.moved = Some((to, moved));
                passwords.legacy.state = LegacyState::Readable;
                if done {
                    passwords.delete_legacy(cx);
                }
                passwords.ask(to, cx);
            });
        })
        .detach();
    }

    /// Deletes the file of the logins of older versions, and the key the
    /// system kept for it. The sites never saved on go to the settings.
    pub fn delete_legacy(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = &self.legacy.old
            && !old.never_saved.is_empty()
        {
            cx.emit(PasswordsEvent::NeverSave(old.never_saved.clone()));
        }
        self.legacy.old = None;
        self.legacy.state = LegacyState::Deleted;
        cx.notify();
        let file = self.profile.join(legacy::FILE);
        let key = OldKey::new(&self.profile, self.for_trying);
        cx.background_executor()
            .spawn(async move {
                if let Err(error) = std::fs::remove_file(&file)
                    && error.kind() != std::io::ErrorKind::NotFound
                {
                    log::error!("{} could not be deleted: {error}", file.display());
                }
                if !key.delete() {
                    log::error!("the key older versions had the system keep could not be deleted");
                }
            })
            .detach();
    }

    /// Deletes the copies older versions set aside of a file they could not
    /// read.
    pub fn delete_set_aside(&mut self, cx: &mut Context<Self>) {
        for copy in std::mem::take(&mut self.legacy.set_aside) {
            if let Err(error) = std::fs::remove_file(&copy) {
                log::error!("{} could not be deleted: {error}", copy.display());
            }
        }
        self.legacy.set_aside = legacy::copies_set_aside(&self.profile);
        cx.notify();
    }
}

/// What went wrong with `manager`, in a few words for the user.
pub fn told(manager: ManagerId, problem: &Problem) -> String {
    let name = manager.name();
    match problem {
        Problem::NotInstalled => format!("Install the {name} command-line tool first"),
        Problem::NotSetUp => "Turn on CLI integration in 1Password".to_string(),
        Problem::AppClosed => format!("Open the {name} app"),
        Problem::SignedOut => format!("Sign in to {name} first"),
        Problem::Locked => format!("{name} is locked"),
        Problem::NeedsTerminal => "Finish signing in with bw login in a terminal".to_string(),
        Problem::WrongPassword => "Wrong master password".to_string(),
        Problem::Refused(why) => why.clone(),
        Problem::Failed(why) => format!("{name} said: {why}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_is_told_without_the_browser_as_its_subject() {
        for problem in [
            Problem::NotInstalled,
            Problem::NotSetUp,
            Problem::AppClosed,
            Problem::SignedOut,
            Problem::Locked,
            Problem::NeedsTerminal,
            Problem::WrongPassword,
            Problem::Failed("Not found.".into()),
        ] {
            for manager in ManagerId::ALL {
                let said = told(manager, &problem);
                assert!(!said.contains("Navi"), "{said}");
                assert!(!said.is_empty());
            }
        }
        assert_eq!(
            told(ManagerId::Bitwarden, &Problem::Locked),
            "Bitwarden is locked"
        );
    }
}
