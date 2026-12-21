//! The Agent Client Protocol (agentclientprotocol.com), as the chat speaks
//! it to every agent: Claude Code's and Codex's adapters, Gemini CLI,
//! Cursor's agent, opencode. JSON-RPC 2.0, a message a line, the chat the
//! client and the agent the server.
//!
//! What the chat says, in order:
//!
//! - `initialize`, with protocol version 1, and no file system or terminal
//!   of the client's: the agent uses its own;
//! - `session/new`, in the mods folder, with the browser's MCP server:
//!   `navi mcp` of the program that runs, the chat's token in its
//!   environment, which goes on the agent's input and never among the
//!   arguments;
//! - `session/prompt` for each message, the first with the browser's
//!   instructions before it, as the protocol has no system prompt;
//! - `session/cancel` when the user stops the turn.
//!
//! What the agent says that the chat uses: `session/update` notifications
//! (text as it is written, its tools' calls and their ends), its
//! `session/request_permission` requests, and the end of each prompt with
//! its stop reason. A request to use one of the browser's tools, named
//! plainly as the browser's, is allowed by itself, once: those tools ask
//! the user themselves before anything that can't be undone. The user
//! answers every other in the chat. Anything else is
//! let be, and a request the chat does not serve is answered that it
//! isn't there: a newer agent may say more than this reads.

use super::{AgentKind, Answer, ConfigOption, Event, Login, OptionKind, Question, Reading, Setup};
use crate::{agent::Ask, chat::said::Said};
use serde_json::{Value, json};
use std::path::PathBuf;

/// The version of the protocol the chat speaks.
pub const PROTOCOL_VERSION: u64 = 1;
/// JSON-RPC's code for a method that isn't there.
const NO_SUCH_METHOD: i64 = -32601;
/// The protocol's code for a request refused until the user signs in.
const AUTH_REQUIRED: i64 = -32000;

/// What the chat's requests to the agent were, by their id.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    Initialize,
    NewSession,
    Prompt,
    SetOption,
    /// The session's model, as the older `session/set_model` sets it.
    SetModel(String),
}

/// The id the session's models are given when an agent lists them the
/// older way (`models` in `session/new`'s answer, set by
/// `session/set_model`), not as a config option.
pub const SESSION_MODEL: &str = "session-model";

/// The agent spoken to in the Agent Client Protocol.
pub struct Acp {
    kind: AgentKind,
    folder: PathBuf,
    /// The MCP servers it is given: the browser's, for the chat.
    servers: Vec<Value>,
    /// The browser's instructions, sent before the first message.
    instructions: Option<String>,
    next_id: u64,
    requests: Vec<(u64, Asked)>,
    /// The session, once the agent made it.
    session: Option<String>,
    /// The messages written before the session was made.
    waiting: Vec<String>,
    /// The number of the prompt under way, to tell its text apart.
    turn: u64,
    /// The questions the agent asked that the user hasn't answered.
    pending: Vec<Value>,
    /// The session's options as the agent last gave them.
    options: Vec<ConfigOption>,
}

impl Acp {
    /// The agent of the chat set up as `setup`, given the browser's tools.
    pub fn new(kind: AgentKind, setup: &Setup) -> Self {
        Self::with(
            kind,
            setup.folder.clone(),
            vec![mcp_server(setup)],
            crate::chat::instructions::for_agent(),
        )
    }

    /// The agent run in `folder` with the MCP servers `servers`, given
    /// `instructions` before the first message.
    pub fn with(
        kind: AgentKind,
        folder: PathBuf,
        servers: Vec<Value>,
        instructions: String,
    ) -> Self {
        Self {
            kind,
            folder,
            servers,
            instructions: Some(instructions),
            next_id: 0,
            requests: Vec::new(),
            session: None,
            waiting: Vec::new(),
            turn: 0,
            pending: Vec::new(),
            options: Vec::new(),
        }
    }

