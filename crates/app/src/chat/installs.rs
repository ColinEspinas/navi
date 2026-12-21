//! The agents being installed, for every window: each install runs away
//! from the windows (see [`super::agents::install`]) and says how far it is
//! here, where the settings read it. One browser installs into one folder
//! (see [`install::root`]), which [`AgentKind::find`] looks in first.

use super::agents::{
    AgentKind, Login,
    install::{self, EngineFetch, Installed, Progress},
    sign_in::{self, Heard, How, Quiet},
};
use engine::Engine;
use futures::{StreamExt as _, channel::mpsc};
use gpui::{Context, EventEmitter};
use std::{
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::OnceLock,
    time::{Duration, Instant},
};

/// How long an agent may take to say whether it is signed in.
const STATUS_TIME: Duration = Duration::from_secs(20);

/// A sign-in that ends this soon, failed, without having named its page,
/// needed a terminal: it is run in one.
const NEEDED_A_TERMINAL: Duration = Duration::from_secs(3);

/// What is known of the models an agent offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Models {
    /// Its models, with the one it runs.
    Offered(super::agents::ConfigOption),
    /// It offers no choice: it runs its own.
    NoChoice,
    /// They couldn't be found out.
    Failed,
}

/// What happens to an agent's sign-in, for those who wait on it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallsEvent {
    /// Open this page in a tab: the sign-in waits on it.
    OpenPage(String),
    SignedIn(AgentKind),
    SignInFailed(AgentKind, String),
}

/// Where this browser installs agents, set once as it starts.
static ROOT: OnceLock<PathBuf> = OnceLock::new();

/// Where this browser installs agents, once it has started.
pub fn root() -> Option<&'static PathBuf> {
    ROOT.get()
}

/// What an install is doing, or why it stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstallState {
    /// Downloading, with the bytes received so far, or unpacking.
    Installing {
        received: u64,
        unpacking: bool,
    },
    Failed(String),
}

/// How an agent stands on this computer, for the settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentSetup {
    /// Installed by the browser, at this version.
    Installed(String),
    /// Installed by the user, found where its installer puts it.
    Found,
    Missing,
    Installing {
        received: u64,
        unpacking: bool,
    },
    /// Signing in, in the user's browser.
    SigningIn,
    Failed(String),
}

pub struct Installs {
    engine: Rc<Engine>,
    states: HashMap<AgentKind, InstallState>,
    /// The sign-ins running with no window.
    signing_in: HashMap<AgentKind, Quiet>,
    /// Why the last sign-in of an agent failed.
    sign_in_problems: HashMap<AgentKind, String>,
    /// Whether each agent is signed in, as last found.
    signed_in: HashMap<AgentKind, bool>,
    /// The agents whose status is being checked.
    checking: std::collections::HashSet<AgentKind>,
    /// The models each agent offers, as last found.
    models: HashMap<AgentKind, Models>,
    /// The agents whose models are being found out.
    finding_models: std::collections::HashSet<AgentKind>,
}

impl EventEmitter<InstallsEvent> for Installs {}

impl Installs {
    /// Installs for the profile `profile`, downloading through `engine`.
    pub fn new(engine: Rc<Engine>, profile: &crate::profile::Profile) -> Self {
        let _ = ROOT.set(install::root(profile));
        Self {
            engine,
            states: HashMap::new(),
            signing_in: HashMap::new(),
            sign_in_problems: HashMap::new(),
            signed_in: HashMap::new(),
            checking: std::collections::HashSet::new(),
            models: HashMap::new(),
            finding_models: std::collections::HashSet::new(),
        }
    }

    /// How `kind` stands now.
    pub fn setup(&self, kind: AgentKind) -> AgentSetup {
        if self.signing_in.contains_key(&kind) {
            return AgentSetup::SigningIn;
        }
        match self.states.get(&kind) {
            Some(InstallState::Installing {
                received,
                unpacking,
            }) => AgentSetup::Installing {
                received: *received,
                unpacking: *unpacking,
            },
            Some(InstallState::Failed(why)) => AgentSetup::Failed(why.clone()),
            None => match root().and_then(|root| install::installed(kind, root)) {
                Some(installed) => AgentSetup::Installed(installed.version),
                None if kind.find().is_some() => AgentSetup::Found,
                None => AgentSetup::Missing,
            },
        }
    }

