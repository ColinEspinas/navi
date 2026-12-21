//! The program of a coding agent, run for the chat: started with its
//! arguments and its environment, spoken to on its standard input and
//! heard on its output, a line of JSON each way.
//!
//! What runs it is a [`Runner`]: the application's starts the real
//! program, and tests give a fake one that answers as an agent would (see
//! the tests of [`super`]). A secret goes to the program in its
//! environment or on its input, never among its arguments, which other
//! programs of the computer can read.

use futures::channel::mpsc;
use std::{
    ffi::OsString,
    io::{self, BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
};

/// The most of what the program wrote on its error output that is kept,
/// in bytes, to say why it ended.
const ERRORS_KEPT: usize = 4096;

/// What the program running the chat says, heard on its own threads.
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// A line of its standard output.
    Line(String),
    /// It ended, and wrote this on its error output.
    Ended(String),
}

/// One run of an agent's program.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    pub arguments: Vec<OsString>,
    /// What the program finds in its environment, the chat's token among
    /// it: never among the arguments.
    pub environment: Vec<(String, OsString)>,
    /// Where it runs.
    pub folder: PathBuf,
    /// Files made for this run, removed when it ends.
    pub made: Vec<PathBuf>,
}

/// The program, running: what it is told goes on its input.
pub trait Process {
    /// Writes a line to the program.
    fn send(&mut self, line: &str) -> io::Result<()>;
    /// Ends the program, and with it what it started, such as the
    /// `navi mcp` that reads nothing more.
    fn end(&mut self);
}

/// Starts an agent's program. What it says is heard on the receiver, from
/// another thread, until it ends.
pub trait Runner {
    fn start(
        &self,
        launch: &Launch,
    ) -> io::Result<(Box<dyn Process>, mpsc::UnboundedReceiver<Heard>)>;
}

/// The application's runner: the real program, on the `PATH` of the user's
/// shell.
pub struct System;

impl Runner for System {
    fn start(
        &self,
        launch: &Launch,
    ) -> io::Result<(Box<dyn Process>, mpsc::UnboundedReceiver<Heard>)> {
        let (running, heard) = Running::start(launch)?;
        Ok((Box::new(running), heard))
    }
}

/// An agent's program, running.
pub struct Running {
    child: Child,
    input: ChildStdin,
}

impl Running {
    fn start(launch: &Launch) -> io::Result<(Self, mpsc::UnboundedReceiver<Heard>)> {
        let mut command = Command::new(&launch.program);
        command
            .args(&launch.arguments)
            .current_dir(&launch.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // An agent installed through npm is a script that `node` runs.
        crate::user_path::give(&mut command, &crate::user_path::path_now());
        for (name, value) in &launch.environment {
            command.env(name, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn()?;
        let input = child.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let errors = child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let (heard, hearing) = mpsc::unbounded();
        let written = Arc::new(Mutex::new(Vec::new()));
        let errors = {
            let written = written.clone();
            std::thread::Builder::new()
                .name("chat-errors".into())
                .spawn(move || {
                    let mut errors = errors;
                    let mut chunk = [0u8; 1024];
                    while let Ok(read) = errors.read(&mut chunk) {
                        if read == 0 {
                            break;
                        }
                        let mut written = written.lock().unwrap_or_else(|e| e.into_inner());
                        written.extend_from_slice(&chunk[..read]);
                        let over = written.len().saturating_sub(ERRORS_KEPT);
                        written.drain(..over);
                    }
                })?
        };
        std::thread::Builder::new()
            .name("chat-output".into())
            .spawn(move || {
                for line in BufReader::new(output).lines() {
                    let Ok(line) = line else { break };
                    if heard.unbounded_send(Heard::Line(line)).is_err() {
                        return;
                    }
                }
                let _ = errors.join();
                let written = written.lock().unwrap_or_else(|e| e.into_inner());
                let _ = heard.unbounded_send(Heard::Ended(
                    String::from_utf8_lossy(&written).trim().to_string(),
                ));
            })?;
        Ok((Self { child, input }, hearing))
    }
}

impl Process for Running {
    fn send(&mut self, line: &str) -> io::Result<()> {
        self.input.write_all(line.as_bytes())?;
        self.input.write_all(b"\n")?;
        self.input.flush()
    }

    fn end(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

/// Where `names` is, looked for on the `PATH` of the user's shell as far as
/// it is read (see [`crate::user_path`]), then in `also`.
pub fn find_program(names: &[&str], also: &[PathBuf]) -> Option<PathBuf> {
    // Not waited for: the chat looks from the window. Before the shell
    // answered, the PATH has the folders of Homebrew already.
    let mut folders: Vec<PathBuf> = std::env::split_paths(&crate::user_path::path_now()).collect();
    folders.extend(also.iter().cloned());
    folders
        .iter()
        .flat_map(|folder| names.iter().map(move |name| folder.join(name)))
        .find(|program| program.is_file())
}

/// The user's home folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}