    fn request(&mut self, asked: Asked, method: &str, params: Value) -> String {
        let id = self.next_id;
        self.next_id += 1;
        self.requests.push((id, asked));
        json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }).to_string()
    }

    fn send_prompt(&mut self, message: &str) -> String {
        let Some(session) = self.session.clone() else {
            return String::new();
        };
        self.turn += 1;
        let mut prompt = Vec::new();
        if let Some(instructions) = self.instructions.take() {
            prompt.push(json!({ "type": "text", "text": instructions }));
        }
        prompt.push(json!({ "type": "text", "text": message }));
        self.request(
            Asked::Prompt,
            "session/prompt",
            json!({ "sessionId": session, "prompt": prompt }),
        )
    }

    /// The turn ends badly, for `why`.
    fn failed(why: String) -> Event {
        Event::Said(Said::Ended {
            failed: true,
            text: why,
            cost_usd: None,
        })
    }

    /// Why a request failed, as the user reads it: a sign-in to make, or
    /// what the agent said.
    fn why(&self, error: &Value) -> String {
        let code = error.get("code").and_then(Value::as_i64);
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let lower = message.to_lowercase();
        if code == Some(AUTH_REQUIRED)
            || lower.contains("auth")
            || lower.contains("login")
            || lower.contains("log in")
            || lower.contains("sign in")
        {
            self.kind.signed_out()
        } else if message.trim().is_empty() {
            format!("{} couldn't answer.", self.kind.name())
        } else {
            format!("{} couldn't answer: {}", self.kind.name(), message.trim())
        }
    }

    /// What an answer to one of the chat's requests says.
    fn answered(&mut self, id: u64, line: &Value) -> Reading {
        let Some(at) = self.requests.iter().position(|(of, _)| *of == id) else {
            return Reading::default();
        };
        let (_, asked) = self.requests.remove(at);
        if let Some(error) = line.get("error") {
            let why = match asked {
                Asked::Initialize => format!(
                    "{} couldn't start: {}",
                    self.kind.name(),
                    error
                        .get("message")
                        .and_then(Value::as_str)
                        .unwrap_or("it gave no reason.")
                ),
                Asked::NewSession | Asked::Prompt => self.why(error),
                // The option stays as it was, which the chat still shows.
                // The options stay as they were: said again, for what
                // showed the change to take it back.
                Asked::SetOption | Asked::SetModel(_) => {
                    log::warn!(
                        "chat: {} refused an option: {}",
                        self.kind.name(),
                        error.get("message").and_then(Value::as_str).unwrap_or("")
                    );
                    return Reading {
                        events: vec![Event::Options(self.options.clone())],
                        replies: Vec::new(),
                    };
                }
            };
            self.waiting.clear();
            return Reading {
                events: vec![Self::failed(why)],
                replies: Vec::new(),
            };
        }
        let result = line.get("result").unwrap_or(&Value::Null);
        match asked {
            Asked::Initialize => {
                let version = result.get("protocolVersion").and_then(Value::as_u64);
                if version != Some(PROTOCOL_VERSION) {
                    self.waiting.clear();
                    return Reading {
                        events: vec![Self::failed(format!(
                            "{} speaks another version of the Agent Client Protocol. Update it, or the browser.",
                            self.kind.name()
                        ))],
                        replies: Vec::new(),
                    };
                }
                let params = json!({
                    "cwd": self.folder,
                    "mcpServers": self.servers,
                });
                let logins = logins_of(result.get("authMethods"));
                Reading {
                    events: if logins.is_empty() {
                        Vec::new()
                    } else {
                        vec![Event::Logins(logins)]
                    },
                    replies: vec![self.request(Asked::NewSession, "session/new", params)],
                }
            }
            Asked::NewSession => {
                let Some(session) = result.get("sessionId").and_then(Value::as_str) else {
                    self.waiting.clear();
                    return Reading {
                        events: vec![Self::failed(format!(
                            "{} didn't start a conversation.",
                            self.kind.name()
                        ))],
                        replies: Vec::new(),
                    };
                };
                self.session = Some(session.to_string());
                let waiting = std::mem::take(&mut self.waiting);
                Reading {
                    events: std::iter::once(Event::Ready)
                        .chain(session_options(result).map(Event::Options))
                        .collect(),
                    replies: waiting
                        .iter()
                        .map(|message| self.send_prompt(message))
                        .collect(),
                }
            }
            Asked::SetOption => Reading {
                events: options_of(result.get("configOptions"))
                    .map(Event::Options)
                    .into_iter()
                    .collect(),
                replies: Vec::new(),
            },
            Asked::SetModel(model) => {
                let mut options = self.options.clone();
                if let Some(option) = options.iter_mut().find(|option| option.id == SESSION_MODEL) {
                    option.current = model;
                }
                Reading {
                    events: vec![Event::Options(options)],
                    replies: Vec::new(),
                }
            }
            Asked::Prompt => {
                self.pending.clear();
                let reason = result
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .unwrap_or("end_turn");
                let name = self.kind.name();
                let (failed, text) = match reason {
                    "max_tokens" => (true, format!("{name} reached its limit and stopped.")),
                    "max_turn_requests" => {
                        (true, format!("{name} took too many steps and stopped."))
                    }
                    "refusal" => (true, format!("{name} declined to answer this.")),
                    // The end of a turn, or of one the user stopped.
                    _ => (false, String::new()),
                };
                Reading {
                    events: vec![Event::Said(Said::Ended {
                        failed,
                        text,
                        cost_usd: None,
                    })],
                    replies: Vec::new(),
                }
            }
        }
    }

    /// What a `session/update` says.
    fn update(&mut self, update: &Value) -> Vec<Event> {
        let kind = update.get("sessionUpdate").and_then(Value::as_str);
        let said = match kind {
            Some("agent_message_chunk") => {
                let content = update.get("content").unwrap_or(&Value::Null);
                let text = match content.get("type").and_then(Value::as_str) {
                    Some("text") => text_of(content.get("text")),
                    _ => String::new(),
                };
                if text.is_empty() {
                    return Vec::new();
                }
                vec![Said::Text {
                    message: format!("acp-{}", self.turn),
                    text,
                }]
            }
            Some("tool_call") => {
                let id = text_of(update.get("toolCallId"));
                let mut said = vec![Said::ToolCalled {
                    id: id.clone(),
                    name: tool_name(update),
                    input: update.get("rawInput").cloned().unwrap_or_else(|| json!({})),
                }];
                said.extend(tool_ended(&id, update));
                said
            }
            Some("tool_call_update") => tool_ended(&text_of(update.get("toolCallId")), update)
                .into_iter()
                .collect(),
            Some("config_option_update") => {
                return options_of(update.get("configOptions"))
                    .map(Event::Options)
                    .into_iter()
                    .collect();
            }
            // Its thinking, its plan, its commands and modes: not shown yet.
            _ => Vec::new(),
        };
        said.into_iter().map(Event::Said).collect()
    }
}

