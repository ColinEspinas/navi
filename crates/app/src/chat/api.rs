//! The chat's second way in, for people without Claude Code: the browser
//! calls Anthropic's Messages API itself, with the user's own API key, and
//! runs the tool loop in process (see docs/adr/0002-chat-through-claude-code.md).
//!
//! This module is the protocol and the loop, and nothing of the network:
//! what a request holds, the server-sent events an answer streams, what is
//! kept of each answer to send back, and the turn that goes from one to
//! the next until Claude is done. Sending is a [`Transport`]'s, the tools
//! are a [`Tools`]'s: the browser gives its own, the tests give theirs.
//!
//! - Streaming: every request streams (`"stream": true`); the text of an
//!   answer is shown as it is written.
//! - Tools: the same catalogue as `navi mcp`'s ([`TOOLS`]) and the chat's
//!   `ask_user`, with eager input streaming; inputs are read and checked by
//!   [`ToolCall::read`] before anything runs.
//! - Caching: the tools and the system prompt never change in a
//!   conversation, so a breakpoint after the system prompt caches them,
//!   and automatic caching follows the conversation as it grows.
//! - Thinking is adaptive, the model's own default, and its blocks are sent
//!   back as they came.

use super::said::Said;
use crate::agent::{
    ToolCall,
    tools::{CHAT_TOOLS, Content, TOOLS, ToolResult},
};
use futures::{StreamExt as _, channel::mpsc};
use serde_json::{Value, json};
use std::cell::RefCell;

pub const ENDPOINT: &str = "https://api.anthropic.com/v1/messages";
/// The version of the API the requests are written for.
pub const VERSION: &str = "2026-10-21";
/// The models offered, by id, with their names, the default first.
pub const MODELS: &[(&str, &str)] = &[
    ("claude-sonnet-5-5", "Claude Sonnet 5.5"),
    ("claude-opus-5-5", "Claude Opus 5.5"),
    ("claude-haiku-5-5", "Claude Haiku 5.5"),
];
/// The model asked for unless the user chose another.
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-5";
/// The most an answer may be, in tokens. Streaming, it is no reason for a
/// request to time out.
const MAX_TOKENS: u32 = 64_000;
/// How hard the model thinks, by id and name: the user picks one in the
/// chat.
pub const EFFORTS: &[(&str, &str)] = &[("low", "Low"), ("medium", "Medium"), ("high", "High")];
/// The level for several steps with tools, unless the user picks another.
pub const DEFAULT_EFFORT: &str = "medium";

/// The effort the chat asks for: the one chosen, when it is one of the
/// [`EFFORTS`], or the default.
pub fn effort(chosen: Option<&str>) -> &'static str {
    EFFORTS
        .iter()
        .find(|(id, _)| Some(*id) == chosen)
        .map_or(DEFAULT_EFFORT, |(id, _)| id)
}
/// The beta of the server's fallback when a model declines a request.
const FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// The most of an answer's body kept to say why it failed, in bytes.
const ERROR_KEPT: usize = 64 * 1024;

/// Names the model the chat asks for, for trying it on a cheaper one.
const MODEL_VARIABLE: &str = "NAVI_CHAT_MODEL";

/// The model named in [`MODEL_VARIABLE`], when one is.
fn named_model() -> Option<String> {
    std::env::var(MODEL_VARIABLE)
        .ok()
        .map(|model| model.trim().to_string())
        .filter(|model| !model.is_empty())
}

/// The model the chat asks for: the one the user chose in the settings,
/// one of the [`MODELS`]; or, for trying, one named in `NAVI_CHAT_MODEL`
/// as an id or as `sonnet`, `opus` or `haiku`.
pub fn model(chosen: Option<&str>) -> String {
    let named = named_model().map(|named| match named.as_str() {
        "sonnet" => "claude-sonnet-5-5".to_string(),
        "opus" => "claude-opus-5-5".to_string(),
        "haiku" => "claude-haiku-5-5".to_string(),
        _ => named,
    });
    named
        .filter(|named| named.starts_with("claude-"))
        .or_else(|| {
            chosen
                .filter(|chosen| MODELS.iter().any(|(id, _)| id == chosen))
                .map(str::to_string)
        })
        .unwrap_or_else(|| DEFAULT_MODEL.to_string())
}

/// Whether the server may answer with another model when `model` declines
/// a request: the newest Sonnet and Opus have such fallbacks, Haiku none.
fn has_fallbacks(model: &str) -> bool {
    model.starts_with("claude-sonnet-5-5") || model.starts_with("claude-opus-5-5")
}

/// The tools the chat gives the model, as the API takes them.
pub fn tools() -> Vec<Value> {
    TOOLS
        .iter()
        .chain(CHAT_TOOLS.iter().filter(|tool| tool.name == "ask_user"))
        .map(|tool| {
            json!({
                "name": tool.name,
                "description": tool.description,
                "input_schema": tool.input_schema(),
                // What a tool is given arrives as it is written; it is
                // read and checked here before the tool runs.
                "eager_input_streaming": true,
            })
        })
        .collect()
}

/// Whether the chat gives the model the tool named `name`.
fn offered(name: &str) -> bool {
    name == "ask_user" || TOOLS.iter().any(|tool| tool.name == name)
}

/// A request, as a [`Transport`] sends it to [`ENDPOINT`].
#[derive(Clone, Debug, PartialEq)]
pub struct HttpRequest {
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// What answers a request, as it arrives.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// A piece of the body, with the status the server answered with.
    Received(u16, Vec<u8>),
    /// The answer ended, with its status, or never came, for this reason.
    Ended(Result<u16, String>),
}

