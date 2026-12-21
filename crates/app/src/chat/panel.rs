//! The chat with Claude, beside the page: the conversation, and the field
//! the user writes in, with the tabs that go with what they write.
//!
//! It reaches a model one of two ways. With the user's coding agent
//! (Claude Code, or another the user chose: see [`super::agents`]), it
//! keeps the program running while the conversation goes on: each message
//! is written to it, and what it says is drawn as it comes; it acts in its
//! own window through the browser's tools, by the `navi mcp` it starts,
//! which the browser knows by the token given to it. With the user's API
//! key, it sends the conversation to Anthropic itself and runs the tools in
//! the browser (see [`super::api`]).

use super::{
    agents::{self, AgentKind, Answer, Event, Heard, Question},
    api::{self, Conversation},
    api_http::{self, EngineTransport},
    api_key::ApiKeyStore,
    markdown::{self, Block, Inline, Mark},
    mention::{self, TabChoice},
    stream::Said,
    transcript::{Asking, Part, SharedTab, Step, Transcript, Turn, TurnState},
};
use crate::{
    agent::{self, Ask, ChatLink, ToolCall, tools::Content, tools::ToolResult},
    browser::Browser,
    shell::Shell,
};
use browser_core::{address::site_shown, settings::SavedPrompt};
use engine::FetchId;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, Spinner, TextArea,
    TextAreaEvent, tokens,
};
use futures::{StreamExt as _, channel::oneshot};
use gpui::{
    AnyElement, App, AppContext as _, AsyncApp, Context, ElementId, Entity, EventEmitter,
    FocusHandle, Focusable, FontStyle, FontWeight, HighlightStyle, InteractiveElement as _,
    InteractiveText, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, StyledText, Task,
    UnderlineStyle, WeakEntity, Window, WindowHandle, div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::mpsc as sync_mpsc,
    time::Duration,
};

/// How long a turn the user stopped is waited for before the agent is
/// ended with it.
const STOPPING_AT_MOST: Duration = Duration::from_secs(5);
/// The most of a tool's answer shown under its step.
const ANSWER_SHOWN: usize = 1200;
/// Steps in a row from this many on are folded under one line.
const FOLDED_FROM: usize = 3;
/// The most lines the field grows to before it scrolls.
const COMPOSER_LINES: usize = 8;
/// The chips of tabs shown in the row over the field, the page in view's
/// included: the other tabs named fold into one chip that counts them.
const CHIPS_SHOWN: usize = 2;
/// The most characters of a tab's name a chip shows, before the row cuts
/// it shorter still.
const CHIP_NAME: usize = 40;
/// How far the conversation scrolls before the header draws its rule.
const RULE_FROM: f32 = 2.;

/// What the chat asks of the window it is in.
pub enum ChatEvent {
    /// Open this address in a new tab.
    Open(String),
    ShowMods,
    /// Put the chat away.
    Close,
    /// The user pressed in the chat: the keys are its.
    Pressed,
    /// The user is done typing: the keys go back to the page.
    ReturnKeys,
    /// Show the settings, where the API key is kept.
    ShowSettings,
}

/// The tab in view, as the chat may share it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveTab {
    pub tab: TabChoice,
    /// Why its page can't go with a message, when it can't.
    pub why_not: Option<String>,
}

/// What the window tells the chat of its tabs, each time it is drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Here {
    /// The tabs that can be named with `@`: none private.
    pub tabs: Vec<TabChoice>,
    pub active: Option<ActiveTab>,
}

/// What is offered for what is being typed: tabs for `@`, saved prompts
/// for `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Offered {
    Tab(TabChoice),
    Prompt(SavedPrompt),
}

/// How the chat reaches a model, and the helpers beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The user's coding agent.
    Agent(AgentKind),
    ApiKey,
}

/// How a model is reached: with the API key when the user chose it, or
/// when no agent is installed; with `agent`, the installed one the user
/// chose; none when neither is there.
pub fn way(with_key: bool, key_kept: bool, agent: Option<AgentKind>) -> Option<Way> {
    match (with_key, key_kept, agent) {
        (true, true, _) | (false, true, None) => Some(Way::ApiKey),
        (false, _, Some(agent)) => Some(Way::Agent(agent)),
        _ => None,
    }
}

/// Where the user's answer to a question goes: back to the agent by the
/// browser's tools, or by the agent's own protocol, or to the turn the chat
/// runs itself.
enum Reply {
    Tools(sync_mpsc::Sender<Value>),
    Agent(Question),
    Api(oneshot::Sender<bool>),
}

impl Reply {
    /// Gives the answer where it goes by itself: an answer to the agent's
    /// protocol is written by its session instead, which is given back.
    fn give(self, ask: &Ask, allowed: bool) -> Option<Question> {
        match self {
            Reply::Tools(reply) => {
                let _ = reply.send(agent::answered(&ask.answer(allowed)));
            }
            Reply::Api(reply) => {
                let _ = reply.send(allowed);
            }
            Reply::Agent(question) => return Some(question),
        }
        None
    }
}

/// The conversation with the API, kept by the chat.
struct ApiSession {
    conversation: Rc<RefCell<Conversation>>,
    /// The request under way.
    current: Rc<Cell<Option<FetchId>>>,
    /// The turn under way: let go, it stops.
    turn: Option<Task<()>>,
}

/// The user's coding agent, running for this chat.
struct Session {
    agent: agents::Session,
    token: String,
    _hearing: Task<()>,
}

pub struct Chat {
    browser: Entity<Browser>,
    window: WindowHandle<Shell>,
    transcript: Transcript,
    session: Option<Session>,
    api: Option<ApiSession>,
    composer: Entity<TextArea>,
    /// The page in view goes with the next message.
    share_page: bool,
    /// The tabs named with `@` for the next message.
    named: Vec<TabChoice>,
    /// What is offered for the `@` or `/` being typed, and the one
    /// highlighted.
    offered: Vec<Offered>,
    highlighted: usize,
    here: Here,
    /// The agent the user chose, as the settings name it, and where its
    /// program is: looked for when the choice changes, and again when a
    /// conversation starts.
    agent: (Option<String>, Option<(AgentKind, Option<PathBuf>)>),
    /// The questions put to the user, waiting for their answer, by number.
    asks: HashMap<u64, (Ask, Reply)>,
    asked: u64,
    /// The pages of a message are being read before it is sent.
    sending: bool,
    /// The number of the last message sent: pages read for an earlier one,
    /// stopped or let go since, are not sent.
    sent: u64,
    /// The user stopped the turn, which has not ended yet.
    stopping: bool,
    /// The groups of steps the user opened, by their first step's id, and
    /// the steps whose answers they opened.
    opened: HashSet<String>,
    scroll: ScrollHandle,
    /// The conversation was at its end when last drawn: it follows what
    /// arrives.
    at_end: bool,
}