impl Acp {
    /// The lines written as the program starts, before any message.
    pub fn open(&mut self) -> Vec<String> {
        let params = json!({
            "protocolVersion": PROTOCOL_VERSION,
            "clientCapabilities": {
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
                // The browser runs a sign-in in a terminal of the system's,
                // for the agents that say which.
                "auth": { "terminal": true },
            },
            "clientInfo": { "name": "navi", "title": "Navi", "version": env!("CARGO_PKG_VERSION") },
        });
        vec![self.request(Asked::Initialize, "initialize", params)]
    }

    /// The lines that give the agent the user's message, once the session
    /// is there: until then it waits.
    pub fn prompt(&mut self, message: &str) -> Vec<String> {
        if self.session.is_none() {
            self.waiting.push(message.to_string());
            return Vec::new();
        }
        vec![self.send_prompt(message)]
    }

    /// The lines that ask the agent to stop the turn under way, keeping
    /// the conversation.
    pub fn interrupt(&mut self) -> Vec<String> {
        self.waiting.clear();
        let Some(session) = self.session.clone() else {
            return Vec::new();
        };
        // The questions left unanswered are cancelled with the turn, as the
        // protocol asks.
        let mut lines: Vec<String> = self
            .pending
            .drain(..)
            .map(|id| {
                json!({ "jsonrpc": "2.0", "id": id, "result": { "outcome": { "outcome": "cancelled" } } })
                    .to_string()
            })
            .collect();
        lines.push(
            json!({ "jsonrpc": "2.0", "method": "session/cancel", "params": { "sessionId": session } })
                .to_string(),
        );
        lines
    }

