//! The seam between the chat and the coding agent the user already runs:
//! Claude Code and Codex through their adapters, Gemini CLI, Cursor's
//! agent, opencode. See docs/adr/0007-chat-with-any-coding-agent.md.
//!
//! Every agent is spoken to the same way, in the Agent Client Protocol
//! ([`acp`]): an [`AgentKind`] says only where its program is found and
//! how it is started. The protocol is sans-IO: it says which lines to
//! write and reads the lines the agent writes back into what the chat
//! shows. A [`Session`] puts it together with the program, run by a
//! [`process::Runner`]: the application's runs the real program, and the
//! tests here a fake agent that answers as the real ones do.
//!
//! Every agent is given the browser's tools the same way: as an MCP server,
//! `navi mcp` of the program that runs, known to the browser by the
//! chat's token. The token goes in the environment, or on the agent's
//! input inside the protocol, never among the arguments, which other
//! programs of the computer can read.

pub mod acp;
pub mod install;
pub mod process;
pub mod registry;
pub mod sign_in;

use crate::agent::Ask;
use crate::chat::said::Said;
use futures::channel::mpsc;
use serde_json::Value;
use std::{
    ffi::OsString,
    io,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub use process::{Heard, Launch, Process, Runner, System};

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
            AgentKind::ClaudeCode => "Claude",
            AgentKind::Gemini => "Gemini CLI",
            AgentKind::Cursor => "Cursor",
            AgentKind::OpenCode => "opencode",
            AgentKind::Codex => "Codex",
        }
    }

    /// The arguments its program speaks the protocol with.
    pub fn arguments(self) -> &'static [&'static str] {
        match self {
            AgentKind::Gemini => &["--acp"],
            AgentKind::Cursor | AgentKind::OpenCode => &["acp"],
            // Claude Code and Codex speak it through their adapters,
            // programs of their own (npm's @agentclientprotocol/
            // claude-agent-acp and codex-acp) that speak nothing else.
            AgentKind::ClaudeCode | AgentKind::Codex => &[],
        }
    }

    /// The names of its program, the first found taken.
    fn programs(self) -> &'static [&'static str] {
        match (self, cfg!(windows)) {
            (AgentKind::ClaudeCode, false) => &["claude-agent-acp"],
            (AgentKind::ClaudeCode, true) => &["claude-agent-acp.cmd", "claude-agent-acp.exe"],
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
    /// The one the browser installed comes first (see [`install`]), then
    /// the user's own, found where its installers put it.
    pub fn find(self) -> Option<PathBuf> {
        if let Some(installed) = self.installed_by_browser() {
            return Some(installed.program);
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

    /// The agent as the browser installed it, when it did.
    fn installed_by_browser(self) -> Option<install::Installed> {
        crate::chat::installs::root().and_then(|root| install::installed(self, root))
    }

    /// The arguments and the environment its program at `program` runs
    /// with: the registry's, for the one the browser installed.
    fn run_with(self, program: &Path) -> (Vec<OsString>, Vec<(String, OsString)>) {
        match self.installed_by_browser() {
            Some(installed) if installed.program == program => (
                installed.arguments.into_iter().map(Into::into).collect(),
                installed
                    .environment
                    .into_iter()
                    .map(|(name, value)| (name, value.into()))
                    .collect(),
            ),
            _ => (
                self.arguments().iter().map(Into::into).collect(),
                Vec::new(),
            ),
        }
    }

    /// Its maker's mark: Claude's and Gemini's in their colours, the
    /// others, of one colour, in the theme's ink.
    pub fn logo(self) -> fndn::Glyph {
        use fndn::Glyph;
        match self {
            AgentKind::ClaudeCode => Glyph::Picture("agents/claude.svg".into()),
            AgentKind::Gemini => Glyph::Picture("agents/gemini.svg".into()),
            AgentKind::Cursor => Glyph::Path("agents/cursor.svg".into()),
            AgentKind::OpenCode => Glyph::Path("agents/opencode.svg".into()),
            AgentKind::Codex => Glyph::Path("agents/openai.svg".into()),
        }
    }

    /// What installing it takes, said before it is installed.
    pub fn install_note(self) -> &'static str {
        match self {
            // The registry has them as npm packages alone.
            AgentKind::Gemini | AgentKind::Codex => "Requires Node.js",
            _ => "",
        }
    }

    /// Whether the browser can run its sign-in from its program.
    pub fn signs_in(self) -> bool {
        self != AgentKind::Codex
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
        if self.signs_in() {
            format!("{} isn't signed in. Sign in, then try again.", self.name())
        } else {
            format!(
                "{} isn't signed in. Run `{line}` in a terminal, then try again.",
                self.name()
            )
        }
    }

    /// How its program at `program` is run for a chat set up as `setup`.
    pub fn launch(self, program: &Path, setup: &Setup) -> Launch {
        let (arguments, mut environment) = self.run_with(program);
        // Also given to `navi mcp` inside the protocol: an agent that drops
        // that leaves it this one, inherited.
        environment.push((
            crate::agent::CHAT_TOKEN.to_string(),
            setup.token.clone().into(),
        ));
        Launch {
            program: program.to_path_buf(),
            arguments,
            environment,
            folder: setup.folder.clone(),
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

/// What a short session of `kind` is for, as the helpers run them.
pub struct Brief<'a> {
    pub instructions: &'a str,
    /// The question, or `None` to learn the session's options alone.
    pub question: Option<&'a str>,
    /// The model wanted, by its value: the quickest the agent offers when
    /// `None`, or the agent's own when it offers none that reads quick.
    pub model: Option<&'a str>,
}

/// The value of the quickest model among `choices`, by value and name, as
/// their names tell: Haiku, Flash, Mini and the like. `None` when none
/// reads quick.
pub fn quickest(choices: &[(String, String)]) -> Option<String> {
    const QUICK: [&str; 7] = ["haiku", "flash", "mini", "lite", "nano", "fast", "small"];
    QUICK.iter().find_map(|word| {
        choices
            .iter()
            .find(|(value, name)| {
                value.to_lowercase().contains(word) || name.to_lowercase().contains(word)
            })
            .map(|(value, _)| value.clone())
    })
}

/// The changes to make to the session's `options` for a helper: the model
/// wanted (see [`Brief::model`]), and the lowest effort offered.
pub fn helper_choices(options: &[ConfigOption], model: Option<&str>) -> Vec<(String, String)> {
    let mut changes = Vec::new();
    if let Some(option) = options
        .iter()
        .find(|option| option.category.as_deref() == Some("model"))
    {
        let wanted = model
            .filter(|model| option.choices.iter().any(|(value, _)| value == model))
            .map(str::to_string)
            .or_else(|| quickest(&option.choices));
        if let Some(wanted) = wanted.filter(|wanted| *wanted != option.current) {
            changes.push((option.id.clone(), wanted));
        }
    }
    if let Some(option) = options
        .iter()
        .find(|option| option.category.as_deref() == Some("thought_level"))
        && let Some(lowest) = ["none", "minimal", "low"]
            .iter()
            .find(|level| option.choices.iter().any(|(value, _)| value == *level))
        && option.current != *lowest
    {
        changes.push((option.id.clone(), lowest.to_string()));
    }
    changes
}

/// Runs `kind`'s program at `program` for one short session in `folder`,
/// given none of the browser's tools, every tool of its own it asks for
/// refused: what it answered to `brief`'s question, and the options it
/// offered, or why it didn't, within `time`. The helpers' model and effort
/// are set before the question. Waits on this thread.
pub fn ask(
    runner: &dyn Runner,
    kind: AgentKind,
    program: &Path,
    folder: &Path,
    brief: &Brief,
    time: Duration,
) -> Result<(String, Vec<ConfigOption>), String> {
    let (arguments, environment) = kind.run_with(program);
    let launch = Launch {
        program: program.to_path_buf(),
        arguments,
        environment,
        folder: folder.to_path_buf(),
    };
    let (mut process, mut heard) = runner
        .start(&launch)
        .map_err(|error| format!("{} couldn't be started: {error}", kind.name()))?;
    let mut protocol = acp::Acp::with(
        kind,
        folder.to_path_buf(),
        Vec::new(),
        brief.instructions.to_string(),
    );
    let mut write = |lines: Vec<String>| -> Result<(), String> {
        for line in lines {
            process
                .send(&line)
                .map_err(|error| format!("{} stopped: {error}", kind.name()))?;
        }
        Ok(())
    };
    let deadline = Instant::now() + time;
    let mut answer = String::new();
    let mut options: Vec<ConfigOption> = Vec::new();
    // The session is there; the changes asked for wait on their answers;
    // the question went.
    let (mut ready, mut changing, mut asked) = (false, 0usize, false);
    let answered = 'heard: {
        if let Err(error) = write(protocol.open()) {
            break 'heard Err(error);
        }
        loop {
            let line = match heard.try_recv() {
                Ok(Heard::Line(line)) => line,
                Ok(Heard::Ended(errors)) => {
                    if !errors.is_empty() {
                        log::warn!("helpers: {} ended: {errors}", kind.name());
                    }
                    break 'heard Err(format!("{} stopped before it answered.", kind.name()));
                }
                Err(_) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                Err(_) => break 'heard Err(format!("{} took too long to answer.", kind.name())),
            };
            let reading = protocol.read(&line);
            if let Err(error) = write(reading.replies) {
                break 'heard Err(error);
            }
            let mut offered = false;
            for event in reading.events {
                match event {
                    Event::Asked(question, _) => {
                        if let Err(error) = write(protocol.answer(&question, Answer::Deny)) {
                            break 'heard Err(error);
                        }
                    }
                    Event::Said(Said::Text { text, .. }) => answer.push_str(&text),
                    Event::Said(Said::Ended {
                        failed: true, text, ..
                    }) => break 'heard Err(text),
                    Event::Said(Said::Ended { .. }) => break 'heard Ok(answer),
                    Event::Ready => ready = true,
                    Event::Options(given) => {
                        if ready && !asked && changing > 0 {
                            changing -= 1;
                        } else {
                            offered = true;
                        }
                        options = given;
                    }
                    Event::Said(_) | Event::Logins(_) => {}
                }
            }
            if !ready || asked {
                continue;
            }
            let Some(question) = brief.question else {
                // Its options were what was wanted.
                break 'heard Ok(String::new());
            };
            if offered {
                for (id, value) in helper_choices(&options, brief.model) {
                    if let Err(error) = write(protocol.set_option(&id, &value)) {
                        break 'heard Err(error);
                    }
                    changing += 1;
                }
            }
            if changing == 0 {
                asked = true;
                if let Err(error) = write(protocol.prompt(question)) {
                    break 'heard Err(error);
                }
            }
        }
    };
    process.end();
    answered.map(|answer| (answer, options))
}

/// What the chat gives the agent it starts.
#[derive(Clone, Debug, Default)]
pub struct Setup {
    /// The program that serves `navi mcp`: the browser's own.
    pub navi: PathBuf,
    /// The profile `navi mcp` opens, when it is one for trying: the user's
    /// own is the one it opens by itself.
    pub trying_profile: Option<PathBuf>,
    /// Where the agent runs: the mods folder.
    pub folder: PathBuf,
    /// What `navi mcp` says to be known as this chat's.
    pub token: String,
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

    /// The id of the answer of kind `kind`, when it is offered.
    pub fn option(&self, kind: OptionKind) -> Option<&str> {
        self.options
            .iter()
            .find(|(_, offered)| *offered == kind)
            .map(|(id, _)| id.as_str())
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

/// A choice the agent offers for its session, such as its model or how
/// hard it thinks, by its id, as the protocol's session config options
/// give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigOption {
    pub id: String,
    pub name: String,
    /// What it is about: `model`, `thought_level` (its effort), `mode`, or
    /// another the agent names.
    pub category: Option<String>,
    /// The value chosen now.
    pub current: String,
    /// The values it takes, each with its name.
    pub choices: Vec<(String, String)>,
}

/// What the chat takes from an agent's line.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Said(Said),
    /// The agent asks the user, through its protocol.
    Asked(Question, Ask),
    /// The choices the agent offers for the session, as they stand now.
    Options(Vec<ConfigOption>),
    /// The ways the agent says it is signed in to, in a terminal.
    Logins(Vec<Login>),
    /// The session is there: the agent is signed in.
    Ready,
}

/// A sign-in the agent offers, run in a terminal: its own program with
/// these arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Login {
    pub id: String,
    pub name: String,
    pub arguments: Vec<String>,
}

/// What a line of the agent's comes to: what the chat shows of it, and the
/// lines that answer it.
#[derive(Debug, Default, PartialEq)]
pub struct Reading {
    pub events: Vec<Event>,
    pub replies: Vec<String>,
}

/// A coding agent running for one conversation of the chat.
pub struct Session {
    kind: AgentKind,
    process: Box<dyn Process>,
    protocol: acp::Acp,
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
        let (process, heard) = runner
            .start(&kind.launch(program, setup))
            .map_err(|error| format!("{} couldn't be started: {error}", kind.name()))?;
        let mut session = Self {
            kind,
            process,
            protocol: acp::Acp::new(kind, setup),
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

    /// Sets the agent's option `id` to `value`, for the session.
    pub fn set_option(&mut self, id: &str, value: &str) -> io::Result<()> {
        let lines = self.protocol.set_option(id, value);
        self.write(&lines)
    }

    /// Gives the agent the user's answer to a question it asked.
    pub fn answer(&mut self, question: &Question, answer: Answer) -> io::Result<()> {
        let lines = self.protocol.answer(question, answer);
        self.write(&lines)
    }

    /// Ends the program.
    pub fn end(&mut self) {
        self.process.end();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.end();
    }
}

#[cfg(test)]
mod tests;
