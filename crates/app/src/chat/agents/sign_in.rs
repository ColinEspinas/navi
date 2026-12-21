//! Signing in to an agent with one click. Where its sign-in only waits
//! for the web page it opens, it runs with no window ([`run_quietly`]):
//! Claude's opens the user's browser itself, Cursor's prints its page,
//! which the browser opens in a tab. Where it asks questions first
//! (opencode's provider, Gemini CLI's way in), it runs in a terminal
//! window of the system's, where the user answers them.
//!
//! The command is the one the agent offers through the protocol (a
//! `terminal` sign-in of its `authMethods`: its own program with the
//! arguments it gives), or, for an agent that offers none, the one its
//! makers document. Nothing is typed for the user, and nothing it reads
//! is kept: the chat finds the agent signed in at its next start.

use super::{AgentKind, Login};
use futures::channel::mpsc;
use std::{
    ffi::OsString,
    io::{self, BufRead as _, BufReader, Read as _},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};

/// How an agent's sign-in runs.
#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// With no window: `command`, with `environment` besides the user's.
    /// When `opens_page`, the browser opens the page it prints; otherwise
    /// the agent opens the user's browser itself.
    Quietly {
        command: Vec<OsString>,
        environment: Vec<(String, OsString)>,
        opens_page: bool,
    },
    /// In a terminal window, where it asks its questions.
    InTerminal(Vec<OsString>),
}

/// How `kind`'s sign-in runs, its program at `program`: `None` when there
/// is none to run from its program.
pub fn how(kind: AgentKind, program: &Path, logins: &[Login]) -> Option<How> {
    let command = command(kind, program, logins)?;
    Some(match kind {
        // Its `auth login` waits for the page it opens.
        AgentKind::ClaudeCode => How::Quietly {
            command,
            environment: Vec::new(),
            opens_page: false,
        },
        // Its `login` prints the page, and opens none with this set.
        AgentKind::Cursor => How::Quietly {
            command,
            environment: vec![("NO_OPEN_BROWSER".into(), "1".into())],
            opens_page: true,
        },
        AgentKind::OpenCode | AgentKind::Gemini | AgentKind::Codex => How::InTerminal(command),
    })
}

/// The command that says whether `kind`, its program at `program`, is
/// signed in, for the agents that have one: `None` for the others, which
/// the chat finds out at their start.
pub fn status_command(kind: AgentKind, program: &Path) -> Option<Vec<OsString>> {
    let arguments: &[&str] = match kind {
        // The adapter runs the Claude CLI it comes with.
        AgentKind::ClaudeCode => &["--cli", "auth", "status", "--json"],
        AgentKind::Cursor => &["status"],
        _ => return None,
    };
    Some(
        std::iter::once(program.as_os_str().to_owned())
            .chain(arguments.iter().map(OsString::from))
            .collect(),
    )
}