    /// Reads a line the agent wrote.
    pub fn read(&mut self, line: &str) -> Reading {
        let reading = self.read_line(line);
        if let Some(options) = reading.events.iter().rev().find_map(|event| match event {
            Event::Options(options) => Some(options.clone()),
            _ => None,
        }) {
            self.options = options;
        }
        reading
    }

    fn read_line(&mut self, line: &str) -> Reading {
        let Ok(line) = serde_json::from_str::<Value>(line.trim()) else {
            return Reading::default();
        };
        let method = line.get("method").and_then(Value::as_str);
        let id = line.get("id").filter(|id| !id.is_null());
        match (method, id) {
            // An answer to one of the chat's requests.
            (None, Some(id)) => match id.as_u64() {
                Some(id) => self.answered(id, &line),
                None => Reading::default(),
            },
            (Some("session/update"), None) => Reading {
                events: line
                    .pointer("/params/update")
                    .map(|update| self.update(update))
                    .unwrap_or_default(),
                replies: Vec::new(),
            },
            (Some("session/request_permission"), Some(id)) => {
                let params = line.get("params").unwrap_or(&Value::Null);
                let call = params.get("toolCall").unwrap_or(&Value::Null);
                let options = params
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|options| {
                        options
                            .iter()
                            .filter_map(|option| {
                                let id = option.get("optionId")?.as_str()?.to_string();
                                let kind = match option.get("kind")?.as_str()? {
                                    "allow_once" => OptionKind::AllowOnce,
                                    "allow_always" => OptionKind::AllowAlways,
                                    "reject_once" => OptionKind::RejectOnce,
                                    "reject_always" => OptionKind::RejectAlways,
                                    _ => return None,
                                };
                                Some((id, kind))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let question = Question {
                    id: id.clone(),
                    options,
                };
                if plainly_the_browser_s(call).is_some()
                    && let Some(allowed) = question.option(OptionKind::AllowOnce)
                {
                    return Reading {
                        events: Vec::new(),
                        replies: vec![selected(id, allowed)],
                    };
                }
                let title = text_of(call.get("title"));
                let ask = Ask::Permission {
                    tool: if title.trim().is_empty() {
                        "a tool".to_string()
                    } else {
                        title.trim().chars().take(200).collect()
                    },
                    input: call.get("rawInput").cloned().unwrap_or(Value::Null),
                };
                self.pending.push(id.clone());
                Reading {
                    events: vec![Event::Asked(question, ask)],
                    replies: Vec::new(),
                }
            }
            // A request the chat doesn't serve: the file system and the
            // terminal it said it hasn't, and what a newer agent asks.
            (Some(_), Some(id)) => Reading {
                events: Vec::new(),
                replies: vec![
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": NO_SUCH_METHOD, "message": "The browser doesn't offer this." },
                    })
                    .to_string(),
                ],
            },
            _ => Reading::default(),
        }
    }

    /// The lines that set the session's option `id` to `value`: none
    /// before the session is there.
    pub fn set_option(&mut self, id: &str, value: &str) -> Vec<String> {
        let Some(session) = self.session.clone() else {
            return Vec::new();
        };
        if id == SESSION_MODEL {
            return vec![self.request(
                Asked::SetModel(value.to_string()),
                "session/set_model",
                json!({ "sessionId": session, "modelId": value }),
            )];
        }
        vec![self.request(
            Asked::SetOption,
            "session/set_config_option",
            json!({ "sessionId": session, "configId": id, "value": value }),
        )]
    }

    /// The lines that give the agent the user's answer to `question`.
    pub fn answer(&mut self, question: &Question, answer: Answer) -> Vec<String> {
        // Asked of a turn that was stopped since: answered then.
        let Some(at) = self.pending.iter().position(|id| *id == question.id) else {
            return Vec::new();
        };
        self.pending.remove(at);
        let wanted: &[OptionKind] = match answer {
            Answer::Allow => &[OptionKind::AllowOnce, OptionKind::AllowAlways],
            Answer::AlwaysAllow => &[OptionKind::AllowAlways, OptionKind::AllowOnce],
            Answer::Deny => &[OptionKind::RejectOnce, OptionKind::RejectAlways],
        };
        match wanted.iter().find_map(|wanted| question.option(*wanted)) {
            Some(option) => vec![selected(&question.id, option)],
            // Nothing to deny with: the question is withdrawn.
            None => vec![
                json!({ "jsonrpc": "2.0", "id": question.id, "result": { "outcome": { "outcome": "cancelled" } } })
                    .to_string(),
            ],
        }
    }
}

/// The sign-ins in `value`, the agent's `authMethods`, that run in a
/// terminal: the agent's own program, with their arguments.
fn logins_of(value: Option<&Value>) -> Vec<Login> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|method| method.get("type").and_then(Value::as_str) == Some("terminal"))
        .filter_map(|method| {
            Some(Login {
                id: method.get("id")?.as_str()?.to_string(),
                name: text_of(method.get("name")),
                arguments: method
                    .get("args")
                    .and_then(Value::as_array)
                    .map(|args| {
                        args.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// The options `session/new` answered with: its config options, and its
/// models when it lists them the older way, as one more.
fn session_options(result: &Value) -> Option<Vec<ConfigOption>> {
    let mut options = options_of(result.get("configOptions")).unwrap_or_default();
    let has_models = options
        .iter()
        .any(|option| option.category.as_deref() == Some("model"));
    if !has_models
        && let Some(models) = result.get("models")
        && let Some(available) = models.get("availableModels").and_then(Value::as_array)
    {
        let choices: Vec<(String, String)> = available
            .iter()
            .filter_map(|model| {
                let id = model.get("modelId")?.as_str()?.to_string();
                let name = model
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map_or_else(|| id.clone(), str::to_string);
                Some((id, name))
            })
            .collect();
        if !choices.is_empty() {
            options.push(ConfigOption {
                id: SESSION_MODEL.to_string(),
                name: "Model".to_string(),
                category: Some("model".to_string()),
                current: text_of(models.get("currentModelId")),
                choices,
            });
        }
    }
    (!options.is_empty() || result.get("configOptions").is_some()).then_some(options)
}

/// The session's options in `value`, as the protocol lists them: each a
/// select of values, flat or in groups. `None` when the agent gave none.
fn options_of(value: Option<&Value>) -> Option<Vec<ConfigOption>> {
    let options = value?.as_array()?;
    Some(
        options
            .iter()
            .filter_map(|option| {
                if option.get("type").and_then(Value::as_str) != Some("select") {
                    return None;
                }
                let mut choices = Vec::new();
                for choice in option.get("options")?.as_array()? {
                    match choice.get("options").and_then(Value::as_array) {
                        // A group: its values, by their own names.
                        Some(grouped) => choices.extend(grouped.iter().filter_map(choice_of)),
                        None => choices.extend(choice_of(choice)),
                    }
                }
                Some(ConfigOption {
                    id: option.get("id")?.as_str()?.to_string(),
                    name: text_of(option.get("name")),
                    category: option
                        .get("category")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    current: text_of(option.get("currentValue")),
                    choices,
                })
            })
            .collect(),
    )
}

fn choice_of(choice: &Value) -> Option<(String, String)> {
    let value = choice.get("value")?.as_str()?.to_string();
    let name = choice
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map_or_else(|| value.clone(), str::to_string);
    Some((value, name))
}

/// The answer to the request `id` that picks the option `option`.
fn selected(id: &Value, option: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": { "outcome": { "outcome": "selected", "optionId": option } },
    })
    .to_string()
}

/// The browser's MCP server, as the protocol gives it to the agent: the
/// token and the profile in its environment.
fn mcp_server(setup: &Setup) -> Value {
    let mut environment = vec![json!({ "name": crate::agent::CHAT_TOKEN, "value": setup.token })];
    if let Some(profile) = &setup.trying_profile {
        environment.push(json!({ "name": "BROWSER_PROFILE", "value": profile }));
    }
    json!({
        "name": "navi",
        "command": setup.navi,
        "args": ["mcp"],
        "env": environment,
    })
}

fn text_of(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The names a tool call goes by, as agents give them: the tool's own
/// name, where the agent says it (`name`, or a `toolName` in its `_meta`),
/// then the title it shows.
fn names_of(call: &Value) -> Vec<&str> {
    let mut names = Vec::new();
    names.extend(call.get("name").and_then(Value::as_str));
    if let Some(meta) = call.get("_meta").and_then(Value::as_object) {
        names.extend(
            meta.values()
                .filter_map(|vendor| vendor.get("toolName")?.as_str()),
        );
    }
    names.extend(call.get("title").and_then(Value::as_str));
    names
}

/// The name a tool call is shown by: the browser's tool's, when it is one
/// of them as agents write it, or the title the agent gave.
fn tool_name(call: &Value) -> String {
    names_of(call)
        .into_iter()
        .find_map(|name| browser_tool(name, true))
        .map(str::to_string)
        .unwrap_or_else(|| text_of(call.get("title")).trim().to_string())
}

/// The name a tool call titled `title` is shown by.
#[cfg(test)]
pub(super) fn shown_name(title: &str) -> String {
    tool_name(&json!({ "title": title }))
}

/// The browser's tool a tool call is, when it is named plainly as the
/// browser's: by the name of its server, not a bare name another tool of
/// the agent's could have.
fn plainly_the_browser_s(call: &Value) -> Option<&'static str> {
    names_of(call)
        .into_iter()
        .find_map(|name| browser_tool(name, false))
}

/// The browser's tool `name` names, written as agents write an MCP tool:
/// `mcp__navi__read_page`, `navi__read_page`, `navi/read_page`,
/// `navi: read_page`, `navi.read_page`, `read_page (navi MCP Server)`, or
/// with `bare`, `read_page`.
fn browser_tool(name: &str, bare: bool) -> Option<&'static str> {
    let name = name.trim();
    let (rest, by_server) = match name
        .strip_suffix("(navi MCP Server)")
        .or_else(|| name.strip_suffix("(navi)"))
    {
        Some(rest) => (rest.trim_end(), true),
        None => (name, false),
    };
    let (rest, by_server) = match ["mcp__navi__", "navi__", "navi/", "navi: ", "navi."]
        .iter()
        .find_map(|prefix| rest.strip_prefix(prefix))
    {
        Some(rest) => (rest, true),
        None => (rest, by_server),
    };
    if !by_server && !bare {
        return None;
    }
    crate::agent::tools::chat_tool(rest).map(|tool| tool.name)
}

/// The end of a tool's call, when `update` says it ended: done or failed,
/// with the text of what it gave.
fn tool_ended(id: &str, update: &Value) -> Option<Said> {
    let failed = match update.get("status").and_then(Value::as_str)? {
        "completed" => false,
        "failed" => true,
        _ => return None,
    };
    let mut text: Vec<String> = update
        .get("content")
        .and_then(Value::as_array)
        .map(|content| {
            content
                .iter()
                .filter_map(|item| match item.get("type")?.as_str()? {
                    "content" => {
                        let block = item.get("content")?;
                        match block.get("type")?.as_str()? {
                            "text" => block.get("text")?.as_str().map(str::to_string),
                            "image" => Some("[a picture]".to_string()),
                            _ => None,
                        }
                    }
                    "diff" => item
                        .get("path")
                        .and_then(Value::as_str)
                        .map(|path| format!("Changed {path}")),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    if text.is_empty()
        && let Some(output) = update.get("rawOutput").filter(|output| !output.is_null())
    {
        text.push(match output.as_str() {
            Some(output) => output.to_string(),
            None => output.to_string(),
        });
    }
    Some(Said::ToolAnswered {
        id: id.to_string(),
        failed,
        text: text.join("\n"),
    })
}
