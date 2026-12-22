//! The passwords of the browser, as its windows use them: those kept on
//! this device, and those of the password managers the user connected,
//! 1Password and Bitwarden, through their tools (see
//! [`browser_core::passwords`]). In memory the browser keeps what each
//! listed, without passwords, and asks for the one the user chose as it
//! fills it.
//!
//! Nothing runs as the browser starts. The logins on this device are opened,
//! and a manager asked, the first time the user goes into a login field, or
//! opens the passwords page: 1Password
//! then has its app ask the user to approve the browser. The user signs in
//! to a manager, or unlocks it, in a dialog of the passwords page; the
//! session its tool gives is kept in memory until the user locks it or
//! quits, and Bitwarden is fetched from its server again every few minutes
//! meanwhile.
//!
//! Mods never reach any of it: nothing here is given to them.

mod asking;
mod presence;
pub mod runner;

use browser_core::{
    passwords::{
        Filled, LoginOrigin, Secret,
        bitwarden::{self, Bitwarden, Status},
        exchange::Imported,
        health::{Finding, Flaw},
        local::{self, Deleted, Draft, Earlier, Local, Whole},
        manager::{
            self, Entry, Manager, ManagerId, NewLogin, Offered, Problem, Revealed, Runner, Vault,
        },
        one_password::OnePassword,
    },
    settings::PasswordManagers,
};
use gpui::{AsyncApp, Context, EventEmitter, Task, WeakEntity};
use presence::Presence;
use runner::SystemRunner;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

/// How often Bitwarden is fetched from its server again, while unlocked.
const SYNC_EVERY: Duration = Duration::from_secs(10 * 60);

/// How many logins a form that names no one is compared with: each is asked
/// of its manager.
const MOST_COMPARED: usize = 5;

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
    /// Never offer saving on these origins: the logins on this device kept
    /// them, as older versions were told.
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
    local: Side,
    /// The logins on this device, once opened.
    local_store: Option<Arc<Local>>,
    /// The vaults of each account of 1Password, as the user chose among them.
    vaults: HashMap<String, Vec<Vault>>,
    /// Bitwarden's session key: in memory alone.
    session: Option<Arc<Secret>>,
    /// 1Password's session token, when the user signed in in the browser
    /// rather than through the 1Password app: in memory alone.
    one_password_session: Option<Arc<Secret>>,
    /// Whether the tool of each manager is on this computer, once looked.
    installed: HashMap<ManagerId, bool>,
    /// Bitwarden's account, as it last said.
    bitwarden_account: Option<bitwarden::Standing>,
    filled: Filled,
    /// The copies of the file of the logins on this device set aside, as
    /// it could not be read.
    set_aside: Vec<PathBuf>,
    /// Whether the user confirmed lately that it is them.
    presence: Presence,
    /// What is wrong with the passwords on this device, once looked at:
    /// `None` until the passwords page was opened.
    findings: Option<Vec<Finding>>,
    /// Counts the times they were looked at: an older look is let go.
    looks: u64,
    /// The service of breaches is being asked.
    asking_breaches: bool,
    /// It did not answer about every password the last time.
    breaches_unknown: bool,
    /// Fetches Bitwarden again now and then, while it is unlocked.
    syncing: Option<Task<()>>,
}

impl EventEmitter<PasswordsEvent> for Passwords {}

impl Passwords {
    /// The passwords of the profile in `profile`, with the managers
    /// `managers` connected. Nothing is run yet.
    pub fn open(profile: &Path, for_trying: bool, managers: PasswordManagers) -> Self {
        Self {
            runner: Arc::new(SystemRunner),
            profile: profile.to_path_buf(),
            for_trying,
            one_password: Side::new(managers.one_password.is_some()),
            bitwarden: Side::new(managers.bitwarden),
            local: Side::new(true),
            local_store: None,
            chosen: managers,
            vaults: HashMap::new(),
            session: None,
            one_password_session: None,
            installed: HashMap::new(),
            bitwarden_account: None,
            filled: Filled::new(),
            set_aside: local::copies_set_aside(profile),
            presence: Presence::default(),
            findings: None,
            looks: 0,
            asking_breaches: false,
            breaches_unknown: false,
            syncing: None,
        }
    }

