//! The agents being installed, for every window: each install runs away
//! from the windows (see [`super::agents::install`]) and says how far it is
//! here, where the settings read it. One browser installs into one folder
//! (see [`install::root`]), which [`AgentKind::find`] looks in first.

use super::agents::{
    AgentKind,
    install::{self, EngineFetch, Installed, Progress},
};
use engine::Engine;
use futures::{StreamExt as _, channel::mpsc};
use gpui::Context;
use std::{collections::HashMap, path::PathBuf, rc::Rc, sync::OnceLock};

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
    Failed(String),
}

pub struct Installs {
    engine: Rc<Engine>,
    states: HashMap<AgentKind, InstallState>,
}

impl Installs {
    /// Installs for the profile `profile`, downloading through `engine`.
    pub fn new(engine: Rc<Engine>, profile: &crate::profile::Profile) -> Self {
        let _ = ROOT.set(install::root(profile));
        Self {
            engine,
            states: HashMap::new(),
        }
    }

    /// How `kind` stands now.
    pub fn setup(&self, kind: AgentKind) -> AgentSetup {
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

/// Runs `kind`'s sign-in in a terminal window of the system's: the one its
/// makers document, for the settings, where no session told of another.
pub fn sign_in(kind: AgentKind) -> Result<(), String> {
    let program = kind
        .find()
        .ok_or_else(|| format!("{} isn't installed.", kind.name()))?;
    let command =
        super::agents::sign_in::command(kind, &program, &[]).ok_or_else(|| kind.signed_out())?;
    super::agents::sign_in::open_terminal(&command)
        .map_err(|error| format!("A terminal couldn't be opened: {error}."))
}
