//! The chat with Claude, beside the page: the conversation, and the field
//! the user writes in, with the tabs that go with what they write.
//!
//! It keeps Claude Code running while the conversation goes on: each
//! message is written to it, and what it says is drawn as it comes. It acts
//! in its own window through the browser's tools, by the `navi mcp` it
//! starts, which the browser knows by the token given to it.

use super::{
    claude_code::{self, Heard, Running},
    markdown::{self, Block, Inline, Mark},
    mention::{self, TabChoice},
    stream::{self, Reader, Said},
    transcript::{Asking, Part, SharedTab, Step, Transcript, Turn, TurnState},
};
use crate::{
    agent::{self, Ask, ChatLink, ToolCall, tools::Content},
    browser::Browser,
    shell::Shell,
};
use browser_core::address::site_shown;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Icon, IconName, Spinner, TextField,
    TextFieldEvent, tokens,
};
use futures::StreamExt as _;
use gpui::{
    AnyElement, App, AppContext as _, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, FontStyle, FontWeight, HighlightStyle, InteractiveElement as _, InteractiveText,
    IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledText, Task, UnderlineStyle, WeakEntity,
    Window, WindowHandle, div, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::mpsc as sync_mpsc,
    time::Duration,
};

/// How long a turn the user stopped is waited for before Claude Code is
/// ended with it.
const STOPPING_AT_MOST: Duration = Duration::from_secs(5);
/// The most of a tool's answer shown under its step.
const ANSWER_SHOWN: usize = 1200;
/// Steps in a row from this many on are folded under one line.
const FOLDED_FROM: usize = 3;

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

/// Why the chat can't go on.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Problem {
    /// Claude Code isn't on this computer.
    NoClaudeCode,
}

/// Claude Code, running for this chat.
struct Session {
    running: Running,
    token: String,
    /// The MCP settings it was started with, removed when it ends.
    config: PathBuf,
    reader: Reader,
    interrupts: u64,
    _hearing: Task<()>,
}

