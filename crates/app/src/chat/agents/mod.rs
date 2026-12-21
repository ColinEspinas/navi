//! The seam between the chat and the coding agent the user already runs:
//! Claude Code, Gemini CLI, Cursor's agent, opencode, Codex through its
//! adapter. See docs/adr/0007-chat-with-any-coding-agent.md.
//!
//! An [`AgentKind`] says where an agent's program is found, how it is
//! started and which [`Protocol`] it speaks: Claude Code its own
//! stream-JSON ([`claude_code`]), every other the Agent Client Protocol
//! ([`acp`]). A protocol is sans-IO: it says which lines to write and
//! reads the lines the agent writes back into what the chat shows. A
//! [`Session`] puts one together with the program, run by a
//! [`process::Runner`]: the application's runs the real program, and the
//! tests here a fake agent that answers as the real ones do.
//!
//! Every agent is given the browser's tools the same way: as an MCP server,
//! `navi mcp` of the program that runs, known to the browser by the
//! chat's token. The token goes in the environment, or on the agent's
//! input inside the protocol, never among the arguments, which other
//! programs of the computer can read.

pub mod acp;
pub mod claude_code;
pub mod process;

use crate::agent::Ask;
use crate::chat::stream::Said;
use futures::channel::mpsc;
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
};

pub use process::{Heard, Launch, Process, Runner, System};

/// How the agent is spoken to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speaks {
    /// Claude Code's own stream-JSON.
    ClaudeStream,
    /// The Agent Client Protocol, started with these arguments.
    Acp(&'static [&'static str]),
}

/// A coding agent the chat can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentKind {
    ClaudeCode,
    Gemini,
    Cursor,
    OpenCode,
    Codex,
}

impl AgentKind {
    /// Every agent, in the order the chat picks one when the user chose
    /// none: Claude Code first, as before there was a choice.
    pub const ALL: [AgentKind; 5] = [
        AgentKind::ClaudeCode,
        AgentKind::Gemini,
        AgentKind::Cursor,
        AgentKind::OpenCode,
        AgentKind::Codex,
    ];