impl EventEmitter<ChatEvent> for Chat {}

impl Focusable for Chat {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.composer.focus_handle(cx)
    }
}

impl Chat {
    pub fn new(
        browser: Entity<Browser>,
        handle: WindowHandle<Shell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let composer = cx.new(|cx| {
            TextArea::new(window, cx)
                .placeholder("Ask anything. Type @ to add a tab.")
                .most_lines(COMPOSER_LINES)
                .submit_on_enter(true)
        });
        cx.subscribe(&composer, |chat, _, event, cx| match event {
            TextAreaEvent::Changed => chat.composer_changed(cx),
            TextAreaEvent::Submit => chat.send(cx),
        })
        .detach();
        // The program and the browser's hold on it go with the chat.
        cx.on_release(|chat, cx| chat.end_session(cx)).detach();
        Self {
            browser,
            window: handle,
            transcript: Transcript::default(),
            session: None,
            api: None,
            composer,
            share_page: true,
            named: Vec::new(),
            offered: Vec::new(),
            highlighted: 0,
            here: Here::default(),
            agent: (None, agents::chosen(None)),
            asks: HashMap::new(),
            asked: 0,
            sending: false,
            sent: 0,
            stopping: false,
            opened: HashSet::new(),
            scroll: ScrollHandle::new(),
            at_end: true,
        }
    }

    /// Takes in what the window says of its tabs now.
    pub fn follow(&mut self, here: Here) {
        if here != self.here {
            self.named
                .retain(|named| here.tabs.iter().any(|tab| tab.id == named.id));
            self.here = here;
        }
    }

