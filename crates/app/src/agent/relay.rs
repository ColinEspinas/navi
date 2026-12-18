//! `navi mcp`: an MCP server over standard input and output that hands
//! each call of a tool to the browser running on the same profile.
//!
//! The handshake and the list of tools are answered here, without the
//! browser: an MCP client starts its servers as it starts, and the browser
//! is not to open each time it does. The first call of a tool reaches the
//! browser, starting it when it isn't running and the user allowed AI
//! tools in its settings.

use super::{
    link::{self, Endpoint, Stream},
    mcp::{Client, Runner, Server},
    tools::{ToolCall, ToolResult},
};
use crate::profile::Profile;
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    time::{Duration, Instant},
};

/// How long a browser that was started is waited for.
const START_TIMEOUT: Duration = Duration::from_secs(45);

/// The variable through which the browser gives the chat it starts its
/// token: `navi mcp` run with it is the chat's, and says so in its hello.
pub const CHAT_TOKEN: &str = "NAVI_CHAT_TOKEN";

/// What is said when the user has not allowed AI tools.
pub const OFF: &str = "Browser control is off. Ask the user to turn on \"Allow AI tools to control the browser\" in Navi's Settings, under Claude and AI tools.";

/// Serves MCP on standard input and output until the client leaves.
pub fn serve() -> i32 {
    let profile = match Profile::open() {
        Ok(profile) => profile,
        Err(error) => {
            eprintln!("navi mcp: the profile could not be opened: {error:#}");
            return 1;
        }
    };
    let chat = std::env::var(CHAT_TOKEN)
        .ok()
        .filter(|token| !token.trim().is_empty());
    let mut server = if chat.is_some() {
        Server::for_chat()
    } else {
        Server::default()
    };
    let mut relay = Relay {
        directory: profile.directory().to_path_buf(),
        profile,
        chat,
        stream: None,
        ended: None,
    };
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if let Some(reply) = server.handle(&line, &mut relay)
            && writeln!(stdout, "{reply}")
                .and_then(|()| stdout.flush())
                .is_err()
        {
            break;
        }
    }
    0
}

struct Relay {
    profile: Profile,
    directory: PathBuf,
    /// The token of the chat inside the browser that started this relay.
    chat: Option<String>,
    /// The connection to the browser, once a tool was called.
    stream: Option<Stream>,
    /// Why the browser will not answer any more: the user stopped the
    /// client, or refused it.
    ended: Option<String>,
}

impl Relay {
    /// Connects to the browser, starting it when it isn't running, and says
    /// hello as `client`.
    fn connect(&mut self, client: &Client) -> Result<Stream, String> {
        let endpoint = Endpoint::of(&self.directory);
        let mut stream = match link::connect(&endpoint) {
            Ok(stream) => stream,
            Err(_) => {
                // None listens: the browser isn't running, or it runs with
                // AI tools off. The chat's browser is gone: none is started.
                if self.chat.is_some() {
                    return Err("The browser that started this chat closed.".into());
                }
                if !self.profile.load_settings().ai_control {
                    return Err(OFF.into());
                }
                start_browser()
                    .map_err(|error| format!("The browser couldn't be started: {error}"))?;
                let start = Instant::now();
                loop {
                    std::thread::sleep(Duration::from_millis(250));
                    match link::connect(&endpoint) {
                        Ok(stream) => break stream,
                        Err(_) if start.elapsed() < START_TIMEOUT => continue,
                        Err(_) => {
                            return Err(
                                "The browser was started but didn't answer. If it is open, check that browser control is on in Settings."
                                    .into(),
                            );
                        }
                    }
                }
            }
        };
        let secret = link::read_secret(&self.directory)
            .ok_or("The browser hasn't made the key for AI tools yet. Turn on browser control in Settings.")?;
        let said = stream
            .write(&link::hello(&secret, client, self.chat.as_deref()))
            .and_then(|()| stream.read())
            .map_err(|error| format!("The browser didn't answer: {error}"))?;
        match said {
            Some(said) if said.get("welcome").is_some() => Ok(stream),
            Some(said) => Err(said
                .get("refused")
                .and_then(Value::as_str)
                .unwrap_or("The browser refused the connection.")
                .to_string()),
            None => Err("The browser closed the connection.".into()),
        }
    }

    /// Asks the browser for a call, and reads its answer.
    fn ask(
        &mut self,
        client: &Client,
        name: &str,
        arguments: &Value,
    ) -> Result<ToolResult, String> {
        if self.stream.is_none() {
            self.stream = Some(self.connect(client)?);
        }
        let stream = self.stream.as_mut().expect("connected above");
        let asked = json!({ "call": { "name": name, "arguments": arguments } });
        let answer = stream.write(&asked).and_then(|()| stream.read());
        match answer {
            Ok(Some(answer)) => {
                if let Some(result) = answer.get("result").and_then(ToolResult::from_mcp) {
                    return Ok(result);
                }
                let ended = answer
                    .get("ended")
                    .and_then(Value::as_str)
                    .unwrap_or("The browser ended the connection.")
                    .to_string();
                self.stream = None;
                self.ended = Some(ended.clone());
                Err(ended)
            }
            // The browser closed, or cut the connection: the user stopped
            // the client from its window, or quit it. Either way it is not
            // reached again from this session.
            Ok(None) | Err(_) => {
                self.stream = None;
                let ended = "The connection to the browser ended: the user stopped access or closed the browser. Don't retry; tell the user.".to_string();
                self.ended = Some(ended.clone());
                Err(ended)
            }
        }
    }
}

impl Runner for Relay {
    fn call(&mut self, client: &Client, call: ToolCall, arguments: &Value) -> ToolResult {
        if let Some(ended) = &self.ended {
            return ToolResult::error(ended.clone());
        }
        self.ask(client, call.name(), arguments)
            .unwrap_or_else(ToolResult::error)
    }
}

/// Starts the browser of the same program and profile, on its own: it
/// lives on when the client ends this server.
fn start_browser() -> io::Result<()> {
    let program = std::env::current_exe()?;
    let mut command = std::process::Command::new(program);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        // Out of the client's job, when it lets go: closing the client
        // does not close the browser.
        command.creation_flags(
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB,
        );
        if command.spawn().is_ok() {
            return Ok(());
        }
        command.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt as _;
        command.process_group(0);
    }
    command.spawn().map(drop)
}
