//! Runs the command-line tools of the password managers: 1Password's `op`
//! and Bitwarden's `bw`, as the system finds them.
//!
//! The tool is looked for each time it is run, where the system looks for
//! programs: one the user installs while the browser runs is found on the
//! next try. Its input is written from a thread of its own, so that a tool
//! that writes before it has read all of it never waits on the browser.
//! What it writes out is kept in a buffer wiped once read.

use browser_core::passwords::manager::{Command, ManagerId, Output, Problem, Runner};
use std::{
    io::{Read as _, Write as _},
    path::PathBuf,
    process::{self, Stdio},
};
use zeroize::Zeroizing;

/// Runs the tools installed on this computer.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn run(&self, manager: ManagerId, command: Command) -> Result<Output, Problem> {
        let tool = find_tool(manager.tool()).ok_or(Problem::NotInstalled)?;
        let mut child = process::Command::new(&tool);
        child
            .args(&command.arguments)
            .stdin(if command.input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (name, secret) in &command.environment {
            child.env(name, secret.expose());
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            // No console window flashes up while the tool runs.
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            child.creation_flags(CREATE_NO_WINDOW);
        }
        let failed = |error: std::io::Error| {
            Problem::Failed(format!("{} could not be run: {error}", manager.tool()))
        };
        let mut child = child.spawn().map_err(failed)?;
        let writing = match (command.input, child.stdin.take()) {
            (Some(input), Some(mut stdin)) => Some(std::thread::spawn(move || {
                // A tool that stops reading early closes its end: what it
                // did with the rest is in what it answers.
                let _ = stdin.write_all(&input);
            })),
            _ => None,
        };
        let mut stdout = Zeroizing::new(Vec::new());
        let reading = child.stdout.take().map(|mut out| {
            std::thread::spawn(move || {
                let mut read = Zeroizing::new(Vec::new());
                let _ = out.read_to_end(&mut read);
                read
            })
        });
        let mut stderr = Vec::new();
        if let Some(mut err) = child.stderr.take() {
            let _ = err.read_to_end(&mut stderr);
        }
        if let Some(reading) = reading
            && let Ok(read) = reading.join()
        {
            stdout = read;
        }
        if let Some(writing) = writing {
            let _ = writing.join();
        }
        let status = child.wait().map_err(failed)?;
        Ok(Output {
            success: status.success(),
            stdout,
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }
}

/// Where the tool named `name` is, looked for where the system looks for
/// programs. On Windows, a tool installed through npm is a `.cmd` script,
/// which is looked for too: the system finds those by their extension.
fn find_tool(name: &str) -> Option<PathBuf> {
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

#[cfg(test)]
mod tests {
    use super::*;

    // The real tools are never run by the tests: they would reach the
    // accounts of whoever runs them.
    #[test]
    fn a_tool_that_is_nowhere_is_not_found() {
        assert!(find_tool("no-such-tool-of-navi").is_none());
    }
}