    /// Gives the keys to the field the user writes in.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.composer.focus_handle(cx), cx);
    }

    fn busy(&self) -> bool {
        self.sending || self.transcript.is_running()
    }

    /// The agent the user chose, or the first installed, and where it is.
    fn agent(&self, cx: &App) -> Option<(AgentKind, Option<PathBuf>)> {
        let choice = self.browser.read(cx).settings().chat_agent.clone();
        if choice == self.agent.0 {
            self.agent.1.clone()
        } else {
            agents::chosen(choice.as_deref())
        }
    }

    /// Looks for the agent again.
    fn find_agent(&mut self, cx: &App) {
        let choice = self.browser.read(cx).settings().chat_agent.clone();
        self.agent = (choice.clone(), agents::chosen(choice.as_deref()));
    }

    /// How the chat reaches a model now: with the API key when the user
    /// chose it, or when no agent is installed; none when neither is
    /// there.
    fn way(&self, cx: &App) -> Option<Way> {
        let with_key = self.browser.read(cx).settings().chat_with_key;
        let kept = self.key_store(cx).is_kept();
        let installed = self
            .agent(cx)
            .and_then(|(kind, program)| program.map(|_| kind));
        way(with_key, kept, installed)
    }

    /// What the header calls the one the user talks to.
    fn talking_to(&self, cx: &App) -> &'static str {
        if let Some(session) = &self.session {
            return session.agent.kind().name();
        }
        match self.way(cx) {
            Some(Way::Agent(kind)) => kind.name(),
            Some(Way::ApiKey) => "Claude",
            None => "Chat",
        }
    }

    fn key_store(&self, cx: &App) -> ApiKeyStore {
        ApiKeyStore::of(self.browser.read(cx).profile())
    }

    fn composer_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        let offered: Vec<Offered> = if let Some(query) = mention::prompt_typing(&text) {
            let prompts = self.browser.read(cx).settings().chat_prompts();
            mention::prompts_matching(query, prompts)
                .into_iter()
                .cloned()
                .map(Offered::Prompt)
                .collect()
        } else {
            match mention::typing(&text) {
                Some((_, query)) => mention::matches(query, &self.here.tabs)
                    .into_iter()
                    .filter(|tab| !self.named.iter().any(|named| named.id == tab.id))
                    .cloned()
                    .map(Offered::Tab)
                    .collect(),
                None => Vec::new(),
            }
        };
        if offered != self.offered {
            self.highlighted = 0;
            self.offered = offered;
        }
        cx.notify();
    }

    /// Takes what is offered at `at`: names the tab for the next message,
    /// or puts the saved prompt in the field.
    fn pick(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(offered) = self.offered.get(at).cloned() else {
            return;
        };
        let text = self.composer.read(cx).text().to_string();
        match offered {
            Offered::Tab(tab) => {
                if let Some((at, _)) = mention::typing(&text) {
                    let kept = mention::without(&text, at);
                    self.composer
                        .update(cx, |field, cx| field.set_text(kept, cx));
                }
                self.named.push(tab);
            }
            Offered::Prompt(prompt) => {
                self.composer
                    .update(cx, |field, cx| field.set_text(prompt.text, cx));
            }
        }
        self.offered.clear();
        self.take_keys(window, cx);
        cx.notify();
    }

    /// The keys that move in what is offered, before the field has them.
    fn offer_keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if self.offered.is_empty()
            || modifiers.control
            || modifiers.alt
            || modifiers.platform
            || modifiers.shift
            || self.composer.read(cx).is_composing()
        {
            return;
        }
        let count = self.offered.len();
        match keystroke.key.as_str() {
            "down" => self.highlighted = (self.highlighted + 1) % count,
            "up" => self.highlighted = (self.highlighted + count - 1) % count,
            "enter" | "tab" => self.pick(self.highlighted, window, cx),
            "escape" => self.offered.clear(),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if keystroke.key == "escape"
            && !(modifiers.control || modifiers.alt || modifiers.platform || modifiers.shift)
        {
            cx.emit(ChatEvent::ReturnKeys);
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Sends what the user wrote, with the pages that go with it.
    fn send(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().trim().to_string();
        if text.is_empty() || self.busy() || self.stopping {
            return;
        }
        let mut shared: Vec<TabChoice> = Vec::new();
        if self.share_page
            && let Some(active) = self
                .here
                .active
                .as_ref()
                .filter(|active| active.why_not.is_none())
        {
            shared.push(active.tab.clone());
        }
        for named in self.named.drain(..) {
            if !shared.iter().any(|tab| tab.id == named.id) {
                shared.push(named);
            }
        }
        let tabs: Vec<SharedTab> = shared
            .iter()
            .map(|tab| SharedTab {
                title: tab.title.clone(),
                url: tab.url.clone(),
            })
            .collect();
        self.transcript.ask(text.clone(), tabs.clone());
        self.composer.update(cx, |field, cx| field.set_text("", cx));
        self.offered.clear();
        self.sending = true;
        self.sent += 1;
        let sent = self.sent;
        self.at_end = true;
        cx.notify();
        // The pages are read as the tools read them: never a private tab's.
        let (browser, window) = (self.browser.downgrade(), self.window);
        cx.spawn(async move |chat, cx| {
            let mut pages = Vec::new();
            for (tab, shared) in shared.iter().zip(tabs) {
                let call = ToolCall::ReadPage { tab: Some(tab.id) };
                let read = agent::driver::run_in(browser.clone(), Some(window), call, cx).await;
                let text: String = read
                    .content
                    .iter()
                    .filter_map(|content| match content {
                        Content::Text(text) => Some(text.as_str()),
                        Content::Image { .. } => None,
                    })
                    .collect();
                let text = if read.is_error {
                    format!("(The page couldn't be read: {text})")
                } else {
                    text
                };
                pages.push((shared, text));
            }
            let _ = chat.update(cx, |chat, cx| {
                if chat.sent == sent {
                    chat.sending = false;
                    chat.deliver(&super::transcript::with_pages(&text, &pages), cx);
                }
            });
        })
        .detach();
    }

    /// Sends a message on, the way the chat reaches Claude: the one the
    /// conversation began with while it goes on.
    fn deliver(&mut self, message: &str, cx: &mut Context<Self>) {
        if !self.transcript.is_running() {
            return;
        }
        if self.session.is_none() {
            self.find_agent(cx);
        }
        let way = if let Some(session) = &self.session {
            Some(Way::Agent(session.agent.kind()))
        } else if self.api.is_some() {
            Some(Way::ApiKey)
        } else {
            self.way(cx)
        };
        match way {
            Some(Way::Agent(kind)) => self.deliver_to_agent(kind, message, cx),
            Some(Way::ApiKey) => self.deliver_to_api(message, cx),
            None => {
                let name = self
                    .agent(cx)
                    .map_or("a coding agent", |(kind, _)| kind.name());
                self.transcript.end(TurnState::Failed(format!(
                    "Install {name} or add an API key to start."
                )));
                cx.notify();
            }
        }
    }

    /// Writes a message to the agent, starting it first if it isn't
    /// running.
    fn deliver_to_agent(&mut self, kind: AgentKind, message: &str, cx: &mut Context<Self>) {
        if self.session.is_none()
            && let Err(why) = self.start_session(kind, cx)
        {
            self.transcript.end(TurnState::Failed(why));
            cx.notify();
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Err(error) = session.agent.send(message) {
            let name = session.agent.kind().name();
            log::error!("chat: {name} couldn't be written to: {error}");
            self.end_session(cx);
            self.transcript.end(TurnState::Failed(format!(
                "{name} stopped. Send your message again to start over."
            )));
        }
        cx.notify();
    }

    /// Sends the conversation to Anthropic with the user's API key, and
    /// runs the turn: the tools Claude calls are carried out here.
    fn deliver_to_api(&mut self, message: &str, cx: &mut Context<Self>) {
        let key = match self.key_store(cx).read() {
            Ok(Some(key)) => key,
            Ok(None) => {
                self.transcript.end(TurnState::Failed(
                    "No API key is saved. Add one in Settings, under Claude and AI tools.".into(),
                ));
                cx.notify();
                return;
            }
            Err(why) => {
                self.transcript.end(TurnState::Failed(why));
                cx.notify();
                return;
            }
        };
        let browser = self.browser.read(cx);
        let model = api::model(browser.settings().chat_model.as_deref());
        let engine = browser.engine().clone();
        let session = self.api.get_or_insert_with(|| ApiSession {
            conversation: Rc::default(),
            current: Rc::default(),
            turn: None,
        });
        session.conversation.borrow_mut().ask(message);
        let (conversation, current) = (session.conversation.clone(), session.current.clone());
        let (browser, window) = (self.browser.downgrade(), self.window);
        log::info!("chat: a message goes to the Messages API, for {model}");
        session.turn = Some(cx.spawn(async move |chat, cx| {
            let mut transport = EngineTransport::new(engine, current);
            let mut tools = InBrowser {
                browser,
                window,
                chat: chat.clone(),
                cx: cx.clone(),
            };
            let mut heard_cx = cx.clone();
            api::turn(
                &conversation,
                &model,
                key.as_str(),
                &mut transport,
                &mut tools,
                |said| {
                    let _ = chat.update(&mut heard_cx, |chat, cx| chat.heard_api(said, cx));
                },
            )
            .await;
        }));
        cx.notify();
    }

    /// What the turn with the API says, as it goes.
    fn heard_api(&mut self, said: Said, cx: &mut Context<Self>) {
        if let Said::Ended { failed, .. } = &said {
            log::info!(
                "chat: a turn with the API ended{}",
                if *failed { " badly" } else { "" }
            );
            self.stopping = false;
        }
        self.transcript.hear(said);
        cx.notify();
    }

    /// Starts the agent for this chat, its `navi mcp` known to the
    /// browser.
    fn start_session(&mut self, kind: AgentKind, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(program) = kind.find() else {
            return Err(format!("{} isn't installed on this computer.", kind.name()));
        };
        let browser = self.browser.read(cx);
        let folder = browser
            .mods()
            .folder()
            .map_err(|error| format!("The mods folder couldn't be made: {error}"))?
            .to_path_buf();
        let profile = browser.profile();
        let directory = profile.directory().to_path_buf();
        let for_trying = profile.is_for_trying();
        let navi = std::env::current_exe()
            .map_err(|error| format!("The browser couldn't find itself: {error}"))?;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let setup = agents::Setup {
            navi,
            trying_profile: for_trying.then(|| directory.clone()),
            profile_folder: directory,
            folder,
            token: token.clone(),
        };
        let (running, mut heard) = agents::Session::start(&agents::System, kind, &program, &setup)?;
        log::info!("chat: {} started from {}", kind.name(), program.display());
        let chat = cx.weak_entity();
        let asks: agent::Asks = Rc::new(move |ask, reply, cx: &mut App| {
            let chat = chat.clone();
            // Not while the browser is busy with the call that asks.
            cx.defer(move |cx| {
                let _ = chat.update(cx, |chat, cx| chat.ask(ask, Reply::Tools(reply), cx));
            });
        });
        let link = ChatLink {
            token: token.clone(),
            window: self.window,
            asks,
        };
        self.browser
            .update(cx, |browser, cx| browser.chat_started(link, cx));
        let hearing = cx.spawn(async move |chat: WeakEntity<Chat>, cx| {
            while let Some(heard) = heard.next().await {
                if chat.update(cx, |chat, cx| chat.heard(heard, cx)).is_err() {
                    break;
                }
            }
        });
        self.session = Some(Session {
            agent: running,
            token,
            _hearing: hearing,
        });
        Ok(())
    }

    /// Ends the agent, and the browser's hold on its tools, or the
    /// conversation with the API.
    fn end_session(&mut self, cx: &mut App) {
        if let Some(mut session) = self.session.take() {
            session.agent.end();
            let token = session.token;
            self.browser
                .update(cx, |browser, cx| browser.chat_ended(&token, cx));
        }
        if let Some(api) = self.api.take() {
            api_http::give_up(self.browser.read(cx).engine(), &api.current);
        }
        // What waits on the user's answer is let go: refused. The agent
        // asking by its protocol has ended.
        for (_, (ask, reply)) in self.asks.drain() {
            reply.give(&ask, false);
        }
        self.stopping = false;
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Line(line) => {
                let Some(session) = self.session.as_mut() else {
                    return;
                };
                for event in session.agent.heard(&line) {
                    let said = match event {
                        Event::Said(said) => said,
                        Event::Asked(question, ask) => {
                            self.ask(ask, Reply::Agent(question), cx);
                            continue;
                        }
                    };
                    match &said {
                        Said::Started {
                            model,
                            tools_connected,
                        } => {
                            log::info!(
                                "chat: {model}, the browser's tools connected: {tools_connected}"
                            );
                        }
                        Said::Ended {
                            cost_usd, failed, ..
                        } => {
                            log::info!(
                                "chat: a turn ended{}, costing about {} USD",
                                if *failed { " badly" } else { "" },
                                cost_usd.map_or("?".into(), |cost| format!("{cost:.4}"))
                            );
                            self.stopping = false;
                        }
                        _ => {}
                    }
                    self.transcript.hear(said);
                }
            }
            Heard::Ended(errors) => {
                let name = self
                    .session
                    .as_ref()
                    .map_or("The agent", |session| session.agent.kind().name());
                if !errors.is_empty() {
                    log::warn!("chat: {name} ended: {errors}");
                }
                self.end_session(cx);
                self.transcript.end(TurnState::Failed(format!(
                    "{name} stopped. Send a message to start a new conversation."
                )));
            }
        }
        cx.notify();
    }

    /// The user stops the turn under way: the agent is asked to stop it,
    /// and ended if it doesn't in a moment; the turn with the API is let
    /// go at once.
    fn stop(&mut self, cx: &mut Context<Self>) {
        // The agent's own questions are cancelled with the turn.
        for (_, (ask, reply)) in self.asks.drain() {
            reply.give(&ask, false);
        }
        self.transcript.end(TurnState::Stopped);
        if self.sending {
            // Nothing was sent yet: the pages being read are let go.
            self.sending = false;
            self.sent += 1;
        } else if let Some(api) = self.api.as_mut() {
            api.turn = None;
            api_http::give_up(self.browser.read(cx).engine(), &api.current);
            api.conversation
                .borrow_mut()
                .interrupted("The user stopped this before it ran.");
        } else if let Some(session) = self.session.as_mut() {
            if session.agent.interrupt().is_ok() {
                self.stopping = true;
                cx.spawn(async move |chat, cx| {
                    cx.background_executor().timer(STOPPING_AT_MOST).await;
                    let _ = chat.update(cx, |chat, cx| {
                        if chat.stopping {
                            log::warn!("chat: the agent didn't stop the turn: ended");
                            chat.end_session(cx);
                            cx.notify();
                        }
                    });
                })
                .detach();
            } else {
                self.end_session(cx);
            }
        }
        cx.notify();
    }

    /// Starts over: the conversation is let go, and the agent with it.
    fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_session(cx);
        self.transcript = Transcript::default();
        self.opened.clear();
        self.sending = false;
        self.sent += 1;
        self.share_page = true;
        self.named.clear();
        self.take_keys(window, cx);
        cx.notify();
    }

    /// Claude asks the user something, in the turn under way.
    fn ask(&mut self, ask: Ask, reply: Reply, cx: &mut Context<Self>) {
        if !self.transcript.is_running() {
            reply.give(&ask, false);
            return;
        }
        self.asked += 1;
        self.transcript.put(self.asked, ask.clone());
        self.asks.insert(self.asked, (ask, reply));
        self.at_end = true;
        cx.notify();
    }

    fn answer(&mut self, number: u64, answer: Answer, cx: &mut Context<Self>) {
        if let Some((ask, reply)) = self.asks.remove(&number) {
            let allowed = answer != Answer::Deny;
            log::info!(
                "chat: the user {} a question",
                if allowed { "allowed" } else { "refused" }
            );
            if let Some(question) = reply.give(&ask, allowed)
                && let Some(session) = self.session.as_mut()
                && let Err(error) = session.agent.answer(&question, answer)
            {
                log::warn!("chat: the answer couldn't be given: {error}");
            }
            self.transcript.answer(number, allowed);
            cx.notify();
        }
    }

    /// Saves a message the user sent, to send it again with `/`.
    fn save_prompt(&mut self, text: &str, cx: &mut Context<Self>) {
        self.browser.update(cx, |browser, cx| {
            let mut changed = browser.settings().clone();
            if changed.save_chat_prompt(text).is_some() {
                log::info!("chat: a prompt is saved");
                browser.change_settings(changed, cx);
            }
        });
        cx.notify();
    }

    /// Puts a starting text in the field.
    fn suggest(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |field, cx| field.set_text(text.to_string(), cx));
        self.take_keys(window, cx);
        cx.notify();
    }
}