    /// How the settings name it.
    pub fn id(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "claude-code",
            AgentKind::Gemini => "gemini",
            AgentKind::Cursor => "cursor",
            AgentKind::OpenCode => "opencode",
            AgentKind::Codex => "codex",
        }
    }

    /// The agent the settings name `id`.
    pub fn of(id: &str) -> Option<AgentKind> {
        Self::ALL.into_iter().find(|kind| kind.id() == id)
    }

    /// Its name, as the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => "Claude Code",
            AgentKind::Gemini => "Gemini CLI",
            AgentKind::Cursor => "Cursor",
            AgentKind::OpenCode => "opencode",
            AgentKind::Codex => "Codex",
        }
    }

    /// How it is spoken to.
    pub fn speaks(self) -> Speaks {
        match self {
            AgentKind::ClaudeCode => Speaks::ClaudeStream,
            AgentKind::Gemini => Speaks::Acp(&["--acp"]),
            AgentKind::Cursor | AgentKind::OpenCode => Speaks::Acp(&["acp"]),
            // Codex speaks the protocol through its adapter, a program of
            // its own (npm's @agentclientprotocol/codex-acp).
            AgentKind::Codex => Speaks::Acp(&[]),
        }
    }

    /// The names of its program, the first found taken.
    fn programs(self) -> &'static [&'static str] {
        match (self, cfg!(windows)) {
            (AgentKind::ClaudeCode, _) => &[],
            (AgentKind::Gemini, false) => &["gemini"],
            (AgentKind::Gemini, true) => &["gemini.cmd", "gemini.exe"],
            (AgentKind::Cursor, false) => &["cursor-agent"],
            (AgentKind::Cursor, true) => &["cursor-agent.exe", "cursor-agent.cmd"],
            (AgentKind::OpenCode, false) => &["opencode"],
            (AgentKind::OpenCode, true) => &["opencode.exe", "opencode.cmd"],
            (AgentKind::Codex, false) => &["codex-acp"],
            (AgentKind::Codex, true) => &["codex-acp.exe", "codex-acp.cmd"],
        }
    }

    /// Where its program is, when it is installed.
    pub fn find(self) -> Option<PathBuf> {
        if self == AgentKind::ClaudeCode {
            return claude_code::find();
        }
        let mut also = Vec::new();
        if let Some(home) = process::home() {
            also.push(home.join(".local").join("bin"));
            match self {
                AgentKind::OpenCode => also.push(home.join(".opencode").join("bin")),
                AgentKind::Codex | AgentKind::Gemini => {
                    also.push(home.join(".cargo").join("bin"));
                }
                _ => {}
            }
        }
        if cfg!(windows)
            && let Some(app_data) = std::env::var_os("APPDATA")
        {
            also.push(PathBuf::from(app_data).join("npm"));
        }
        process::find_program(self.programs(), &also)
    }

    /// Where the user learns to install it.
    pub fn install_url(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => claude_code::INSTALL_URL,
            AgentKind::Gemini => "https://github.com/google-gemini/gemini-cli#-installation",
            AgentKind::Cursor => "https://cursor.com/cli",
            AgentKind::OpenCode => "https://opencode.ai/docs/",
            AgentKind::Codex => "https://github.com/agentclientprotocol/codex-acp",
        }
    }

    /// What the user does to set it up, in a sentence: install it, and
    /// sign in once in a terminal.
    pub fn setup_steps(self) -> &'static str {
        match self {
            AgentKind::ClaudeCode => {
                "Install Claude Code, then run claude in a terminal once to sign in."
            }
            AgentKind::Gemini => {
                "Install Gemini CLI, then run gemini in a terminal once to sign in."
            }
            AgentKind::Cursor => {
                "Install Cursor's command-line agent, then run cursor-agent login in a terminal."
            }
            AgentKind::OpenCode => "Install opencode, then run opencode auth login in a terminal.",
            AgentKind::Codex => {
                "Install Codex and its adapter codex-acp, then run codex login in a terminal."
            }
        }
    }

    /// What the chat says when the agent answers that no one is signed in.
    pub fn signed_out(self) -> String {
        let line = match self {
            AgentKind::ClaudeCode => "claude",
            AgentKind::Gemini => "gemini",
            AgentKind::Cursor => "cursor-agent login",
            AgentKind::OpenCode => "opencode auth login",
            AgentKind::Codex => "codex login",
        };
        format!(
            "{} isn't signed in. Run `{line}` in a terminal and sign in, then send your message again.",
            self.name()
        )
    }

    /// The protocol it is spoken to in, for a chat set up as `setup`.
    pub fn protocol(self, setup: &Setup) -> Box<dyn Protocol> {
        match self.speaks() {
            Speaks::ClaudeStream => Box::<claude_code::StreamJson>::default(),
            Speaks::Acp(_) => Box::new(acp::Acp::new(self, setup)),
        }
    }

    /// How its program at `program` is run for a chat set up as `setup`.
    pub fn launch(self, program: &Path, setup: &Setup) -> Result<Launch, String> {
        match self.speaks() {
            Speaks::ClaudeStream => claude_code::launch(program, setup),
            Speaks::Acp(arguments) => Ok(Launch {
                program: program.to_path_buf(),
                arguments: arguments.iter().map(Into::into).collect(),
                // Also given to `navi mcp` inside the protocol: an agent
                // that drops that leaves it this one, inherited.
                environment: vec![(
                    crate::agent::CHAT_TOKEN.to_string(),
                    setup.token.clone().into(),
                )],
                folder: setup.folder.clone(),
                made: Vec::new(),
            }),
        }
    }
}

/// The agents installed on this computer, in the order of [`AgentKind::ALL`].
pub fn installed() -> Vec<(AgentKind, PathBuf)> {
    AgentKind::ALL
        .into_iter()
        .filter_map(|kind| kind.find().map(|program| (kind, program)))
        .collect()
}

/// The agent the chat runs: the one the user chose, installed or not (the
/// chat then says how to set it up, and never runs another in its place);
/// without a choice, the first installed.
pub fn chosen(choice: Option<&str>) -> Option<(AgentKind, Option<PathBuf>)> {
    match choice.and_then(AgentKind::of) {
        Some(kind) => Some((kind, kind.find())),
        None => installed()
            .into_iter()
            .next()
            .map(|(kind, program)| (kind, Some(program))),
    }
}

/// What the chat gives the agent it starts.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// The program that serves `navi mcp`: the browser's own.
    pub navi: PathBuf,
    /// The profile `navi mcp` opens, when it is one for trying: the user's
    /// own is the one it opens by itself.
    pub trying_profile: Option<PathBuf>,
    /// The profile's folder, where a file made for the run is kept.
    pub profile_folder: PathBuf,
    /// Where the agent runs: the mods folder.
    pub folder: PathBuf,
    /// What `navi mcp` says to be known as this chat's.
    pub token: String,
}

impl Setup {
    /// A few characters of the token, to tell this chat's files apart:
    /// not enough to guess the rest.
    pub fn token_tag(&self) -> &str {
        &self.token[..self.token.len().min(8)]
    }
}

