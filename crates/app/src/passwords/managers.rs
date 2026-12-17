//! The password managers the browser reads through their command-line
//! tools: Bitwarden's `bw` and 1Password's `op`.
//!
//! The user installs the tool, signs in and unlocks it themselves: the
//! browser never asks for, sees or keeps a master password. For Bitwarden,
//! the user gives the browser the session `bw unlock` prints, which it
//! keeps in memory alone, until it quits, and hands the tool in its
//! environment, never on its command line. 1Password's tool unlocks
//! through the 1Password app, which asks the user itself.
//!
//! The tool is run with arguments of the browser's own, never with
//! anything a page says: the logins are listed once, kept in memory, and
//! matched with the page here. 1Password's tool does not list passwords:
//! it is asked for the one the user chose, by the id it gave, which is
//! checked to be letters and digits alone.

use anyhow::{Context as _, Result, bail};
use browser_core::passwords::{
    Secret,
    cli::{self, ManagedLogin},
    source::{Given, Listed, SourceId},
};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Arc,
};

/// Where a manager stands, as the settings show it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Its tool is not on this computer.
    NotInstalled,
    /// The user has not turned it on.
    Off,
    /// The browser is reading it.
    Reading,
    /// The user is not signed in to the tool.
    SignedOut,
    /// The user has not unlocked it, or not given the browser the session.
    Locked,
    /// Read: it has this many logins of the web.
    Read(usize),
    /// It could not be read, for this reason.
    Failed(String),
}

/// A password manager, as the browser knows it.
pub struct Manager {
    pub id: SourceId,
    /// Where its tool is, if it is installed.
    tool: Option<PathBuf>,
    pub standing: Standing,
    /// What it listed last time it was read.
    pub listed: Option<Listed>,
    /// The session the user gave for Bitwarden: in memory alone.
    session: Option<Arc<Secret>>,
}

impl Manager {
    pub fn new(id: SourceId) -> Self {
        let tool = find_tool(tool_name(id));
        Self {
            id,
            standing: if tool.is_some() {
                Standing::Off
            } else {
                Standing::NotInstalled
            },
            tool,
            listed: None,
            session: None,
        }
    }

    pub fn is_installed(&self) -> bool {
        self.tool.is_some()
    }

    /// The session the user gave, for Bitwarden.
    pub fn set_session(&mut self, session: Option<Secret>) {
        self.session = session.filter(|session| !session.is_empty()).map(Arc::new);
    }

    /// Turns it off: what it listed is let go.
    pub fn turn_off(&mut self) {
        self.listed = None;
        if self.tool.is_some() {
            self.standing = Standing::Off;
        }
    }

    /// What reads the manager, to be run away from the window: what it
    /// lists, or where it stands when it lists nothing.
    pub fn reading(&self) -> Option<impl FnOnce() -> Result<Listed, Standing> + Send + 'static> {
        let tool = self.tool.clone()?;
        let session = self.session.clone();
        let id = self.id;
        Some(move || read(id, &tool, session.as_deref()))
    }
}

fn tool_name(id: SourceId) -> &'static str {
    match id {
        SourceId::Bitwarden => "bw",
        SourceId::OnePassword => "op",
        SourceId::Navi => "",
    }
}

/// Where the tool named `name` is, looked for where the system looks for
/// programs. On Windows, a tool installed through npm is a `.cmd` script,
/// which is looked for too: the system finds those by their extension.
fn find_tool(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let paths = std::env::var_os("PATH")?;
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|extension| format!("{name}.{extension}"))
            .collect()
    } else {
        vec![name.to_string()]
    };
    std::env::split_paths(&paths)
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|path| path.is_file())
}

/// Runs `tool` with `arguments`, and what it wrote when it succeeded.
fn run<I, S>(tool: &Path, arguments: I, session: Option<&Secret>) -> Result<Vec<u8>>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut command = Command::new(tool);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(session) = session {
        command.env("BW_SESSION", session.expose());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // No console window flashes up while the tool runs.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = command
        .output()
        .with_context(|| format!("{} could not be run", tool.display()))?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.trim();
        bail!(
            "{} failed{}",
            tool.file_stem().unwrap_or_default().to_string_lossy(),
            if said.is_empty() {
                String::new()
            } else {
                format!(": {}", said.lines().next().unwrap_or_default())
            }
        );
    }
    Ok(output.stdout)
}

fn read(id: SourceId, tool: &Path, session: Option<&Secret>) -> Result<Listed, Standing> {
    let failed = |error: anyhow::Error| Standing::Failed(format!("{error:#}"));
    match id {
        SourceId::Bitwarden => {
            let status = run(tool, ["--nointeraction", "status"], session).map_err(failed)?;
            match cli::bitwarden::status(&status).map_err(failed)? {
                cli::bitwarden::Status::SignedOut => return Err(Standing::SignedOut),
                cli::bitwarden::Status::Locked => return Err(Standing::Locked),
                cli::bitwarden::Status::Unlocked => {}
            }
            let items = run(tool, ["--nointeraction", "list", "items"], session).map_err(failed)?;
            let logins = cli::bitwarden::items(&items).map_err(failed)?;
            Ok(Listed {
                id,
                logins,
                ask: None,
            })
        }
        SourceId::OnePassword => {
            let items = run(
                tool,
                ["item", "list", "--categories", "Login", "--format", "json"],
                None,
            )
            .map_err(|error| {
                let said = format!("{error:#}");
                if said.contains("not signed in") || said.contains("sign in") {
                    Standing::SignedOut
                } else {
                    Standing::Failed(said)
                }
            })?;
            let logins: Vec<ManagedLogin> = cli::one_password::items(&items).map_err(failed)?;
            let tool = tool.to_path_buf();
            let ask = Arc::new(move |key: &str| -> Given {
                if !cli::one_password::is_id(key) {
                    bail!("1Password gave an id this version does not pass on");
                }
                let item = run(
                    &tool,
                    ["item", "get", key, "--reveal", "--format", "json"],
                    None,
                )?;
                cli::one_password::secret(&item)
            });
            Ok(Listed {
                id,
                logins,
                ask: Some(ask),
            })
        }
        SourceId::Navi => Err(Standing::Failed(
            "the browser's own store is not a manager".into(),
        )),
    }
}
