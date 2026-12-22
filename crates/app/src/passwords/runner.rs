//! Runs the command-line tools of the password managers: 1Password's `op`
//! and Bitwarden's `bw`, as the user's shell finds them.
//!
//! The tool is looked for each time it is run, on the `PATH` of the user's
//! shell, which it is run with too (see [`crate::user_path`]): one the user
//! installs while the browser runs is found on the next try, in a folder of
//! that `PATH`. Its input is written from a thread of its own, so that a tool
//! that writes before it has read all of it never waits on the browser.
//! What it writes out is kept in a buffer wiped once read.
//!
//! A conversation, for signing in, keeps the tool's input open for the
//! answers, and reads its error output on a thread of its own as it comes:
//! the tool asks there, without ending the line. A conversation dropped
//! before the tool ended stops it, and on Windows the programs it started
//! with it: a tool installed through npm is a script that starts Node.

use crate::user_path;
use browser_core::passwords::{
    Secret,
    manager::{Command, Conversation, Heard, ManagerId, Output, Problem, Runner, Stop},
};
use std::{
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::{self, Child, ChildStdin, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread::JoinHandle,
};
use zeroize::Zeroizing;

/// Runs the tools installed on this computer.
pub struct SystemRunner;

impl Runner for SystemRunner {
    fn installed(&self, manager: ManagerId) -> bool {
        find_tool(manager.tool()).is_some()
    }

    fn run(&self, manager: ManagerId, command: Command) -> Result<Output, Problem> {
        let tool = find_tool(manager.tool()).ok_or(Problem::NotInstalled)?;
        let mut child = process_of(&tool, &command, command.input.is_some())
            .spawn()
            .map_err(|error| could_not_run(manager, error))?;
        let writing = match (command.input, child.stdin.take()) {
            (Some(input), Some(mut stdin)) => Some(std::thread::spawn(move || {
                // A tool that stops reading early closes its end: what it
                // did with the rest is in what it answers.
                let _ = stdin.write_all(&input);
            })),
            _ => None,
        };
        let reading = read_out(&mut child);
        let mut stderr = Vec::new();
        if let Some(mut err) = child.stderr.take() {
            let _ = err.read_to_end(&mut stderr);
        }
        let stdout = reading
            .and_then(|reading| reading.join().ok())
            .unwrap_or_default();
        if let Some(writing) = writing {
            let _ = writing.join();
        }
        let status = child
            .wait()
            .map_err(|error| could_not_run(manager, error))?;
        Ok(Output {
            success: status.success(),
            stdout,
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        })
    }

    fn talk(&self, manager: ManagerId, command: Command) -> Result<Box<dyn Conversation>, Problem> {
        let tool = find_tool(manager.tool()).ok_or(Problem::NotInstalled)?;
        let mut child = process_of(&tool, &command, true)
            .spawn()
            .map_err(|error| could_not_run(manager, error))?;
        #[cfg(windows)]
        let job = job::Job::holding(&child).map(Arc::new);
        let stdin = child.stdin.take();
        let reading = read_out(&mut child);
        let (heard, said) = mpsc::channel();
        if let Some(mut err) = child.stderr.take() {
            std::thread::spawn(move || {
                let mut buffer = [0u8; 1024];
                loop {
                    match err.read(&mut buffer) {
                        Ok(0) | Err(_) => break,
                        Ok(read) => {
                            if heard.send(buffer[..read].to_vec()).is_err() {
                                break;
                            }
                        }
                    }
                }
            });
        }
        Ok(Box::new(Talk {
            child: Arc::new(Mutex::new(child)),
            stdin,
            said,
            reading,
            undecoded: Vec::new(),
            ended: false,
            #[cfg(windows)]
            job,
        }))
    }
}

/// The process of `tool` for `command`, its outputs read, its input open
/// when `input`.
fn process_of(tool: &Path, command: &Command, input: bool) -> process::Command {
    let mut child = process::Command::new(tool);
    child
        .args(&command.arguments)
        .stdin(if input { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A tool installed through npm is a script that `node` runs: it is
    // found on the same PATH as the tool.
    user_path::give(&mut child, &user_path::path());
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
    child
}

fn could_not_run(manager: ManagerId, error: std::io::Error) -> Problem {
    Problem::Failed(format!("{} could not be run: {error}", manager.tool()))
}

/// Reads all the child writes out, on a thread of its own.
fn read_out(child: &mut Child) -> Option<JoinHandle<Zeroizing<Vec<u8>>>> {
    child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut read = Zeroizing::new(Vec::new());
            let _ = out.read_to_end(&mut read);
            read
        })
    })
}

