//! The chat with Claude, beside the page: the conversation, and the field
//! the user writes in, with the tabs that go with what they write.
//!
//! It reaches a model one of two ways. With the user's coding agent
//! (Claude Code, or another the user chose, each through the Agent Client
//! Protocol: see [`super::agents`]), it keeps the program running while the
//! conversation goes on: each message is written to it, and what it says
//! is drawn as it comes; it acts in its
//! own window through the browser's tools, by the `navi mcp` it starts,
//! which the browser knows by the token given to it. With the user's API
//! key, it sends the conversation to Anthropic itself and runs the tools in
//! the browser (see [`super::api`]).

use super::{
    agents::{self, AgentKind, Answer, ConfigOption, Event, Heard, Login, Question},
    api::{self, Conversation},
    api_http::{self, EngineTransport},
    api_key::ApiKeyStore,
    markdown::{self, Block, Inline, Mark},
    mention::{self, TabChoice},
    said::Said,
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
    ActiveTheme as _, Alert, AlertTone, Button, ButtonSize, ButtonVariant, Elevated as _,
    EmptyState, EmptyStateSize, Icon, IconName, Menu, MenuItem, Shape, Spinner, Tag, TagSize,
    TagVariant, TextArea, TextAreaEvent, elevation,
    motion::{self, Timing},
    tokens,
};
use futures::{StreamExt as _, channel::oneshot};
use gpui::{
    AnyElement, App, AppContext as _, AsyncApp, ClipboardItem, Context, ElementId, Entity,
    EventEmitter, FocusHandle, Focusable, FontStyle, FontWeight, HighlightStyle,
    InteractiveElement as _, InteractiveText, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Render, ScrollHandle, SharedString, StatefulInteractiveElement as _,
    Styled as _, StyledText, Task, UnderlineStyle, WeakEntity, Window, WindowHandle, div,
    prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::{Arc, mpsc as sync_mpsc},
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
/// The most of a chat's first message its title shows, in characters.
const TITLE_MOST: usize = 48;
/// The height of a line of the conversation's text.
const LINE: f32 = 20.;

/// What the chat asks of the window it is in.
#[derive(Clone, Debug)]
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
    /// Start another chat, with this way: picked in a chat that has
    /// begun, which goes on as it began.
    NewChat(Way),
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

impl Way {
    /// Its maker's mark: Claude's for the key.
    pub fn logo(self) -> fndn::Glyph {
        match self {
            Way::Agent(kind) => kind.logo(),
            Way::ApiKey => AgentKind::ClaudeCode.logo(),
        }
    }

    /// What the chat calls it.
    pub fn name(self) -> &'static str {
        match self {
            Way::Agent(kind) => kind.name(),
            Way::ApiKey => "Claude API",
        }
    }
}