/// What sends the requests.
pub trait Transport {
    /// Sends `request`; what answers arrives on the receiver.
    fn send(&mut self, request: HttpRequest) -> mpsc::UnboundedReceiver<Piece>;
}

/// What carries out the tools.
#[allow(async_fn_in_trait)]
pub trait Tools {
    async fn run(&mut self, call: ToolCall) -> ToolResult;
}

/// One event of a stream of server-sent events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub name: String,
    pub data: String,
}

/// Reads server-sent events from the pieces of a body, however it is cut.
#[derive(Default)]
pub struct Sse {
    pending: Vec<u8>,
    name: String,
    data: Vec<String>,
}

impl Sse {
    /// The events `bytes` completes.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        self.pending.extend_from_slice(bytes);
        let mut events = Vec::new();
        while let Some(end) = self.pending.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            if line.is_empty() {
                if !self.data.is_empty() {
                    events.push(Event {
                        name: std::mem::take(&mut self.name),
                        data: std::mem::take(&mut self.data).join("\n"),
                    });
                }
                self.name.clear();
                continue;
            }
            if line.starts_with(':') {
                continue;
            }
            let (field, value) = line.split_once(':').unwrap_or((line, ""));
            let value = value.strip_prefix(' ').unwrap_or(value);
            match field {
                "event" => self.name = value.to_string(),
                "data" => self.data.push(value.to_string()),
                _ => {}
            }
        }
        events
    }
}

/// Why a request came to nothing, as the user is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The key was refused.
    Key,
    /// The key may not do this.
    Forbidden,
    /// The model is not one the key reaches.
    NoModel,
    /// Too many requests, or too many tokens, for now.
    RateLimited,
    /// The account has no credit left.
    NoCredit,
    /// Anthropic's servers are busy or failed.
    Busy,
    /// What was sent is too large.
    TooLarge,
    /// The request was refused, for this reason.
    Refused(String),
    /// Anthropic was not reached, or stopped answering.
    Network,
}

impl Failure {
    /// What the panel says.
    pub fn said(&self) -> String {
        match self {
            Failure::Key => "The API key was refused. Check it in Settings, under Agents.".into(),
            Failure::Forbidden => "This API key isn't allowed to do that.".into(),
            Failure::NoModel => {
                "This API key can't use the chosen model. Choose another in Settings.".into()
            }
            Failure::RateLimited => {
                "Too many requests for this API key right now. Wait a moment, then send again."
                    .into()
            }
            Failure::NoCredit => {
                "The API account is out of credit. Add some in the Claude Console.".into()
            }
            Failure::Busy => "Anthropic's servers are busy. Try again in a moment.".into(),
            Failure::TooLarge => {
                "The message is too large. Share fewer tabs, or start a new chat.".into()
            }
            Failure::Refused(why) => format!("The request was refused: {why}"),
            Failure::Network => {
                "Anthropic couldn't be reached. Check your connection, then send again.".into()
            }
        }
    }

    /// What an error object of the API says.
    fn of_error(error: &Value, status: u16) -> Self {
        let kind = error.get("type").and_then(Value::as_str).unwrap_or("");
        let message = error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        match (kind, status) {
            ("authentication_error", _) | (_, 401) => Failure::Key,
            ("permission_error", _) | (_, 403) => Failure::Forbidden,
            ("not_found_error", _) | (_, 404) => Failure::NoModel,
            ("rate_limit_error", _) | (_, 429) => Failure::RateLimited,
            ("request_too_large", _) | (_, 413) => Failure::TooLarge,
            ("overloaded_error" | "api_error" | "timeout_error", _) => Failure::Busy,
            _ if message.to_lowercase().contains("credit balance") => Failure::NoCredit,
            ("invalid_request_error", _) | (_, 400) => Failure::Refused(if message.is_empty() {
                "it was not understood.".into()
            } else {
                message
            }),
            (_, 500..) => Failure::Busy,
            _ => Failure::Refused(if message.is_empty() {
                format!("the server answered {status}.")
            } else {
                message
            }),
        }
    }

    /// Why an answer with `status` failed, from its body.
    pub fn of_answer(status: u16, body: &[u8]) -> Self {
        let error = serde_json::from_slice::<Value>(body)
            .ok()
            .and_then(|body| body.get("error").cloned())
            .unwrap_or(Value::Null);
        Self::of_error(&error, status)
    }
}

/// A call of a tool the model made, its input read or not.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    /// The input, or what arrived of it when it is not JSON.
    pub input: Result<Value, String>,
}

/// One answer of the model, built from its events as they arrive.
#[derive(Default)]
pub struct Reply {
    message: String,
    /// Its content blocks, by index.
    blocks: Vec<Value>,
    /// What arrived of the input of each tool's call, by index.
    inputs: Vec<String>,
    stop_reason: Option<String>,
    failure: Option<Failure>,
}

impl Reply {
    fn block(&mut self, index: usize) -> Option<&mut Value> {
        self.blocks.get_mut(index)
    }