/// What the user is asked by the agent itself, through its protocol: the
/// request to answer, and the answers it takes.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// The request's id, as the agent gave it.
    pub id: Value,
    /// The answers it offers, by their id, and their kind.
    pub options: Vec<(String, OptionKind)>,
}

impl Question {
    /// Whether the agent offers to stop asking for this.
    pub fn offers_always(&self) -> bool {
        self.options
            .iter()
            .any(|(_, kind)| *kind == OptionKind::AllowAlways)
    }
}

/// What an answer the agent offers does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionKind {
    AllowOnce,
    AllowAlways,
    RejectOnce,
    RejectAlways,
}

/// The user's answer to a question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Deny,
    Allow,
    /// Allow it, and this kind of thing again in this conversation.
    AlwaysAllow,
}

/// What the chat takes from an agent's line.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Said(Said),
    /// The agent asks the user, through its protocol.
    Asked(Question, Ask),
}

/// What a line of the agent's comes to: what the chat shows of it, and the
/// lines that answer it.
#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    pub events: Vec<Event>,
    pub replies: Vec<String>,
}

/// How the chat speaks to an agent, without its program: the lines to
/// write, and what the lines it writes back say.
pub trait Protocol {
    /// The lines written as the program starts, before any message.
    fn open(&mut self) -> Vec<String>;
    /// The lines that give the agent the user's message. Written once the
    /// agent is ready, which the protocol waits for.
    fn prompt(&mut self, message: &str) -> Vec<String>;
    /// The lines that ask the agent to stop the turn under way, keeping
    /// the conversation.
    fn interrupt(&mut self) -> Vec<String>;
    /// Reads a line the agent wrote.
    fn read(&mut self, line: &str) -> Reading;
    /// The lines that give the agent the user's answer to `question`.
    fn answer(&mut self, question: &Question, answer: Answer) -> Vec<String>;
}

/// A coding agent running for one conversation of the chat.
pub struct Session {
    kind: AgentKind,
    process: Box<dyn Process>,
    protocol: Box<dyn Protocol>,
    made: Vec<PathBuf>,
}

impl Session {
    /// Starts `kind`'s program at `program` for a chat set up as `setup`:
    /// what it says is heard on the receiver, to be given to
    /// [`Session::heard`].
    pub fn start(
        runner: &dyn Runner,
        kind: AgentKind,
        program: &Path,
        setup: &Setup,
    ) -> Result<(Self, mpsc::UnboundedReceiver<Heard>), String> {
        let launch = kind.launch(program, setup)?;
        let (process, heard) = runner.start(&launch).map_err(|error| {
            for made in &launch.made {
                let _ = std::fs::remove_file(made);
            }
            format!("{} couldn't be started: {error}", kind.name())
        })?;
        let mut session = Self {
            kind,
            process,
            protocol: kind.protocol(setup),
            made: launch.made,
        };
        let opening = session.protocol.open();
        session
            .write(&opening)
            .map_err(|error| format!("{} couldn't be started: {error}", kind.name()))?;
        Ok((session, heard))
    }

    pub fn kind(&self) -> AgentKind {
        self.kind
    }

    fn write(&mut self, lines: &[String]) -> io::Result<()> {
        for line in lines {
            self.process.send(line)?;
        }
        Ok(())
    }

    /// Gives the agent the user's message.
    pub fn send(&mut self, message: &str) -> io::Result<()> {
        let lines = self.protocol.prompt(message);
        self.write(&lines)
    }

    /// Asks the agent to stop the turn under way.
    pub fn interrupt(&mut self) -> io::Result<()> {
        let lines = self.protocol.interrupt();
        self.write(&lines)
    }

    /// Takes in a line the agent wrote, answering what the protocol
    /// answers by itself: what the chat shows of it.
    pub fn heard(&mut self, line: &str) -> Vec<Event> {
        let reading = self.protocol.read(line);
        if let Err(error) = self.write(&reading.replies) {
            log::warn!("chat: {} couldn't be answered: {error}", self.kind.name());
        }
        reading.events
    }

    /// Gives the agent the user's answer to a question it asked.
    pub fn answer(&mut self, question: &Question, answer: Answer) -> io::Result<()> {
        let lines = self.protocol.answer(question, answer);
        self.write(&lines)
    }

    /// Ends the program, and removes what was made for it.
    pub fn end(&mut self) {
        self.process.end();
        for made in self.made.drain(..) {
            let _ = std::fs::remove_file(made);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests;
