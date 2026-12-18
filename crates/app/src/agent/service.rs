//! The browser's side of `navi mcp`: it listens while the user allows AI
//! tools, asks the user the first time a client acts, shows that a client
//! acts, lets the user stop it, and carries out each call.

use super::{
    consent::{self, ACTING_FOR, Limiter},
    driver,
    link::{self, Cut, Endpoint, Listener, Stream},
    mcp::Client,
    relay,
    tools::{Ask, ToolCall, ToolResult},
};
use crate::{browser::Browser, shell::Shell};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{App, Context, Task, WindowHandle};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc as sync_mpsc,
    },
    time::Instant,
};

/// What a connection's thread tells the browser.
enum Heard {
    Opened {
        id: u64,
        client: Client,
        cut: Cut,
        /// The token it gave as the chat inside the browser.
        chat: Option<String>,
    },
    Call {
        id: u64,
        name: String,
        arguments: Value,
        reply: sync_mpsc::Sender<Value>,
    },
    Closed {
        id: u64,
    },
}

/// What the user said of a connection's client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word {
    /// Not asked yet: nothing was called.
    Unasked,
    Asking,
    Allowed,
    Refused,
    /// The user stopped it while it acted.
    Stopped,
}

/// What becomes of a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Decision {
    Run,
    /// It waits for the user's word.
    Ask,
    Refused,
    Stopped,
}

/// What becomes of a call on a connection the user said `word` of, its
/// client `allowed` before or not. Nothing runs unless the user allowed
/// the client, on this connection or before, and did not stop it since.
fn decide(word: Word, allowed: bool) -> Decision {
    match word {
        Word::Refused => Decision::Refused,
        Word::Stopped => Decision::Stopped,
        Word::Allowed => Decision::Run,
        Word::Unasked if allowed => Decision::Run,
        Word::Unasked | Word::Asking => Decision::Ask,
    }
}

struct Connection {
    client: Client,
    word: Word,
    cut: Cut,
    limiter: Limiter,
    /// Calls carried out now.
    busy: usize,
    last_call: Option<Instant>,
    /// Calls waiting for the user's word.
    waiting: Vec<(ToolCall, sync_mpsc::Sender<Value>)>,
    /// The chat inside the browser this is the connection of, by its
    /// token: it acts in that chat's window, asks in it, and needs no
    /// other word from the user than the message they sent.
    chat: Option<String>,
}

/// Where a chat puts the questions its Claude asks the user, each with
/// where its answer goes.
pub type Asks = Rc<dyn Fn(Ask, sync_mpsc::Sender<Value>, &mut App)>;

/// A chat inside the browser, as the AI tools know it: the token its
/// `navi mcp` gives, the window it acts in, and where it asks the user.
pub struct ChatLink {
    pub token: String,
    pub window: WindowHandle<Shell>,
    pub asks: Asks,
}

/// The AI tools that reach the browser, while the user allows it.
#[derive(Default)]
pub struct Agent {
    listener: Option<Listener>,
    /// Hears what the connections' threads say, while listening.
    _hearing: Option<Task<()>>,
    connections: HashMap<u64, Connection>,
    /// The connections whose clients the user is asked about, the one
    /// asked now first.
    asking: VecDeque<u64>,
    /// The clients the user stopped since the browser started: asked again
    /// before they act again.
    stopped: HashSet<String>,
    /// Why the browser couldn't listen, for the settings to say.
    problem: Option<String>,
    /// The chats inside the browser that run now.
    chats: Vec<ChatLink>,
}

impl Agent {
    /// The client the user is asked about now, as they read its name.
    pub fn asking(&self) -> Option<String> {
        let id = self.asking.front()?;
        self.connections
            .get(id)
            .map(|connection| consent::display_name(&connection.client.name))
    }

    /// Who acts on the browser now, or did a moment ago, as the bar over
    /// the window names it.
    pub fn acting(&self) -> Option<String> {
        let now = Instant::now();
        self.connections
            .values()
            .find(|connection| {
                // The chat shows itself that it acts, with its own Stop.
                connection.chat.is_none()
                    && connection.word == Word::Allowed
                    && (connection.busy > 0
                        || connection
                            .last_call
                            .is_some_and(|last| now.duration_since(last) < ACTING_FOR))
            })
            .map(|connection| consent::actor(&connection.client.name))
    }