/// What carries out the tools of a turn with the API: in the chat's own
/// window, as the tools of `navi mcp` are, and the questions in the chat.
struct InBrowser {
    browser: WeakEntity<Browser>,
    window: WindowHandle<Shell>,
    chat: WeakEntity<Chat>,
    cx: AsyncApp,
}

impl api::Tools for InBrowser {
    async fn run(&mut self, call: ToolCall) -> ToolResult {
        match call {
            ToolCall::AskUser(ask) => {
                let (give, take) = oneshot::channel();
                let asked = self.chat.update(&mut self.cx, |chat, cx| {
                    chat.ask(ask.clone(), Reply::Api(give), cx)
                });
                let allowed = asked.is_ok() && take.await.unwrap_or(false);
                ask.answer(allowed)
            }
            call => {
                agent::driver::run_in(self.browser.clone(), Some(self.window), call, &mut self.cx)
                    .await
            }
        }
    }
}

/// The glyph of a step's tool.
fn glyph(tool: &str) -> IconName {
    match tool {
        "read_page" | "find_in_page" | "screenshot" => IconName::Article,
        "open_tab" | "navigate" | "go_back" | "go_forward" | "reload" | "activate_tab" => {
            IconName::Globe
        }
        "list_tabs" | "close_tab" | "list_spaces" | "switch_space" | "list_windows"
        | "move_tab" => IconName::Browsers,
        "click" | "type" | "select_option" | "press_key" | "scroll" | "wait_for" => {
            IconName::Command
        }
        "list_mods" | "mod_guide" | "read_mod" | "write_mod_file" | "check_mod" => {
            IconName::Package
        }
        _ => IconName::Terminal,
    }
}