pub struct Chat {
    browser: Entity<Browser>,
    window: WindowHandle<Shell>,
    transcript: Transcript,
    session: Option<Session>,
    composer: Entity<TextField>,
    /// The page in view goes with the next message.
    share_page: bool,
    /// The tabs named with `@` for the next message.
    named: Vec<TabChoice>,
    /// The tabs offered for the `@` being typed, and the one highlighted.
    offered: Vec<TabChoice>,
    highlighted: usize,
    here: Here,
    problem: Option<Problem>,
    /// The questions put to the user, waiting for their answer, by number.
    asks: HashMap<u64, (Ask, sync_mpsc::Sender<Value>)>,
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
        let composer =
            cx.new(|cx| TextField::new(window, cx).placeholder("Ask Claude. Type @ to add a tab."));
        cx.subscribe(&composer, |chat, _, event, cx| match event {
            TextFieldEvent::Changed => chat.composer_changed(cx),
        })
        .detach();
        // The program and the browser's hold on it go with the chat.
        cx.on_release(|chat, cx| chat.end_session(cx)).detach();
        Self {
            browser,
            window: handle,
            transcript: Transcript::default(),
            session: None,
            composer,
            share_page: true,
            named: Vec::new(),
            offered: Vec::new(),
            highlighted: 0,
            here: Here::default(),
            problem: claude_code::find()
                .is_none()
                .then_some(Problem::NoClaudeCode),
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

    fn composer_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        let offered: Vec<TabChoice> = match mention::typing(&text) {
            Some((_, query)) => mention::matches(query, &self.here.tabs)
                .into_iter()
                .filter(|tab| !self.named.iter().any(|named| named.id == tab.id))
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        if offered != self.offered {
            self.highlighted = 0;
            self.offered = offered;
        }
        cx.notify();
    }

    /// Names the tab offered at `at` for the next message.
    fn name_tab(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.offered.get(at).cloned() else {
            return;
        };
        let text = self.composer.read(cx).text().to_string();
        if let Some((at, _)) = mention::typing(&text) {
            let kept = mention::without(&text, at);
            self.composer
                .update(cx, |field, cx| field.set_text(kept, cx));
        }
        self.named.push(tab);
        self.offered.clear();
        self.take_keys(window, cx);
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let offering = !self.offered.is_empty();
        match keystroke.key.as_str() {
            "down" if offering => {
                self.highlighted = (self.highlighted + 1) % self.offered.len();
            }
            "up" if offering => {
                self.highlighted = (self.highlighted + self.offered.len() - 1) % self.offered.len();
            }
            "enter" | "tab" if offering => self.name_tab(self.highlighted, window, cx),
            "escape" if offering => self.offered.clear(),
            "enter" if !modifiers.shift => self.send(cx),
            "escape" => cx.emit(ChatEvent::ReturnKeys),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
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

    /// Writes a message to Claude Code, starting it first if it isn't
    /// running.
    fn deliver(&mut self, message: &str, cx: &mut Context<Self>) {
        if !self.transcript.is_running() {
            return;
        }
        if self.session.is_none()
            && let Err(why) = self.start_session(cx)
        {
            self.transcript.end(TurnState::Failed(why));
            cx.notify();
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Err(error) = session.running.send(&stream::user_message(message)) {
            log::error!("chat: Claude Code couldn't be written to: {error}");
            self.end_session(cx);
            self.transcript.end(TurnState::Failed(
                "Claude Code stopped. Send your message again to start over.".into(),
            ));
        }
        cx.notify();
    }

    /// Starts Claude Code for this chat, its `navi mcp` known to the
    /// browser.
    fn start_session(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let Some(program) = claude_code::find() else {
            self.problem = Some(Problem::NoClaudeCode);
            return Err("Claude Code isn't installed on this computer.".into());
        };
        self.problem = None;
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
        // Each chat has its own, which holds no secret: the token goes to
        // Claude Code by its environment.
        let config_file = directory.join(format!("chat-mcp-{}.json", &token[..8]));
        let config = claude_code::mcp_config(&navi, for_trying.then_some(directory.as_path()));
        std::fs::write(&config_file, config.to_string())
            .map_err(|error| format!("The chat's settings couldn't be written: {error}"))?;
        let arguments = claude_code::arguments(&config_file, claude_code::model().as_deref());
        let (running, mut heard) = match Running::start(&program, &folder, &arguments, &token) {
            Ok(started) => started,
            Err(error) => {
                let _ = std::fs::remove_file(&config_file);
                return Err(format!("Claude Code couldn't be started: {error}"));
            }
        };
        log::info!("chat: Claude Code started from {}", program.display());
        let chat = cx.weak_entity();
        let asks: agent::Asks = Rc::new(move |ask, reply, cx: &mut App| {
            let chat = chat.clone();
            // Not while the browser is busy with the call that asks.
            cx.defer(move |cx| {
                let _ = chat.update(cx, |chat, cx| chat.ask(ask, reply, cx));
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
            running,
            token,
            config: config_file,
            reader: Reader::default(),
            interrupts: 0,
            _hearing: hearing,
        });
        Ok(())
    }

    /// Ends Claude Code, and the browser's hold on its tools.
    fn end_session(&mut self, cx: &mut App) {
        if let Some(mut session) = self.session.take() {
            session.running.end();
            let _ = std::fs::remove_file(&session.config);
            let token = session.token;
            self.browser
                .update(cx, |browser, cx| browser.chat_ended(&token, cx));
        }
        // What waits on the user's answer is let go: refused.
        for (_, (ask, reply)) in self.asks.drain() {
            let _ = reply.send(agent::answered(&ask.answer(false)));
        }
        self.stopping = false;
    }

    fn heard(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Line(line) => {
                let Some(session) = self.session.as_mut() else {
                    return;
                };
                for said in session.reader.read(&line) {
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
                    self.transcript.hear(friendlier(said));
                }
            }
            Heard::Ended(errors) => {
                if !errors.is_empty() {
                    log::warn!("chat: Claude Code ended: {errors}");
                }
                self.end_session(cx);
                self.transcript.end(TurnState::Failed(
                    "Claude Code stopped. Send a message to start a new conversation.".into(),
                ));
            }
        }
        cx.notify();
    }

    /// The user stops the turn under way: Claude Code is asked to stop it,
    /// and ended if it doesn't in a moment.
    fn stop(&mut self, cx: &mut Context<Self>) {
        for (_, (ask, reply)) in self.asks.drain() {
            let _ = reply.send(agent::answered(&ask.answer(false)));
        }
        self.transcript.end(TurnState::Stopped);
        if self.sending {
            // Nothing was sent yet: the pages being read are let go.
            self.sending = false;
            self.sent += 1;
        } else if let Some(session) = self.session.as_mut() {
            session.interrupts += 1;
            let sent = session.running.send(&stream::interrupt(session.interrupts));
            if sent.is_ok() {
                self.stopping = true;
                cx.spawn(async move |chat, cx| {
                    cx.background_executor().timer(STOPPING_AT_MOST).await;
                    let _ = chat.update(cx, |chat, cx| {
                        if chat.stopping {
                            log::warn!("chat: Claude Code didn't stop the turn: ended");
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

    /// Starts over: the conversation is let go, and Claude Code with it.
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
    pub fn ask(&mut self, ask: Ask, reply: sync_mpsc::Sender<Value>, cx: &mut Context<Self>) {
        if !self.transcript.is_running() {
            let _ = reply.send(agent::answered(&ask.answer(false)));
            return;
        }
        self.asked += 1;
        self.transcript.put(self.asked, ask.clone());
        self.asks.insert(self.asked, (ask, reply));
        self.at_end = true;
        cx.notify();
    }

    fn answer(&mut self, number: u64, allowed: bool, cx: &mut Context<Self>) {
        if let Some((ask, reply)) = self.asks.remove(&number) {
            log::info!(
                "chat: the user {} a question",
                if allowed { "allowed" } else { "refused" }
            );
            let _ = reply.send(agent::answered(&ask.answer(allowed)));
            self.transcript.answer(number, allowed);
            cx.notify();
        }
    }

    /// Puts a starting text in the field.
    fn suggest(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.composer
            .update(cx, |field, cx| field.set_text(text.to_string(), cx));
        self.take_keys(window, cx);
        cx.notify();
    }
}

/// What Claude Code said, in words for the user where it said them for a
/// developer.
fn friendlier(said: Said) -> Said {
    match said {
        Said::Ended {
            failed: true,
            text,
            cost_usd,
        } if text.contains("/login") || text.contains("API key") => Said::Ended {
            failed: true,
            text: "Claude Code isn't signed in. Run `claude` in a terminal once and sign in, then send your message again.".into(),
            cost_usd,
        },
        said => said,
    }
}

/// The glyph of a step's tool.
fn glyph(tool: &str) -> IconName {
    match tool {
        "read_page" | "find_in_page" | "screenshot" => IconName::Article,
        "open_tab" | "navigate" | "go_back" | "go_forward" | "reload" | "activate_tab" => {
            IconName::Globe
        }
        "list_tabs" | "close_tab" | "list_spaces" | "switch_space" => IconName::Browsers,
        "click" | "type" | "select_option" | "press_key" | "scroll" | "wait_for" => {
            IconName::Command
        }
        "list_mods" | "mod_guide" | "read_mod" | "write_mod_file" | "check_mod" => {
            IconName::Package
        }
        _ => IconName::Terminal,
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
fn title(text: &'static str) -> gpui::Div {
    div()
        .text_size(px(tokens::TEXT_MD))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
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
                format!("Claude asks to use {tool}"),
                Some(cut(&input.to_string(), 400)),
            ),
        };
        let number = asking.number;
        let footer = match asking.answer {
            None => div()
                .flex()
                .justify_end()
                .gap(px(6.))
                .child(
                    Button::new(ElementId::Name(format!("chat-deny-{number}").into()))
                        .label("Deny")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .on_click(
                            cx.listener(move |chat, _, _, cx| chat.answer(number, false, cx)),
                        ),
                )
                .child(
                    Button::new(ElementId::Name(format!("chat-allow-{number}").into()))
                        .label("Allow")
                        .variant(ButtonVariant::Accent)
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(move |chat, _, _, cx| chat.answer(number, true, cx))),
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
    fn sent(&self, turn: &Turn, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let shared = (!turn.shared.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(px(tokens::SPACE_1))
                .text_size(px(tokens::TEXT_2XS))
                .text_color(colors.ink_3)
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
        });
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
            .children(shared)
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
            .child(self.sent(turn, cx))
            .child(answer)
            .children(status)
            .children(mods)
            .into_any_element()
    }

    /// What says how to install Claude Code, which the chat runs on.
    fn install(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pt(px(tokens::SPACE_6))
            .child(title("The chat needs Claude Code"))
            .child(div().text_color(colors.ink_2).child(
                "Install Claude Code, then run claude in a terminal once to sign in. \
                     The chat uses your Claude plan through it.",
            ))
            .child(
                div().child(
                    Button::new("chat-install")
                        .label("How to install")
                        .icon(IconName::ArrowSquareOut)
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(ChatEvent::Open(claude_code::INSTALL_URL.into()))
                        })),
                ),
            )
            .into_any_element()
    }

    /// What the chat shows before anything is asked.
    fn starting(&self, cx: &Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        if self.problem == Some(Problem::NoClaudeCode) {
            return self.install(cx);
        }
        let suggestion = |id: &'static str, label: &'static str, text: &'static str| {
            Button::new(id)
                .label(label)
                .size(ButtonSize::Sm)
                .on_click(cx.listener(move |chat, _, window, cx| chat.suggest(text, window, cx)))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pt(px(tokens::SPACE_6))
            .child(title("Ask about your tabs, or have Claude act in them"))
            .child(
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
                    )),
            )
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

    /// The tabs that go with the next message: the page in view, and those
    /// named with `@`.
    fn going_with(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let mut chips: Vec<AnyElement> = Vec::new();
        if let Some(active) = &self.here.active {
            chips.push(match &active.why_not {
                Some(why) => div()
                    .flex()
                    .items_center()
                    .h(px(24.))
                    .px(px(6.))
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .child(why.clone())
                    .into_any_element(),
                None => {
                    let on = self.share_page;
                    let name = if active.tab.title.trim().is_empty() {
                        &active.tab.url
                    } else {
                        &active.tab.title
                    };
                    Button::new("chat-this-page")
                        .label(cut(name, 28))
                        .icon(if on { IconName::Check } else { IconName::Globe })
                        .variant(if on {
                            ButtonVariant::Secondary
                        } else {
                            ButtonVariant::Ghost
                        })
                        .size(ButtonSize::Xs)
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
        for named in &self.named {
            let id = named.id;
            chips.push(
                Button::new(ElementId::Name(format!("chat-named-{id}").into()))
                    .label(cut(&named.title, 24))
                    .icon(IconName::X)
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Xs)
                    .tooltip("Leave this tab out", None::<SharedString>)
                    .on_click(cx.listener(move |chat, _, _, cx| {
                        chat.named.retain(|named| named.id != id);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        (!chips.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .gap(px(tokens::SPACE_1))
                .children(chips)
                .into_any_element()
        })
    }

    /// The tabs offered for the `@` being typed.
    fn offered(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.offered.is_empty() {
            return None;
        }
        let colors = cx.theme().colors();
        let rows = self.offered.iter().enumerate().map(|(at, tab)| {
            div()
                .id(ElementId::Name(format!("chat-offer-{}", tab.id).into()))
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .h(px(28.))
                .px(px(tokens::SPACE_2))
                .rounded(px(tokens::RADIUS_CHIP))
                .cursor_pointer()
                .when(at == self.highlighted, |row| row.bg(colors.hover))
                .hover(move |row| row.bg(colors.hover))
                .child(Icon::new(IconName::Globe).size(px(13.)).color(colors.ink_3))
                .child(one_line().child(tab.title.clone()))
                .child(
                    div()
                        .flex_none()
                        .max_w(px(120.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_3)
                        .child(site_shown(&tab.url).to_string()),
                )
                .on_click(cx.listener(move |chat, _, window, cx| chat.name_tab(at, window, cx)))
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
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(44.))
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
                    .child("Claude"),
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
            let install = (self.problem == Some(Problem::NoClaudeCode)).then(|| self.install(cx));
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
                    .items_center()
                    .gap(px(6.))
                    .min_h(px(40.))
                    .pl(px(tokens::SPACE_3))
                    .pr(px(6.))
                    .rounded(px(tokens::RADIUS_CONTROL))
                    .border_1()
                    .border_color(colors.line)
                    .bg(colors.field)
                    .child(div().flex_1().min_w_0().child(self.composer.clone()))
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
                            cx.notify();
                        }
                    }))
                    .px(px(tokens::SPACE_3))
                    .pb(px(tokens::SPACE_3))
                    .child(conversation),
            )
            .child(composer)
    }
}