    /// Installs `kind`, the newest version the registry has.
    pub fn install(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        if matches!(
            self.states.get(&kind),
            Some(InstallState::Installing { .. })
        ) {
            return;
        }
        let Some(root) = root().cloned() else {
            return;
        };
        log::info!(
            "agents: {} is being installed in {}",
            kind.name(),
            root.display()
        );
        self.states.insert(
            kind,
            InstallState::Installing {
                received: 0,
                unpacking: false,
            },
        );
        cx.notify();
        let fetch = EngineFetch::new(self.engine.clone(), cx);
        let (told, mut hearing) = mpsc::unbounded::<Result<Progress, Result<Installed, String>>>();
        let started = std::thread::Builder::new()
            .name("agent-install".into())
            .spawn(move || {
                let progress_told = told.clone();
                let ended = install::install(kind, &root, &fetch, &mut |progress| {
                    let _ = progress_told.unbounded_send(Ok(progress));
                });
                let _ = told.unbounded_send(Err(ended));
            });
        if let Err(error) = started {
            self.states.insert(
                kind,
                InstallState::Failed(format!("{} couldn't be installed: {error}", kind.name())),
            );
            return;
        }
        cx.spawn(async move |installs, cx| {
            while let Some(heard) = hearing.next().await {
                let gone = installs
                    .update(cx, |installs, cx| {
                        match heard {
                            Ok(Progress::Downloading { done, .. }) => {
                                installs.states.insert(
                                    kind,
                                    InstallState::Installing {
                                        received: done,
                                        unpacking: false,
                                    },
                                );
                            }
                            Ok(Progress::Unpacking | Progress::Installing) => {
                                let received = match installs.states.get(&kind) {
                                    Some(InstallState::Installing { received, .. }) => *received,
                                    _ => 0,
                                };
                                installs.states.insert(
                                    kind,
                                    InstallState::Installing {
                                        received,
                                        unpacking: true,
                                    },
                                );
                            }
                            Err(Ok(installed)) => {
                                log::info!(
                                    "agents: {} {} is installed",
                                    kind.name(),
                                    installed.version
                                );
                                installs.states.remove(&kind);
                            }
                            Err(Err(why)) => {
                                log::warn!("agents: {} wasn't installed: {why}", kind.name());
                                installs.states.insert(kind, InstallState::Failed(why));
                            }
                        }
                        cx.notify();
                    })
                    .is_err();
                if gone {
                    break;
                }
            }
        })
        .detach();
    }

    /// Why `kind`'s last sign-in failed, when it did.
    pub fn sign_in_problem(&self, kind: AgentKind) -> Option<&str> {
        self.sign_in_problems.get(&kind).map(String::as_str)
    }

    /// What is known of the models `kind` offers: `None` when nothing.
    pub fn models(&self, kind: AgentKind) -> Option<&Models> {
        self.models.get(&kind)
    }

    /// Finds out `kind`'s models again, after they couldn't be.
    pub fn retry_models(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        if self.models.get(&kind) == Some(&Models::Failed) {
            self.models.remove(&kind);
        }
        self.find_models(kind, cx);
    }

    /// Whether `kind`'s models are being found out.
    pub fn is_finding_models(&self, kind: AgentKind) -> bool {
        self.finding_models.contains(&kind)
    }

    /// Keeps what `kind` offered in a session: its models.
    pub fn offered(
        &mut self,
        kind: AgentKind,
        options: &[super::agents::ConfigOption],
        cx: &mut Context<Self>,
    ) {
        let models = options
            .iter()
            .find(|option| option.category.as_deref() == Some("model"))
            .cloned()
            .map_or(Models::NoChoice, Models::Offered);
        if self.models.get(&kind) != Some(&models) {
            self.models.insert(kind, models);
            cx.notify();
        }
    }