/// What names a tab: its title, or its address without one.
fn tab_name(tab: &TabChoice) -> &str {
    if tab.title.trim().is_empty() {
        &tab.url
    } else {
        &tab.title
    }
}

/// `text` cut to `at_most` characters, with an ellipsis when cut.
fn cut(text: &str, at_most: usize) -> String {
    let mut kept: String = text.chars().take(at_most).collect();
    if text.chars().nth(at_most).is_some() {
        kept.push('…');
    }
    kept
}

/// The parts of an answer as they are drawn: text, a question, or steps in
/// a row.
enum Drawn<'a> {
    Text(&'a str),
    Asked(&'a Asking),
    Steps(Vec<&'a Step>),
}

fn drawn(parts: &[Part]) -> Vec<Drawn<'_>> {
    let mut drawn: Vec<Drawn> = Vec::new();
    for part in parts {
        match part {
            Part::Text { text, .. } => drawn.push(Drawn::Text(text)),
            Part::Asked(asking) => drawn.push(Drawn::Asked(asking)),
            Part::Step(step) => match drawn.last_mut() {
                Some(Drawn::Steps(steps)) => steps.push(step),
                _ => drawn.push(Drawn::Steps(vec![step])),
            },
        }
    }
    drawn
}

/// The title of what the chat shows while empty.
fn title(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .text_size(px(tokens::TEXT_MD))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}

/// A line that is cut short with an ellipsis rather than wrapped.
fn one_line() -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
}

