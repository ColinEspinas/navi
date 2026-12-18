//! What each tool does in the browser that runs: on the tabs of its normal
//! windows, through their shells, and in their pages, through the developer
//! tools protocol. A call acts in the window that has the tab it names, or
//! in the window it names; otherwise in the window a chat is in, or in the
//! one in front.
//!
//! This is the in-process side every way in shares: [`run_in`] carries out a
//! [`ToolCall`] and says what came of it. Whoever calls it has the user's
//! word already: [`super::service::Agent`] asks it for the clients of
//! `navi mcp`.
//!
//! What it never reaches: private tabs and private windows, the pages of
//! the browser's own (settings, passwords, history), the cookies, the
//! saved passwords and the settings. A page is read through its
//! accessibility tree and acted on with the protocol's input events, as a
//! person's pointer and keys would.

use super::{
    keys::KeyPress,
    mods, snapshot,
    tools::{Direction, Scroll, ToolCall, ToolResult, Wait, commands},
};
use crate::{
    browser::{Browser, MoveTo},
    cli,
    shell::Shell,
};
use browser_core::{TabId, windows::WindowKey};
use engine::{DevToolsCall, Engine, PageId};
use futures::channel::oneshot;
use gpui::{AsyncApp, Context, WeakEntity, Window, WindowHandle};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long a call of the protocol is waited for.
const CALL_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a page is waited for to load.
const LOAD_TIMEOUT: Duration = Duration::from_secs(20);
/// How often a page is looked at while it is waited for.
const POLL: Duration = Duration::from_millis(100);

const NO_WINDOW: &str = "The browser has no window open.";

/// Where the answer to a call of the protocol is sent.
type Answer = oneshot::Sender<Result<String, String>>;

thread_local! {
    /// The calls of the protocol waiting for their answer, and the last
    /// number given to one.
    static CALLS: RefCell<(u64, HashMap<u64, Answer>)> = RefCell::new((0, HashMap::new()));
    /// The refs of the last reading of each tab's page: the DOM node of
    /// each, ref 1 first.
    static REFS: RefCell<HashMap<u64, Vec<i64>>> = RefCell::new(HashMap::new());
}

/// Takes in the answer to a call of the protocol made here.
pub fn answered(call: DevToolsCall, result: Result<String, String>) {
    let waiting = CALLS.with_borrow_mut(|(_, waiting)| waiting.remove(&call.0));
    if let Some(waiting) = waiting {
        let _ = waiting.send(result);
    }
}

/// What a tool works with.
struct Driver {
    browser: WeakEntity<Browser>,
    /// The window acted on: the window in front when none is named. See
    /// [`Driver::aim`].
    window: Option<WindowHandle<Shell>>,
    engine: Rc<Engine>,
    cx: AsyncApp,
}

/// Carries out `call` in `window`, or in the window in front when none is
/// named, and says what came of it.
pub async fn run_in(
    browser: WeakEntity<Browser>,
    window: Option<WindowHandle<Shell>>,
    call: ToolCall,
    cx: &mut AsyncApp,
) -> ToolResult {
    let Some(engine) = browser
        .upgrade()
        .map(|browser| cx.update(|cx| browser.read(cx).engine().clone()))
    else {
        return ToolResult::error("The browser is closing.");
    };
    let mut driver = Driver {
        browser,
        window,
        engine,
        cx: cx.clone(),
    };
    // A browser that was just started for the call opens its window a
    // moment after it listens.
    let start = Instant::now();
    while driver.shell(|_, _, _| ()).is_err() && start.elapsed() < LOAD_TIMEOUT {
        driver.sleep(POLL).await;
    }
    match driver.carry_out(call).await {
        Ok(result) => result,
        Err(error) => ToolResult::error(error),
    }
}

/// The address `url` names, when it is one an agent may open: of the web,
/// or a blank page. A bare host is taken for an address over HTTPS.
pub fn web_address(url: &str) -> Result<String, String> {
    let url = url.trim();
    let refused = || {
        format!("{url:?} can't be opened: give an http or https address, like https://example.com.")
    };
    if url.eq_ignore_ascii_case("about:blank") {
        return Ok("about:blank".into());
    }
    if url.is_empty() || url.chars().any(char::is_whitespace) {
        return Err(refused());
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return Ok(url.to_string());
    }
    // Another scheme (file:, javascript:, data:, chrome:, about:) is not
    // the web's. A host with a port has a colon too: it has a dot or is
    // the machine itself, and a scheme has neither before its colon.
    let host = url.split(['/', '?', '#']).next().unwrap_or("");
    let before_colon = host.split(':').next().unwrap_or("");
    let looks_like_host = before_colon.contains('.')
        || before_colon.eq_ignore_ascii_case("localhost")
        || before_colon.starts_with('[');
    if url.contains("://") || (host.contains(':') && !looks_like_host) || !looks_like_host {
        return Err(refused());
    }
    let local = before_colon.eq_ignore_ascii_case("localhost")
        || before_colon.starts_with("127.")
        || before_colon.starts_with('[');
    Ok(format!(
        "{}{url}",
        if local { "http://" } else { "https://" }
    ))
}