/// The way a chat goes: the one picked for it, or the settings' default,
/// when either is set up, among `available`; or the first set up. The
/// chat knows only the ways that are set up: the others are the
/// settings'.
pub fn way_among(picked: Option<Way>, default: Option<Way>, available: &[Way]) -> Option<Way> {
    picked
        .filter(|way| available.contains(way))
        .or(default.filter(|way| available.contains(way)))
        .or(available.first().copied())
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
    /// The choices the agent offers, such as its model and effort.
    options: Vec<ConfigOption>,
    /// The user's earlier choices were given to it.
    applied: bool,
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
    /// How many times something was offered: each time arrives anew.
    offers: u64,
    here: Here,
    /// The way the user picked for this chat, in place of the settings'
    /// default for new chats: the chat's alone.
    picked: Option<Way>,
    /// The ways set up now: the agents installed, then the key when one
    /// is kept. Looked for again each time the chat is shown.
    available: Vec<Way>,
    /// Why the agent couldn't start, before anything was asked.
    problem: Option<String>,
    /// The sign-ins the agent last offered, and the agent.
    logins: Option<(AgentKind, Vec<Login>)>,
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
        // A sign-in ends: the chat of that agent starts it again, or says
        // why it couldn't.
        let installs = browser.read(cx).installs().clone();
        cx.observe(&installs, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&installs, |chat, _, event, cx| {
            chat.sign_in_ended(event, cx)
        })
        .detach();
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
            offers: 0,
            here: Here::default(),
            picked: None,
            available: Vec::new(),
            problem: None,
            logins: None,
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

    /// Looks again for the ways set up, and starts the chat's agent, so
    /// that the choices it offers are there before the first message.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let mut available: Vec<Way> = agents::installed()
            .into_iter()
            .map(|(kind, _)| Way::Agent(kind))
            .collect();
        if self.key_store(cx).is_kept() {
            available.push(Way::ApiKey);
        }
        self.available = available;
        self.warm(cx);
        cx.notify();
    }

    /// Gives the chat a way of its own, in place of the default.
    pub fn start_with(&mut self, way: Option<Way>) {
        self.picked = way;
    }

    /// The way the settings give new chats.
    fn default_way(&self, cx: &App) -> Option<Way> {
        let settings = self.browser.read(cx).settings();
        if settings.chat_with_key {
            Some(Way::ApiKey)
        } else {
            settings
                .chat_agent
                .as_deref()
                .and_then(AgentKind::of)
                .map(Way::Agent)
        }
    }

    /// How the chat reaches a model now: the way its conversation began,
    /// or the one it would begin with; none when nothing is set up.
    pub fn way(&self, cx: &App) -> Option<Way> {
        if let Some(session) = &self.session {
            return Some(Way::Agent(session.agent.kind()));
        }
        if self.api.is_some() {
            return Some(Way::ApiKey);
        }
        way_among(self.picked, self.default_way(cx), &self.available)
    }

    /// What the chat calls the one the user talks to.
    pub fn talking_to(&self, cx: &App) -> &'static str {
        self.way(cx).map_or("Chat", Way::name)
    }

    /// What the chat is called among the others: its first message.
    pub fn title(&self) -> String {
        match self.transcript.turns.first() {
            Some(turn) => {
                let asked = turn.asked.split_whitespace().collect::<Vec<_>>().join(" ");
                if asked.chars().count() > TITLE_MOST {
                    let cut: String = asked.chars().take(TITLE_MOST).collect();
                    format!("{}…", cut.trim_end())
                } else {
                    asked
                }
            }
            None => "New chat".to_string(),
        }
    }

    /// Whether nothing was asked yet.
    pub fn is_empty(&self) -> bool {
        self.transcript.turns.is_empty()
    }

    /// Whether a turn is under way.
    pub fn is_busy(&self) -> bool {
        self.busy() || self.stopping
    }

    /// Whether the conversation is scrolled under the header.
    pub fn is_scrolled(&self) -> bool {
        -self.scroll.offset().y > px(RULE_FROM)
    }

    /// Starts the chat's agent before anything is asked, when it is one.
    fn warm(&mut self, cx: &mut Context<Self>) {
        if self.session.is_some() || self.api.is_some() || self.transcript.is_running() {
            return;
        }
        if let Some(Way::Agent(kind)) = self.way(cx) {
            self.problem = self.start_session(kind, cx).err();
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
            if self.offered.is_empty() {
                self.offers += 1;
            }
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
        self.problem = None;
        match self.way(cx) {
            Some(Way::Agent(kind)) => self.deliver_to_agent(kind, message, cx),
            Some(Way::ApiKey) => self.deliver_to_api(message, cx),
            None => {
                self.transcript.end(TurnState::Failed(
                    "No agent is set up. Install one or add an API key in Settings, under Agents."
                        .into(),
                ));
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
                    "No API key is saved. Add one in Settings, under Agents.".into(),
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
        let effort = api::effort(browser.settings().chat_effort.as_deref());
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
                effort,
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
        if let Some(why) = agents::install::lacks_node(&program) {
            return Err(why.into());
        }
        let browser = self.browser.read(cx);
        let folder = browser
            .mods()
            .folder()
            .map_err(|error| format!("The mods folder couldn't be made: {error}"))?
            .to_path_buf();
        let profile = browser.profile();
        let trying_profile = profile
            .is_for_trying()
            .then(|| profile.directory().to_path_buf());
        let navi = std::env::current_exe()
            .map_err(|error| format!("The browser couldn't find itself: {error}"))?;
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
        let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
        let setup = agents::Setup {
            navi,
            trying_profile,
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
            options: Vec::new(),
            applied: false,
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
                let mut failed_outside = None;
                let kind = session.agent.kind();
                for event in session.agent.heard(&line) {
                    let said = match event {
                        Event::Said(said) => said,
                        Event::Asked(question, ask) => {
                            self.ask(ask, Reply::Agent(question), cx);
                            continue;
                        }
                        Event::Options(options) => {
                            self.offered_options(options, cx);
                            continue;
                        }
                        Event::Logins(logins) => {
                            self.logins = Some((kind, logins));
                            continue;
                        }
                        Event::Ready => {
                            let installs = self.browser.read(cx).installs().clone();
                            installs.update(cx, |installs, cx| {
                                installs.found_signed_in(kind, true, cx)
                            });
                            continue;
                        }
                    };
                    // The agent couldn't start before anything was asked:
                    // said above the field, and started again with the
                    // next message.
                    if let Said::Ended {
                        failed: true, text, ..
                    } = &said
                        && !self.transcript.is_running()
                    {
                        failed_outside = Some(text.clone());
                        continue;
                    }
                    if let Said::Ended {
                        cost_usd, failed, ..
                    } = &said
                    {
                        log::info!(
                            "chat: a turn ended{}, costing about {} USD",
                            if *failed { " badly" } else { "" },
                            cost_usd.map_or("?".into(), |cost| format!("{cost:.4}"))
                        );
                        self.stopping = false;
                    }
                    self.transcript.hear(said);
                }
                if let Some(why) = failed_outside {
                    if why == kind.signed_out() {
                        let installs = self.browser.read(cx).installs().clone();
                        installs
                            .update(cx, |installs, cx| installs.found_signed_in(kind, false, cx));
                    }
                    self.end_session(cx);
                    self.problem = Some(why);
                }
            }
            // The chat ended the session itself: what its program said last
            // is let be.
            Heard::Ended(_) if self.session.is_none() => return,
            Heard::Ended(errors) => {
                let name = self
                    .session
                    .as_ref()
                    .map_or("The agent", |session| session.agent.kind().name());
                if !errors.is_empty() {
                    log::warn!("chat: {name} ended: {errors}");
                }
                self.end_session(cx);
                if self.transcript.is_running() {
                    self.transcript.end(TurnState::Failed(format!(
                        "{name} stopped. Send a message to start a new conversation."
                    )));
                } else {
                    self.problem =
                        Some(format!("{name} stopped. Send a message to start it again."));
                }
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

    /// Sends again what the user sent in turn `at`, which failed.
    fn retry(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(turn) = self.transcript.turns.get(at) else {
            return;
        };
        let asked = turn.asked.clone();
        self.composer
            .update(cx, |field, cx| field.set_text(asked, cx));
        self.take_keys(window, cx);
        self.send(cx);
    }

    /// Starts naming a tab: an `@` at the end of what is written.
    fn mention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        let spaced = if text.is_empty() || text.ends_with(char::is_whitespace) {
            format!("{text}@")
        } else {
            format!("{text} @")
        };
        self.composer
            .update(cx, |field, cx| field.set_text(spaced, cx));
        self.take_keys(window, cx);
        self.composer_changed(cx);
    }

    /// The user picks the way this chat goes, for this chat alone: the
    /// settings' default for new chats stays. A chat that has begun goes
    /// on as it began: another chat starts with the way picked.
    fn choose(&mut self, way: Way, cx: &mut Context<Self>) {
        if self.way(cx) == Some(way) {
            return;
        }
        if !self.transcript.turns.is_empty() {
            cx.emit(ChatEvent::NewChat(way));
            return;
        }
        log::info!("chat: this chat goes to {} now", way.name());
        self.end_session(cx);
        self.picked = Some(way);
        self.problem = None;
        self.warm(cx);
        cx.notify();
    }

    /// Why the agent couldn't start, on one line above the field: what is
    /// wrong, **Sign in** when that is it, and try again.
    fn problem_line(&self, why: &str, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let (title, _) = title_and_rest(why);
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .py(px(tokens::SPACE_1))
            .pl(px(tokens::SPACE_3))
            .pr(px(tokens::SPACE_1))
            .min_h(px(36.))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.red_tint)
            .child(
                Icon::new(IconName::WarningCircle)
                    .size(px(15.))
                    .color(colors.red),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(tokens::TEXT_DENSE))
                    .text_color(colors.ink)
                    .child(title),
            )
            .children(
                self.sign_in_button(why, cx)
                    .map(|button| button.size(ButtonSize::Xs)),
            )
            .child(
                Button::new("chat-start-again")
                    .icon(IconName::ArrowClockwise)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .muted()
                    .tooltip("Try again", None::<SharedString>)
                    .on_click(cx.listener(|chat, _, _, cx| {
                        chat.problem = None;
                        chat.refresh(cx);
                    })),
            )
            .into_any_element()
    }

    /// **Sign in**, beside a failure that says the agent of the chat isn't
    /// signed in: its sign-in runs in a terminal window.
    fn sign_in_button(&self, why: &str, cx: &Context<Self>) -> Option<Button> {
        let Some(Way::Agent(kind)) = self.way(cx) else {
            return None;
        };
        (why == kind.signed_out()).then(|| {
            Button::new("chat-sign-in")
                .label("Sign in")
                .icon(IconName::User)
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |chat, _, _, cx| chat.sign_in(kind, cx)))
        })
    }

    /// Runs `kind`'s sign-in in a terminal window of the system's.
    fn sign_in(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        let logins = self
            .logins
            .as_ref()
            .filter(|(of, _)| *of == kind)
            .map(|(_, logins)| logins.clone())
            .unwrap_or_default();
        let installs = self.browser.read(cx).installs().clone();
        installs.update(cx, |installs, cx| installs.sign_in(kind, &logins, cx));
        cx.notify();
    }

    /// What became of a sign-in: the chat waiting on that agent starts it
    /// again, signed in, or says why it isn't.
    fn sign_in_ended(&mut self, event: &crate::chat::InstallsEvent, cx: &mut Context<Self>) {
        use crate::chat::InstallsEvent;
        let ours = |kind: &AgentKind, chat: &Self, cx: &Context<Self>| {
            chat.way(cx) == Some(Way::Agent(*kind))
        };
        match event {
            InstallsEvent::SignedIn(kind) if ours(kind, self, cx) => {
                if !self.transcript.is_running() {
                    // A session that started signed out stays so.
                    self.end_session(cx);
                    self.problem = None;
                    self.refresh(cx);
                }
            }
            InstallsEvent::SignInFailed(kind, why) if ours(kind, self, cx) => {
                self.problem = Some(why.clone());
                cx.notify();
            }
            _ => {}
        }
    }

    /// While the chat's agent signs in, one line above the field: where
    /// to finish, and Cancel.
    fn signing_in_line(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let Some(Way::Agent(kind)) = self.way(cx) else {
            return None;
        };
        let installs = self.browser.read(cx).installs().clone();
        if !installs.read(cx).is_signing_in(kind) {
            return None;
        }
        let colors = cx.theme().colors();
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .py(px(tokens::SPACE_1))
                .pl(px(tokens::SPACE_3))
                .pr(px(tokens::SPACE_1))
                .min_h(px(36.))
                .rounded(px(tokens::RADIUS_CARD))
                .bg(colors.inset)
                .child(Spinner::new("chat-signing-in"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(tokens::TEXT_DENSE))
                        .text_color(colors.ink)
                        .child(format!(
                            "Finish signing in to {} in your browser.",
                            kind.name()
                        )),
                )
                .child(
                    Button::new("chat-stop-sign-in")
                        .label("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .on_click(cx.listener(move |chat, _, _, cx| {
                            let installs = chat.browser.read(cx).installs().clone();
                            installs.update(cx, |installs, cx| installs.stop_signing_in(kind, cx));
                        })),
                )
                .into_any_element(),
        )
    }

    /// The agent offers its choices: the user's earlier ones are given to
    /// it the first time, where it still offers them.
    fn offered_options(&mut self, options: Vec<ConfigOption>, cx: &mut Context<Self>) {
        let Some(kind) = self.session.as_ref().map(|session| session.agent.kind()) else {
            return;
        };
        let installs = self.browser.read(cx).installs().clone();
        installs.update(cx, |installs, cx| installs.offered(kind, &options, cx));
        let saved = self
            .browser
            .read(cx)
            .settings()
            .chat_options
            .get(kind.id())
            .cloned()
            .unwrap_or_default();
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if !session.applied {
            session.applied = true;
            for option in &options {
                if let Some(value) = saved.get(&option.id)
                    && *value != option.current
                    && option.choices.iter().any(|(offered, _)| offered == value)
                    && let Err(error) = session.agent.set_option(&option.id, value)
                {
                    log::warn!("chat: {} couldn't be given a choice: {error}", kind.name());
                }
            }
        }
        session.options = options;
        cx.notify();
    }

    /// The user picks `value` for the agent's option `id`: for this chat,
    /// and the next with this agent.
    fn choose_option(&mut self, id: String, value: String, cx: &mut Context<Self>) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let kind = session.agent.kind();
        if let Err(error) = session.agent.set_option(&id, &value) {
            log::warn!("chat: {} couldn't be given a choice: {error}", kind.name());
        }
        // Shown at once: the agent's answer says it again, or puts it back.
        if let Some(option) = session.options.iter_mut().find(|option| option.id == id) {
            option.current = value.clone();
        }
        self.browser.update(cx, |browser, cx| {
            let mut changed = browser.settings().clone();
            changed
                .chat_options
                .entry(kind.id().to_string())
                .or_default()
                .insert(id, value);
            browser.change_settings(changed, cx);
        });
        cx.notify();
    }

    /// The user picks the model or the effort the key asks for.
    fn choose_api(
        &mut self,
        model: Option<String>,
        effort: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.browser.update(cx, |browser, cx| {
            let mut changed = browser.settings().clone();
            if let Some(model) = model {
                changed.chat_model = (model != api::DEFAULT_MODEL).then_some(model);
            }
            if let Some(effort) = effort {
                changed.chat_effort = (effort != api::DEFAULT_EFFORT).then_some(effort);
            }
            browser.change_settings(changed, cx);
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

/// A line that is cut short with an ellipsis rather than wrapped.
fn one_line() -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
}

/// A failure's sentence parted into the alert's title, its first sentence,
/// and its description, the rest.
fn title_and_rest(why: &str) -> (String, Option<String>) {
    let why = why.trim();
    match why.find(". ") {
        Some(at) => (
            why[..=at].to_string(),
            Some(why[at + 2..].trim().to_string()).filter(|rest| !rest.is_empty()),
        ),
        None => (why.to_string(), None),
    }
}

/// A tab as a chip of the composer, drawn as fndn's small outlined tag is,
/// pressed to take it out or put it back.
fn chip(
    id: impl Into<ElementId>,
    label: String,
    lead: AnyElement,
    end: Option<IconName>,
    faint: bool,
    cx: &App,
) -> gpui::Stateful<gpui::Div> {
    let colors = cx.theme().colors();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(22.))
        .max_w(px(180.))
        .px(px(6.))
        .rounded(px(tokens::RADIUS_CHIP))
        .border_1()
        .border_color(colors.line_strong)
        .bg(if faint { colors.field } else { colors.surface })
        .text_size(px(tokens::TEXT_XS))
        .text_color(if faint { colors.ink_3 } else { colors.ink_2 })
        .cursor_pointer()
        .hover(move |chip| chip.bg(colors.hover))
        .child(lead)
        .child(one_line().child(label))
        .children(end.map(|icon| Icon::new(icon).size(px(11.)).color(colors.ink_3)))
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
                        style.color = Some(colors.accent_ink.into());
                        style.underline = Some(UnderlineStyle {
                            thickness: px(1.),
                            color: Some(colors.accent_ink.into()),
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
        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .min_w_0()
            .line_height(px(LINE));
        for (at, block) in markdown::blocks(text).iter().enumerate() {
            let id = ElementId::Name(format!("{id}-{at}").into());
            column = column.child(match block {
                Block::Paragraph(inline) => div().child(self.inline(id, inline, cx)),
                Block::Heading(inline) => div()
                    .pt(px(tokens::SPACE_1))
                    .text_size(px(tokens::TEXT_MD))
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
                            .text_color(colors.ink_3)
                            .child(mark.clone()),
                    )
                    .child(div().flex_1().min_w_0().child(self.inline(id, text, cx))),
                Block::Quote(inline) => div()
                    .pl(px(10.))
                    .border_l_2()
                    .border_color(colors.line_strong)
                    .text_color(colors.ink_2)
                    .child(self.inline(id, inline, cx)),
                Block::Code(code) => self.code_block(id, code, cx),
                Block::Rule => div().my(px(tokens::SPACE_1)).h(px(1.)).bg(colors.line),
            });
        }
        column.into_any_element()
    }

    /// A block of code: on the inset grey, on a hairline, with Copy.
    fn code_block(&self, id: ElementId, code: &str, cx: &Context<Self>) -> gpui::Div {
        let colors = cx.theme().colors();
        let copied = code.to_string();
        div()
            .relative()
            .rounded(px(tokens::RADIUS_CONTROL))
            .bg(colors.inset)
            .border_1()
            .border_color(colors.line)
            .child(
                div()
                    .px(px(10.))
                    .py(px(tokens::SPACE_2))
                    .pr(px(32.))
                    .font_family(cx.theme().mono_family())
                    .text_size(px(tokens::TEXT_XS))
                    .line_height(px(18.))
                    .child(code.to_string()),
            )
            .child(
                div().absolute().top(px(2.)).right(px(2.)).child(
                    Button::new(ElementId::NamedChild(Arc::new(id), "copy".into()))
                        .icon(IconName::Copy)
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Xs)
                        .muted()
                        .tooltip("Copy", None::<SharedString>)
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(copied.clone()));
                        }),
                ),
            )
    }

    /// A row of the conversation that is not text: a step, a status, a
    /// question answered. fndn's option row, 28px, its glyph in the third
    /// ink and its words in the second.
    fn quiet_row(&self, cx: &Context<Self>) -> gpui::Div {
        let colors = cx.theme().colors();
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(28.))
            .px(px(6.))
            .mx(px(-6.))
            .rounded(px(tokens::RADIUS_CHIP))
            .text_size(px(tokens::TEXT_DENSE))
            .text_color(colors.ink_2)
    }

    /// A row that opens or folds what is under it.
    /// From the keyboard, Enter or Space open and close it, and it wears
    /// the ring inside its edge, as the rows of a list.
    fn fold_row(
        &self,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = cx.theme().colors();
        let key = ElementId::Name(format!("chat-{id}").into());
        let row = self.quiet_row(cx).id(key.clone());
        fndn::focus::pressable(row, &key, tokens::RADIUS_CHIP, window, cx)
            .cursor_pointer()
            .hover(move |row| row.bg(colors.hover))
            .on_click(cx.listener(move |chat, _, _, cx| {
                if !chat.opened.remove(&id) {
                    chat.opened.insert(id.clone());
                }
                cx.notify();
            }))
    }

    fn step_row(&self, step: &Step, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let open = self.opened.contains(&step.id);
        let failed = matches!(step.answer, Some((true, _)));
        let row = self
            .fold_row(step.id.clone(), window, cx)
            .child(
                Icon::new(glyph(&step.tool))
                    .size(px(14.))
                    .color(colors.ink_3),
            )
            .child(one_line().child(step.label.clone()))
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
            let shown = motion::follow_from(
                ElementId::Name(format!("chat-detail-{}", step.id).into()),
                0.,
                1.,
                Timing::BASE,
                window,
                cx,
            );
            div()
                .mt(px(2.))
                .mb(px(tokens::SPACE_1))
                .px(px(10.))
                .py(px(tokens::SPACE_2))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.inset)
                .border_1()
                .border_color(colors.line)
                .opacity(shown)
                .font_family(cx.theme().mono_family())
                .text_size(px(tokens::TEXT_2XS))
                .line_height(px(16.))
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

    fn steps(&self, steps: &[&Step], window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let group = format!(
            "group-{}",
            steps
                .first()
                .map(|step| step.id.as_str())
                .unwrap_or_default()
        );
        if steps.len() < FOLDED_FROM {
            let mut column = div().flex().flex_col();
            for step in steps {
                column = column.child(self.step_row(step, window, cx));
            }
            return column.into_any_element();
        }
        // Three or more in a row fold under the last one, the count and
        // the caret at the row's end, as fndn's collapsible has them.
        let open = self.opened.contains(&group);
        let busy = steps.iter().any(|step| step.answer.is_none());
        let failed = steps
            .iter()
            .any(|step| matches!(step.answer, Some((true, _))));
        let last = steps
            .last()
            .map(|step| step.label.clone())
            .unwrap_or_default();
        let head = self
            .fold_row(group.clone(), window, cx)
            .child(
                Icon::new(IconName::ListChecks)
                    .size(px(14.))
                    .color(colors.ink_3),
            )
            .child(one_line().child(last))
            .when(busy && !open, |row| {
                row.child(
                    Spinner::new(ElementId::Name(format!("chat-{group}-spin").into()))
                        .size(px(12.)),
                )
            })
            .when(failed && !open, |row| {
                row.child(
                    Icon::new(IconName::WarningCircle)
                        .size(px(13.))
                        .color(colors.red),
                )
            })
            .child(
                div()
                    .flex_none()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .child(format!("{} steps", steps.len())),
            )
            .child(
                Icon::new(if open {
                    IconName::CaretDown
                } else {
                    IconName::CaretRight
                })
                .size(px(12.))
                .color(colors.ink_3),
            );
        let body = open.then(|| {
            let shown = motion::follow_from(
                ElementId::Name(format!("chat-{group}-shown").into()),
                0.,
                1.,
                Timing::BASE,
                window,
                cx,
            );
            let mut column = div()
                .flex()
                .flex_col()
                .ml(px(7.))
                .pl(px(10.))
                .border_l_1()
                .border_color(colors.line)
                .opacity(shown);
            for step in steps {
                column = column.child(self.step_row(step, window, cx));
            }
            column
        });
        div()
            .flex()
            .flex_col()
            .child(head)
            .children(body)
            .into_any_element()
    }

    /// A question put to the user, as a card of fndn's: its glyph, who
    /// asks, what, and the answers. It arrives with fndn's reveal; once
    /// answered it is one quiet row.
    fn asked(&self, asking: &Asking, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let name = self.talking_to(cx);
        let (caption, question, detail, icon) = match &asking.ask {
            Ask::Action(action) => (
                format!("{name} asks before it acts"),
                action.clone(),
                None,
                IconName::HandPointing,
            ),
            Ask::Permission { tool, input } => (
                format!("{name} asks to use a tool"),
                tool.clone(),
                (!input.is_null()).then(|| cut(&input.to_string(), 400)),
                IconName::Terminal,
            ),
        };
        let number = asking.number;
        if let Some(allowed) = asking.answer {
            return self
                .quiet_row(cx)
                .child(
                    Icon::new(if allowed {
                        IconName::CheckCircle
                    } else {
                        IconName::MinusCircle
                    })
                    .size(px(14.))
                    .color(if allowed { colors.green } else { colors.ink_3 }),
                )
                .child(one_line().child(format!(
                    "{}: {question}",
                    if allowed { "Allowed" } else { "Denied" }
                )))
                .into_any_element();
        }
        // An agent asking by its own protocol may offer to stop asking.
        let always = matches!(
            self.asks.get(&number),
            Some((_, Reply::Agent(question))) if question.offers_always()
        );
        let shown = motion::follow_from(
            ElementId::Name(format!("chat-ask-{number}").into()),
            0.,
            1.,
            Timing::REVEAL,
            window,
            cx,
        );
        let rise = if cx.theme().reduced_motion() {
            0.
        } else {
            8. * (1. - shown)
        };
        let footer = div()
            .flex()
            .justify_end()
            .gap(px(6.))
            .child(
                Button::new(ElementId::Name(format!("chat-deny-{number}").into()))
                    .label("Deny")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .on_click(
                        cx.listener(move |chat, _, _, cx| chat.answer(number, Answer::Deny, cx)),
                    ),
            )
            .when(always, |row| {
                row.child(
                    Button::new(ElementId::Name(format!("chat-always-{number}").into()))
                        .label("Always allow")
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(move |chat, _, _, cx| {
                            chat.answer(number, Answer::AlwaysAllow, cx)
                        })),
                )
            })
            .child(
                Button::new(ElementId::Name(format!("chat-allow-{number}").into()))
                    .label("Allow")
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .on_click(
                        cx.listener(move |chat, _, _, cx| chat.answer(number, Answer::Allow, cx)),
                    ),
            );
        div()
            .relative()
            .top(px(rise))
            .opacity(shown)
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(tokens::SPACE_3))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(28.))
                            .rounded(px(tokens::RADIUS_CONTROL))
                            .bg(colors.hover)
                            .border_1()
                            .border_color(colors.line_soft)
                            .child(Icon::new(icon).size(px(14.)).color(colors.ink_2)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(caption),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::MEDIUM)
                                    .line_height(px(18.))
                                    .child(question),
                            ),
                    ),
            )
            .children(detail.map(|detail| {
                div()
                    .px(px(10.))
                    .py(px(tokens::SPACE_2))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .bg(colors.inset)
                    .border_1()
                    .border_color(colors.line)
                    .font_family(cx.theme().mono_family())
                    .text_size(px(tokens::TEXT_2XS))
                    .line_height(px(16.))
                    .text_color(colors.ink_2)
                    .child(detail)
            }))
            .child(footer)
            .elevated(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().card),
            )
            .into_any_element()
    }

    /// What the user sent: the field's grey, as wide as the conversation,
    /// the tabs that went with it as tags, and Save at its end.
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
        let tags = (!turn.shared.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(tokens::SPACE_1))
                .children(turn.shared.iter().map(|tab| {
                    Tag::new(cut(
                        if tab.title.trim().is_empty() {
                            &tab.url
                        } else {
                            &tab.title
                        },
                        CHIP_NAME,
                    ))
                    .variant(TagVariant::Outline)
                    .size(TagSize::Sm)
                    .icon(Some(IconName::Globe))
                }))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .py(px(tokens::SPACE_2))
            .pl(px(tokens::SPACE_3))
            .pr(px(6.))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.field)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pt(px(2.))
                            .line_height(px(LINE))
                            .child(turn.asked.clone()),
                    )
                    .child(save),
            )
            .children(tags)
            .into_any_element()
    }

    fn turn(
        &self,
        at: usize,
        turn: &Turn,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let mut answer = div().flex().flex_col().gap(px(tokens::SPACE_3)).min_w_0();
        for (part, drawn) in drawn(&turn.parts).into_iter().enumerate() {
            answer = answer.child(match drawn {
                Drawn::Text(text) => self.answer_text(&format!("chat-{at}-{part}"), text, cx),
                Drawn::Asked(asking) => self.asked(asking, window, cx),
                Drawn::Steps(steps) => self.steps(&steps, window, cx),
            });
        }
        let last = at + 1 == self.transcript.turns.len();
        let status = match &turn.state {
            TurnState::Running => Some(
                self.quiet_row(cx)
                    .text_color(colors.ink_3)
                    .child(
                        Spinner::new(ElementId::Name(format!("chat-busy-{at}").into()))
                            .size(px(12.)),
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
                self.quiet_row(cx)
                    .text_color(colors.ink_3)
                    .child(
                        Icon::new(IconName::StopCircle)
                            .size(px(14.))
                            .color(colors.ink_3),
                    )
                    .child(if self.stopping && last {
                        "Stopping…"
                    } else {
                        "Stopped"
                    })
                    .into_any_element(),
            ),
            TurnState::Failed(why) => {
                let (title, rest) = title_and_rest(why);
                let mut alert = Alert::new(AlertTone::Red).title(title);
                if let Some(rest) = rest {
                    alert = alert.description(rest);
                }
                if last && !self.busy() {
                    alert = alert.action(
                        div()
                            .flex()
                            .gap(px(6.))
                            .children(self.sign_in_button(why, cx))
                            .child(
                                Button::new(ElementId::Name(format!("chat-retry-{at}").into()))
                                    .label("Try again")
                                    .icon(IconName::ArrowClockwise)
                                    .size(ButtonSize::Sm)
                                    .on_click(cx.listener(move |chat, _, window, cx| {
                                        chat.retry(at, window, cx)
                                    })),
                            ),
                    );
                }
                Some(alert.into_any_element())
            }
        };
        let mods = (turn.state != TurnState::Running && !turn.mods_changed.is_empty()).then(|| {
            let names = turn
                .mods_changed
                .iter()
                .map(|id| format!("“{id}”"))
                .collect::<Vec<_>>()
                .join(", ");
            Alert::new(AlertTone::Neutral)
                .title(if turn.mods_changed.len() == 1 {
                    format!("Mod {names} changed")
                } else {
                    format!("Mods {names} changed")
                })
                .description("The browser picked the change up.")
                .action(
                    Button::new(ElementId::Name(format!("chat-mods-{at}").into()))
                        .label("Open mods")
                        .size(ButtonSize::Sm)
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

    /// What the chat shows when nothing is set up: the agents are set up
    /// in the settings, and the chat knows only those that are.
    fn set_up(&self, cx: &Context<Self>) -> AnyElement {
        EmptyState::new("Set up an agent")
            .size(EmptyStateSize::Block)
            .icon(IconName::DownloadSimple)
            .hint("Install one in Settings, or add an API key.")
            .action(
                Button::new("chat-open-settings")
                    .label("Open settings")
                    .icon(IconName::Gear)
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::ShowSettings))),
            )
            .into_any_element()
    }

    /// What the chat shows before anything is asked: fndn's empty state,
    /// with a start or two.
    fn starting(&self, cx: &Context<Self>) -> AnyElement {
        if self.way(cx).is_none() {
            return self.set_up(cx);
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
        let mut empty = EmptyState::new(format!("Ask {} about your tabs", self.talking_to(cx)))
            .size(EmptyStateSize::Block)
            .icon(
                self.way(cx)
                    .map_or(fndn::Glyph::Icon(IconName::Terminal), Way::logo),
            )
            .hint("It reads and acts in this window, and writes mods.");
        if !private {
            empty = empty.action(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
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
                    )),
            );
        }
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .size_full()
            .pb(px(40.))
            .child(empty)
            .into_any_element()
    }

    /// The tabs that go with the next message, on one line in the field:
    /// the page in view, and those named with `@`, past the first few
    /// counted in one chip.
    fn going_with(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let favicon = |url: &str| {
            let icon = self
                .browser
                .read(cx)
                .icons()
                .get(browser_core::address::site_of(url))
                .cloned();
            match icon {
                Some(icon) => crate::site_icons::mark(Some(icon), 12., cx),
                None => Icon::new(IconName::Globe)
                    .size(px(12.))
                    .color(colors.ink_3)
                    .into_any_element(),
            }
        };
        let mut chips: Vec<AnyElement> = Vec::new();
        if let Some(active) = &self.here.active {
            chips.push(match &active.why_not {
                Some(why) => one_line()
                    .flex_none()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .child(why.clone())
                    .into_any_element(),
                None => {
                    let on = self.share_page;
                    chip(
                        "chat-this-page",
                        cut(tab_name(&active.tab), CHIP_NAME),
                        favicon(&active.tab.url),
                        (!on).then_some(IconName::Plus),
                        !on,
                        cx,
                    )
                    .tooltip(move |_, cx| {
                        fndn::Tooltip::build(
                            if on {
                                "This page goes with your message"
                            } else {
                                "Send this page with your message"
                            },
                            None,
                            cx,
                        )
                    })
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
                chip(
                    ElementId::Name(format!("chat-named-{id}").into()),
                    cut(tab_name(named), CHIP_NAME),
                    favicon(&named.url),
                    Some(IconName::X),
                    false,
                    cx,
                )
                .tooltip(|_, cx| fndn::Tooltip::build("Leave this tab out", None, cx))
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
                chip(
                    "chat-named-more",
                    format!("+{}", folded.len()),
                    Icon::new(IconName::Browsers)
                        .size(px(12.))
                        .color(colors.ink_3)
                        .into_any_element(),
                    None,
                    false,
                    cx,
                )
                .tooltip(move |_, cx| fndn::Tooltip::build(format!("Also: {names}"), None, cx))
                .into_any_element(),
            );
        }
        // The row cuts the chips that do not fit.
        (!chips.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .gap(px(tokens::SPACE_1))
                .px(px(tokens::SPACE_2))
                .pt(px(tokens::SPACE_2))
                .children(chips)
                .into_any_element()
        })
    }

    /// What is offered for the `@` or `/` being typed: fndn's popover,
    /// arriving as its popups do.
    fn offered(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.offered.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let heading = match self.offered.first() {
            Some(Offered::Prompt(_)) => "Saved prompts",
            _ => "Tabs",
        };
        let rows: Vec<AnyElement> = self
            .offered
            .iter()
            .enumerate()
            .map(|(at, offered)| {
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
                    .h(px(30.))
                    .px(px(tokens::SPACE_2))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .cursor_pointer()
                    .when(at == self.highlighted, |row| row.bg(colors.hover))
                    .hover(move |row| row.bg(colors.hover))
                    .child(match favicon {
                        Some(favicon) => crate::site_icons::mark(Some(favicon), 14., cx),
                        None => Icon::new(icon)
                            .size(px(14.))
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
                    .into_any_element()
            })
            .collect();
        let shown = motion::follow_from(
            ElementId::Name(format!("chat-offers-{}", self.offers).into()),
            0.,
            1.,
            Timing::POPUP,
            window,
            cx,
        );
        Some(
            div()
                .relative()
                .top(motion::popup_shift(shown, cx))
                .opacity(shown)
                .flex()
                .flex_col()
                .p(px(tokens::SPACE_1))
                .rounded(px(tokens::RADIUS_CARD))
                .bg(colors.surface)
                .child(
                    div()
                        .px(px(tokens::SPACE_2))
                        .pt(px(6.))
                        .pb(px(tokens::SPACE_1))
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_3)
                        .child(heading),
                )
                .children(rows)
                .elevated(
                    px(tokens::RADIUS_CARD),
                    elevation(cx.theme().shadows().overlay),
                )
                .into_any_element(),
        )
    }

    /// The way the chat goes, in the field's row: a menu of the agents set
    /// up, and the key when one is kept, that picks another for this chat.
    fn way_menu(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let current = self.way(cx)?;
        let mut ways = self.available.clone();
        // A conversation under way goes on with its agent, even one
        // removed since.
        if !ways.contains(&current) {
            ways.insert(0, current);
        }
        let mut menu = Menu::new(
            "chat-way",
            Button::new("chat-way-button")
                .label(current.name())
                .icon(current.logo())
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .caret(true)
                .shrinks()
                .tooltip(
                    if self.transcript.turns.is_empty() {
                        "Choose the agent"
                    } else {
                        "Choose the agent of a new chat"
                    },
                    None::<SharedString>,
                ),
        );
        menu = menu.above().label("Agent");
        for way in &ways {
            menu = menu.item(
                MenuItem::new(way.name())
                    .radio(*way == current)
                    .glyph(way.logo())
                    .keys((*way == Way::ApiKey).then_some("Key")),
            );
        }
        let chat = cx.weak_entity();
        Some(
            menu.separator()
                .item(MenuItem::new("Agent settings").icon(Some(IconName::Gear)))
                .on_choose(move |action, _, cx| {
                    let _ = chat.update(cx, |chat, cx| match ways.get(action) {
                        Some(way) => chat.choose(*way, cx),
                        None => cx.emit(ChatEvent::ShowSettings),
                    });
                })
                .into_any_element(),
        )
    }

    /// The model and the effort, in the field's row: what the agent
    /// offers, or the key's models and efforts.
    fn option_menus(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let chat = cx.weak_entity();
        match self.way(cx) {
            Some(Way::ApiKey) => {
                let settings = self.browser.read(cx).settings();
                let model = api::model(settings.chat_model.as_deref());
                let effort = api::effort(settings.chat_effort.as_deref());
                let models: Vec<(String, String)> = api::MODELS
                    .iter()
                    .map(|(id, name)| (id.to_string(), name.to_string()))
                    .collect();
                let efforts: Vec<(String, String)> = api::EFFORTS
                    .iter()
                    .map(|(id, name)| (id.to_string(), name.to_string()))
                    .collect();
                let on_model = {
                    let chat = chat.clone();
                    move |value: String, cx: &mut App| {
                        let _ = chat.update(cx, |chat, cx| chat.choose_api(Some(value), None, cx));
                    }
                };
                let on_effort = move |value: String, cx: &mut App| {
                    let _ = chat.update(cx, |chat, cx| chat.choose_api(None, Some(value), cx));
                };
                vec![
                    choice_menu("chat-model", "Model", models, &model, on_model),
                    choice_menu("chat-effort", "Effort", efforts, effort, on_effort),
                ]
            }
            Some(Way::Agent(_)) => {
                let Some(session) = &self.session else {
                    return Vec::new();
                };
                ["model", "thought_level"]
                    .iter()
                    .filter_map(|category| {
                        session
                            .options
                            .iter()
                            .find(|option| option.category.as_deref() == Some(category))
                    })
                    .filter(|option| option.choices.len() > 1)
                    .map(|option| {
                        let (chat, id) = (chat.clone(), option.id.clone());
                        choice_menu(
                            ElementId::Name(format!("chat-option-{}", option.id).into()),
                            option.name.as_str(),
                            option.choices.clone(),
                            &option.current,
                            move |value, cx| {
                                let id = id.clone();
                                let _ =
                                    chat.update(cx, |chat, cx| chat.choose_option(id, value, cx));
                            },
                        )
                    })
                    .collect()
            }
            None => Vec::new(),
        }
    }
}

/// `names` without the beginning they all share up to a " / ", as an agent
/// names its models by their provider ("OpenCode / Big Pickle"): what tells
/// them apart, or the names as they are.
pub fn without_shared_prefix<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names: Vec<&str> = names.collect();
    let prefix = names
        .first()
        .and_then(|first| first.find(" / ").map(|at| &first[..at + 3]))
        .filter(|prefix| names.len() > 1 && names.iter().all(|name| name.starts_with(prefix)));
    names
        .iter()
        .map(|name| match prefix {
            Some(prefix) if name.len() > prefix.len() => name[prefix.len()..].to_string(),
            _ => name.to_string(),
        })
        .collect()
}

/// A menu of `choices`, by value and name, on a quiet button that names
/// the one chosen, `current`: `on_choose` is given the value picked.
fn choice_menu(
    id: impl Into<ElementId>,
    what: &str,
    choices: Vec<(String, String)>,
    current: &str,
    on_choose: impl Fn(String, &mut App) + 'static,
) -> AnyElement {
    let id = id.into();
    let names = without_shared_prefix(choices.iter().map(|(_, name)| name.as_str()));
    let shown = choices
        .iter()
        .position(|(value, _)| value == current)
        .map_or(current.to_string(), |at| names[at].clone());
    let mut menu = Menu::new(
        id.clone(),
        Button::new(ElementId::Name(format!("{id}-button").into()))
            .label(shown)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .muted()
            .caret(true)
            .shrinks()
            .tooltip(what.to_string(), None::<SharedString>),
    )
    .above()
    .label(what.to_string());
    for ((value, _), name) in choices.iter().zip(names) {
        menu = menu.item(MenuItem::new(name).radio(value == current));
    }
    menu.on_choose(move |action, _, cx| {
        if let Some((value, _)) = choices.get(action) {
            on_choose(value.clone(), cx);
        }
    })
    .into_any_element()
}

impl Render for Chat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        let focused = self.composer.focus_handle(cx).is_focused(window);
        let conversation = if self.transcript.turns.is_empty() {
            self.starting(cx)
        } else {
            let mut turns: Vec<AnyElement> = Vec::with_capacity(self.transcript.turns.len());
            for (at, turn) in self.transcript.turns.iter().enumerate() {
                turns.push(self.turn(at, turn, window, cx));
            }
            // A conversation under way goes on the way it began.
            let install = (self.session.is_none()
                && self.api.is_none()
                && !self.transcript.is_running()
                && self.way(cx).is_none())
            .then(|| self.set_up(cx));
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_5))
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
        // One field, as fndn's input group grown to many lines: the tabs
        // that go, the text, @ and Send, on the hairline ring or, with the
        // keys, the accent's.
        let field = div()
            .flex()
            .flex_col()
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.field)
            .children(self.going_with(cx))
            .child(
                div()
                    .px(px(tokens::SPACE_3))
                    .pt(px(9.))
                    .pb(px(tokens::SPACE_1))
                    .line_height(px(LINE))
                    .child(self.composer.clone()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .h(px(36.))
                    .px(px(tokens::SPACE_1))
                    .pb(px(tokens::SPACE_1))
                    .child(
                        Button::new("chat-mention")
                            .icon(IconName::At)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .muted()
                            .tooltip("Add a tab", Some("@"))
                            .on_click(cx.listener(|chat, _, window, cx| chat.mention(window, cx))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .children(self.way_menu(cx))
                            .children(self.option_menus(cx)),
                    )
                    .child(action),
            )
            .elevated(
                px(tokens::RADIUS_CARD),
                if focused {
                    fndn::focus::field_ring(colors.accent, colors.accent_tint)
                } else {
                    elevation(cx.theme().shadows().hairline)
                },
            );
        let composer = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(6.))
            .p(px(tokens::SPACE_2))
            .children(self.offered(window, cx))
            .children(self.signing_in_line(cx).or_else(|| {
                self.problem
                    .as_deref()
                    .map(|why| self.problem_line(why, cx))
            }))
            .child(field);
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
                    .pt(px(tokens::SPACE_1))
                    .pb(px(tokens::SPACE_3))
                    .child(conversation),
            )
            .child(composer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_a_title_and_what_to_do() {
        assert_eq!(
            title_and_rest(
                "Claude Code isn't signed in. Run `claude` in a terminal once and sign in, then send your message again."
            ),
            (
                "Claude Code isn't signed in.".to_string(),
                Some(
                    "Run `claude` in a terminal once and sign in, then send your message again."
                        .to_string()
                )
            )
        );
        assert_eq!(
            title_and_rest("Gemini CLI declined to answer this."),
            ("Gemini CLI declined to answer this.".to_string(), None)
        );
        assert_eq!(title_and_rest(" Stopped. "), ("Stopped.".to_string(), None));
    }

    #[test]
    fn a_prefix_every_choice_shares_is_left_out() {
        let names = ["OpenCode / Big Pickle", "OpenCode / Flint 1.1"];
        assert_eq!(
            without_shared_prefix(names.into_iter()),
            ["Big Pickle", "Flint 1.1"]
        );
        // Not shared by all, or a single one: as they are.
        let names = ["OpenCode / Big Pickle", "Anthropic / Haiku"];
        assert_eq!(without_shared_prefix(names.into_iter()), names);
        assert_eq!(
            without_shared_prefix(["OpenCode / Big Pickle"].into_iter()),
            ["OpenCode / Big Pickle"]
        );
        assert_eq!(
            without_shared_prefix(["Low", "High"].into_iter()),
            ["Low", "High"]
        );
    }

    #[test]
    fn a_chat_goes_its_own_way_among_those_set_up() {
        let opencode = Way::Agent(AgentKind::OpenCode);
        let claude = Way::Agent(AgentKind::ClaudeCode);
        let both = [claude, opencode, Way::ApiKey];
        // Picked for the chat, then the default, then the first set up.
        assert_eq!(
            way_among(Some(opencode), Some(Way::ApiKey), &both),
            Some(opencode)
        );
        assert_eq!(way_among(None, Some(Way::ApiKey), &both), Some(Way::ApiKey));
        assert_eq!(way_among(None, None, &both), Some(claude));
        // What isn't set up is never the chat's.
        assert_eq!(
            way_among(Some(opencode), None, &[Way::ApiKey]),
            Some(Way::ApiKey)
        );
        assert_eq!(way_among(Some(opencode), Some(claude), &[]), None);
        assert_eq!(Way::ApiKey.name(), "Claude API");
        assert_eq!(claude.name(), "Claude");
    }
}