    /// Takes in an event: what the chat shows of it.
    pub fn take(&mut self, event: &Event) -> Vec<Said> {
        let Ok(data) = serde_json::from_str::<Value>(&event.data) else {
            return Vec::new();
        };
        let kind = data
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or(event.name.as_str());
        let index = data.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
        let text = |value: Option<&Value>| value.and_then(Value::as_str).unwrap_or("").to_string();
        match kind {
            "message_start" => {
                self.message = text(data.pointer("/message/id"));
                Vec::new()
            }
            "content_block_start" => {
                let block = data.get("content_block").cloned().unwrap_or(Value::Null);
                if self.blocks.len() <= index {
                    self.blocks.resize(index + 1, Value::Null);
                    self.inputs.resize(index + 1, String::new());
                }
                let shown = text(block.get("text"));
                self.blocks[index] = block;
                if shown.is_empty() {
                    Vec::new()
                } else {
                    vec![Said::Text {
                        message: self.message.clone(),
                        text: shown,
                    }]
                }
            }
            "content_block_delta" => {
                let delta = data.get("delta").cloned().unwrap_or(Value::Null);
                let piece = |key: &str| text(delta.get(key));
                match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => {
                        let added = piece("text");
                        if let Some(block) = self.block(index) {
                            let was = text(block.get("text"));
                            block["text"] = Value::String(was + &added);
                        }
                        vec![Said::Text {
                            message: self.message.clone(),
                            text: added,
                        }]
                    }
                    Some("thinking_delta") => {
                        let added = piece("thinking");
                        if let Some(block) = self.block(index) {
                            let was = text(block.get("thinking"));
                            block["thinking"] = Value::String(was + &added);
                        }
                        Vec::new()
                    }
                    Some("signature_delta") => {
                        let added = piece("signature");
                        if let Some(block) = self.block(index) {
                            let was = text(block.get("signature"));
                            block["signature"] = Value::String(was + &added);
                        }
                        Vec::new()
                    }
                    Some("input_json_delta") => {
                        if let Some(input) = self.inputs.get_mut(index) {
                            input.push_str(&piece("partial_json"));
                        }
                        Vec::new()
                    }
                    _ => Vec::new(),
                }
            }
            "content_block_stop" => match self.blocks.get(index) {
                Some(block) if block.get("type").and_then(Value::as_str) == Some("text") => {
                    vec![Said::TextDone {
                        message: self.message.clone(),
                        text: text(block.get("text")),
                    }]
                }
                _ => Vec::new(),
            },
            "message_delta" => {
                if let Some(reason) = data.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop_reason = Some(reason.to_string());
                }
                Vec::new()
            }
            "error" => {
                self.failure = Some(Failure::of_error(
                    data.get("error").unwrap_or(&Value::Null),
                    0,
                ));
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// The answer, once its stream ended: what is sent back of it, and
    /// the calls to carry out.
    pub fn finish(self) -> Result<Answer, Failure> {
        if let Some(failure) = self.failure {
            return Err(failure);
        }
        let Some(stop_reason) = self.stop_reason else {
            return Err(Failure::Network);
        };
        // After a fallback mid-answer, what the declining model began
        // before it is not sent back but its text; nor are its calls made.
        let boundary = self
            .blocks
            .iter()
            .rposition(|block| block.get("type").and_then(Value::as_str) == Some("fallback"));
        let mut content = Vec::new();
        let mut calls = Vec::new();
        for (at, (mut block, input)) in self.blocks.into_iter().zip(self.inputs).enumerate() {
            let kind = block
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let before = boundary.is_some_and(|boundary| at < boundary);
            if before && !matches!(kind.as_str(), "text" | "fallback") {
                continue;
            }
            match kind.as_str() {
                "" => continue,
                "tool_use" => {
                    let read = if input.trim().is_empty() {
                        Ok(json!({}))
                    } else {
                        serde_json::from_str::<Value>(&input)
                            .ok()
                            .filter(Value::is_object)
                            .ok_or(input)
                    };
                    block["input"] = read.clone().unwrap_or_else(|_| json!({}));
                    calls.push(Call {
                        id: block
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        name: block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        input: read,
                    });
                }
                // An empty text block is refused when sent back.
                "text" if block.get("text").and_then(Value::as_str) == Some("") => continue,
                _ => {}
            }
            content.push(block);
        }
        Ok(Answer {
            content,
            calls,
            stop_reason,
        })
    }
}

/// A whole answer of the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// Its blocks, as they are sent back.
    pub content: Vec<Value>,
    pub calls: Vec<Call>,
    pub stop_reason: String,
}

/// What comes after an answer.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    /// Carry out these calls, and send what they answered.
    Run(Vec<Call>),
    Done,
    /// The turn ends here, for this reason.
    Failed(String),
}

/// The conversation as the API is sent it: every message so far.
#[derive(Default)]
pub struct Conversation {
    messages: Vec<Value>,
    /// Where the turn under way started.
    turn_start: usize,
}

impl Conversation {
    /// The user sent a message.
    pub fn ask(&mut self, text: &str) {
        self.turn_start = self.messages.len();
        self.messages.push(json!({
            "role": "user",
            "content": [{ "type": "text", "text": text }],
        }));
    }

    #[cfg(test)]
    pub fn messages(&self) -> &[Value] {
        &self.messages
    }