    /// The system confirmed that it is the user: passwords are shown and
    /// copied without asking again for a while.
    pub fn confirm_presence(&mut self) {
        self.presence.confirm();
    }

    /// Asks again the next time.
    pub fn forget_presence(&mut self) {
        self.presence.forget();
    }

    /// Whether the user confirmed lately that it is them.
    pub fn is_present(&self) -> bool {
        self.presence.holds()
    }

    /// What is wrong with the passwords on this device: `None` until looked
    /// at.
    pub fn findings(&self) -> Option<&[Finding]> {
        self.findings.as_deref()
    }

    /// Whether the service of breaches is being asked.
    pub fn is_asking_breaches(&self) -> bool {
        self.asking_breaches
    }

    /// Whether the service of breaches could not be asked about every
    /// password.
    pub fn breaches_unknown(&self) -> bool {
        self.breaches_unknown
    }

    /// Looks at the passwords on this device, away from the window: nothing
    /// is asked of the web.
    pub fn look_at_health(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.local_store.clone() else {
            return;
        };
        self.looks += 1;
        let look = self.looks;
        let looking = cx
            .background_executor()
            .spawn(async move { store.health() });
        cx.spawn(async move |passwords, cx| {
            let findings = looking.await;
            let _ = passwords.update(cx, |passwords, cx| {
                if passwords.looks == look {
                    passwords.findings = Some(findings);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Asks the service of breaches about the passwords on this device it
    /// was not asked about lately, then looks at them.
    pub fn ask_breaches(&mut self, engine: Rc<engine::Engine>, cx: &mut Context<Self>) {
        let Some(store) = self.local_store.clone() else {
            return;
        };
        if self.asking_breaches {
            return;
        }
        self.asking_breaches = true;
        self.breaches_unknown = false;
        cx.notify();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |passwords, cx| {
            // Hashed away from the window.
            let questions = executor
                .spawn({
                    let store = store.clone();
                    async move { store.breach_questions() }
                })
                .await;
            let asked = questions.len();
            let answers = asking::breaches(engine, executor.clone(), questions).await;
            let unknown = answers.len() < asked;
            let kept = executor
                .spawn(async move { store.answer_breaches(&answers) })
                .await;
            if let Err(problem) = kept {
                log::warn!("what is known of breaches was not kept: {problem}");
            }
            let _ = passwords.update(cx, |passwords, cx| {
                passwords.asking_breaches = false;
                passwords.breaches_unknown = unknown;
                passwords.look_at_health(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Leaves `flaw` of `entry` as it is, or not any more.
    pub fn dismiss_flaw(
        &mut self,
        entry: &Entry,
        flaw: Flaw,
        dismissed: bool,
        cx: &mut Context<Self>,
    ) {
        let entry = entry.clone();
        self.change_local(cx, move |store| store.dismiss(&entry, flaw, dismissed))
            .detach();
    }

    /// The page to open for the user to change their password on `origin`.
    pub fn change_page(
        &self,
        engine: Rc<engine::Engine>,
        origin: LoginOrigin,
        cx: &mut Context<Self>,
    ) -> Task<String> {
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, _| asking::change_page(engine, executor, origin).await)
    }

    /// The managers a login on this device can be moved to now.
    pub fn movable_to(&self) -> Vec<ManagerId> {
        ManagerId::TOOLS
            .into_iter()
            .filter(|id| self.side(*id).state == State::Ready)
            .collect()
    }

    /// Saves all of `entry`, one of the logins on this device, in `to`,
    /// then deletes it here: it stays in the trash. Nothing is deleted when
    /// it could not be saved there.
    pub fn move_local(
        &mut self,
        entry: &Entry,
        to: ManagerId,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Problem>> {
        let (whole, manager) = match (self.whole_local(entry), self.manager(to)) {
            (Ok(whole), Some(manager)) => (whole, manager),
            (Err(problem), _) => return Task::ready(Err(problem)),
            (_, None) => return Task::ready(Err(Problem::NotSetUp)),
        };
        let task = cx
            .background_executor()
            .spawn(async move { manager.take_in(&whole) });
        let saved = self.heard(to, task, cx);
        let entry = entry.clone();
        cx.spawn(async move |passwords, cx| {
            let made = saved.await?;
            let deleting = passwords.update(cx, |passwords, cx| {
                passwords.side_mut(to).entries.push(made);
                passwords.delete_local(&entry, cx)
            });
            match deleting {
                Ok(deleting) => deleting.await,
                Err(_) => Ok(()),
            }
        })
    }

    pub fn side(&self, id: ManagerId) -> &Side {
        match id {
            ManagerId::OnePassword => &self.one_password,
            ManagerId::Bitwarden => &self.bitwarden,
            ManagerId::Local => &self.local,
        }
    }

    fn side_mut(&mut self, id: ManagerId) -> &mut Side {
        match id {
            ManagerId::OnePassword => &mut self.one_password,
            ManagerId::Bitwarden => &mut self.bitwarden,
            ManagerId::Local => &mut self.local,
        }
    }

    pub fn is_connected(&self, id: ManagerId) -> bool {
        match id {
            ManagerId::OnePassword => self.chosen.one_password.is_some(),
            ManagerId::Bitwarden => self.chosen.bitwarden,
            ManagerId::Local => true,
        }
    }

    /// What runs the managers' tools.
    pub fn runner(&self) -> Arc<dyn Runner> {
        self.runner.clone()
    }

    /// Whether the tool of `id` is on this computer: `None` until looked.
    pub fn installed(&self, id: ManagerId) -> Option<bool> {
        self.installed.get(&id).copied()
    }

    /// Looks whether the tools of the managers are on this computer, away
    /// from the window.
    pub fn look_for_tools(&mut self, cx: &mut Context<Self>) {
        let runner = self.runner.clone();
        let looking = cx
            .background_executor()
            .spawn(async move { ManagerId::TOOLS.map(|id| (id, runner.installed(id))) });
        cx.spawn(async move |passwords, cx| {
            let found = looking.await;
            let _ = passwords.update(cx, |passwords, cx| {
                passwords.installed.extend(found);
                cx.notify();
            });
        })
        .detach();
    }

    /// Bitwarden as it can be asked before it is unlocked: for the user to
    /// sign in to it, or unlock it.
    pub fn locked_bitwarden(&self) -> Bitwarden {
        self.bitwarden_with(None)
    }

    /// The account of 1Password the browser works in, once connected.
    pub fn one_password_account(&self) -> Option<&str> {
        self.chosen
            .one_password
            .as_ref()
            .map(|place| place.account.as_str())
    }

    /// The user signed in to `id`, or unlocked it: `session` is what its
    /// tool gave, none when the 1Password app approves each run. A manager
    /// already connected is asked again; one being connected is asked once
    /// the settings connect it. `vaults` are those of the account of
    /// 1Password the user chose among.
    pub fn signed_in(
        &mut self,
        id: ManagerId,
        session: Option<Secret>,
        vaults: Option<(String, Vec<Vault>)>,
        cx: &mut Context<Self>,
    ) {
        let session = session.map(Arc::new);
        match id {
            ManagerId::OnePassword => self.one_password_session = session,
            ManagerId::Bitwarden => {
                self.session = session;
                self.keep_syncing(cx);
            }
            ManagerId::Local => {}
        }
        if let Some((account, vaults)) = vaults {
            self.vaults.insert(account, vaults);
        }
        self.installed.insert(id, true);
        if self.is_connected(id) {
            self.ask(id, cx);
        }
        cx.notify();
    }

    pub fn bitwarden_account(&self) -> Option<&bitwarden::Standing> {
        self.bitwarden_account.as_ref()
    }

    /// The copies of the file of the logins on this device set aside.
    pub fn set_aside(&self) -> &[PathBuf] {
        &self.set_aside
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
                    self.one_password_session.clone(),
                )))
            }
            ManagerId::Bitwarden => Some(Arc::new(self.bitwarden_with(self.session.clone()))),
            ManagerId::Local => self
                .local_store
                .clone()
                .map(|store| store as Arc<dyn Manager>),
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
        let listed = self
            .vaults
            .get(account)
            .and_then(|vaults| vaults.iter().find(|listed| listed.id == vault));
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
            if self.chosen.one_password.is_none() {
                self.one_password_session = None;
            }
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
            ManagerId::Local => match self.local_store.clone() {
                Some(store) => self.answer(id, cx, move || (store.list(), None)),
                None => self.open_local(cx),
            },
        }
    }

    /// Opens the logins on this device, away from the window: the system
    /// may ask the user to let the browser read their key. Then lists them.
    fn open_local(&mut self, cx: &mut Context<Self>) {
        if self.local.state == State::Busy {
            return;
        }
        self.local.state = State::Busy;
        cx.notify();
        let path = self.profile.join(local::FILE);
        let keeper = crate::autofill::key_keeper::SystemKeeper::of(
            local::SERVICE,
            "logins on this device",
            &self.profile,
            self.for_trying,
        );
        let opening = cx
            .background_executor()
            .spawn(async move { Local::open(&path, &keeper) });
        cx.spawn(async move |passwords, cx| {
            let (store, opening) = opening.await;
            let _ = passwords.update(cx, |passwords, cx| {
                if let browser_core::sealed::Opening::Unavailable(_) = opening {
                    passwords.failed(
                        ManagerId::Local,
                        Problem::Refused("The logins on this device can't be opened now.".into()),
                    );
                    cx.notify();
                    return;
                }
                let never_saved = store.never_saved();
                if !never_saved.is_empty() {
                    cx.emit(PasswordsEvent::NeverSave(never_saved));
                }
                let store = Arc::new(store);
                passwords.local_store = Some(store.clone());
                passwords.set_aside = local::copies_set_aside(&passwords.profile);
                passwords.listed(ManagerId::Local, store.list(), cx);
            });
        })
        .detach();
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
            match id {
                ManagerId::Bitwarden => {
                    self.session = None;
                    self.syncing = None;
                }
                ManagerId::OnePassword => self.one_password_session = None,
                ManagerId::Local => {}
            }
            self.filled.forget(id);
            self.side_mut(id).entries.clear();
        }
        let side = self.side_mut(id);
        side.state = State::Problem(problem);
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
            return Task::ready(Err(Problem::Failed(format!(
                "{} is not connected",
                entry.manager.name()
            ))));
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

    /// `entry` was filled now: the page lists the logins used last first.
    /// Known for the logins on this device alone.
    pub fn used_now(&mut self, entry: &Entry, cx: &mut Context<Self>) {
        if let (ManagerId::Local, Some(store)) = (entry.manager, self.local_store.clone()) {
            let entry = entry.clone();
            cx.background_executor()
                .spawn(async move {
                    if let Err(problem) = store.mark_used(&entry) {
                        log::warn!("when a login was used was not kept: {problem}");
                    }
                })
                .detach();
        }
    }

    /// What to offer the user who signed in to a page at `origin` with
    /// `username` and `password`. A manager that has a login under that
    /// name is asked for its password, to tell whether it changed: the
    /// browser compares, and drops it. `current` is the password it takes the
    /// place of, in a form that changes it.
    ///
    /// A form that names no one is most often one to change a password, or
    /// to give it again. The login it is about is the one that has the
    /// current password, then the one last filled there, then the only one
    /// there is. When none is known it is offered as a new login, whose name
    /// the user gives: better than changing the wrong one.
    pub fn offer(
        &mut self,
        origin: &LoginOrigin,
        username: &str,
        password: Secret,
        current: Option<Secret>,
        cx: &mut Context<Self>,
    ) -> Task<Offer> {
        let destinations: Vec<ManagerId> = ManagerId::ALL
            .into_iter()
            .filter(|id| self.is_connected(*id))
            .filter(|id| match &self.side(*id).state {
                State::Problem(Problem::NotInstalled | Problem::NotSetUp) => false,
                // The logins on this device could not be opened: nothing
                // can be saved there this run.
                State::Problem(_) => *id != ManagerId::Local,
                _ => true,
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
        let last = self.filled.last_on(origin).cloned();
        let mut about: Vec<Entry> = ManagerId::ALL
            .iter()
            .flat_map(|id| &self.side(*id).entries)
            .filter(|entry| {
                (username.is_empty() || entry.username == username)
                    && entry.matching(origin) == browser_core::passwords::origin::Match::Exact
            })
            .cloned()
            .collect();
        if username.is_empty() {
            about.retain(|entry| Some(entry) != last.as_ref());
            let known = last.is_some() || about.len() == 1;
            about.splice(0..0, last);
            about.truncate(MOST_COMPARED);
            return self.offer_nameless(about, known, destinations, password, current, cx);
        }
        let Some(kept) = about.into_iter().next() else {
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

    /// [`Passwords::offer`], for a form that names no one: `about` are the
    /// logins it may be about, the likeliest first, and `known` says that
    /// the first is it when no password tells.
    fn offer_nameless(
        &mut self,
        about: Vec<Entry>,
        known: bool,
        destinations: Vec<ManagerId>,
        password: Secret,
        current: Option<Secret>,
        cx: &mut Context<Self>,
    ) -> Task<Offer> {
        cx.spawn(
            async move |passwords: WeakEntity<Self>, cx: &mut AsyncApp| {
                let mut unread = false;
                for entry in &about {
                    let Ok(revealing) =
                        passwords.update(cx, |passwords, cx| passwords.reveal(entry, cx))
                    else {
                        return Offer::Nothing;
                    };
                    match revealing.await {
                        Ok(revealed) if revealed.password == password => return Offer::Nothing,
                        Ok(revealed) if Some(&revealed.password) == current.as_ref() => {
                            return Offer::Update(entry.clone());
                        }
                        Ok(_) => {}
                        Err(problem) => {
                            log::info!("a login was not compared with the one sent: {problem}");
                            unread = true;
                        }
                    }
                }
                match about.into_iter().next() {
                    Some(_) if unread => Offer::Nothing,
                    Some(entry) if known => Offer::Update(entry),
                    _ => Offer::Save(destinations),
                }
            },
        )
    }

    /// Whether a password made for a form can be kept: the logins on this
    /// device are open.
    pub fn keeps_drafts(&self) -> bool {
        self.local_store.is_some()
    }

    /// Keeps `password`, made for a form at `origin`, on this device until
    /// it is saved with a login: a site that fails, or a page that goes,
    /// does not lose it. In place of the draft `replacing` when there is one.
    pub fn keep_draft(
        &self,
        replacing: Option<String>,
        origin: &LoginOrigin,
        username: &str,
        password: Secret,
        cx: &mut Context<Self>,
    ) -> Task<Result<Draft, Problem>> {
        let Some(store) = self.local_store.clone() else {
            return Task::ready(Err(Problem::Refused(
                "The logins on this device can't be opened now.".into(),
            )));
        };
        let (origin, username) = (origin.clone(), username.to_string());
        cx.background_executor().spawn(async move {
            store.keep_draft(replacing.as_deref(), &origin, &username, &password)
        })
    }

    /// The passwords made for forms of the site of `page` and saved with no
    /// login, the latest first.
    pub fn drafts_for(&self, page: &LoginOrigin) -> Vec<Draft> {
        let mut drafts = self
            .local_store
            .as_ref()
            .map(|store| store.drafts())
            .unwrap_or_default();
        drafts.retain(|draft| draft.origin == *page);
        drafts
    }

    /// The draft that has `password` for `origin`.
    pub fn draft_with(&self, origin: &LoginOrigin, password: &Secret) -> Option<String> {
        let drafts = self.drafts_for(origin).into_iter();
        drafts
            .map(|draft| draft.id)
            .find(|id| self.draft_password(id).as_ref() == Some(password))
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

    /// Adds the logins of a file another browser or password manager
    /// exported to those on this device, away from the window.
    pub fn import_local(
        &mut self,
        csv: zeroize::Zeroizing<String>,
        cx: &mut Context<Self>,
    ) -> Task<anyhow::Result<Imported>> {
        let Some(store) = self.local_store.clone() else {
            return Task::ready(Err(anyhow::anyhow!(
                "the logins on this device can't be opened now"
            )));
        };
        let importing = cx.background_executor().spawn(async move {
            let imported = store.import(&csv)?;
            anyhow::Ok((imported, store.list()))
        });
        cx.spawn(async move |passwords, cx| {
            let (imported, listed) = importing.await?;
            passwords.update(cx, |passwords, cx| {
                if let Ok(listed) = listed {
                    passwords.local.entries = listed;
                }
                if passwords.findings.is_some() {
                    passwords.look_at_health(cx);
                }
                cx.notify();
            })?;
            Ok(imported)
        })
    }

    /// Deletes `entry`, one of the logins on this device: it goes to the
    /// trash.
    pub fn delete_local(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Problem>> {
        let entry = entry.clone();
        self.change_local(cx, move |store| store.delete(&entry))
    }

    /// The one-time code of `entry` as it is now, asked of its manager
    /// away from the window.
    pub fn one_time_code(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Task<Result<Secret, Problem>> {
        let Some(manager) = self.manager(entry.manager) else {
            return Task::ready(Err(Problem::Failed(format!(
                "{} is not connected",
                entry.manager.name()
            ))));
        };
        let id = entry.manager;
        let entry = entry.clone();
        let task = cx
            .background_executor()
            .spawn(async move { manager.one_time_code(&entry) });
        self.heard(id, task, cx)
    }

    /// Whether `entry` has one-time codes: known for the logins on this
    /// device, `None` for a manager's, which says only when asked.
    pub fn has_one_time(&self, entry: &Entry) -> Option<bool> {
        match entry.manager {
            ManagerId::Local => Some(
                self.local_store
                    .as_ref()
                    .is_some_and(|store| store.has_one_time(entry)),
            ),
            ManagerId::OnePassword | ManagerId::Bitwarden => None,
        }
    }

    /// The store of the logins on this device, or why nothing can be asked
    /// of it.
    fn store(&self) -> Result<Arc<Local>, Problem> {
        self.local_store.clone().ok_or_else(|| {
            Problem::Refused("The logins on this device can't be opened now.".into())
        })
    }

    /// Runs `change` on the logins on this device, away from the window,
    /// then lists them again.
    fn change_local<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&Local) -> Result<T, Problem> + Send + 'static,
    ) -> Task<Result<T, Problem>> {
        let store = match self.store() {
            Ok(store) => store,
            Err(problem) => return Task::ready(Err(problem)),
        };
        let changing = cx.background_executor().spawn(async move {
            let made = change(&store)?;
            Ok((made, store.list()?))
        });
        cx.spawn(async move |passwords, cx| {
            let (made, listed) = changing.await?;
            let _ = passwords.update(cx, |passwords, cx| {
                passwords.local.entries = listed;
                if passwords.findings.is_some() {
                    passwords.look_at_health(cx);
                }
                cx.notify();
            });
            Ok(made)
        })
    }

    /// Everything `entry`, one of the logins on this device, holds: its
    /// password among it.
    pub fn whole_local(&self, entry: &Entry) -> Result<Whole, Problem> {
        self.store()?.whole(entry)
    }

    /// Changes all of `entry`, one of the logins on this device, together.
    pub fn edit_local(
        &mut self,
        entry: &Entry,
        to: Whole,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entry, Problem>> {
        let entry = entry.clone();
        self.change_local(cx, move |store| store.edit(&entry, to))
    }

    /// Saves a login the user typed whole on this device.
    pub fn add_local(
        &mut self,
        login: Whole,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entry, Problem>> {
        self.change_local(cx, move |store| store.add(login))
    }

    /// The passwords `entry` had before, the latest first: known for the
    /// logins on this device alone.
    pub fn history(&self, entry: &Entry) -> Vec<Earlier> {
        match (&self.local_store, entry.manager) {
            (Some(store), ManagerId::Local) => store.history(entry),
            _ => Vec::new(),
        }
    }

    /// The passwords made and not saved with a login, the latest first.
    pub fn drafts(&self) -> Vec<Draft> {
        self.local_store
            .as_ref()
            .map(|store| store.drafts())
            .unwrap_or_default()
    }

    /// The password of the draft `id`.
    pub fn draft_password(&self, id: &str) -> Option<Secret> {
        self.local_store.as_ref()?.draft_password(id)
    }

    /// Lets the draft `id` go.
    pub fn forget_draft(
        &mut self,
        id: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Problem>> {
        self.change_local(cx, move |store| store.forget_draft(&id))
    }

    /// The logins on this device deleted lately, the last first.
    pub fn trash(&self) -> Vec<Deleted> {
        self.local_store
            .as_ref()
            .map(|store| store.trash())
            .unwrap_or_default()
    }

    /// Brings `entry` back from the trash.
    pub fn restore_local(
        &mut self,
        entry: &Entry,
        cx: &mut Context<Self>,
    ) -> Task<Result<Entry, Problem>> {
        let entry = entry.clone();
        self.change_local(cx, move |store| store.restore(&entry))
    }

    /// Deletes `entries`, in the trash, for good.
    pub fn delete_for_good(
        &mut self,
        entries: Vec<Entry>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Problem>> {
        self.change_local(cx, move |store| store.delete_for_good(&entries))
    }

    /// When each login on this device was last filled, by id.
    pub fn used_local(&self) -> HashMap<String, u64> {
        self.local_store
            .as_ref()
            .map(|store| store.used())
            .unwrap_or_default()
    }

    /// Every login on this device, as a file other browsers and password
    /// managers import, with the passwords in the clear. `None` when the
    /// logins on this device are not open.
    pub fn export_local(&self) -> Option<zeroize::Zeroizing<String>> {
        Some(self.local_store.as_ref()?.export())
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

    /// Deletes the copies set aside of the file of the logins on this
    /// device, as it could not be read.
    pub fn delete_set_aside(&mut self, cx: &mut Context<Self>) {
        for copy in std::mem::take(&mut self.set_aside) {
            if let Err(error) = std::fs::remove_file(&copy) {
                log::error!("{} could not be deleted: {error}", copy.display());
            }
        }
        self.set_aside = local::copies_set_aside(&self.profile);
        cx.notify();
    }
}

/// What went wrong with `manager`, in a few words for the user.
pub fn told(manager: ManagerId, problem: &Problem) -> String {
    let name = manager.name();
    match problem {
        Problem::NotInstalled => format!("Install the {name} command-line tool first"),
        Problem::NotSetUp => "Sign in to 1Password first".to_string(),
        Problem::AppClosed => format!("Open the {name} app"),
        Problem::SignedOut => format!("Sign in to {name} first"),
        Problem::Locked => format!("{name} is locked"),
        Problem::WrongPassword => match manager {
            ManagerId::Bitwarden => "Wrong master password".to_string(),
            ManagerId::OnePassword | ManagerId::Local => "Wrong password".to_string(),
        },
        Problem::WrongCode => "Wrong code. Try again.".to_string(),
        Problem::Refused(why) => why.clone(),
        Problem::Failed(why) if manager == ManagerId::Local => why.clone(),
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
            Problem::WrongPassword,
            Problem::WrongCode,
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