impl Chat {
    /// A line of an answer: its marks drawn, its links opened in a tab.
    fn inline(&self, id: ElementId, inline: &Inline, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let mono = cx.theme().mono_family();
        let mut highlights = Vec::new();
        let mut fonts = Vec::new();
        for (range, marks) in inline.segments() {
            let mut style = HighlightStyle::default();
            for mark in marks {
                match mark {
                    Mark::Bold => style.font_weight = Some(FontWeight::SEMIBOLD),
                    Mark::Italic => style.font_style = Some(FontStyle::Italic),
                    Mark::Code => {
                        style.background_color = Some(colors.inset.into());
                        fonts.push((range.clone(), mono.clone()));
                    }
                    Mark::Link(_) => {
                        style.color = Some(colors.accent.into());
                        style.underline = Some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(colors.accent.into()),
                            wavy: false,
                        });
                    }
                }
            }
            highlights.push((range, style));
        }
        let text = StyledText::new(inline.text.clone())
            .with_highlights(highlights)
            .with_font_family_overrides(fonts);
        let links = inline.links();
        if links.is_empty() {
            return text.into_any_element();
        }
        let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
        let chat = cx.weak_entity();
        InteractiveText::new(id, text)
            .on_click(ranges, move |at, _, cx| {
                if let Some(url) = urls.get(at).cloned() {
                    let _ = chat.update(cx, |_, cx| cx.emit(ChatEvent::Open(url)));
                }
            })
            .into_any_element()
    }

    /// Text of an answer, read as Markdown.
    fn answer_text(&self, id: &str, text: &str, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let mut column = div().flex().flex_col().gap(px(tokens::SPACE_2)).min_w_0();
        for (at, block) in markdown::blocks(text).iter().enumerate() {
            let id = ElementId::Name(format!("{id}-{at}").into());
            column = column.child(match block {
                Block::Paragraph(inline) => div().child(self.inline(id, inline, cx)),
                Block::Heading(inline) => div()
                    .pt(px(tokens::SPACE_1))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.inline(id, inline, cx)),
                Block::Item { mark, depth, text } => div()
                    .flex()
                    .gap(px(tokens::SPACE_2))
                    .pl(px(*depth as f32 * 16.))
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(12.))
                            .text_color(colors.ink_2)
                            .child(mark.clone()),
                    )
                    .child(div().flex_1().min_w_0().child(self.inline(id, text, cx))),
                Block::Quote(inline) => div()
                    .pl(px(10.))
                    .border_l_2()
                    .border_color(colors.line)
                    .text_color(colors.ink_2)
                    .child(self.inline(id, inline, cx)),
                Block::Code(code) => div()
                    .px(px(10.))
                    .py(px(tokens::SPACE_2))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.inset)
                    .font_family(cx.theme().mono_family())
                    .text_size(px(tokens::TEXT_XS))
                    .child(code.clone()),
                Block::Rule => div().h(px(1.)).bg(colors.line),
            });
        }
        column.into_any_element()
    }

    /// A row that opens or folds what is under it, as fndn's tool chips.
    fn fold_row(&self, id: String, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
        let colors = cx.theme().colors();
        div()
            .id(ElementId::Name(format!("chat-{id}").into()))
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(28.))
            .px(px(6.))
            .rounded(px(tokens::RADIUS_CHIP))
            .cursor_pointer()
            .hover(move |row| row.bg(colors.hover))
            .text_size(px(tokens::TEXT_XS))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if !chat.opened.remove(&id) {
                    chat.opened.insert(id.clone());
                }
                cx.notify();
            }))
    }

    fn step_row(&self, step: &Step, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let open = self.opened.contains(&step.id);
        let failed = matches!(step.answer, Some((true, _)));
        let row = self
            .fold_row(step.id.clone(), cx)
            .child(
                Icon::new(glyph(&step.tool))
                    .size(px(13.))
                    .color(colors.ink_3),
            )
            .child(
                one_line()
                    .font_weight(FontWeight::MEDIUM)
                    .child(step.label.clone()),
            )
            .map(|row| match &step.answer {
                None => row.child(
                    Spinner::new(ElementId::Name(format!("chat-spin-{}", step.id).into()))
                        .size(px(12.)),
                ),
                Some((true, _)) => row.child(
                    Icon::new(IconName::WarningCircle)
                        .size(px(13.))
                        .color(colors.red),
                ),
                Some((false, _)) => row,
            });
        let detail = open.then(|| {
            let answer = match &step.answer {
                Some((_, text)) => cut(text, ANSWER_SHOWN),
                None => "Waiting for the browser…".into(),
            };
            div()
                .ml(px(12.))
                .pl(px(10.))
                .py(px(tokens::SPACE_1))
                .border_l_1()
                .border_color(colors.line)
                .font_family(cx.theme().mono_family())
                .text_size(px(tokens::TEXT_2XS))
                .text_color(if failed { colors.red } else { colors.ink_2 })
                .child(answer)
        });
        div()
            .flex()
            .flex_col()
            .child(row)
            .children(detail)
            .into_any_element()
    }

    fn steps(&self, steps: &[&Step], cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let mut column = div().flex().flex_col().gap(px(1.));
        let group = format!(
            "group-{}",
            steps
                .first()
                .map(|step| step.id.as_str())
                .unwrap_or_default()
        );
        let grouped = steps.len() >= FOLDED_FROM;
        let folded = grouped && !self.opened.contains(&group);
        if grouped {
            let busy = steps.iter().any(|step| step.answer.is_none());
            let last = steps
                .last()
                .map(|step| step.label.clone())
                .unwrap_or_default();
            column = column.child(
                self.fold_row(group.clone(), cx)
                    .child(
                        Icon::new(if folded {
                            IconName::CaretRight
                        } else {
                            IconName::CaretDown
                        })
                        .size(px(12.))
                        .color(colors.ink_3),
                    )
                    .child(one_line().font_weight(FontWeight::MEDIUM).child(if folded {
                        last
                    } else {
                        "Steps".into()
                    }))
                    .child(
                        div()
                            .flex_none()
                            .text_color(colors.ink_3)
                            .child(format!("{} steps", steps.len())),
                    )
                    .when(busy && folded, |row| {
                        row.child(
                            Spinner::new(ElementId::Name(format!("chat-{group}-spin").into()))
                                .size(px(12.)),
                        )
                    }),
            );
        }
        if !folded {
            for step in steps {
                column = column.child(self.step_row(step, cx));
            }
        }
        column.into_any_element()
    }

    /// A question put to the user, as fndn's approval card.
    fn asked(&self, asking: &Asking, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let (question, detail) = match &asking.ask {
            Ask::Action(action) => (action.clone(), None),
            Ask::Permission { tool, input } => (
                format!("{} asks to use {tool}", self.talking_to(cx)),
                (!input.is_null()).then(|| cut(&input.to_string(), 400)),
            ),
        };
        let number = asking.number;
        // An agent asking by its own protocol may offer to stop asking.
        let always = matches!(
            self.asks.get(&number),
            Some((_, Reply::Agent(question))) if question.offers_always()
        );
        let footer =
            match asking.answer {
                None => div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        Button::new(ElementId::Name(format!("chat-deny-{number}").into()))
                            .label("Deny")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                chat.answer(number, Answer::Deny, cx)
                            })),
                    )
                    .when(always, |row| {
                        row.child(
                            Button::new(ElementId::Name(format!("chat-always-{number}").into()))
                                .label("Always allow")
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Sm)
                                .on_click(cx.listener(move |chat, _, _, cx| {
                                    chat.answer(number, Answer::AlwaysAllow, cx)
                                })),
                        )
                    })
                    .child(
                        Button::new(ElementId::Name(format!("chat-allow-{number}").into()))
                            .label("Allow")
                            .variant(ButtonVariant::Accent)
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(move |chat, _, _, cx| {
                                chat.answer(number, Answer::Allow, cx)
                            })),
                    ),
                Some(allowed) => div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(if allowed { colors.green } else { colors.ink_2 })
                    .child(
                        Icon::new(if allowed {
                            IconName::CheckCircle
                        } else {
                            IconName::MinusCircle
                        })
                        .size(px(13.)),
                    )
                    .child(if allowed { "Allowed" } else { "Denied" }),
            };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .p(px(tokens::SPACE_3))
            .rounded(px(tokens::RADIUS_CARD))
            .border_1()
            .border_color(colors.line)
            .bg(colors.surface)
            .child(div().font_weight(FontWeight::MEDIUM).child(question))
            .children(detail.map(|detail| {
                div()
                    .px(px(10.))
                    .py(px(tokens::SPACE_2))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.inset)
                    .font_family(cx.theme().mono_family())
                    .text_size(px(tokens::TEXT_XS))
                    .child(detail)
            }))
            .child(footer)
            .into_any_element()
    }

    /// What the user sent, in a bubble at the end, with the tabs that went
    /// with it.
    fn sent(&self, at: usize, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let saved = self
            .browser
            .read(cx)
            .settings()
            .chat_prompts()
            .iter()
            .any(|prompt| prompt.text == turn.asked.trim());
        let text = turn.asked.clone();
        let save = Button::new(ElementId::Name(format!("chat-save-{at}").into()))
            .icon(IconName::BookmarkSimple)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .muted()
            .disabled(saved)
            .tooltip(
                if saved {
                    "Saved as a prompt"
                } else {
                    "Save as prompt"
                },
                None::<SharedString>,
            )
            .on_click(cx.listener(move |chat, _, window, cx| {
                chat.save_prompt(&text, cx);
                chat.take_keys(window, cx);
            }));
        let shared = {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_end()
                .gap(px(tokens::SPACE_1))
                .text_size(px(tokens::TEXT_2XS))
                .text_color(colors.ink_3)
                .child(save)
                .children(turn.shared.iter().map(|tab| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_1))
                        .max_w(px(220.))
                        .h(px(20.))
                        .px(px(6.))
                        .rounded(px(tokens::RADIUS_CHIP))
                        .border_1()
                        .border_color(colors.line)
                        .child(Icon::new(IconName::Globe).size(px(11.)))
                        .child(one_line().child(if tab.title.trim().is_empty() {
                            tab.url.clone()
                        } else {
                            tab.title.clone()
                        }))
                }))
        };
        div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(tokens::SPACE_1))
            .pl(px(48.))
            .child(
                div()
                    .py(px(6.))
                    .px(px(tokens::SPACE_3))
                    .rounded(px(12.))
                    .bg(colors.field)
                    .child(turn.asked.clone()),
            )
            .child(shared)
            .into_any_element()
    }

    fn turn(&self, at: usize, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let mut answer = div().flex().flex_col().gap(px(tokens::SPACE_2)).min_w_0();
        for (part, drawn) in drawn(&turn.parts).into_iter().enumerate() {
            answer = answer.child(match drawn {
                Drawn::Text(text) => self.answer_text(&format!("chat-{at}-{part}"), text, cx),
                Drawn::Asked(asking) => self.asked(asking, cx),
                Drawn::Steps(steps) => self.steps(&steps, cx),
            });
        }
        let status = match &turn.state {
            TurnState::Running => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .text_color(colors.ink_2)
                    .child(
                        Spinner::new(ElementId::Name(format!("chat-busy-{at}").into()))
                            .size(px(14.)),
                    )
                    .child(if self.sending {
                        "Reading the tabs…"
                    } else {
                        "Working…"
                    })
                    .into_any_element(),
            ),
            TurnState::Done => None,
            TurnState::Stopped => Some(
                div()
                    .text_color(colors.ink_3)
                    .child(if self.stopping {
                        "Stopping…"
                    } else {
                        "Stopped."
                    })
                    .into_any_element(),
            ),
            TurnState::Failed(why) => Some(
                div()
                    .flex()
                    .items_start()
                    .gap(px(tokens::SPACE_2))
                    .text_color(colors.red)
                    .child(
                        div()
                            .pt(px(2.))
                            .child(Icon::new(IconName::WarningCircle).size(px(14.))),
                    )
                    .child(div().flex_1().min_w_0().child(why.clone()))
                    .into_any_element(),
            ),
        };
        let mods = (turn.state != TurnState::Running && !turn.mods_changed.is_empty()).then(|| {
            let names = turn
                .mods_changed
                .iter()
                .map(|id| format!("“{id}”"))
                .collect::<Vec<_>>()
                .join(", ");
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .p(px(tokens::SPACE_2))
                .pl(px(tokens::SPACE_3))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.inset)
                .child(
                    Icon::new(IconName::Package)
                        .size(px(14.))
                        .color(colors.ink_2),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(if turn.mods_changed.len() == 1 {
                            format!("Mod {names} changed.")
                        } else {
                            format!("Mods {names} changed.")
                        }),
                )
                .child(
                    Button::new(ElementId::Name(format!("chat-mods-{at}").into()))
                        .label("Open mods")
                        .size(ButtonSize::Xs)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::ShowMods))),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .child(self.sent(at, turn, cx))
            .child(answer)
            .children(status)
            .children(mods)
            .into_any_element()
    }

    /// What says how to set the chat up: the agent the user chose, or
    /// Claude Code when they chose none, or an API key.
    fn install(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let with_key = self.browser.read(cx).settings().chat_with_key;
        let kind = self
            .agent(cx)
            .map_or(AgentKind::ClaudeCode, |(kind, _)| kind);
        let (heading, text) = if with_key {
            (
                "Add your API key".to_string(),
                "You chose to chat with an Anthropic API key. Save it in Settings, under Claude and AI tools.".to_string(),
            )
        } else {
            (
                format!("Set up {}", kind.name()),
                format!(
                    "{} The chat uses your own plan. Or choose another agent, or add an Anthropic API key, in Settings.",
                    kind.setup_steps()
                ),
            )
        };
        let settings = Button::new("chat-use-key")
            .label("Open settings")
            .icon(IconName::Gear)
            .size(ButtonSize::Sm)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::ShowSettings)));
        let install = (!with_key).then(|| {
            Button::new("chat-install")
                .label(format!("Install {}", kind.name()))
                .icon(IconName::ArrowSquareOut)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.emit(ChatEvent::Open(kind.install_url().into()))
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pt(px(tokens::SPACE_6))
            .child(title(heading))
            .child(div().text_color(colors.ink_2).child(text))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(install)
                    .child(settings),
            )
            .into_any_element()
    }

    /// What the chat shows before anything is asked.
    fn starting(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        if self.way(cx).is_none() {
            return self.install(cx);
        }
        // Nothing of a private tab is offered to be sent.
        let private = self
            .here
            .active
            .as_ref()
            .is_some_and(|active| active.why_not.is_some());
        let suggestion = |id: &'static str, label: &'static str, text: &'static str| {
            Button::new(id)
                .label(label)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |chat, _, window, cx| chat.suggest(text, window, cx)))
        };
        let suggestions = (!private).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .child(suggestion(
                    "chat-summarize",
                    "Summarize this page",
                    "Summarize this page",
                ))
                .child(suggestion(
                    "chat-make-mod",
                    "Make a mod…",
                    "Make a mod that ",
                ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pt(px(tokens::SPACE_6))
            .child(title(format!(
                "Ask about your tabs, or have {} act in them",
                self.talking_to(cx)
            )))
            .children(suggestions)
            .child(
                div()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .child(
                        "Nothing is sent until you send a message. \
                         Private tabs are never shared.",
                    ),
            )
            .into_any_element()
    }

    /// The tabs that go with the next message, on one line: the page in
    /// view, and those named with `@`, past the first few counted in one
    /// chip.
    fn going_with(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let mut chips: Vec<AnyElement> = Vec::new();
        if let Some(active) = &self.here.active {
            chips.push(match &active.why_not {
                Some(why) => one_line()
                    .flex_none()
                    .h(px(24.))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .child(why.clone())
                    .into_any_element(),
                None => {
                    let on = self.share_page;
                    Button::new("chat-this-page")
                        .label(cut(tab_name(&active.tab), CHIP_NAME))
                        .icon(if on { IconName::Check } else { IconName::Globe })
                        .variant(if on {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .size(ButtonSize::Xs)
                        .shrinks()
                        .tooltip(
                            if on {
                                "This page goes with your message"
                            } else {
                                "Send this page with your message"
                            },
                            None::<SharedString>,
                        )
                        .on_click(cx.listener(|chat, _, _, cx| {
                            chat.share_page = !chat.share_page;
                            cx.notify();
                        }))
                        .into_any_element()
                }
            });
        }
        let room = CHIPS_SHOWN - chips.len().min(1);
        let (shown, folded) = self.named.split_at(self.named.len().min(room));
        for named in shown {
            let id = named.id;
            chips.push(
                Button::new(ElementId::Name(format!("chat-named-{id}").into()))
                    .label(cut(tab_name(named), CHIP_NAME))
                    .icon(IconName::X)
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .shrinks()
                    .tooltip("Leave this tab out", None::<SharedString>)
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        chat.named.retain(|named| named.id != id);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        if !folded.is_empty() {
            let names = folded
                .iter()
                .map(|tab| cut(tab_name(tab), 40))
                .collect::<Vec<_>>()
                .join(", ");
            chips.push(
                Button::new("chat-named-more")
                    .label(format!("+{}", folded.len()))
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .tooltip(format!("Also: {names}"), None::<SharedString>)
                    .into_any_element(),
            );
        }
        (!chips.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .gap(px(tokens::SPACE_1))
                .children(chips)
                .into_any_element()
        })
    }

    /// What is offered for the `@` or `/` being typed.
    fn offered(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.offered.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let rows = self.offered.iter().enumerate().map(|(at, offered)| {
            // A tab shows its site's icon once one is known.
            let favicon = match offered {
                Offered::Tab(tab) => self
                    .browser
                    .read(cx)
                    .icons()
                    .get(browser_core::address::site_of(&tab.url))
                    .cloned(),
                Offered::Prompt(_) => None,
            };
            let (icon, name, aside) = match offered {
                Offered::Tab(tab) => (
                    IconName::Globe,
                    tab_name(tab).to_string(),
                    site_shown(&tab.url).to_string(),
                ),
                Offered::Prompt(prompt) => {
                    (IconName::BookmarkSimple, prompt.name.clone(), String::new())
                }
            };
            div()
                .id(ElementId::Name(format!("chat-offer-{at}").into()))
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .h(px(28.))
                .px(px(tokens::SPACE_2))
                .rounded(px(tokens::RADIUS_CHIP))
                .cursor_pointer()
                .when(at == self.highlighted, |row| row.bg(colors.hover))
                .hover(move |row| row.bg(colors.hover))
                .child(match favicon {
                    Some(favicon) => crate::site_icons::mark(Some(favicon), 13., cx),
                    None => Icon::new(icon)
                        .size(px(13.))
                        .color(colors.ink_3)
                        .into_any_element(),
                })
                .child(one_line().child(name))
                .when(!aside.is_empty(), |row| {
                    row.child(
                        div()
                            .flex_none()
                            .max_w(px(120.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_3)
                            .child(aside),
                    )
                })
                .on_click(cx.listener(move |chat, _, window, cx| chat.pick(at, window, cx)))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .p(px(tokens::SPACE_1))
                .rounded(px(tokens::RADIUS_CONTROL))
                .border_1()
                .border_color(colors.line)
                .bg(colors.surface)
                .children(rows)
                .into_any_element(),
        )
    }
}

impl Render for Chat {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        // The conversation follows what arrives while the user is at its
        // end.
        let max = self.scroll.max_offset().y;
        let scrolled = -self.scroll.offset().y;
        if !self.at_end && max - scrolled < px(24.) {
            self.at_end = true;
        }
        if self.at_end {
            self.scroll.scroll_to_bottom();
        }
        let busy = self.busy();
        let empty = self.composer.read(cx).text().trim().is_empty();
        // Scrolled, the conversation passes under the header: a hairline
        // parts them.
        let ruled = scrolled > px(RULE_FROM);
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(44.))
            .border_b_1()
            .border_color(if ruled {
                colors.line.into()
            } else {
                gpui::transparent_black()
            })
            .pl(px(tokens::SPACE_3))
            .pr(px(tokens::SPACE_2))
            .child(
                Icon::new(IconName::Sparkle)
                    .size(px(15.))
                    .color(colors.accent),
            )
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.talking_to(cx)),
            )
            .child(
                Button::new("chat-new")
                    .icon(IconName::Plus)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .muted()
                    .disabled(self.transcript.turns.is_empty())
                    .tooltip("New chat", None::<SharedString>)
                    .on_click(cx.listener(|chat, _, window, cx| chat.new_chat(window, cx))),
            )
            .child(
                Button::new("chat-close")
                    .icon(IconName::X)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .muted()
                    .tooltip("Close", None::<SharedString>)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Close))),
            );
        let conversation = if self.transcript.turns.is_empty() {
            self.starting(cx)
        } else {
            let turns: Vec<AnyElement> = self
                .transcript
                .turns
                .iter()
                .enumerate()
                .map(|(at, turn)| self.turn(at, turn, cx))
                .collect();
            // A conversation under way goes on the way it began.
            let install = (self.session.is_none()
                && self.api.is_none()
                && !self.transcript.is_running()
                && self.way(cx).is_none())
            .then(|| self.install(cx));
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_6))
                .children(turns)
                .children(install)
                .into_any_element()
        };
        let action = if busy || self.stopping {
            Button::new("chat-stop")
                .icon(IconName::Stop)
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .disabled(self.stopping)
                .tooltip("Stop", None::<SharedString>)
                .on_click(cx.listener(|chat, _, _, cx| chat.stop(cx)))
        } else {
            Button::new("chat-send")
                .icon(IconName::ArrowUp)
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Sm)
                .disabled(empty)
                .tooltip("Send", Some("Enter"))
                .on_click(cx.listener(|chat, _, _, cx| chat.send(cx)))
        };
        let composer = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .p(px(tokens::SPACE_2))
            .children(self.offered(cx))
            .children(self.going_with(cx))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(6.))
                    .min_h(px(40.))
                    .py(px(6.))
                    .pl(px(tokens::SPACE_3))
                    .pr(px(6.))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .border_1()
                    .border_color(colors.line)
                    .bg(colors.field)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .py(px(4.))
                            .child(self.composer.clone()),
                    )
                    .child(action),
            );
        div()
            .id("chat")
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .overflow_hidden()
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Pressed)),
            )
            .capture_key_down(cx.listener(Self::offer_keys))
            .on_key_down(cx.listener(Self::key_down))
            .child(header)
            .child(
                div()
                    .id("chat-conversation")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .on_scroll(cx.listener(|chat, event: &gpui::ScrollEvent, window, cx| {
                        // Up, the user reads back: what arrives no
                        // longer moves the conversation.
                        if event.delta.pixel_delta(window.line_height()).y > px(0.) {
                            chat.at_end = false;
                        }
                        // The header's rule follows the scroll.
                        cx.notify();
                    }))
                    .px(px(tokens::SPACE_3))
                    .pb(px(tokens::SPACE_3))
                    .child(conversation),
            )
            .child(composer)
    }
}