/// The script that finds `text` in a page: how many times, and an excerpt
/// around the first places.
fn find_script(text: &str) -> String {
    let needle = Value::String(text.to_string());
    format!(
        r#"(() => {{
  const needle = {needle}.toLowerCase();
  const text = document.body ? document.body.innerText : "";
  const lower = text.toLowerCase();
  const found = [];
  let count = 0;
  let at = lower.indexOf(needle);
  while (at !== -1 && count < 10000) {{
    count++;
    if (found.length < 20) found.push(text.slice(Math.max(0, at - 60), at + needle.length + 60).replace(/\s+/g, " ").trim());
    at = lower.indexOf(needle, at + needle.length);
  }}
  return {{ count, found }};
}})()"#
    )
}

/// The function that selects what a field holds, so that what is typed
/// takes its place.
const SELECT_ALL: &str = r#"function () {
  if (typeof this.select === "function" && /^(INPUT|TEXTAREA)$/.test(this.tagName)) { this.select(); return true; }
  if (this.isContentEditable) {
    const range = document.createRange();
    range.selectNodeContents(this);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    return true;
  }
  return false;
}"#;

/// The function that chooses an option of a list by its value or label, as
/// a person's choice would: the page hears it.
const CHOOSE: &str = r#"function (wanted) {
  if (this.tagName !== "SELECT") return { error: "not a select list" };
  const want = String(wanted).trim().toLowerCase();
  const option = Array.from(this.options).find((o) => o.value === wanted)
    || Array.from(this.options).find((o) => o.label.trim().toLowerCase() === want || o.text.trim().toLowerCase() === want);
  if (!option) return { error: "no option", options: Array.from(this.options).slice(0, 30).map((o) => o.label || o.text) };
  if (option.disabled) return { error: "disabled" };
  this.focus();
  this.value = option.value;
  this.dispatchEvent(new Event("input", { bubbles: true }));
  this.dispatchEvent(new Event("change", { bubbles: true }));
  return { chosen: option.label || option.text };
}"#;

/// Where the page is scrolled to, and how far it goes.
const POSITION: &str = "({ x: Math.round(scrollX), y: Math.round(scrollY), width: document.documentElement.scrollWidth, height: document.documentElement.scrollHeight, viewportWidth: innerWidth, viewportHeight: innerHeight })";

/// A tab as an agent knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentTab {
    pub id: u64,
    pub title: String,
    pub url: String,
    pub in_view: bool,
    pub space: String,
    pub pinned: bool,
    pub asleep: bool,
    pub loading: bool,
    /// A pinned tab or a favorite: every window has it.
    pub shared: bool,
}

impl AgentTab {
    /// The tab as `list_tabs` gives it, in the window of the key `window`
    /// (none for a pinned tab whose page no window has).
    fn listed(&self, window: Option<u64>, front: bool) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "url": self.url,
            "active": self.in_view,
            "space": self.space,
            "pinned": self.pinned,
            "asleep": self.asleep,
            "loading": self.loading,
            "window": window,
            "front_window": front,
        })
    }
}

/// A normal window as an agent knows it.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentWindow {
    /// The name of the space it shows.
    pub space: String,
    /// Its tab in view, by id and title, unless it is private.
    pub active: Option<(u64, String)>,
    /// How many tabs of its own it has, pinned tabs and favorites aside.
    pub tabs: usize,
}

/// The tabs of the windows, `windows` the key and the tabs of each, the one
/// in front first, as `list_tabs` gives them: each window's own tabs in it,
/// and each pinned tab or favorite once, as the window that has its page
/// knows it (`holder`), or as the one in front does when none has.
fn gather(
    windows: &[(u64, Vec<AgentTab>)],
    holder: impl Fn(u64) -> Option<u64>,
) -> Vec<(AgentTab, Option<u64>)> {
    let mut listed: Vec<(AgentTab, Option<u64>)> = Vec::new();
    for (key, tabs) in windows {
        for tab in tabs {
            if !tab.shared {
                listed.push((tab.clone(), Some(*key)));
                continue;
            }
            let held = holder(tab.id);
            let here = held == Some(*key);
            match listed.iter_mut().find(|(seen, _)| seen.id == tab.id) {
                Some(seen) if here => *seen = (tab.clone(), held),
                Some(_) => {}
                None => listed.push((tab.clone(), held.filter(|_| here))),
            }
        }
    }
    listed
}

/// Which way a tab goes through its history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Back,
    Forward,
    Reload,
}