/// Whether what `kind`'s status command printed says it is signed in:
/// `None` when it can't be read.
pub fn read_status(kind: AgentKind, printed: &str) -> Option<bool> {
    match kind {
        AgentKind::ClaudeCode => {
            let start = printed.find('{')?;
            let status: serde_json::Value = serde_json::from_str(printed[start..].trim()).ok()?;
            status.get("loggedIn")?.as_bool()
        }
        AgentKind::Cursor => {
            let printed = printed.to_lowercase();
            if printed.contains("not logged in") || printed.contains("not authenticated") {
                Some(false)
            } else if printed.contains("logged in") {
                Some(true)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// Runs `command` and says whether it is signed in, as [`read_status`]
/// reads it, within `time`. Waits on this thread.
pub fn check_status(kind: AgentKind, command: &[OsString], time: Duration) -> Option<bool> {
    let (program, arguments) = command.split_first()?;
    let mut run = Command::new(program);
    run.args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::user_path::give(&mut run, crate::user_path::path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        run.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = run.spawn().ok()?;
    let mut outputs = Vec::new();
    for output in [
        child
            .stdout
            .take()
            .map(|out| Box::new(out) as Box<dyn io::Read + Send>),
        child
            .stderr
            .take()
            .map(|err| Box::new(err) as Box<dyn io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    {
        outputs.push(std::thread::spawn(move || {
            let mut printed = String::new();
            let _ = io::Read::take(output, 64 * 1024).read_to_string(&mut printed);
            printed
        }));
    }
    let deadline = std::time::Instant::now() + time;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(100));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let printed: String = outputs
        .into_iter()
        .filter_map(|reader| reader.join().ok())
        .collect::<Vec<_>>()
        .join("\n");
    read_status(kind, &printed)
}

/// What a sign-in running with no window says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The page it waits on.
    Page(String),
    /// It ended, signed in or not, with the last thing it said.
    Ended { signed_in: bool, said: String },
}

/// A sign-in running with no window.
pub struct Quiet {
    child: Arc<Mutex<Child>>,
}

impl Quiet {
    /// Stops it.
    pub fn stop(&self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
        }
    }
}

/// Runs `command` with no window and nothing on its input: what it says is
/// heard on the receiver, the page it prints once, then its end.
pub fn run_quietly(
    command: &[OsString],
    environment: &[(String, OsString)],
) -> io::Result<(Quiet, mpsc::UnboundedReceiver<Heard>)> {
    let Some((program, arguments)) = command.split_first() else {
        return Err(io::Error::other("nothing to run"));
    };
    let mut run = Command::new(program);
    run.args(arguments)
        .envs(environment.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    crate::user_path::give(&mut run, crate::user_path::path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        run.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = run.spawn()?;
    let (told, heard) = mpsc::unbounded();
    let last = Arc::new(Mutex::new(String::new()));
    let mut readers = Vec::new();
    let outputs: Vec<Box<dyn io::Read + Send>> = [
        child
            .stdout
            .take()
            .map(|out| Box::new(out) as Box<dyn io::Read + Send>),
        child
            .stderr
            .take()
            .map(|err| Box::new(err) as Box<dyn io::Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    for output in outputs {
        let (told, last) = (told.clone(), last.clone());
        readers.push(std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Some(page) = page_in(&line) {
                    let _ = told.unbounded_send(Heard::Page(page));
                }
                let line = line.trim();
                if !line.is_empty()
                    && let Ok(mut last) = last.lock()
                {
                    *last = line.chars().take(300).collect();
                }
            }
        }));
    }
    let child = Arc::new(Mutex::new(child));
    let waited = child.clone();
    std::thread::spawn(move || {
        for reader in readers {
            let _ = reader.join();
        }
        // Not waited on under the lock, which [`Quiet::stop`] takes.
        let status = loop {
            let status = waited.lock().map(|mut child| child.try_wait());
            match status {
                Ok(Ok(Some(status))) => break Some(status),
                Ok(Ok(None)) => std::thread::sleep(Duration::from_millis(100)),
                _ => break None,
            }
        };
        let said = last.lock().map(|last| last.clone()).unwrap_or_default();
        let _ = told.unbounded_send(Heard::Ended {
            signed_in: status.is_some_and(|status| status.success()),
            said,
        });
    });
    Ok((Quiet { child }, heard))
}

/// The web page a sign-in's line names: its first `https://` address.
pub fn page_in(line: &str) -> Option<String> {
    let at = line.find("https://")?;
    let page: String = line[at..]
        .chars()
        .take_while(|c| !c.is_whitespace() && !matches!(c, '"' | '\'' | '<' | '>' | '`'))
        .collect();
    let page = page.trim_end_matches(['.', ',', ')', ']', ';', ':']);
    (page.len() > "https://".len()).then(|| page.to_string())
}

/// The sign-in to run for `kind`, whose program is at `program`: the first
/// one the agent offers in `logins`, or the one its makers document. `None`
/// when there is none to run from its program.
pub fn command(kind: AgentKind, program: &Path, logins: &[Login]) -> Option<Vec<OsString>> {
    let arguments: Vec<String> = match logins.first() {
        Some(login) => login.arguments.clone(),
        None => match kind {
            // The adapter runs the Claude CLI it comes with.
            AgentKind::ClaudeCode => vec!["--cli".into(), "auth".into(), "login".into()],
            AgentKind::Cursor => vec!["login".into()],
            AgentKind::OpenCode => vec!["auth".into(), "login".into()],
            // Its first run signs in.
            AgentKind::Gemini => Vec::new(),
            // The adapter isn't Codex's own program, which signs in.
            AgentKind::Codex => return None,
        },
    };
    Some(
        std::iter::once(program.as_os_str().to_owned())
            .chain(arguments.into_iter().map(OsString::from))
            .collect(),
    )
}

/// Runs `command` in a new terminal window of the system's.
pub fn open_terminal(command: &[OsString]) -> io::Result<()> {
    let Some((program, arguments)) = command.split_first() else {
        return Err(io::Error::other("nothing to run"));
    };
    if cfg!(target_os = "macos") {
        // A `.command` file opens in the user's terminal app, which asks for
        // no permission to be driven.
        let script = script_file(command)?;
        Command::new("open").arg(&script).spawn().map(|_| ())
    } else if cfg!(windows) {
        Command::new("cmd")
            .args(["/c", "start", "", "cmd", "/k"])
            .arg(program)
            .args(arguments)
            .spawn()
            .map(|_| ())
    } else {
        let terminals: [(&str, &[&str]); 4] = [
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("konsole", &["-e"]),
            ("xterm", &["-e"]),
        ];
        for (terminal, before) in terminals {
            let started = Command::new(terminal)
                .args(before)
                .arg(program)
                .args(arguments)
                .spawn();
            if started.is_ok() {
                return Ok(());
            }
        }
        Err(io::Error::other("no terminal was found"))
    }
}

/// Writes the script a terminal runs for `command`, in the system's
/// temporary folder, readable and runnable by the user alone.
fn script_file(command: &[OsString]) -> io::Result<PathBuf> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|error| io::Error::other(error.to_string()))?;
    let tag: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = std::env::temp_dir().join(format!("sign-in-{tag}.command"));
    std::fs::write(&path, script(command))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(path)
}

/// The script that runs `command`, each word quoted for the shell, then
/// says the window can be closed and removes itself.
fn script(command: &[OsString]) -> String {
    let line: Vec<String> = command
        .iter()
        .map(|word| quoted(&word.to_string_lossy()))
        .collect();
    format!(
        "#!/bin/sh\nrm -f \"$0\"\nclear\n{}\necho\necho 'Done. You can close this window and go back to the browser.'\n",
        line.join(" ")
    )
}

/// `word` in single quotes, for a POSIX shell: nothing in it is read.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_in_is_the_agent_s_own_or_the_documented_one() {
        let program = Path::new("/agents/claude-agent-acp");
        let offered = [Login {
            id: "claude-ai-login".into(),
            name: "Claude Subscription".into(),
            arguments: vec![
                "--cli".into(),
                "auth".into(),
                "login".into(),
                "--claudeai".into(),
            ],
        }];
        let words = |command: Option<Vec<OsString>>| -> Vec<String> {
            command
                .expect("a command")
                .into_iter()
                .map(|word| word.to_string_lossy().into_owned())
                .collect()
        };
        assert_eq!(
            words(command(AgentKind::ClaudeCode, program, &offered)),
            [
                "/agents/claude-agent-acp",
                "--cli",
                "auth",
                "login",
                "--claudeai"
            ]
        );
        assert_eq!(
            words(command(
                AgentKind::Cursor,
                Path::new("/bin/cursor-agent"),
                &[]
            )),
            ["/bin/cursor-agent", "login"]
        );
        assert_eq!(
            words(command(AgentKind::Gemini, Path::new("/bin/gemini"), &[])),
            ["/bin/gemini"]
        );
        assert!(command(AgentKind::Codex, Path::new("/bin/codex-acp"), &[]).is_none());
    }

    #[test]
    fn claude_and_cursor_sign_in_quietly_the_others_in_a_terminal() {
        let program = Path::new("/bin/agent");
        assert!(matches!(
            how(AgentKind::ClaudeCode, program, &[]),
            Some(How::Quietly {
                opens_page: false,
                ..
            })
        ));
        let Some(How::Quietly {
            environment,
            opens_page: true,
            ..
        }) = how(AgentKind::Cursor, program, &[])
        else {
            panic!("Cursor signs in quietly");
        };
        assert_eq!(
            environment,
            [("NO_OPEN_BROWSER".to_string(), OsString::from("1"))]
        );
        assert!(matches!(
            how(AgentKind::OpenCode, program, &[]),
            Some(How::InTerminal(_))
        ));
        assert!(how(AgentKind::Codex, program, &[]).is_none());
    }

    #[test]
    fn whether_an_agent_is_signed_in_is_read_from_its_status() {
        assert_eq!(
            read_status(
                AgentKind::ClaudeCode,
                r#"{"loggedIn":true,"authMethod":"claude.ai"}"#
            ),
            Some(true)
        );
        assert_eq!(
            read_status(AgentKind::ClaudeCode, "{\n  \"loggedIn\": false\n}\n"),
            Some(false)
        );
        assert_eq!(read_status(AgentKind::ClaudeCode, "Not JSON"), None);
        assert_eq!(
            read_status(
                AgentKind::Cursor,
                "Logged in (unable to fetch user details)"
            ),
            Some(true)
        );
        assert_eq!(read_status(AgentKind::Cursor, "Not logged in"), Some(false));
        assert_eq!(read_status(AgentKind::Gemini, "anything"), None);
        assert!(status_command(AgentKind::OpenCode, Path::new("/bin/opencode")).is_none());
    }

    #[test]
    fn the_page_a_sign_in_names_is_found_in_its_line() {
        assert_eq!(
            page_in("Open https://cursor.com/loginDeepControl?challenge=a1&uuid=b2 to sign in."),
            Some("https://cursor.com/loginDeepControl?challenge=a1&uuid=b2".into())
        );
        assert_eq!(
            page_in("If it didn't open, visit: <https://claude.ai/oauth/authorize?code=1>"),
            Some("https://claude.ai/oauth/authorize?code=1".into())
        );
        assert_eq!(page_in("Waiting for you to sign in…"), None);
        assert_eq!(page_in("https://"), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_quiet_run_says_its_page_and_its_end() {
        let script = [
            OsString::from("/bin/sh"),
            OsString::from("-c"),
            OsString::from("echo \"Visit https://example.com/login?x=1\"; echo done >&2; exit 0"),
        ];
        let (_quiet, mut heard) = run_quietly(&script, &[]).expect("started");
        let mut said = Vec::new();
        while let Some(heard) = futures::executor::block_on(futures::StreamExt::next(&mut heard)) {
            said.push(heard);
        }
        assert!(said.contains(&Heard::Page("https://example.com/login?x=1".into())));
        assert!(matches!(
            said.last(),
            Some(Heard::Ended {
                signed_in: true,
                ..
            })
        ));
    }

    #[test]
    fn the_script_reads_nothing_of_what_it_runs() {
        let script = script(&[
            OsString::from("/Users/a b/it's here/agent"),
            OsString::from("$(rm -rf ~)"),
        ]);
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains(r"'/Users/a b/it'\''s here/agent' '$(rm -rf ~)'"));
    }
}
