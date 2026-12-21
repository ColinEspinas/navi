//! Signing in to an agent without typing a command: the sign-in runs in a
//! terminal window of the system's, where the user reads what it says.
//! Most open the web browser to sign in, and end by themselves.
//!
//! The command is the one the agent offers through the protocol (a
//! `terminal` sign-in of its `authMethods`: its own program with the
//! arguments it gives), or, for an agent that offers none, the one its
//! makers document. Nothing is typed for the user and nothing is read back:
//! the chat finds the agent signed in at its next start.

use super::{AgentKind, Login};
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    process::Command,
};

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
    fn the_script_reads_nothing_of_what_it_runs() {
        let script = script(&[
            OsString::from("/Users/a b/it's here/agent"),
            OsString::from("$(rm -rf ~)"),
        ]);
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains(r"'/Users/a b/it'\''s here/agent' '$(rm -rf ~)'"));
    }
}