    /// The clients connected now, as the user reads their names.
    pub fn connected(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .connections
            .values()
            .filter(|connection| {
                connection.chat.is_none()
                    && !matches!(connection.word, Word::Refused | Word::Stopped)
            })
            .map(|connection| consent::display_name(&connection.client.name))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// Why the browser couldn't listen for AI tools.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// Ends the connections `which` picks, telling each call that waits
    /// why.
    fn cut(&mut self, why: &str, which: impl Fn(&Connection) -> bool) {
        let cut: Vec<u64> = self
            .connections
            .iter()
            .filter(|(_, connection)| which(connection))
            .map(|(id, _)| *id)
            .collect();
        for id in cut {
            let Some(connection) = self.connections.remove(&id) else {
                continue;
            };
            for (_, reply) in connection.waiting {
                let _ = reply.send(ended(why));
            }
            connection.cut.cut();
            self.asking.retain(|asked| *asked != id);
        }
    }

    /// The chat whose token `given` is, of those running.
    fn chat_of(&self, given: &str) -> Option<&ChatLink> {
        self.chats
            .iter()
            .find(|chat| link::same_secret(given, &chat.token))
    }
}

/// The answer that ends a connection, saying why.
fn ended(why: &str) -> Value {
    json!({ "ended": why })
}

/// The answer to a call, as the connection writes it to `navi mcp`.
pub fn answered(result: &ToolResult) -> Value {
    json!({ "result": result.to_mcp() })
}

const STOPPED: &str =
    "The user stopped your access from the browser. Don't retry; ask the user what to do next.";

/// Serves one connection, on its own thread: checks the secret, then hands
/// each call to the browser and waits for its answer.
fn serve(
    mut stream: Stream,
    cut: Cut,
    secret: &str,
    heard: &mpsc::UnboundedSender<Heard>,
    id: u64,
) {
    let Ok(Some(hello)) = stream.read() else {
        return;
    };
    let given = hello
        .pointer("/hello/secret")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !link::same_secret(given, secret) {
        log::warn!("an AI tool's connection was refused: its key didn't match");
        let _ = stream.write(&json!({ "refused": "The browser's key didn't match. Start navi mcp from the same Navi and profile." }));
        return;
    }
    let text = |key: &str| {
        hello
            .pointer(&format!("/hello/client/{key}"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .chars()
            .take(80)
            .collect::<String>()
    };
    let client = Client {
        name: text("name"),
        version: text("version"),
    };
    let chat = hello
        .pointer("/hello/chat")
        .and_then(Value::as_str)
        .map(str::to_string);
    if heard
        .unbounded_send(Heard::Opened {
            id,
            client,
            cut,
            chat,
        })
        .is_err()
        || stream.write(&json!({ "welcome": true })).is_err()
    {
        return;
    }
    while let Ok(Some(message)) = stream.read() {
        let Some(call) = message.get("call") else {
            break;
        };
        let (reply, answer) = sync_mpsc::channel();
        let call = Heard::Call {
            id,
            name: call
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            arguments: call.get("arguments").cloned().unwrap_or_else(|| json!({})),
            reply,
        };
        if heard.unbounded_send(call).is_err() {
            let _ = stream.write(&ended("The browser is closing."));
            break;
        }
        let answer = answer
            .recv()
            .unwrap_or_else(|_| ended("The browser is closing."));
        let last = answer.get("ended").is_some();
        if stream.write(&answer).is_err() || last {
            break;
        }
    }
    let _ = heard.unbounded_send(Heard::Closed { id });
}

impl Browser {
    /// Listens for AI tools while the settings allow them, or a chat inside
    /// the browser runs, and lets go of them when neither does. With the
    /// settings' switch off, the AI tools outside the browser are let go.
    pub fn follow_ai_control(&mut self, cx: &mut Context<Self>) {
        let outside = self.settings().ai_control;
        if !outside {
            self.agent_mut()
                .cut(relay::OFF, |connection| connection.chat.is_none());
        }
        if !outside && self.agent().chats.is_empty() {
            let agent = self.agent_mut();
            if agent.listener.take().is_some() {
                log::info!("AI tools: no longer listening");
            }
            agent._hearing = None;
            agent.problem = None;
            agent.cut(relay::OFF, |_| true);
            cx.notify();
            return;
        }
        if self.agent().listener.is_some() {
            return;
        }
        let directory = self.profile().directory().to_path_buf();
        let secret = match link::secret(&directory) {
            Ok(secret) => secret,
            Err(error) => {
                log::error!("AI tools: the key couldn't be made: {error}");
                self.agent_mut().problem = Some(format!("The key couldn't be made: {error}"));
                return;
            }
        };
        let (heard, mut hearing) = mpsc::unbounded();
        let next = Arc::new(AtomicU64::new(1));
        let endpoint = Endpoint::of(&directory);
        let listener = Listener::start(endpoint, move |stream, cut| {
            let id = next.fetch_add(1, Ordering::SeqCst);
            serve(stream, cut, &secret, &heard, id);
        });
        match listener {
            Ok(listener) => {
                log::info!("AI tools: listening");
                let hearing = cx.spawn(async move |browser, cx| {
                    while let Some(heard) = hearing.next().await {
                        if browser
                            .update(cx, |browser, cx| browser.agent_heard(heard, cx))
                            .is_err()
                        {
                            break;
                        }
                    }
                });
                let agent = self.agent_mut();
                agent.listener = Some(listener);
                agent._hearing = Some(hearing);
                agent.problem = None;
            }
            Err(error) => {
                log::error!("AI tools: couldn't listen: {error}");
                self.agent_mut().problem =
                    Some(format!("The browser couldn't listen for AI tools: {error}"));
            }
        }
        cx.notify();
    }

    fn agent_heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Opened {
                id,
                client,
                cut,
                chat,
            } => {
                // A chat of this browser's is known by its token alone: a
                // token that is no running chat's leaves the client one
                // like any other.
                let chat = chat
                    .and_then(|given| self.agent().chat_of(&given).map(|chat| chat.token.clone()));
                log::info!(
                    "AI tools: {} {} connected{}",
                    client.name,
                    client.version,
                    if chat.is_some() { " for the chat" } else { "" }
                );
                self.agent_mut().connections.insert(
                    id,
                    Connection {
                        client,
                        // The user's message is their word.
                        word: if chat.is_some() {
                            Word::Allowed
                        } else {
                            Word::Unasked
                        },
                        cut,
                        limiter: Limiter::new(Instant::now()),
                        busy: 0,
                        last_call: None,
                        waiting: Vec::new(),
                        chat,
                    },
                );
            }
            Heard::Closed { id } => {
                let agent = self.agent_mut();
                if let Some(connection) = agent.connections.remove(&id) {
                    log::info!("AI tools: {} left", connection.client.name);
                }
                agent.asking.retain(|asked| *asked != id);
            }
            Heard::Call {
                id,
                name,
                arguments,
                reply,
            } => self.agent_called(id, &name, arguments, reply, cx),
        }
        cx.notify();
    }

    fn agent_called(
        &mut self,
        id: u64,
        name: &str,
        arguments: Value,
        reply: sync_mpsc::Sender<Value>,
        cx: &mut Context<Self>,
    ) {
        let allowed_before = |browser: &Self, client: &str| {
            browser.settings().allows_ai_client(client) && !browser.agent().stopped.contains(client)
        };
        let Some(connection) = self.agent().connections.get(&id) else {
            let _ = reply.send(ended("The connection ended."));
            return;
        };
        let client = connection.client.name.clone();
        let allowed = allowed_before(self, &client);
        let agent = self.agent_mut();
        let connection = agent.connections.get_mut(&id).expect("found above");
        if !connection.limiter.allows(Instant::now()) {
            log::warn!("AI tools: {client} called too often");
            let _ = reply.send(answered(&ToolResult::error(
                "Too many calls at once: wait a moment, then go on more slowly.",
            )));
            return;
        }
        let call = match ToolCall::read(name, Some(arguments)) {
            Ok(call) => call,
            Err(wrong) => {
                let _ = reply.send(answered(&ToolResult::error(wrong)));
                return;
            }
        };
        log::debug!("AI tools: {client} calls {}", call.logged());
        let chat = connection.chat.clone();
        match (chat, call) {
            // The chat asks the user in its own panel.
            (Some(token), ToolCall::AskUser(ask)) => {
                let asks = agent.chat_of(&token).map(|chat| chat.asks.clone());
                match asks {
                    Some(asks) => asks(ask, reply, cx),
                    None => {
                        let _ = reply.send(ended("The chat closed."));
                    }
                }
            }
            (Some(_), call) => self.agent_run(id, call, reply, cx),
            // Only the chat is given the tool that asks.
            (None, ToolCall::AskUser(_)) => {
                let _ = reply.send(answered(&ToolResult::error(
                    "There is no tool named \"ask_user\".",
                )));
            }
            // Outside programs reach the browser only while the user allows
            // them in the settings: it may listen for a chat alone.
            (None, _) if !self.settings().ai_control => {
                let _ = reply.send(ended(relay::OFF));
            }
            (None, call) => self.agent_decide(id, call, allowed, reply, cx),
        }
    }

    /// Carries out the call of a client outside the browser, or has it wait
    /// for the user's word.
    fn agent_decide(
        &mut self,
        id: u64,
        call: ToolCall,
        allowed: bool,
        reply: sync_mpsc::Sender<Value>,
        cx: &mut Context<Self>,
    ) {
        let agent = self.agent_mut();
        let Some(connection) = agent.connections.get_mut(&id) else {
            let _ = reply.send(ended("The connection ended."));
            return;
        };
        let client = connection.client.name.clone();
        match decide(connection.word, allowed) {
            Decision::Refused => {
                let _ = reply.send(ended(&format!(
                    "The user didn't allow {} to control the browser.",
                    consent::display_name(&client)
                )));
            }
            Decision::Stopped => {
                let _ = reply.send(ended(STOPPED));
            }
            Decision::Run => {
                connection.word = Word::Allowed;
                self.agent_run(id, call, reply, cx);
            }
            Decision::Ask => {
                connection.word = Word::Asking;
                connection.waiting.push((call, reply));
                if !agent.asking.contains(&id) {
                    agent.asking.push_back(id);
                }
                // The window that asks comes to the front.
                if let Some(window) = self.front_window() {
                    let _ = window.update(cx, |_, window, _| window.activate_window());
                }
            }
        }
    }

    /// Carries out a call of an allowed client.
    fn agent_run(
        &mut self,
        id: u64,
        call: ToolCall,
        reply: sync_mpsc::Sender<Value>,
        cx: &mut Context<Self>,
    ) {
        let agent = self.agent_mut();
        let mut window = None;
        if let Some(connection) = agent.connections.get_mut(&id) {
            connection.busy += 1;
            connection.last_call = Some(Instant::now());
            // The chat acts in its own window.
            window = connection.chat.clone();
        }
        let window = window.and_then(|token| agent.chat_of(&token).map(|chat| chat.window));
        cx.spawn(async move |browser, cx| {
            let result = driver::run_in(browser.clone(), window, call, cx).await;
            let _ = browser.update(cx, |browser, cx| {
                let stopped = match browser.agent_mut().connections.get_mut(&id) {
                    Some(connection) => {
                        connection.busy = connection.busy.saturating_sub(1);
                        connection.last_call = Some(Instant::now());
                        connection.word != Word::Allowed
                    }
                    None => true,
                };
                let _ = reply.send(if stopped {
                    ended(STOPPED)
                } else {
                    answered(&result)
                });
                cx.notify();
            });
            // The bar goes once the client has been still a while.
            cx.background_executor().timer(ACTING_FOR).await;
            let _ = browser.update(cx, |_, cx| cx.notify());
        })
        .detach();
        cx.notify();
    }

    /// The user answered whether the client asked about may control the
    /// browser.
    pub fn answer_agent(&mut self, allow: bool, cx: &mut Context<Self>) {
        let Some(id) = self.agent_mut().asking.pop_front() else {
            return;
        };
        let Some(client) = self
            .agent()
            .connections
            .get(&id)
            .map(|connection| connection.client.name.clone())
        else {
            return;
        };
        log::info!(
            "AI tools: the user {} {client}",
            if allow { "allowed" } else { "refused" }
        );
        if allow {
            let mut settings = self.settings().clone();
            settings.set_ai_client_allowed(&client, true);
            self.change_settings(settings, cx);
            self.agent_mut().stopped.remove(&client);
        }
        // Each connection of the same client waiting on the user takes the
        // same answer.
        let same: Vec<u64> = self
            .agent()
            .connections
            .iter()
            .filter(|(_, connection)| {
                connection.client.name == client && connection.word == Word::Asking
            })
            .map(|(id, _)| *id)
            .collect();
        for id in same {
            let agent = self.agent_mut();
            agent.asking.retain(|asked| *asked != id);
            let Some(connection) = agent.connections.get_mut(&id) else {
                continue;
            };
            let waiting = std::mem::take(&mut connection.waiting);
            if allow {
                connection.word = Word::Allowed;
                let _ = connection;
                for (call, reply) in waiting {
                    self.agent_run(id, call, reply, cx);
                }
            } else {
                connection.word = Word::Refused;
                let why = format!(
                    "The user didn't allow {} to control the browser.",
                    consent::display_name(&client)
                );
                // The connection ends once the answer is written: it is
                // not cut before, for the client to read why.
                for (_, reply) in waiting {
                    let _ = reply.send(ended(&why));
                }
            }
        }
        cx.notify();
    }

    /// The user stopped the clients that act: their connections are cut,
    /// and they are asked about again before they act again.
    pub fn stop_agents(&mut self, cx: &mut Context<Self>) {
        let agent = self.agent_mut();
        let mut stopped = Vec::new();
        for connection in agent.connections.values_mut() {
            // The chat is stopped from its own panel.
            if connection.word == Word::Allowed && connection.chat.is_none() {
                connection.word = Word::Stopped;
                connection.cut.cut();
                stopped.push(connection.client.name.clone());
            }
        }
        for client in stopped {
            log::info!("AI tools: the user stopped {client}");
            agent.stopped.insert(client);
        }
        cx.notify();
    }

    /// A chat inside the browser starts: the `navi mcp` it runs is known by
    /// its token, and reaches the browser whether or not the settings
    /// allow AI tools from outside.
    pub fn chat_started(&mut self, chat: ChatLink, cx: &mut Context<Self>) {
        self.agent_mut().chats.push(chat);
        self.follow_ai_control(cx);
    }

    /// A chat inside the browser ended: its connections end with it.
    pub fn chat_ended(&mut self, token: &str, cx: &mut Context<Self>) {
        let agent = self.agent_mut();
        agent.chats.retain(|chat| chat.token != token);
        agent.cut("The chat ended.", |connection| {
            connection.chat.as_deref() == Some(token)
        });
        self.follow_ai_control(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_runs_without_the_user_s_word() {
        assert_eq!(decide(Word::Unasked, false), Decision::Ask);
        assert_eq!(decide(Word::Asking, false), Decision::Ask);
        // Still asking: a word given meanwhile elsewhere does not skip it.
        assert_eq!(decide(Word::Asking, true), Decision::Ask);
        assert_eq!(decide(Word::Unasked, true), Decision::Run);
        assert_eq!(decide(Word::Allowed, false), Decision::Run);
    }

    #[test]
    fn a_client_refused_or_stopped_stays_so_on_its_connection() {
        for allowed in [false, true] {
            assert_eq!(decide(Word::Refused, allowed), Decision::Refused);
            assert_eq!(decide(Word::Stopped, allowed), Decision::Stopped);
        }
    }

    #[test]
    fn a_connection_ends_with_why() {
        assert_eq!(ended("stopped"), json!({ "ended": "stopped" }));
        let result = answered(&ToolResult::text("ok"));
        assert_eq!(result["result"]["isError"], false);
    }
}