    /// The request that goes on with the conversation, with `key`.
    pub fn request(&self, model: &str, effort: &str, key: &str) -> HttpRequest {
        let mut body = json!({
            "model": model,
            "max_tokens": MAX_TOKENS,
            "stream": true,
            // The conversation is cached as it grows, after the tools and
            // the system prompt, which have a breakpoint of their own.
            "cache_control": { "type": "ephemeral" },
            "system": [{
                "type": "text",
                "text": super::instructions::SYSTEM_PROMPT,
                "cache_control": { "type": "ephemeral" },
            }],
            "tools": tools(),
            "output_config": { "effort": effort },
            "messages": self.messages,
        });
        let mut headers = vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("x-api-key".to_string(), key.to_string()),
            ("anthropic-version".to_string(), VERSION.to_string()),
        ];
        if has_fallbacks(model) {
            body["fallbacks"] = json!("default");
            headers.push(("anthropic-beta".to_string(), FALLBACK_BETA.to_string()));
        }
        HttpRequest {
            headers,
            body: serde_json::to_vec(&body).unwrap_or_default(),
        }
    }

    /// Takes in a whole answer, and says what comes next.
    pub fn answered(&mut self, answer: Answer) -> Next {
        match answer.stop_reason.as_str() {
            "refusal" => {
                // Nothing of the declined turn is kept: the next message
                // starts afresh.
                self.messages.truncate(self.turn_start);
                Next::Failed("Claude declined to answer this. Try asking another way.".into())
            }
            "max_tokens" if !answer.calls.is_empty() => {
                self.messages.truncate(self.turn_start);
                Next::Failed("The answer grew too long and was cut off.".into())
            }
            reason => {
                if !answer.content.is_empty() {
                    self.messages.push(json!({
                        "role": "assistant",
                        "content": answer.content,
                    }));
                }
                if reason == "max_tokens" {
                    Next::Failed("The answer grew too long and was cut off.".into())
                } else if answer.calls.is_empty() {
                    Next::Done
                } else {
                    Next::Run(answer.calls)
                }
            }
        }
    }

    /// What the tools answered, all in one message.
    pub fn tool_results(&mut self, results: &[(String, ToolResult)]) {
        let content: Vec<Value> = results
            .iter()
            .map(|(id, result)| tool_result(id, result))
            .collect();
        self.messages
            .push(json!({ "role": "user", "content": content }));
    }

    /// The turn under way was stopped or failed: the calls it was making
    /// are answered so, and the conversation can go on.
    pub fn interrupted(&mut self, why: &str) {
        let pending: Vec<String> = match self.messages.last() {
            Some(last) if last["role"] == "assistant" => last["content"]
                .as_array()
                .map(|blocks| {
                    blocks
                        .iter()
                        .filter(|block| block["type"] == "tool_use")
                        .filter_map(|block| block["id"].as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        if !pending.is_empty() {
            let results: Vec<(String, ToolResult)> = pending
                .into_iter()
                .map(|id| (id, ToolResult::error(why)))
                .collect();
            self.tool_results(&results);
        }
    }
}

/// What a tool answered, as the API takes it.
fn tool_result(id: &str, result: &ToolResult) -> Value {
    let content: Vec<Value> = result
        .content
        .iter()
        .filter_map(|content| match content {
            Content::Text(text) if text.is_empty() => None,
            Content::Text(text) => Some(json!({ "type": "text", "text": text })),
            Content::Image { data, mime } => Some(json!({
                "type": "image",
                "source": { "type": "base64", "media_type": mime, "data": data },
            })),
        })
        .collect();
    let mut block = json!({ "type": "tool_result", "tool_use_id": id });
    if !content.is_empty() {
        block["content"] = Value::Array(content);
    }
    if result.is_error {
        block["is_error"] = json!(true);
    }
    block
}

/// The text of what a tool answered, as a step shows it.
fn answer_text(result: &ToolResult) -> String {
    result
        .content
        .iter()
        .map(|content| match content {
            Content::Text(text) => text.as_str(),
            Content::Image { .. } => "[a picture]",
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Carries out one call, its input read and checked first.
async fn run_call(call: &Call, tools: &mut impl Tools) -> ToolResult {
    let input = match &call.input {
        Ok(input) => input.clone(),
        Err(arrived) => {
            return ToolResult::error(json!({ "INVALID_JSON": arrived }).to_string());
        }
    };
    if !offered(&call.name) {
        return ToolResult::error(format!("There is no tool named {:?}.", call.name));
    }
    match ToolCall::read(&call.name, Some(input)) {
        Ok(read) => tools.run(read).await,
        Err(wrong) => ToolResult::error(wrong),
    }
}

/// The model of the small requests made beside the chat: the quickest of
/// the [`MODELS`].
pub const QUICK_MODEL: &str = "claude-haiku-5-5";

/// A request of one message and no tools, for a short answer: what the
/// helpers beside the chat ask (see `crate::helpers`). Nothing is cached:
/// each is asked once.
pub fn one_shot_request(
    model: &str,
    system: &str,
    text: &str,
    max_tokens: u32,
    key: &str,
) -> HttpRequest {
    let body = json!({
        "model": model,
        "max_tokens": max_tokens,
        "stream": true,
        "system": [{ "type": "text", "text": system }],
        "messages": [{ "role": "user", "content": [{ "type": "text", "text": text }] }],
    });
    HttpRequest {
        headers: vec![
            ("content-type".to_string(), "application/json".to_string()),
            ("x-api-key".to_string(), key.to_string()),
            ("anthropic-version".to_string(), VERSION.to_string()),
        ],
        body: serde_json::to_vec(&body).unwrap_or_default(),
    }
}

/// Sends a request made by [`one_shot_request`], and gives the text of its
/// answer, or why there is none, as the user is told.
pub async fn ask_once(
    transport: &mut impl Transport,
    request: HttpRequest,
) -> Result<String, String> {
    let mut pieces = transport.send(request);
    let mut sse = Sse::default();
    let mut reply = Reply::default();
    let mut error_body = Vec::new();
    let mut ended = Err("The answer stopped.".to_string());
    while let Some(piece) = pieces.next().await {
        match piece {
            Piece::Received(200, bytes) => {
                for event in sse.feed(&bytes) {
                    reply.take(&event);
                }
            }
            Piece::Received(_, bytes) => {
                if error_body.len() < ERROR_KEPT {
                    error_body.extend_from_slice(&bytes);
                }
            }
            Piece::Ended(result) => {
                ended = result;
                break;
            }
        }
    }
    match ended {
        Ok(200) => {}
        Ok(status) => return Err(Failure::of_answer(status, &error_body).said()),
        Err(_) => return Err(Failure::Network.said()),
    }
    let answer = reply.finish().map_err(|failure| failure.said())?;
    if answer.stop_reason == "refusal" {
        return Err("Claude declined to answer this.".into());
    }
    Ok(answer
        .content
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join(""))
}

/// One turn of the conversation, from the user's message, already asked,
/// until Claude is done: each answer streamed and told to `heard`, the
/// tools it calls carried out, what they answered sent back. The turn's
/// end is told last, as [`Said::Ended`].
pub async fn turn(
    conversation: &RefCell<Conversation>,
    model: &str,
    effort: &str,
    key: &str,
    transport: &mut impl Transport,
    tools: &mut impl Tools,
    mut heard: impl FnMut(Said),
) {
    let fail = |conversation: &RefCell<Conversation>, why: String, heard: &mut dyn FnMut(Said)| {
        conversation.borrow_mut().interrupted(&why);
        heard(Said::Ended {
            failed: true,
            text: why,
            cost_usd: None,
        });
    };
    loop {
        let request = conversation.borrow().request(model, effort, key);
        let mut pieces = transport.send(request);
        let mut sse = Sse::default();
        let mut reply = Reply::default();
        let mut status = 0;
        let mut error_body = Vec::new();
        let mut ended = Err("The answer stopped.".to_string());
        while let Some(piece) = pieces.next().await {
            match piece {
                Piece::Received(answered, bytes) => {
                    status = answered;
                    if answered == 200 {
                        for event in sse.feed(&bytes) {
                            for said in reply.take(&event) {
                                heard(said);
                            }
                        }
                    } else if error_body.len() < ERROR_KEPT {
                        error_body.extend_from_slice(&bytes);
                    }
                }
                Piece::Ended(result) => {
                    ended = result;
                    break;
                }
            }
        }
        match ended {
            Ok(answered) if answered != 200 => {
                log::warn!("chat: the Messages API answered {answered}");
                return fail(
                    conversation,
                    Failure::of_answer(answered, &error_body).said(),
                    &mut heard,
                );
            }
            Ok(_) => {}
            Err(why) => {
                log::warn!("chat: the Messages API wasn't reached ({status}): {why}");
                return fail(conversation, Failure::Network.said(), &mut heard);
            }
        }
        let answer = match reply.finish() {
            Ok(answer) => answer,
            Err(failure) => return fail(conversation, failure.said(), &mut heard),
        };
        let next = conversation.borrow_mut().answered(answer);
        match next {
            Next::Done => {
                return heard(Said::Ended {
                    failed: false,
                    text: String::new(),
                    cost_usd: None,
                });
            }
            Next::Failed(why) => {
                return heard(Said::Ended {
                    failed: true,
                    text: why,
                    cost_usd: None,
                });
            }
            Next::Run(calls) => {
                for call in &calls {
                    heard(Said::ToolCalled {
                        id: call.id.clone(),
                        name: call.name.clone(),
                        input: call.input.clone().unwrap_or(Value::Null),
                    });
                }
                let mut results = Vec::new();
                for call in &calls {
                    let result = run_call(call, tools).await;
                    heard(Said::ToolAnswered {
                        id: call.id.clone(),
                        failed: result.is_error,
                        text: answer_text(&result),
                    });
                    results.push((call.id.clone(), result));
                }
                conversation.borrow_mut().tool_results(&results);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Ask;

    /// An answer that reads the page, as the API streams it.
    const READS_THE_PAGE: &str = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_1\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"claude-sonnet-5-5\",\"content\":[],\"stop_reason\":null,\"usage\":{\"input_tokens\":10,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"c2ln\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: ping\n",
        "data: {\"type\":\"ping\"}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"Let me \"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"text_delta\",\"text\":\"read it. \u{e9}t\u{e9}\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"read_page\",\"input\":{}}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"ta\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"b\\\": 4}\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":2}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\",\"stop_sequence\":null},\"usage\":{\"output_tokens\":30}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );

    /// An answer that ends the turn.
    const ENDS: &str = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_2\",\"type\":\"message\",\"role\":\"assistant\",\"content\":[]}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"It is the example page.\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );

    fn events_of(stream: &str, cut_every: usize) -> Vec<Event> {
        let mut sse = Sse::default();
        stream
            .as_bytes()
            .chunks(cut_every)
            .flat_map(|piece| sse.feed(piece))
            .collect()
    }

    #[test]
    fn events_read_the_same_however_the_body_is_cut() {
        let whole = events_of(READS_THE_PAGE, READS_THE_PAGE.len());
        assert_eq!(whole.len(), 15);
        assert_eq!(whole[0].name, "message_start");
        // Cut anywhere, inside a character of more than one byte too.
        for cut in [1, 2, 3, 7, 64] {
            assert_eq!(events_of(READS_THE_PAGE, cut), whole, "cut every {cut}");
        }
        // Lines ended by CR LF, comments, and data over several lines.
        let mut sse = Sse::default();
        let events = sse.feed(b": hello\r\nevent: x\r\ndata: a\r\ndata: b\r\n\r\n");
        assert_eq!(
            events,
            vec![Event {
                name: "x".into(),
                data: "a\nb".into()
            }]
        );
    }

    #[test]
    fn an_answer_is_shown_as_it_streams_and_kept_whole() {
        let mut reply = Reply::default();
        let said: Vec<Said> = events_of(READS_THE_PAGE, 5)
            .iter()
            .flat_map(|event| reply.take(event))
            .collect();
        assert_eq!(
            said,
            vec![
                Said::Text {
                    message: "msg_1".into(),
                    text: "Let me ".into()
                },
                Said::Text {
                    message: "msg_1".into(),
                    text: "read it. \u{e9}t\u{e9}".into()
                },
                Said::TextDone {
                    message: "msg_1".into(),
                    text: "Let me read it. \u{e9}t\u{e9}".into()
                },
            ]
        );
        let answer = reply.finish().expect("a whole answer");
        assert_eq!(answer.stop_reason, "tool_use");
        assert_eq!(
            answer.calls,
            vec![Call {
                id: "toolu_1".into(),
                name: "read_page".into(),
                input: Ok(json!({ "tab": 4 })),
            }]
        );
        // The thinking goes back as it came, its signature with it.
        assert_eq!(answer.content[0]["type"], "thinking");
        assert_eq!(answer.content[0]["signature"], "c2ln");
        assert_eq!(answer.content[1]["text"], "Let me read it. \u{e9}t\u{e9}");
        assert_eq!(answer.content[2]["input"], json!({ "tab": 4 }));
    }

    #[test]
    fn an_input_that_is_not_json_is_not_run_but_answered() {
        let mut reply = Reply::default();
        let broken = READS_THE_PAGE.replace(r#"b\": 4}"#, r#"b\": "#);
        assert_ne!(broken, READS_THE_PAGE);
        for event in events_of(&broken, 9) {
            reply.take(&event);
        }
        let answer = reply.finish().expect("an answer");
        assert_eq!(answer.calls[0].input, Err("{\"tab\": ".into()));
        assert_eq!(answer.content[2]["input"], json!({}));
    }

    #[test]
    fn after_a_fallback_only_the_text_of_what_came_before_goes_back() {
        let mut reply = Reply::default();
        let events = [
            json!({"type":"message_start","message":{"id":"m"}}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":"","signature":"a"}}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":"Part"}}),
            json!({"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t0","name":"click","input":{}}}),
            json!({"type":"content_block_start","index":3,"content_block":{"type":"fallback","from":{"model":"a"},"to":{"model":"b"}}}),
            json!({"type":"content_block_start","index":4,"content_block":{"type":"thinking","thinking":"","signature":"b"}}),
            json!({"type":"content_block_start","index":5,"content_block":{"type":"tool_use","id":"t1","name":"list_tabs","input":{}}}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
        ];
        for event in events {
            reply.take(&Event {
                name: String::new(),
                data: event.to_string(),
            });
        }
        let answer = reply.finish().expect("an answer");
        let kinds: Vec<&str> = answer
            .content
            .iter()
            .map(|block| block["type"].as_str().unwrap_or(""))
            .collect();
        assert_eq!(kinds, vec!["text", "fallback", "thinking", "tool_use"]);
        assert_eq!(answer.calls.len(), 1);
        assert_eq!(answer.calls[0].id, "t1");
    }

    #[test]
    fn errors_are_told_plainly() {
        let body = br#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
        assert_eq!(Failure::of_answer(401, body), Failure::Key);
        let body = br#"{"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}"#;
        assert_eq!(Failure::of_answer(429, body), Failure::RateLimited);
        let body = br#"{"type":"error","error":{"type":"invalid_request_error","message":"Your credit balance is too low to access the Anthropic API."}}"#;
        assert_eq!(Failure::of_answer(400, body), Failure::NoCredit);
        assert_eq!(Failure::of_answer(529, b"<html>"), Failure::Busy);
        assert_eq!(Failure::of_answer(404, b""), Failure::NoModel);
        let body = br#"{"type":"error","error":{"type":"invalid_request_error","message":"messages: bad"}}"#;
        assert_eq!(
            Failure::of_answer(400, body),
            Failure::Refused("messages: bad".into())
        );
        // An error in the middle of a stream.
        let mut reply = Reply::default();
        reply.take(&Event {
            name: "error".into(),
            data: r#"{"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#
                .into(),
        });
        assert_eq!(reply.finish(), Err(Failure::Busy));
        // A stream that stopped before the answer ended.
        assert_eq!(Reply::default().finish(), Err(Failure::Network));
        for failure in [Failure::Key, Failure::Network, Failure::RateLimited] {
            assert!(!failure.said().contains("error"), "{failure:?}");
        }
    }

    #[test]
    fn the_request_caches_the_tools_and_the_prompt_and_keeps_the_key_out_of_the_body() {
        let mut conversation = Conversation::default();
        conversation.ask("Summarize this page");
        let request = conversation.request("claude-sonnet-5-5", DEFAULT_EFFORT, "sk-test");
        let body: Value = serde_json::from_slice(&request.body).expect("JSON");
        assert_eq!(body["model"], "claude-sonnet-5-5");
        assert_eq!(body["stream"], true);
        assert_eq!(body["cache_control"]["type"], "ephemeral");
        assert_eq!(body["system"][0]["cache_control"]["type"], "ephemeral");
        assert_eq!(body["output_config"]["effort"], "medium");
        assert_eq!(body["fallbacks"], "default");
        assert!(body.get("thinking").is_none());
        assert!(body.get("temperature").is_none());
        let names: Vec<&str> = body["tools"]
            .as_array()
            .expect("tools")
            .iter()
            .map(|tool| tool["name"].as_str().unwrap_or(""))
            .collect();
        assert!(names.contains(&"read_page"));
        assert!(names.contains(&"ask_user"));
        assert!(!names.contains(&"permission_prompt"));
        assert!(
            body["tools"]
                .as_array()
                .expect("tools")
                .iter()
                .all(|tool| tool["eager_input_streaming"] == true
                    && tool["input_schema"]["type"] == "object")
        );
        assert!(!String::from_utf8_lossy(&request.body).contains("sk-test"));
        let header = |name: &str| {
            request
                .headers
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(header("x-api-key"), Some("sk-test"));
        assert_eq!(header("anthropic-version"), Some(VERSION));
        assert_eq!(header("anthropic-beta"), Some(FALLBACK_BETA));
        // The same conversation asks the same way: nothing in it moves.
        assert_eq!(
            conversation
                .request("claude-sonnet-5-5", DEFAULT_EFFORT, "sk-test")
                .body,
            request.body
        );
        // Haiku has no fallback.
        let request = conversation.request("claude-haiku-5-5", "low", "k");
        let body: Value = serde_json::from_slice(&request.body).expect("JSON");
        assert_eq!(body["output_config"]["effort"], "low");
        assert_eq!(effort(Some("high")), "high");
        assert_eq!(effort(Some("max")), DEFAULT_EFFORT);
        assert!(body.get("fallbacks").is_none());
        assert!(
            request
                .headers
                .iter()
                .all(|(key, _)| key != "anthropic-beta")
        );
    }

    #[test]
    fn the_model_is_the_chosen_one_or_the_default() {
        if named_model().is_some() {
            return;
        }
        assert_eq!(model(None), DEFAULT_MODEL);
        assert_eq!(model(Some("claude-opus-5-5")), "claude-opus-5-5");
        assert_eq!(model(Some("gpt-4")), DEFAULT_MODEL);
    }

    #[test]
    fn a_refused_turn_leaves_nothing_and_a_stopped_one_answers_its_calls() {
        let mut conversation = Conversation::default();
        conversation.ask("hello");
        assert_eq!(
            conversation.answered(Answer {
                content: vec![json!({"type":"text","text":"Hi"})],
                calls: vec![],
                stop_reason: "end_turn".into(),
            }),
            Next::Done
        );
        conversation.ask("something declined");
        assert!(matches!(
            conversation.answered(Answer {
                content: vec![],
                calls: vec![],
                stop_reason: "refusal".into(),
            }),
            Next::Failed(_)
        ));
        assert_eq!(conversation.messages().len(), 2);
        conversation.ask("click it");
        let call = Call {
            id: "t".into(),
            name: "click".into(),
            input: Ok(json!({ "ref": 1 })),
        };
        let next = conversation.answered(Answer {
            content: vec![json!({"type":"tool_use","id":"t","name":"click","input":{"ref":1}})],
            calls: vec![call.clone()],
            stop_reason: "tool_use".into(),
        });
        assert_eq!(next, Next::Run(vec![call]));
        conversation.interrupted("The user stopped this.");
        let last = conversation.messages().last().expect("a message");
        assert_eq!(last["role"], "user");
        assert_eq!(last["content"][0]["tool_use_id"], "t");
        assert_eq!(last["content"][0]["is_error"], true);
        // Nothing is waiting any more: stopping again adds nothing.
        let count = conversation.messages().len();
        conversation.interrupted("again");
        assert_eq!(conversation.messages().len(), count);
    }

    /// Answers each request with the next stream, and keeps the bodies.
    struct Recorded {
        answers: Vec<Vec<Piece>>,
        sent: Vec<Value>,
    }

    impl Transport for Recorded {
        fn send(&mut self, request: HttpRequest) -> mpsc::UnboundedReceiver<Piece> {
            self.sent
                .push(serde_json::from_slice(&request.body).expect("JSON"));
            let (give, take) = mpsc::unbounded();
            let pieces = if self.answers.is_empty() {
                vec![Piece::Ended(Err("nothing more".into()))]
            } else {
                self.answers.remove(0)
            };
            for piece in pieces {
                let _ = give.unbounded_send(piece);
            }
            take
        }
    }

    fn streamed(stream: &str) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = stream
            .as_bytes()
            .chunks(17)
            .map(|piece| Piece::Received(200, piece.to_vec()))
            .collect();
        pieces.push(Piece::Ended(Ok(200)));
        pieces
    }

    /// Carries out calls as if in the browser, and keeps them.
    #[derive(Default)]
    struct Browser {
        ran: Vec<ToolCall>,
    }

    impl Tools for Browser {
        async fn run(&mut self, call: ToolCall) -> ToolResult {
            self.ran.push(call.clone());
            match call {
                ToolCall::ReadPage { .. } => ToolResult::text("# Example Domain"),
                ToolCall::AskUser(ask) => ask.answer(false),
                _ => ToolResult::error("not here"),
            }
        }
    }

    #[test]
    fn a_turn_streams_runs_the_tools_and_sends_back_their_answers() {
        let conversation = RefCell::new(Conversation::default());
        conversation.borrow_mut().ask("What is this page?");
        let mut transport = Recorded {
            answers: vec![streamed(READS_THE_PAGE), streamed(ENDS)],
            sent: Vec::new(),
        };
        let mut tools = Browser::default();
        let mut said = Vec::new();
        futures::executor::block_on(turn(
            &conversation,
            "claude-sonnet-5-5",
            DEFAULT_EFFORT,
            "sk",
            &mut transport,
            &mut tools,
            |heard| said.push(heard),
        ));
        assert_eq!(tools.ran, vec![ToolCall::ReadPage { tab: Some(4) }]);
        assert_eq!(transport.sent.len(), 2);
        // The second request holds the first answer as it came, then every
        // result in one message.
        let messages = transport.sent[1]["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[1]["role"], "assistant");
        assert_eq!(messages[1]["content"][0]["type"], "thinking");
        assert_eq!(messages[2]["role"], "user");
        assert_eq!(messages[2]["content"][0]["type"], "tool_result");
        assert_eq!(messages[2]["content"][0]["tool_use_id"], "toolu_1");
        assert_eq!(
            messages[2]["content"][0]["content"][0]["text"],
            "# Example Domain"
        );
        // What the panel was told, in order.
        assert!(said.contains(&Said::ToolCalled {
            id: "toolu_1".into(),
            name: "read_page".into(),
            input: json!({ "tab": 4 }),
        }));
        assert!(said.contains(&Said::ToolAnswered {
            id: "toolu_1".into(),
            failed: false,
            text: "# Example Domain".into(),
        }));
        assert_eq!(
            said.last(),
            Some(&Said::Ended {
                failed: false,
                text: String::new(),
                cost_usd: None
            })
        );
        assert_eq!(conversation.borrow().messages().len(), 4);
    }

    #[test]
    fn a_one_shot_request_has_no_tools_and_gives_the_answer_s_text() {
        let mut transport = Recorded {
            answers: vec![streamed(ENDS)],
            sent: Vec::new(),
        };
        let request = one_shot_request(QUICK_MODEL, "Be brief.", "Hello", 300, "sk-ant-x");
        assert!(
            request
                .headers
                .contains(&("x-api-key".to_string(), "sk-ant-x".to_string()))
        );
        let answer = futures::executor::block_on(ask_once(&mut transport, request));
        assert_eq!(answer, Ok("It is the example page.".to_string()));
        let sent = &transport.sent[0];
        assert_eq!(sent["model"], QUICK_MODEL);
        assert_eq!(sent["max_tokens"], 300);
        assert!(sent.get("tools").is_none());
        assert_eq!(sent["system"][0]["text"], "Be brief.");
        assert_eq!(sent["messages"][0]["content"][0]["text"], "Hello");
        assert!(
            !String::from_utf8_lossy(&serde_json::to_vec(sent).expect("JSON")).contains("sk-ant")
        );
        // An answer that never came is told plainly.
        let mut transport = Recorded {
            answers: Vec::new(),
            sent: Vec::new(),
        };
        let answer = futures::executor::block_on(ask_once(
            &mut transport,
            one_shot_request(QUICK_MODEL, "s", "t", 10, "k"),
        ));
        assert_eq!(answer, Err(Failure::Network.said()));
    }

    #[test]
    fn a_bad_key_ends_the_turn_with_a_plain_sentence() {
        let conversation = RefCell::new(Conversation::default());
        conversation.borrow_mut().ask("hi");
        let mut transport = Recorded {
            answers: vec![vec![
                Piece::Received(
                    401,
                    br#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#.to_vec(),
                ),
                Piece::Ended(Ok(401)),
            ]],
            sent: Vec::new(),
        };
        let mut said = Vec::new();
        futures::executor::block_on(turn(
            &conversation,
            "claude-sonnet-5-5",
            DEFAULT_EFFORT,
            "bad",
            &mut transport,
            &mut Browser::default(),
            |heard| said.push(heard),
        ));
        assert_eq!(
            said,
            vec![Said::Ended {
                failed: true,
                text: Failure::Key.said(),
                cost_usd: None
            }]
        );
        // The network gone is told too.
        let mut transport = Recorded {
            answers: vec![vec![Piece::Ended(Err("reset".into()))]],
            sent: Vec::new(),
        };
        let mut said = Vec::new();
        futures::executor::block_on(turn(
            &conversation,
            "claude-sonnet-5-5",
            DEFAULT_EFFORT,
            "k",
            &mut transport,
            &mut Browser::default(),
            |heard| said.push(heard),
        ));
        assert!(
            matches!(&said[0], Said::Ended { failed: true, text, .. } if *text == Failure::Network.said())
        );
    }

    #[test]
    fn a_call_is_read_before_it_runs() {
        let mut tools = Browser::default();
        let call = |name: &str, input: Result<Value, String>| Call {
            id: "x".into(),
            name: name.into(),
            input,
        };
        futures::executor::block_on(async {
            let result = run_call(&call("permission_prompt", Ok(json!({}))), &mut tools).await;
            assert!(result.is_error);
            let result = run_call(&call("read_page", Err("{\"ta".into())), &mut tools).await;
            assert!(result.is_error);
            assert!(answer_text(&result).contains("INVALID_JSON"));
            let result = run_call(&call("click", Ok(json!({ "nope": 1 }))), &mut tools).await;
            assert!(result.is_error);
            let result = run_call(
                &call(
                    "ask_user",
                    Ok(json!({ "question": "Buy it on shop.example" })),
                ),
                &mut tools,
            )
            .await;
            assert!(!result.is_error);
        });
        assert_eq!(
            tools.ran,
            vec![ToolCall::AskUser(Ask::Action(
                "Buy it on shop.example".into()
            ))]
        );
    }
}