impl Driver {
    /// Runs `f` on the shell of the window acted on.
    fn shell<R>(
        &mut self,
        f: impl FnOnce(&mut Shell, &mut Window, &mut Context<Shell>) -> R,
    ) -> Result<R, String> {
        let browser = self.browser.upgrade().ok_or(NO_WINDOW)?;
        let named = self.window;
        let handle = self
            .cx
            .update(|cx| named.or_else(|| browser.read(cx).front_window()))
            .ok_or(NO_WINDOW)?;
        handle
            .update(&mut self.cx, f)
            .map_err(|_| NO_WINDOW.to_string())
    }

    fn browser(&self) -> Result<gpui::Entity<Browser>, String> {
        self.browser.upgrade().ok_or_else(|| NO_WINDOW.to_string())
    }

    /// The normal window of the key `key`.
    fn window_named(&mut self, key: u64) -> Result<WindowHandle<Shell>, String> {
        let browser = self.browser()?;
        self.cx
            .update(|cx| browser.read(cx).normal_window_by_key(WindowKey(key)))
            .ok_or_else(|| {
                format!("There is no window {key}. Call list_windows for the windows there are.")
            })
    }

    /// The normal window that has `tab`: among its own tabs, or, for a
    /// pinned tab or a favorite, the one that has its page.
    fn window_of_tab(&mut self, tab: u64) -> Result<Option<WindowHandle<Shell>>, String> {
        let browser = self.browser()?;
        Ok(self.cx.update(|cx| {
            let browser = browser.read(cx);
            browser
                .normal_windows()
                .into_iter()
                .find(|handle| handle.read(cx).is_ok_and(|shell| shell.agent_has_own(tab)))
                .or_else(|| browser.holder_of(TabId::from_u64(tab)))
        }))
    }

    /// Aims the driver at the window `call` acts in: the window it names,
    /// or the one that has the tab it names. Otherwise it acts in the
    /// window it was given, or in the one in front.
    fn aim(&mut self, call: &ToolCall) -> Result<(), String> {
        if let Some(key) = call.window() {
            self.window = Some(self.window_named(key)?);
        } else if let Some(tab) = call.tab()
            && let Some(handle) = self.window_of_tab(tab)?
        {
            self.window = Some(handle);
        }
        Ok(())
    }

    /// The tabs of every normal window, as `list_tabs` gives them.
    fn list_tabs(&mut self) -> Result<Value, String> {
        let browser = self.browser()?;
        Ok(self.cx.update(|cx| {
            let browser = browser.read(cx);
            let windows: Vec<(u64, Vec<AgentTab>)> = browser
                .normal_windows()
                .into_iter()
                .filter_map(|handle| {
                    let tabs = handle.read(cx).ok()?.agent_tabs();
                    Some((Browser::window_key(handle).0, tabs))
                })
                .collect();
            let front = windows.first().map(|(key, _)| *key);
            let holder = |tab: u64| {
                browser
                    .holder_of(TabId::from_u64(tab))
                    .map(|handle| Browser::window_key(handle).0)
            };
            Value::Array(
                gather(&windows, holder)
                    .into_iter()
                    .map(|(tab, window)| tab.listed(window, window.is_some() && window == front))
                    .collect(),
            )
        }))
    }

    /// The normal windows, the one in front first, as `list_windows` gives
    /// them.
    fn list_windows(&mut self) -> Result<Value, String> {
        let browser = self.browser()?;
        Ok(self.cx.update(|cx| {
            let windows = browser.read(cx).normal_windows();
            Value::Array(
                windows
                    .into_iter()
                    .enumerate()
                    .filter_map(|(at, handle)| {
                        let window = handle.read(cx).ok()?.agent_window();
                        Some(json!({
                            "id": Browser::window_key(handle).0,
                            "space": window.space,
                            "active_tab": window.active.map(|(id, title)| json!({ "id": id, "title": title })),
                            "tabs": window.tabs,
                            "front": at == 0,
                        }))
                    })
                    .collect(),
            )
        }))
    }

    /// Moves `tab` to the window of the key `to`, or to a new window, and
    /// says which window has it then.
    async fn move_tab(&mut self, tab: u64, to: Option<u64>) -> Result<ToolResult, String> {
        let to = match to {
            Some(key) => {
                self.window_named(key)?;
                MoveTo::Window(WindowKey(key))
            }
            None => MoveTo::NewWindow,
        };
        let from = self.shell(|shell, window, cx| shell.agent_move(tab, to, window, cx))??;
        let start = Instant::now();
        loop {
            self.sleep(POLL).await;
            let now = self.window_of_tab(tab)?;
            if let Some(now) = now.filter(|now| Browser::window_key(*now) != from) {
                let key = Browser::window_key(now).0;
                return Ok(ToolResult::json(&json!({ "tab": tab, "window": key })));
            }
            if start.elapsed() > LOAD_TIMEOUT {
                return Err(format!("Tab {tab} didn't reach its window in time."));
            }
        }
    }