    /// Finds out the models `kind` offers when they aren't known: a short
    /// session that asks nothing, away from the windows.
    pub fn find_models(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        if self.models.contains_key(&kind)
            || self.finding_models.contains(&kind)
            || self.signed_in.get(&kind) == Some(&false)
        {
            return;
        }
        let Some(program) = kind.find() else {
            return;
        };
        self.finding_models.insert(kind);
        cx.notify();
        let (told, heard) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let folder = std::env::temp_dir().join("navi-helpers");
            let offered = std::fs::create_dir_all(&folder)
                .map_err(|error| error.to_string())
                .and_then(|()| {
                    let brief = super::agents::Brief {
                        instructions: "",
                        question: None,
                        model: None,
                    };
                    super::agents::ask(
                        &super::agents::System,
                        kind,
                        &program,
                        &folder,
                        &brief,
                        STATUS_TIME,
                    )
                });
            let _ = told.send(offered.map(|(_, options)| options));
        });
        cx.spawn(async move |installs, cx| {
            let offered = heard.await;
            let _ = installs.update(cx, |installs, cx| {
                installs.finding_models.remove(&kind);
                match offered {
                    Ok(Ok(options)) => installs.offered(kind, &options, cx),
                    // Not asked again in this run: it would spin forever.
                    Ok(Err(why)) => {
                        log::info!("agents: {}'s models aren't known: {why}", kind.name());
                        installs.models.insert(kind, Models::Failed);
                    }
                    Err(_) => {
                        installs.models.insert(kind, Models::Failed);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether `kind` is signed in, as last found: `None` when not known.
    pub fn is_signed_in(&self, kind: AgentKind) -> Option<bool> {
        self.signed_in.get(&kind).copied()
    }

    /// Says whether `kind` is signed in, as a chat found it.
    pub fn found_signed_in(&mut self, kind: AgentKind, signed_in: bool, cx: &mut Context<Self>) {
        if self.signed_in.insert(kind, signed_in) != Some(signed_in) {
            cx.notify();
        }
    }

    /// Finds out whether the agents installed are signed in, those whose
    /// status a command says and that weren't found out yet, away from the
    /// windows.
    pub fn check_signed_in(&mut self, cx: &mut Context<Self>) {
        for kind in AgentKind::ALL {
            if self.signed_in.contains_key(&kind)
                || self.checking.contains(&kind)
                || self.signing_in.contains_key(&kind)
            {
                continue;
            }
            let Some(program) = kind.find() else {
                continue;
            };
            let Some(command) = sign_in::status_command(kind, &program) else {
                continue;
            };
            self.checking.insert(kind);
            let (told, heard) = futures::channel::oneshot::channel();
            std::thread::spawn(move || {
                let _ = told.send(sign_in::check_status(kind, &command, STATUS_TIME));
            });
            cx.spawn(async move |installs, cx| {
                let signed_in = heard.await.ok().flatten();
                let _ = installs.update(cx, |installs, cx| {
                    installs.checking.remove(&kind);
                    if let Some(signed_in) = signed_in {
                        installs.signed_in.insert(kind, signed_in);
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Whether `kind`'s sign-in runs now.
    pub fn is_signing_in(&self, kind: AgentKind) -> bool {
        self.signing_in.contains_key(&kind)
    }

    /// Signs in to `kind`, with the first of `logins` it offered, or the
    /// sign-in its makers document: with no window where it only waits on
    /// a web page, in a terminal window where it asks questions.
    pub fn sign_in(&mut self, kind: AgentKind, logins: &[Login], cx: &mut Context<Self>) {
        if self.signing_in.contains_key(&kind) {
            return;
        }
        self.sign_in_problems.remove(&kind);
        let Some(program) = kind.find() else {
            cx.emit(InstallsEvent::SignInFailed(
                kind,
                format!("{} isn't installed.", kind.name()),
            ));
            return;
        };
        let Some(how) = sign_in::how(kind, &program, logins) else {
            cx.emit(InstallsEvent::SignInFailed(kind, kind.signed_out()));
            return;
        };
        let (command, environment, opens_page) = match how {
            How::InTerminal(command) => {
                if let Err(error) = sign_in::open_terminal(&command) {
                    cx.emit(InstallsEvent::SignInFailed(
                        kind,
                        format!("A terminal couldn't be opened: {error}."),
                    ));
                }
                return;
            }
            How::Quietly {
                command,
                environment,
                opens_page,
            } => (command, environment, opens_page),
        };
        let (quiet, mut heard) = match sign_in::run_quietly(&command, &environment) {
            Ok(running) => running,
            Err(error) => {
                cx.emit(InstallsEvent::SignInFailed(
                    kind,
                    format!("{}'s sign-in couldn't start: {error}.", kind.name()),
                ));
                return;
            }
        };
        log::info!("agents: {} signs in, with no window", kind.name());
        self.signing_in.insert(kind, quiet);
        cx.notify();
        let started = Instant::now();
        cx.spawn(async move |installs, cx| {
            let mut named_page = false;
            while let Some(heard) = heard.next().await {
                let gone = installs
                    .update(cx, |installs, cx| match heard {
                        Heard::Page(page) => {
                            if !named_page && opens_page {
                                cx.emit(InstallsEvent::OpenPage(page));
                            }
                            named_page = true;
                        }
                        Heard::Ended { signed_in, said } => {
                            installs.signing_in.remove(&kind);
                            if signed_in {
                                log::info!("agents: {} is signed in", kind.name());
                                installs.signed_in.insert(kind, true);
                                cx.emit(InstallsEvent::SignedIn(kind));
                            } else if !named_page && started.elapsed() < NEEDED_A_TERMINAL {
                                // It wanted a terminal to ask in.
                                log::info!("agents: {}'s sign-in needs a terminal", kind.name());
                                if let Err(error) = sign_in::open_terminal(&command) {
                                    cx.emit(InstallsEvent::SignInFailed(
                                        kind,
                                        format!("A terminal couldn't be opened: {error}."),
                                    ));
                                }
                            } else if !said.is_empty() {
                                log::warn!("agents: {} wasn't signed in: {said}", kind.name());
                                let why = format!("{} wasn't signed in. {said}", kind.name());
                                installs.sign_in_problems.insert(kind, why.clone());
                                cx.emit(InstallsEvent::SignInFailed(kind, why));
                            }
                            cx.notify();
                        }
                    })
                    .is_err();
                if gone {
                    break;
                }
            }
        })
        .detach();
    }

    /// Stops `kind`'s sign-in.
    pub fn stop_signing_in(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        if let Some(quiet) = self.signing_in.remove(&kind) {
            quiet.stop();
            cx.notify();
        }
    }

    /// Removes `kind`, when the browser installed it.
    pub fn remove(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        self.states.remove(&kind);
        if let Some(root) = root()
            && let Err(why) = install::uninstall(kind, root)
        {
            self.states.insert(kind, InstallState::Failed(why));
        }
        cx.notify();
    }
}