/// A tool started for a conversation.
struct Talk {
    /// Shared with what stops it: it is never held while waiting.
    child: Arc<Mutex<Child>>,
    /// Its input, open until it ends.
    stdin: Option<ChildStdin>,
    /// What it writes on its error output, as it writes it.
    said: mpsc::Receiver<Vec<u8>>,
    reading: Option<JoinHandle<Zeroizing<Vec<u8>>>>,
    /// The start of a character it wrote the rest of not yet.
    undecoded: Vec<u8>,
    ended: bool,
    /// The tool and the programs it started, on Windows.
    #[cfg(windows)]
    job: Option<Arc<job::Job>>,
}

impl Conversation for Talk {
    fn stopper(&self) -> Stop {
        let child = self.child.clone();
        #[cfg(windows)]
        let job = self.job.clone();
        Arc::new(move || {
            // The programs the tool started hold its error output open:
            // they are stopped with it.
            #[cfg(windows)]
            if let Some(job) = &job {
                job.stop();
            }
            if let Ok(mut child) = child.lock() {
                let _ = child.kill();
            }
        })
    }

    fn hear(&mut self) -> Heard {
        if let Ok(bytes) = self.said.recv() {
            self.undecoded.extend(bytes);
            let whole = match std::str::from_utf8(&self.undecoded) {
                Ok(_) => self.undecoded.len(),
                Err(error) if error.error_len().is_none() => error.valid_up_to(),
                // Not UTF-8 at all: read as best it can be.
                Err(_) => self.undecoded.len(),
            };
            let said: Vec<u8> = self.undecoded.drain(..whole).collect();
            return Heard::Said(String::from_utf8_lossy(&said).into_owned());
        }
        self.stdin = None;
        let stdout = self
            .reading
            .take()
            .and_then(|reading| reading.join().ok())
            .unwrap_or_default();
        let success = self
            .child
            .lock()
            .is_ok_and(|mut child| child.wait().is_ok_and(|status| status.success()));
        self.ended = true;
        Heard::Ended(Output {
            success,
            stdout,
            stderr: String::from_utf8_lossy(&std::mem::take(&mut self.undecoded)).into_owned(),
        })
    }

    fn answer(&mut self, answer: &Secret) -> Result<(), Problem> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| Problem::Failed("the tool stopped reading".into()))?;
        let mut line = Zeroizing::new(Vec::with_capacity(answer.expose().len() + 1));
        line.extend_from_slice(answer.expose().as_bytes());
        line.push(b'\n');
        stdin
            .write_all(&line)
            .and_then(|()| stdin.flush())
            .map_err(|error| Problem::Failed(format!("the tool stopped reading: {error}")))
    }
}

impl Drop for Talk {
    fn drop(&mut self) {
        if !self.ended {
            self.stdin = None;
            if let Ok(mut child) = self.child.lock() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

#[cfg(windows)]
mod job {
    //! A job of Windows that ends the programs in it when it is closed: the
    //! tool, and those it started.

    use std::{os::windows::io::AsRawHandle as _, process::Child};
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
            SetInformationJobObject, TerminateJobObject,
        },
    };

    pub struct Job(HANDLE);

    // The handle is the job's alone, and Windows takes it from any thread.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// A job holding `child`, or `None` when Windows made none: the
        /// tool is still stopped, the programs it started maybe not.
        pub fn holding(child: &Child) -> Option<Self> {
            // SAFETY: the arguments are a null security description and
            // name, a structure of the size given, and two live handles.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return None;
                }
                let job = Job(job);
                let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let limited = SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&raw const limits).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if limited == 0 || AssignProcessToJobObject(job.0, child.as_raw_handle()) == 0 {
                    log::warn!("a password manager's tool could not be put in a job");
                    return None;
                }
                Some(job)
            }
        }
    }

    impl Job {
        /// Stops every program in the job.
        pub fn stop(&self) {
            // SAFETY: the handle is the job's, open until it is dropped.
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            // SAFETY: the handle is the job's, closed once.
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// Where the tool named `name` is, looked for on the `PATH` of the user's
/// shell (see [`user_path`]). On Windows, a tool installed through npm is a
/// `.cmd` script, which is looked for too: the system finds those by their
/// extension.
fn find_tool(name: &str) -> Option<PathBuf> {
    let paths = user_path::path();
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