    async fn sleep(&self, time: Duration) {
        self.cx.background_executor().timer(time).await;
    }

    /// Calls `method` of the protocol in `page`, and waits for its answer.
    async fn call(&self, page: PageId, method: &str, params: Value) -> Result<Value, String> {
        let (give, take) = oneshot::channel();
        let id = CALLS.with_borrow_mut(|(last, waiting)| {
            *last += 1;
            waiting.insert(*last, give);
            *last
        });
        self.engine
            .call_dev_tools(page, DevToolsCall(id), method, &params.to_string());
        let timer = self.cx.background_executor().timer(CALL_TIMEOUT);
        let answer = futures::future::select(take, Box::pin(timer)).await;
        let answer = match answer {
            futures::future::Either::Left((Ok(answer), _)) => answer,
            futures::future::Either::Left((Err(_), _)) => Err("The page closed.".to_string()),
            futures::future::Either::Right(_) => {
                CALLS.with_borrow_mut(|(_, waiting)| waiting.remove(&id));
                Err("The page didn't answer in time.".to_string())
            }
        };
        let answer = answer.map_err(|error| format!("The page refused: {error}"))?;
        serde_json::from_str(&answer)
            .map_err(|error| format!("The page's answer couldn't be read: {error}"))
    }

    /// Evaluates `expression` in the page, and gives its value.
    async fn evaluate(&self, page: PageId, expression: &str) -> Result<Value, String> {
        let answer = self
            .call(
                page,
                "Runtime.evaluate",
                json!({ "expression": expression, "returnByValue": true, "awaitPromise": true }),
            )
            .await?;
        if let Some(thrown) = answer.get("exceptionDetails") {
            let said = thrown
                .pointer("/exception/description")
                .or_else(|| thrown.get("text"))
                .and_then(Value::as_str)
                .unwrap_or("an error");
            return Err(format!("The page's script failed: {said}"));
        }
        Ok(answer
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// The DOM node ref `target` named in the last reading of `tab`.
    fn node_of(tab: u64, target: u32) -> Result<i64, String> {
        REFS.with_borrow(|refs| {
            let refs = refs
                .get(&tab)
                .ok_or("Read the page with read_page first: refs come from it.")?;
            target
                .checked_sub(1)
                .and_then(|at| refs.get(at as usize))
                .copied()
                .ok_or_else(|| {
                    format!(
                        "There is no ref {target} in the last read_page of this tab, which has {}.",
                        refs.len()
                    )
                })
        })
    }

    /// A remote object for a DOM node, for functions to be called on.
    async fn object_of(&self, page: PageId, node: i64) -> Result<String, String> {
        let resolved = self
            .call(page, "DOM.resolveNode", json!({ "backendNodeId": node }))
            .await
            .map_err(stale)?;
        resolved
            .pointer("/object/objectId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| stale(String::new()))
    }

    /// Calls `function` on a DOM node with `arguments`, and gives its value.
    async fn call_on(
        &self,
        page: PageId,
        node: i64,
        function: &str,
        arguments: Vec<Value>,
    ) -> Result<Value, String> {
        let object = self.object_of(page, node).await?;
        let arguments: Vec<Value> = arguments
            .into_iter()
            .map(|value| json!({ "value": value }))
            .collect();
        let answer = self
            .call(
                page,
                "Runtime.callFunctionOn",
                json!({
                    "objectId": object,
                    "functionDeclaration": function,
                    "arguments": arguments,
                    "returnByValue": true,
                }),
            )
            .await?;
        Ok(answer
            .pointer("/result/value")
            .cloned()
            .unwrap_or(Value::Null))
    }

    /// The tab and its page an agent acts on: `tab`, or the active one.
    fn page_of(&mut self, tab: Option<u64>) -> Result<(u64, PageId), String> {
        self.shell(|shell, _, _| shell.agent_page(tab))?
    }

    /// Waits for `tab` to be done loading, a moment after it may have
    /// started to, and says where it is then.
    async fn settled(&mut self, tab: u64) -> Result<Value, String> {
        self.sleep(Duration::from_millis(250)).await;
        let start = Instant::now();
        loop {
            let now = self.shell(|shell, _, _| shell.agent_tab(Some(tab)))?;
            let Ok(now) = now else {
                return Ok(json!({ "tab": tab, "closed": true }));
            };
            if !now.loading || start.elapsed() > LOAD_TIMEOUT {
                return Ok(json!({
                    "tab": tab,
                    "title": now.title,
                    "url": now.url,
                    "loading": now.loading,
                }));
            }
            self.sleep(POLL).await;
        }
    }

    async fn carry_out(&mut self, call: ToolCall) -> Result<ToolResult, String> {
        self.aim(&call)?;
        Ok(match call {
            ToolCall::ListTabs => ToolResult::json(&self.list_tabs()?),
            ToolCall::ListWindows => ToolResult::json(&self.list_windows()?),
            ToolCall::MoveTab { tab, window } => self.move_tab(tab, window).await?,
            ToolCall::OpenTab { url, background, .. } => {
                let url = web_address(&url)?;
                let tab = self.shell(|shell, window, cx| shell.agent_open(&url, background, window, cx))?;
                ToolResult::json(&self.settled(tab).await?)
            }
            ToolCall::ActivateTab { tab } => {
                self.shell(|shell, window, cx| shell.agent_activate(tab, window, cx))??;
                ToolResult::json(&self.settled(tab).await?)
            }
            ToolCall::CloseTab { tab } => {
                self.shell(|shell, window, cx| shell.agent_close(tab, window, cx))??;
                self.sleep(Duration::from_millis(300)).await;
                let open = self.shell(|shell, _, _| shell.agent_tab(Some(tab)).is_ok())?;
                ToolResult::text(if open {
                    format!("Tab {tab} asks the user before it closes: its page has unsaved work.")
                } else {
                    format!("Closed tab {tab}.")
                })
            }
            ToolCall::Navigate { tab, url } => {
                let url = web_address(&url)?;
                let tab = self.shell(|shell, window, cx| shell.agent_navigate(tab, &url, window, cx))??;
                ToolResult::json(&self.settled(tab).await?)
            }
            ToolCall::GoBack { tab } => self.step(tab, Step::Back).await?,
            ToolCall::GoForward { tab } => self.step(tab, Step::Forward).await?,
            ToolCall::Reload { tab } => self.step(tab, Step::Reload).await?,
            ToolCall::ReadPage { tab } => self.read_page(tab).await?,
            ToolCall::FindInPage { tab, text } => {
                let (_, page) = self.page_of(tab)?;
                ToolResult::json(&self.evaluate(page, &find_script(&text)).await?)
            }
            ToolCall::Screenshot { tab } => {
                let (tab, page) = self.page_of(tab)?;
                let in_view = self.shell(|shell, _, _| shell.agent_in_view(tab))?;
                if !in_view {
                    return Err(format!(
                        "Tab {tab} isn't in view: call activate_tab first, then screenshot."
                    ));
                }
                let shot = self
                    .call(page, "Page.captureScreenshot", json!({ "format": "png" }))
                    .await?;
                let data = shot
                    .get("data")
                    .and_then(Value::as_str)
                    .ok_or("The page gave no picture.")?;
                ToolResult::image(data.to_string(), "image/png")
            }
            ToolCall::Click { tab, target } => self.click(tab, target).await?,
            ToolCall::Type {
                tab,
                target,
                text,
                submit,
            } => self.type_text(tab, target, &text, submit).await?,
            ToolCall::SelectOption { tab, target, value } => {
                let (tab, page) = self.page_of(tab)?;
                let node = Self::node_of(tab, target)?;
                let chosen = self.call_on(page, node, CHOOSE, vec![json!(value)]).await?;
                match chosen.get("chosen").and_then(Value::as_str) {
                    Some(label) => ToolResult::text(format!("Chose \"{label}\" in [{target}].")),
                    None => match chosen.get("error").and_then(Value::as_str) {
                        Some("no option") => {
                            return Err(format!(
                                "[{target}] has no option {value:?}. Its options: {}",
                                chosen.get("options").cloned().unwrap_or_default()
                            ));
                        }
                        Some(error) => return Err(format!("[{target}] can't be chosen in: {error}.")),
                        None => return Err(format!("[{target}] can't be chosen in.")),
                    },
                }
            }
            ToolCall::PressKey { tab, key } => {
                let (tab, page) = self.page_of(tab)?;
                let press = KeyPress::parse(&key)?;
                for event in press.events() {
                    self.call(page, "Input.dispatchKeyEvent", event).await?;
                }
                let at = self.settled(tab).await?;
                ToolResult::text(format!("Pressed {key}. The tab is at {}.", at["url"]))
            }
            ToolCall::Scroll { tab, scroll } => {
                let (tab, page) = self.page_of(tab)?;
                match scroll {
                    Scroll::To(target) => {
                        let node = Self::node_of(tab, target)?;
                        self.call(page, "DOM.scrollIntoViewIfNeeded", json!({ "backendNodeId": node }))
                            .await
                            .map_err(stale)?;
                    }
                    Scroll::By(direction, amount) => {
                        let viewport = self.evaluate(page, "[innerWidth, innerHeight]").await?;
                        let width = viewport[0].as_f64().unwrap_or(1000.);
                        let height = viewport[1].as_f64().unwrap_or(800.);
                        let (x, y) = match direction {
                            Direction::Up => (0., -height * amount),
                            Direction::Down => (0., height * amount),
                            Direction::Left => (-width * amount, 0.),
                            Direction::Right => (width * amount, 0.),
                        };
                        self.call(
                            page,
                            "Input.dispatchMouseEvent",
                            json!({
                                "type": "mouseWheel",
                                "x": (width / 2.).round(),
                                "y": (height / 2.).round(),
                                "deltaX": x.round(),
                                "deltaY": y.round(),
                            }),
                        )
                        .await?;
                        self.sleep(Duration::from_millis(300)).await;
                    }
                }
                ToolResult::json(&self.evaluate(page, POSITION).await?)
            }
            ToolCall::WaitFor { tab, wait } => match wait {
                Wait::Time(ms) => {
                    self.sleep(Duration::from_millis(ms)).await;
                    ToolResult::text(format!("Waited {ms} ms."))
                }
                Wait::Text(text, timeout) => {
                    let (_, page) = self.page_of(tab)?;
                    let needle = Value::String(text.clone());
                    let script = format!(
                        "!!(document.body && document.body.innerText.toLowerCase().includes({needle}.toLowerCase()))"
                    );
                    let start = Instant::now();
                    loop {
                        // A page between two documents answers nothing for a moment.
                        if self.evaluate(page, &script).await.ok() == Some(Value::Bool(true)) {
                            break ToolResult::text(format!(
                                "The page shows {text:?} after {} ms.",
                                start.elapsed().as_millis()
                            ));
                        }
                        if start.elapsed() >= Duration::from_millis(timeout) {
                            return Err(format!("The page didn't show {text:?} within {timeout} ms."));
                        }
                        self.sleep(Duration::from_millis(250)).await;
                    }
                }
            },
            ToolCall::ListCommands => ToolResult::json(&Value::Array(
                commands()
                    .map(|command| json!({ "name": command.name(), "label": command.label() }))
                    .collect(),
            )),
            ToolCall::RunCommand { command, .. } => {
                self.shell(|shell, window, cx| shell.agent_run(command, window, cx))??;
                ToolResult::text(format!("Ran {}.", command.name()))
            }
            ToolCall::ListSpaces { .. } => ToolResult::json(&Value::Array(
                self.shell(|shell, _, _| shell.agent_spaces())?
                    .into_iter()
                    .map(|(id, name, shown, tabs)| {
                        json!({ "id": id, "name": name, "shown": shown, "tabs": tabs })
                    })
                    .collect(),
            )),
            ToolCall::SwitchSpace { space, .. } => {
                self.shell(|shell, window, cx| shell.agent_show_space(space, window, cx))??;
                ToolResult::text(format!("Space {space} is shown."))
            }
            ToolCall::ListMods => {
                let browser = self.browser.upgrade().ok_or(NO_WINDOW)?;
                let listed = self.cx.update(|cx| {
                    browser
                        .read(cx)
                        .mods()
                        .mods()
                        .list()
                        .iter()
                        .map(|one| {
                            json!({
                                "id": one.id(),
                                "name": one.name(),
                                "on": one.is_on(),
                                "origin": match one.origin() {
                                    browser_core::mods::Origin::Shipped => "shipped",
                                    browser_core::mods::Origin::User => "user",
                                },
                                "problem": one.problem(),
                            })
                        })
                        .collect::<Vec<_>>()
                });
                ToolResult::json(&Value::Array(listed))
            }
            ToolCall::ModGuide => ToolResult::text(crate::author_guides::agents()),
            ToolCall::ReadMod { id } => ToolResult::text(mods::read(&self.mods_folder()?, &id)?),
            ToolCall::WriteModFile { id, path, content } => {
                let said = mods::write(&self.mods_folder()?, &id, &path, &content)?;
                // Followed at once, without waiting for the folder's watch.
                if let Some(browser) = self.browser.upgrade() {
                    self.cx
                        .update(|cx| browser.update(cx, |browser, cx| browser.reload_mods(cx)));
                }
                ToolResult::text(said)
            }
            ToolCall::AskUser(_) => {
                return Err("Only the chat inside the browser can ask the user.".into());
            }
            ToolCall::CheckMod { id } => {
                let folder = self.mods_folder()?.join(mods::mod_id(&id)?);
                if !folder.is_dir() {
                    return Err(format!("No mod {id} in the user's mods."));
                }
                let (said, _) = cli::check(&folder);
                ToolResult::text(said)
            }
        })
    }

    fn mods_folder(&mut self) -> Result<std::path::PathBuf, String> {
        let browser = self.browser.upgrade().ok_or(NO_WINDOW)?;
        Ok(self
            .cx
            .update(|cx| browser.read(cx).profile().mods_directory()))
    }

    async fn step(&mut self, tab: Option<u64>, step: Step) -> Result<ToolResult, String> {
        let tab = self.shell(|shell, window, cx| shell.agent_step(tab, step, window, cx))??;
        Ok(ToolResult::json(&self.settled(tab).await?))
    }

    async fn read_page(&mut self, tab: Option<u64>) -> Result<ToolResult, String> {
        let (tab, page) = self.page_of(tab)?;
        let tree = self
            .call(page, "Accessibility.getFullAXTree", json!({}))
            .await?;
        let read = snapshot::write(&tree);
        let known = self.shell(|shell, _, _| shell.agent_tab(Some(tab)))??;
        REFS.with_borrow_mut(|refs| refs.insert(tab, read.refs.clone()));
        let mut text = format!(
            "Tab {tab}: {}\nURL: {}\n\n{}",
            known.title, known.url, read.text
        );
        if read.cut {
            text.push_str("\n(The page goes on. Scroll and read it again, or use find_in_page.)\n");
        }
        if read.text.trim().is_empty() {
            text.push_str("(The page shows nothing to read yet.)\n");
        }
        Ok(ToolResult::text(text))
    }

    async fn click(&mut self, tab: Option<u64>, target: u32) -> Result<ToolResult, String> {
        let (tab, page) = self.page_of(tab)?;
        let node = Self::node_of(tab, target)?;
        self.call(
            page,
            "DOM.scrollIntoViewIfNeeded",
            json!({ "backendNodeId": node }),
        )
        .await
        .map_err(stale)?;
        let quads = self
            .call(
                page,
                "DOM.getContentQuads",
                json!({ "backendNodeId": node }),
            )
            .await
            .map_err(stale)?;
        let viewport = self.evaluate(page, "[innerWidth, innerHeight]").await?;
        let size = (
            viewport[0].as_f64().unwrap_or(f64::MAX),
            viewport[1].as_f64().unwrap_or(f64::MAX),
        );
        let Some((x, y)) = center_in_view(&quads, size) else {
            // Nothing of it is drawn where a pointer reaches: it is clicked
            // as a script would.
            self.call_on(page, node, "function () { this.click(); }", Vec::new())
                .await?;
            let at = self.settled(tab).await?;
            return Ok(ToolResult::text(format!(
                "[{target}] has no visible place: it was clicked by script. The tab is at {}.",
                at["url"]
            )));
        };
        let before = self.shell(|shell, _, _| shell.agent_tab(Some(tab)))??.url;
        for kind in ["mouseMoved", "mousePressed", "mouseReleased"] {
            let mut event = json!({ "type": kind, "x": x, "y": y });
            if kind != "mouseMoved" {
                event["button"] = json!("left");
                event["clickCount"] = json!(1);
            }
            self.call(page, "Input.dispatchMouseEvent", event).await?;
        }
        let at = self.settled(tab).await?;
        let went = at["url"].as_str().is_some_and(|url| url != before);
        Ok(ToolResult::text(if went {
            format!(
                "Clicked [{target}]. The tab went to {} ({}). Read the page again for new refs.",
                at["url"], at["title"]
            )
        } else {
            format!("Clicked [{target}].")
        }))
    }

    async fn type_text(
        &mut self,
        tab: Option<u64>,
        target: u32,
        text: &str,
        submit: bool,
    ) -> Result<ToolResult, String> {
        let (tab, page) = self.page_of(tab)?;
        let node = Self::node_of(tab, target)?;
        self.call(
            page,
            "DOM.scrollIntoViewIfNeeded",
            json!({ "backendNodeId": node }),
        )
        .await
        .map_err(stale)?;
        self.call(page, "DOM.focus", json!({ "backendNodeId": node }))
            .await
            .map_err(|error| format!("[{target}] can't take text: {error}"))?;
        let selected = self.call_on(page, node, SELECT_ALL, Vec::new()).await?;
        if selected != Value::Bool(true) {
            return Err(format!("[{target}] isn't a field that takes text."));
        }
        if text.is_empty() {
            // What is selected goes, as when a person deletes it.
            for event in KeyPress::parse("Delete")?.events() {
                self.call(page, "Input.dispatchKeyEvent", event).await?;
            }
        } else {
            self.call(page, "Input.insertText", json!({ "text": text }))
                .await?;
        }
        if submit {
            for event in KeyPress::parse("Enter")?.events() {
                self.call(page, "Input.dispatchKeyEvent", event).await?;
            }
            let at = self.settled(tab).await?;
            return Ok(ToolResult::text(format!(
                "Typed into [{target}] and pressed Enter. The tab is at {} ({}).",
                at["url"], at["title"]
            )));
        }
        Ok(ToolResult::text(format!("Typed into [{target}].")))
    }
}

/// Says that a ref names a node the page no longer has.
fn stale(error: String) -> String {
    let detail = if error.is_empty() {
        String::new()
    } else {
        format!(" ({error})")
    };
    format!("That element is no longer in the page{detail}. Call read_page again for fresh refs.")
}

/// The middle of the first of `quads` with some of it inside a viewport of
/// `size`, kept inside it: where a pointer presses the element.
fn center_in_view(quads: &Value, size: (f64, f64)) -> Option<(f64, f64)> {
    quads.get("quads")?.as_array()?.iter().find_map(|quad| {
        let points: Vec<f64> = quad.as_array()?.iter().filter_map(Value::as_f64).collect();
        if points.len() != 8 {
            return None;
        }
        let xs = [points[0], points[2], points[4], points[6]];
        let ys = [points[1], points[3], points[5], points[7]];
        let (left, right) = (
            xs.iter().copied().fold(f64::MAX, f64::min),
            xs.iter().copied().fold(f64::MIN, f64::max),
        );
        let (top, bottom) = (
            ys.iter().copied().fold(f64::MAX, f64::min),
            ys.iter().copied().fold(f64::MIN, f64::max),
        );
        let (left, top) = (left.max(0.), top.max(0.));
        let (right, bottom) = (right.min(size.0), bottom.min(size.1));
        (right - left >= 1. && bottom - top >= 1.)
            .then(|| (((left + right) / 2.).round(), ((top + bottom) / 2.).round()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_addresses_of_the_web_are_opened() {
        assert_eq!(
            web_address("https://a.example/x"),
            Ok("https://a.example/x".into())
        );
        assert_eq!(
            web_address(" HTTP://a.example "),
            Ok("HTTP://a.example".into())
        );
        assert_eq!(web_address("example.com"), Ok("https://example.com".into()));
        assert_eq!(
            web_address("example.com/a?b"),
            Ok("https://example.com/a?b".into())
        );
        assert_eq!(
            web_address("localhost:8080/x"),
            Ok("http://localhost:8080/x".into())
        );
        assert_eq!(
            web_address("127.0.0.1:3000"),
            Ok("http://127.0.0.1:3000".into())
        );
        assert_eq!(web_address("about:blank"), Ok("about:blank".into()));
        for refused in [
            "file:///C:/Users/me/secret.txt",
            "javascript:alert(1)",
            "data:text/html,hi",
            "chrome://settings",
            "about:settings",
            "view-source:https://a.example",
            "ftp://a.example",
            "hello world",
            "settings",
            "",
        ] {
            assert!(web_address(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_click_lands_in_the_visible_middle_of_an_element() {
        let quads = json!({ "quads": [[10.0, 20.0, 110.0, 20.0, 110.0, 60.0, 10.0, 60.0]] });
        assert_eq!(center_in_view(&quads, (800., 600.)), Some((60., 40.)));
        // Half out of view: the middle of what is in it.
        let quads = json!({ "quads": [[700.0, 0.0, 900.0, 0.0, 900.0, 20.0, 700.0, 20.0]] });
        assert_eq!(center_in_view(&quads, (800., 600.)), Some((750., 10.)));
        let none = json!({ "quads": [[900.0, 0.0, 950.0, 0.0, 950.0, 20.0, 900.0, 20.0]] });
        assert_eq!(center_in_view(&none, (800., 600.)), None);
        assert_eq!(center_in_view(&json!({ "quads": [] }), (800., 600.)), None);
    }

    #[test]
    fn refs_name_the_nodes_of_the_last_reading() {
        REFS.with_borrow_mut(|refs| refs.insert(7, vec![41, 42, 43]));
        assert_eq!(Driver::node_of(7, 2), Ok(42));
        assert!(Driver::node_of(7, 0).is_err());
        assert!(Driver::node_of(7, 4).is_err());
        assert!(Driver::node_of(8, 1).is_err());
    }

    fn tab(id: u64, shared: bool, asleep: bool) -> AgentTab {
        AgentTab {
            id,
            title: format!("Tab {id}"),
            url: format!("https://{id}.example/"),
            in_view: false,
            space: "Home".into(),
            pinned: shared,
            asleep,
            loading: false,
            shared,
        }
    }

    #[test]
    fn a_pinned_tab_is_listed_once_in_the_window_that_has_its_page() {
        // Window 1 is in front; window 2 has the page of pinned tab 10.
        let windows = vec![
            (
                1,
                vec![
                    tab(10, true, true),
                    tab(11, true, true),
                    tab(20, false, false),
                ],
            ),
            (
                2,
                vec![
                    tab(10, true, false),
                    tab(11, true, true),
                    tab(30, false, false),
                ],
            ),
        ];
        let listed = gather(&windows, |tab| (tab == 10).then_some(2));
        let ids: Vec<(u64, Option<u64>, bool)> = listed
            .iter()
            .map(|(tab, window)| (tab.id, *window, tab.asleep))
            .collect();
        assert_eq!(
            ids,
            vec![
                // As the window that has it knows it: awake.
                (10, Some(2), false),
                // No window has its page: asleep, in none.
                (11, None, true),
                (20, Some(1), false),
                (30, Some(2), false),
            ]
        );
    }

    #[test]
    fn the_text_looked_for_cannot_break_out_of_its_script() {
        let script = find_script("\"); alert(1); (\"");
        assert!(script.contains(r#"const needle = "\"); alert(1); (\"".toLowerCase();"#));
    }
}
