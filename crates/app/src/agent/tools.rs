//! The tools an agent is given over the browser: their names, what each
//! says of itself to a model, the arguments it takes as a JSON schema, and
//! the reading of those arguments into a [`ToolCall`].
//!
//! The same catalogue serves every way in: `navi mcp` lists it to an MCP
//! client, and a chat inside the browser hands it to its model. What a
//! call does is [`super::driver`]'s.

use browser_core::Command;
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// A tool, as it is listed.
pub struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// What the tool tells of the browser, without changing anything.
    pub read_only: bool,
    schema: fn() -> Value,
}

impl Tool {
    /// The JSON schema of its arguments: an object.
    pub fn input_schema(&self) -> Value {
        (self.schema)()
    }

    /// The tool as MCP lists it.
    pub fn listed(&self) -> Value {
        json!({
            "name": self.name,
            "description": self.description,
            "inputSchema": self.input_schema(),
            "annotations": {
                "readOnlyHint": self.read_only,
                "openWorldHint": true,
            },
        })
    }
}

/// An object schema with these properties, of which `required` must be
/// given. Nothing else is taken.
fn object(properties: Value, required: &[&str]) -> Value {
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
        "additionalProperties": false,
    })
}

fn nothing() -> Value {
    object(json!({}), &[])
}

const TAB: &str = "The tab's id from list_tabs. Leave it out for the tab in view.";

const WINDOW: &str = "The window's id from list_windows. Leave it out for the window in front.";

fn tab_only() -> Value {
    object(
        json!({ "tab": { "type": "integer", "description": TAB } }),
        &[],
    )
}

fn window_only() -> Value {
    object(
        json!({ "window": { "type": "integer", "description": WINDOW } }),
        &[],
    )
}

/// Every tool, in the order they are listed.
pub const TOOLS: &[Tool] = &[
    Tool {
        name: "list_tabs",
        description: "List the browser's open tabs in every window and space: id, title, address, which one is in view, its space, its window, and whether it is pinned, asleep or loading. Pinned tabs and favorites are in every window: each is listed once, with the window that has its page. Private tabs are never listed.",
        read_only: true,
        schema: nothing,
    },
    Tool {
        name: "list_windows",
        description: "List the browser's windows: id, the space each shows, its tab in view, how many tabs of its own it has, and which one is in front. Private windows are never listed.",
        read_only: true,
        schema: nothing,
    },
    Tool {
        name: "open_tab",
        description: "Open an http or https address in a new tab, in the space shown, and wait for it to load. Returns the new tab's id.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "url": { "type": "string", "description": "An http or https address. A bare host such as example.com gets https." },
                    "background": { "type": "boolean", "description": "Open it without bringing it into view. Default false." },
                    "window": { "type": "integer", "description": WINDOW },
                }),
                &["url"],
            )
        },
    },
    Tool {
        name: "activate_tab",
        description: "Bring a tab into view, switching to its space if needed. A sleeping tab loads again.",
        read_only: false,
        schema: || {
            object(
                json!({ "tab": { "type": "integer", "description": "The tab's id from list_tabs." } }),
                &["tab"],
            )
        },
    },
    Tool {
        name: "close_tab",
        description: "Close a tab. A page with unsaved work asks the user first.",
        read_only: false,
        schema: || {
            object(
                json!({ "tab": { "type": "integer", "description": "The tab's id from list_tabs." } }),
                &["tab"],
            )
        },
    },
    Tool {
        name: "navigate",
        description: "Load an http or https address in a tab and wait for it to load.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "url": { "type": "string", "description": "An http or https address. A bare host such as example.com gets https." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &["url"],
            )
        },
    },
    Tool {
        name: "move_tab",
        description: "Move a tab to another window, or to a new window, with its page as it is. Pinned tabs and favorites are in every window and don't move. Returns the window the tab is in then.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "tab": { "type": "integer", "description": "The tab's id from list_tabs." },
                    "window": { "type": "integer", "description": "The window's id from list_windows. Leave it out for a new window." },
                }),
                &["tab"],
            )
        },
    },
    Tool {
        name: "go_back",
        description: "Go back one page in a tab's history and wait for it to load.",
        read_only: false,
        schema: tab_only,
    },
    Tool {
        name: "go_forward",
        description: "Go forward one page in a tab's history and wait for it to load.",
        read_only: false,
        schema: tab_only,
    },
    Tool {
        name: "reload",
        description: "Reload a tab's page and wait for it to load.",
        read_only: false,
        schema: tab_only,
    },
    Tool {
        name: "read_page",
        description: "Read a tab's page as compact text: headings, text, and every link, button, field and list with a number in brackets, like [12]. Use that number as `ref` with click, type, select_option and scroll. Numbers hold until the next read_page of that tab: read again after the page changes. Password values are never shown.",
        read_only: true,
        schema: tab_only,
    },
    Tool {
        name: "find_in_page",
        description: "Find a text in a tab's page, ignoring case. Returns how many times it is there and a short excerpt around each place.",
        read_only: true,
        schema: || {
            object(
                json!({
                    "text": { "type": "string", "description": "The text to look for." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &["text"],
            )
        },
    },
    Tool {
        name: "screenshot",
        description: "Take a PNG picture of the visible part of a tab's page. The tab must be in view: use activate_tab first.",
        read_only: true,
        schema: tab_only,
    },
    Tool {
        name: "click",
        description: "Click an element of the page, named by its number from read_page. The element is scrolled into view and clicked with the mouse, as a person would.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "ref": { "type": "integer", "description": "The element's number from the last read_page." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &["ref"],
            )
        },
    },
    Tool {
        name: "type",
        description: "Replace the text of a field with `text`, as typed, then press Enter if `submit` is true.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "ref": { "type": "integer", "description": "The field's number from the last read_page." },
                    "text": { "type": "string", "description": "The text the field gets." },
                    "submit": { "type": "boolean", "description": "Press Enter afterwards. Default false." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &["ref", "text"],
            )
        },
    },
    Tool {
        name: "select_option",
        description: "Choose an option of a select list, by its value or its visible label.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "ref": { "type": "integer", "description": "The list's number from the last read_page." },
                    "value": { "type": "string", "description": "The option's value or label." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &["ref", "value"],
            )
        },
    },
    Tool {
        name: "press_key",
        description: "Press a key in the page, where its focus is: Enter, Tab, Escape, Backspace, Delete, ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Home, End, PageUp, PageDown, Space, F1 to F12, or a single character. Add modifiers with +, like Control+a or Shift+Tab.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "key": { "type": "string", "description": "The key, like Enter or Control+a." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &["key"],
            )
        },
    },
    Tool {
        name: "scroll",
        description: "Scroll a page: by a direction, or until an element is in view. Returns where the page is scrolled to.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "direction": { "type": "string", "enum": ["up", "down", "left", "right"], "description": "Which way to scroll." },
                    "amount": { "type": "number", "description": "How far, in screens. Default 0.8." },
                    "ref": { "type": "integer", "description": "Scroll until this element from read_page is in view, instead of a direction." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &[],
            )
        },
    },
    Tool {
        name: "wait_for",
        description: "Wait until a text appears in a tab's page, or for a number of milliseconds.",
        read_only: true,
        schema: || {
            object(
                json!({
                    "text": { "type": "string", "description": "Wait until the page shows this text." },
                    "ms": { "type": "integer", "description": "Wait this long, at most 10000, when no text is given." },
                    "timeout_ms": { "type": "integer", "description": "How long to wait for the text, at most 30000. Default 10000." },
                    "tab": { "type": "integer", "description": TAB },
                }),
                &[],
            )
        },
    },
    Tool {
        name: "list_commands",
        description: "List the browser commands run_command can run, with their labels.",
        read_only: true,
        schema: nothing,
    },
    Tool {
        name: "run_command",
        description: "Run one of the browser's commands by name, as from its command palette, on the tab in view. See list_commands.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "name": { "type": "string", "description": "The command's name, like reload or split-view." },
                    "window": { "type": "integer", "description": WINDOW },
                }),
                &["name"],
            )
        },
    },
    Tool {
        name: "list_spaces",
        description: "List the browser's spaces: id, name, whether the window shows it, and how many tabs it has there.",
        read_only: true,
        schema: window_only,
    },
    Tool {
        name: "switch_space",
        description: "Show another space in a window, named by its id from list_spaces.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "space": { "type": "integer", "description": "The space's id from list_spaces." },
                    "window": { "type": "integer", "description": WINDOW },
                }),
                &["space"],
            )
        },
    },
    Tool {
        name: "list_mods",
        description: "List the browser's mods: id, name, whether it is on, whether it ships with the browser or is the user's, and what is wrong with it.",
        read_only: true,
        schema: nothing,
    },
    Tool {
        name: "mod_guide",
        description: "Read the guide for writing mods: the manifest, views and their API, styles, scripts, themes, layouts and commands. Read it before writing a mod.",
        read_only: true,
        schema: nothing,
    },
    Tool {
        name: "read_mod",
        description: "Read the files of one of the user's mods.",
        read_only: true,
        schema: || {
            object(
                json!({ "id": { "type": "string", "description": "The mod's id: its folder's name." } }),
                &["id"],
            )
        },
    },
    Tool {
        name: "write_mod_file",
        description: "Write a file of one of the user's mods, making the mod if it is new. The browser follows the change within a second. Call check_mod afterwards.",
        read_only: false,
        schema: || {
            object(
                json!({
                    "id": { "type": "string", "description": "The mod's id, its folder's name: small letters, digits and dashes." },
                    "path": { "type": "string", "description": "The file's path inside the mod's folder, like mod.json or views/clock.js." },
                    "content": { "type": "string", "description": "The whole text of the file." },
                }),
                &["id", "path", "content"],
            )
        },
    },
    Tool {
        name: "check_mod",
        description: "Check one of the user's mods as the browser reads it, running each of its views once. Returns ok or what is wrong.",
        read_only: true,
        schema: || {
            object(
                json!({ "id": { "type": "string", "description": "The mod's id: its folder's name." } }),
                &["id"],
            )
        },
    },
];

/// The tools only the chat inside the browser is given: the one the model
/// asks the user with before an action they should agree to, and the one
/// Claude Code asks permission for a tool with (`--permission-prompt-tool`,
/// which it keeps from the model).
pub const CHAT_TOOLS: &[Tool] = &[
    Tool {
        name: "ask_user",
        description: "Ask the user to allow an action before you do it: they see it in the chat with Allow and Deny. Call it before you submit a payment or a purchase, post or publish anything, send a message or an email, or delete data. Give `question` as one short line naming the action and the site, like: Buy 2 tickets for 40 EUR on example.com. Returns whether the user allowed it.",
        read_only: true,
        schema: || {
            object(
                json!({ "question": { "type": "string", "description": "The action to allow, in one short line." } }),
                &["question"],
            )
        },
    },
    Tool {
        name: PERMISSION_PROMPT,
        description: "Claude Code's permission prompt: asks the user in the chat whether a tool may run.",
        read_only: true,
        schema: || {
            json!({
                "type": "object",
                "properties": {
                    "tool_name": { "type": "string", "description": "The tool that asks to run." },
                    "input": { "type": "object", "description": "Its input." },
                    "tool_use_id": { "type": "string", "description": "The call." },
                },
                "required": ["tool_name"],
            })
        },
    },
];

/// The name of the chat's permission prompt tool.
pub const PERMISSION_PROMPT: &str = "permission_prompt";

/// The tool named `name`, of those every client is given.
pub fn tool(name: &str) -> Option<&'static Tool> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The tool named `name`, of those the chat inside the browser is given:
/// every client's, and the [`CHAT_TOOLS`].
pub fn chat_tool(name: &str) -> Option<&'static Tool> {
    tool(name).or_else(|| CHAT_TOOLS.iter().find(|tool| tool.name == name))
}

/// What the user is asked to allow, through the [`CHAT_TOOLS`].
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// An action the model is about to take, in its words.
    Action(String),
    /// Claude Code asks whether a tool may run, with its input.
    Permission { tool: String, input: Value },
}

impl Ask {
    /// What the tool answers once the user said `allowed`, as the model,
    /// or Claude Code, reads it.
    pub fn answer(&self, allowed: bool) -> ToolResult {
        match (self, allowed) {
            (Ask::Action(_), true) => ToolResult::text("The user allowed it. Go ahead."),
            (Ask::Action(_), false) => ToolResult::text(
                "The user said no. Don't do it, and don't try another way: ask them what they want instead.",
            ),
            // Claude Code reads one text holding its decision as JSON.
            (Ask::Permission { input, .. }, true) => {
                ToolResult::text(json!({ "behavior": "allow", "updatedInput": input }).to_string())
            }
            (Ask::Permission { .. }, false) => ToolResult::text(
                json!({ "behavior": "deny", "message": "The user denied this in the chat." })
                    .to_string(),
            ),
        }
    }
}

/// Where to scroll.
#[derive(Clone, Debug, PartialEq)]
pub enum Scroll {
    /// This way, this many screens.
    By(Direction, f64),
    /// Until this element is in view.
    To(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// What to wait for.
#[derive(Clone, Debug, PartialEq)]
pub enum Wait {
    /// A text in the page, for at most this many milliseconds.
    Text(String, u64),
    /// This many milliseconds.
    Time(u64),
}

/// The most a wait for a text lasts.
pub const WAIT_TEXT_AT_MOST: u64 = 30_000;
/// The most a plain wait lasts.
pub const WAIT_AT_MOST: u64 = 10_000;

/// A call of a tool, its arguments read. A tab is named by its id, `None`
/// for the tab in view.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolCall {
    ListTabs,
    ListWindows,
    OpenTab {
        url: String,
        background: bool,
        window: Option<u64>,
    },
    ActivateTab {
        tab: u64,
    },
    CloseTab {
        tab: u64,
    },
    /// Moves a tab to the window named, or to a new one.
    MoveTab {
        tab: u64,
        window: Option<u64>,
    },
    Navigate {
        tab: Option<u64>,
        url: String,
    },
    GoBack {
        tab: Option<u64>,
    },
    GoForward {
        tab: Option<u64>,
    },
    Reload {
        tab: Option<u64>,
    },
    ReadPage {
        tab: Option<u64>,
    },
    FindInPage {
        tab: Option<u64>,
        text: String,
    },
    Screenshot {
        tab: Option<u64>,
    },
    Click {
        tab: Option<u64>,
        target: u32,
    },
    Type {
        tab: Option<u64>,
        target: u32,
        text: String,
        submit: bool,
    },
    SelectOption {
        tab: Option<u64>,
        target: u32,
        value: String,
    },
    PressKey {
        tab: Option<u64>,
        key: String,
    },
    Scroll {
        tab: Option<u64>,
        scroll: Scroll,
    },
    WaitFor {
        tab: Option<u64>,
        wait: Wait,
    },
    ListCommands,
    RunCommand {
        command: Command,
        window: Option<u64>,
    },
    ListSpaces {
        window: Option<u64>,
    },
    SwitchSpace {
        space: u64,
        window: Option<u64>,
    },
    ListMods,
    ModGuide,
    ReadMod {
        id: String,
    },
    WriteModFile {
        id: String,
        path: String,
        content: String,
    },
    CheckMod {
        id: String,
    },
    /// Asks the user, in the chat: only the chat inside the browser calls
    /// it.
    AskUser(Ask),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AskArgs {
    question: String,
}

/// What Claude Code gives its permission prompt: the tool, and its input.
/// What else it adds is let be.
#[derive(Deserialize)]
struct PermissionArgs {
    tool_name: String,
    input: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TabArg {
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RequiredTab {
    tab: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowArg {
    window: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OpenArgs {
    url: String,
    #[serde(default)]
    background: bool,
    window: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveArgs {
    tab: u64,
    window: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NavigateArgs {
    url: String,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindArgs {
    text: String,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RefArgs {
    #[serde(rename = "ref")]
    target: u32,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TypeArgs {
    #[serde(rename = "ref")]
    target: u32,
    text: String,
    #[serde(default)]
    submit: bool,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectArgs {
    #[serde(rename = "ref")]
    target: u32,
    value: String,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyArgs {
    key: String,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScrollArgs {
    direction: Option<Direction>,
    amount: Option<f64>,
    #[serde(rename = "ref")]
    target: Option<u32>,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WaitArgs {
    text: Option<String>,
    ms: Option<u64>,
    timeout_ms: Option<u64>,
    tab: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NameArgs {
    name: String,
    window: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SpaceArgs {
    space: u64,
    window: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ModArgs {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteArgs {
    id: String,
    path: String,
    content: String,
}

/// The commands an agent may not run: those that open private tabs and
/// windows, reach the passwords or the notes, change the settings, write
/// the clipboard, open the developer tools or restart the browser.
pub const REFUSED_COMMANDS: &[Command] = &[
    Command::NewPrivateTab,
    Command::NewPrivateWindow,
    Command::NewMiniWindow,
    Command::AddWebPanel,
    Command::FillPassword,
    Command::ShowPasswords,
    Command::OpenDevTools,
    Command::RestartInSafeMode,
    Command::Quit,
    Command::ToggleBlocking,
    Command::CopyAddress,
    Command::ToggleChat,
    // The notes are the user's own writing: an agent neither opens them
    // nor writes in them.
    Command::ToggleNotes,
    Command::NewNote,
    Command::AddPageToNotes,
    Command::ExportNotes,
];

/// The commands an agent may run, in the order the palette lists them.
pub fn commands() -> impl Iterator<Item = Command> {
    Command::LISTED
        .iter()
        .copied()
        .filter(|command| !REFUSED_COMMANDS.contains(command))
}

impl ToolCall {
    /// Reads a call of the tool `name` with `arguments`, or says what is
    /// wrong with it, in words for the model that called.
    pub fn read(name: &str, arguments: Option<Value>) -> Result<Self, String> {
        let arguments = match arguments {
            None | Some(Value::Null) => Value::Object(Map::new()),
            Some(object @ Value::Object(_)) => object,
            Some(_) => return Err("The arguments must be an object.".into()),
        };
        fn args<T: serde::de::DeserializeOwned>(arguments: Value) -> Result<T, String> {
            serde_json::from_value(arguments)
                .map_err(|error| format!("Invalid arguments: {error}."))
        }
        Ok(match name {
            "list_tabs" => args::<NoArgs>(arguments).map(|_| ToolCall::ListTabs)?,
            "list_windows" => args::<NoArgs>(arguments).map(|_| ToolCall::ListWindows)?,
            "open_tab" => {
                let OpenArgs {
                    url,
                    background,
                    window,
                } = args(arguments)?;
                ToolCall::OpenTab {
                    url,
                    background,
                    window,
                }
            }
            "activate_tab" => ToolCall::ActivateTab {
                tab: args::<RequiredTab>(arguments)?.tab,
            },
            "close_tab" => ToolCall::CloseTab {
                tab: args::<RequiredTab>(arguments)?.tab,
            },
            "move_tab" => {
                let MoveArgs { tab, window } = args(arguments)?;
                ToolCall::MoveTab { tab, window }
            }
            "navigate" => {
                let NavigateArgs { url, tab } = args(arguments)?;
                ToolCall::Navigate { tab, url }
            }
            "go_back" => ToolCall::GoBack {
                tab: args::<TabArg>(arguments)?.tab,
            },
            "go_forward" => ToolCall::GoForward {
                tab: args::<TabArg>(arguments)?.tab,
            },
            "reload" => ToolCall::Reload {
                tab: args::<TabArg>(arguments)?.tab,
            },
            "read_page" => ToolCall::ReadPage {
                tab: args::<TabArg>(arguments)?.tab,
            },
            "find_in_page" => {
                let FindArgs { text, tab } = args(arguments)?;
                if text.trim().is_empty() {
                    return Err("Give a text to find.".into());
                }
                ToolCall::FindInPage { tab, text }
            }
            "screenshot" => ToolCall::Screenshot {
                tab: args::<TabArg>(arguments)?.tab,
            },
            "click" => {
                let RefArgs { target, tab } = args(arguments)?;
                ToolCall::Click { tab, target }
            }
            "type" => {
                let TypeArgs {
                    target,
                    text,
                    submit,
                    tab,
                } = args(arguments)?;
                ToolCall::Type {
                    tab,
                    target,
                    text,
                    submit,
                }
            }
            "select_option" => {
                let SelectArgs { target, value, tab } = args(arguments)?;
                ToolCall::SelectOption { tab, target, value }
            }
            "press_key" => {
                let KeyArgs { key, tab } = args(arguments)?;
                super::keys::KeyPress::parse(&key)?;
                ToolCall::PressKey { tab, key }
            }
            "scroll" => {
                let ScrollArgs {
                    direction,
                    amount,
                    target,
                    tab,
                } = args(arguments)?;
                let scroll = match (target, direction) {
                    (Some(target), None) => Scroll::To(target),
                    (None, Some(direction)) => {
                        let amount = amount.unwrap_or(0.8);
                        if !(amount.is_finite() && amount > 0. && amount <= 20.) {
                            return Err(
                                "The amount is a number of screens, above 0 and at most 20.".into(),
                            );
                        }
                        Scroll::By(direction, amount)
                    }
                    (Some(_), Some(_)) => return Err("Give a direction or a ref, not both.".into()),
                    (None, None) => return Err("Give a direction or a ref.".into()),
                };
                ToolCall::Scroll { tab, scroll }
            }
            "wait_for" => {
                let WaitArgs {
                    text,
                    ms,
                    timeout_ms,
                    tab,
                } = args(arguments)?;
                let wait = match (text, ms) {
                    (Some(text), None) if !text.trim().is_empty() => {
                        Wait::Text(text, timeout_ms.unwrap_or(10_000).min(WAIT_TEXT_AT_MOST))
                    }
                    (None, Some(ms)) => Wait::Time(ms.min(WAIT_AT_MOST)),
                    _ => return Err("Give either a text or a number of milliseconds.".into()),
                };
                ToolCall::WaitFor { tab, wait }
            }
            "list_commands" => args::<NoArgs>(arguments).map(|_| ToolCall::ListCommands)?,
            "run_command" => {
                let NameArgs { name, window } = args(arguments)?;
                let command = Command::named(name.trim())
                    .filter(|command| commands().any(|allowed| allowed == *command))
                    .ok_or_else(|| {
                        format!("{name:?} isn't a command that can be run here. See list_commands.")
                    })?;
                ToolCall::RunCommand { command, window }
            }
            "list_spaces" => ToolCall::ListSpaces {
                window: args::<WindowArg>(arguments)?.window,
            },
            "switch_space" => {
                let SpaceArgs { space, window } = args(arguments)?;
                ToolCall::SwitchSpace { space, window }
            }
            "list_mods" => args::<NoArgs>(arguments).map(|_| ToolCall::ListMods)?,
            "mod_guide" => args::<NoArgs>(arguments).map(|_| ToolCall::ModGuide)?,
            "read_mod" => ToolCall::ReadMod {
                id: super::mods::mod_id(&args::<ModArgs>(arguments)?.id)?,
            },
            "write_mod_file" => {
                let WriteArgs { id, path, content } = args(arguments)?;
                let id = super::mods::mod_id(&id)?;
                super::mods::relative_path(&path)?;
                if content.len() > super::mods::FILE_AT_MOST {
                    return Err(format!(
                        "A mod's file is at most {} KiB.",
                        super::mods::FILE_AT_MOST / 1024
                    ));
                }
                ToolCall::WriteModFile { id, path, content }
            }
            "check_mod" => ToolCall::CheckMod {
                id: super::mods::mod_id(&args::<ModArgs>(arguments)?.id)?,
            },
            "ask_user" => {
                let AskArgs { question } = args(arguments)?;
                if question.trim().is_empty() {
                    return Err("Give the action to allow as `question`.".into());
                }
                ToolCall::AskUser(Ask::Action(question.trim().chars().take(500).collect()))
            }
            PERMISSION_PROMPT => {
                let PermissionArgs { tool_name, input } = args(arguments)?;
                ToolCall::AskUser(Ask::Permission {
                    tool: tool_name.trim().chars().take(200).collect(),
                    input: input.unwrap_or_else(|| json!({})),
                })
            }
            _ => return Err(format!("There is no tool named {name:?}.")),
        })
    }

    /// The tab the call names: it acts in the window that has it.
    pub fn tab(&self) -> Option<u64> {
        match self {
            ToolCall::ActivateTab { tab }
            | ToolCall::CloseTab { tab }
            | ToolCall::MoveTab { tab, .. } => Some(*tab),
            ToolCall::Navigate { tab, .. }
            | ToolCall::GoBack { tab }
            | ToolCall::GoForward { tab }
            | ToolCall::Reload { tab }
            | ToolCall::ReadPage { tab }
            | ToolCall::FindInPage { tab, .. }
            | ToolCall::Screenshot { tab }
            | ToolCall::Click { tab, .. }
            | ToolCall::Type { tab, .. }
            | ToolCall::SelectOption { tab, .. }
            | ToolCall::PressKey { tab, .. }
            | ToolCall::Scroll { tab, .. }
            | ToolCall::WaitFor { tab, .. } => *tab,
            _ => None,
        }
    }

    /// The window the call names to act in. That of `move_tab` is where
    /// the tab goes, not where it acts.
    pub fn window(&self) -> Option<u64> {
        match self {
            ToolCall::OpenTab { window, .. }
            | ToolCall::RunCommand { window, .. }
            | ToolCall::ListSpaces { window }
            | ToolCall::SwitchSpace { window, .. } => *window,
            _ => None,
        }
    }

    /// The tool's name, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            ToolCall::ListTabs => "list_tabs",
            ToolCall::ListWindows => "list_windows",
            ToolCall::OpenTab { .. } => "open_tab",
            ToolCall::ActivateTab { .. } => "activate_tab",
            ToolCall::CloseTab { .. } => "close_tab",
            ToolCall::MoveTab { .. } => "move_tab",
            ToolCall::Navigate { .. } => "navigate",
            ToolCall::GoBack { .. } => "go_back",
            ToolCall::GoForward { .. } => "go_forward",
            ToolCall::Reload { .. } => "reload",
            ToolCall::ReadPage { .. } => "read_page",
            ToolCall::FindInPage { .. } => "find_in_page",
            ToolCall::Screenshot { .. } => "screenshot",
            ToolCall::Click { .. } => "click",
            ToolCall::Type { .. } => "type",
            ToolCall::SelectOption { .. } => "select_option",
            ToolCall::PressKey { .. } => "press_key",
            ToolCall::Scroll { .. } => "scroll",
            ToolCall::WaitFor { .. } => "wait_for",
            ToolCall::ListCommands => "list_commands",
            ToolCall::RunCommand { .. } => "run_command",
            ToolCall::ListSpaces { .. } => "list_spaces",
            ToolCall::SwitchSpace { .. } => "switch_space",
            ToolCall::ListMods => "list_mods",
            ToolCall::ModGuide => "mod_guide",
            ToolCall::ReadMod { .. } => "read_mod",
            ToolCall::WriteModFile { .. } => "write_mod_file",
            ToolCall::CheckMod { .. } => "check_mod",
            ToolCall::AskUser(Ask::Action(_)) => "ask_user",
            ToolCall::AskUser(Ask::Permission { .. }) => PERMISSION_PROMPT,
        }
    }

    /// What the log says of the call: its tool and where it acts, never
    /// what is typed nor what a file holds.
    pub fn logged(&self) -> String {
        match self {
            ToolCall::OpenTab { url, .. } | ToolCall::Navigate { url, .. } => {
                format!("{} {url}", self.name())
            }
            ToolCall::Click { target, .. }
            | ToolCall::Type { target, .. }
            | ToolCall::SelectOption { target, .. } => format!("{} ref {target}", self.name()),
            ToolCall::RunCommand { command, .. } => format!("{} {}", self.name(), command.name()),
            ToolCall::WriteModFile { id, path, content } => {
                format!("{} {id}/{path} ({} bytes)", self.name(), content.len())
            }
            ToolCall::ReadMod { id } | ToolCall::CheckMod { id } => format!("{} {id}", self.name()),
            _ => self.name().to_string(),
        }
    }
}

/// What a tool answers: text, and pictures.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    pub content: Vec<Content>,
    /// The tool could not do what it was asked: the text says why.
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Text(String),
    /// A picture, in base64, of this MIME type.
    Image {
        data: String,
        mime: &'static str,
    },
}

impl ToolResult {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            content: vec![Content::Text(text.into())],
            is_error: false,
        }
    }

    /// A result whose text is `value` as JSON.
    pub fn json(value: &Value) -> Self {
        Self::text(serde_json::to_string_pretty(value).unwrap_or_default())
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            content: vec![Content::Text(text.into())],
            is_error: true,
        }
    }

    pub fn image(data: String, mime: &'static str) -> Self {
        Self {
            content: vec![Content::Image { data, mime }],
            is_error: false,
        }
    }

    /// The result as MCP gives it.
    pub fn to_mcp(&self) -> Value {
        let content: Vec<Value> = self
            .content
            .iter()
            .map(|content| match content {
                Content::Text(text) => json!({ "type": "text", "text": text }),
                Content::Image { data, mime } => {
                    json!({ "type": "image", "data": data, "mimeType": mime })
                }
            })
            .collect();
        json!({ "content": content, "isError": self.is_error })
    }

    /// Reads a result as [`ToolResult::to_mcp`] gives it.
    pub fn from_mcp(value: &Value) -> Option<Self> {
        let content = value
            .get("content")?
            .as_array()?
            .iter()
            .map(|content| match content.get("type")?.as_str()? {
                "text" => Some(Content::Text(content.get("text")?.as_str()?.to_string())),
                "image" => Some(Content::Image {
                    data: content.get("data")?.as_str()?.to_string(),
                    mime: match content.get("mimeType")?.as_str()? {
                        "image/jpeg" => "image/jpeg",
                        _ => "image/png",
                    },
                }),
                _ => None,
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            content,
            is_error: value
                .get("isError")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_tool_has_a_unique_snake_case_name_and_an_object_schema() {
        let mut names = HashSet::new();
        for tool in TOOLS {
            assert!(names.insert(tool.name), "{} twice", tool.name);
            assert!(
                tool.name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c == '_'),
                "{}",
                tool.name
            );
            assert!(tool.description.len() > 20, "{}", tool.name);
            let schema = tool.input_schema();
            assert_eq!(schema["type"], "object", "{}", tool.name);
            assert_eq!(schema["additionalProperties"], false, "{}", tool.name);
            let properties = schema["properties"].as_object().expect("properties");
            for required in schema["required"].as_array().expect("required") {
                let required = required.as_str().expect("a name");
                assert!(
                    properties.contains_key(required),
                    "{}: {required}",
                    tool.name
                );
            }
            for (name, property) in properties {
                assert!(property["type"].is_string(), "{}.{name}", tool.name);
                assert!(property["description"].is_string(), "{}.{name}", tool.name);
            }
        }
    }

    #[test]
    fn each_tool_reads_the_arguments_its_schema_names() {
        // One call of each tool with every property it names, of its type.
        for tool in TOOLS {
            let schema = tool.input_schema();
            let mut arguments = Map::new();
            for (name, property) in schema["properties"].as_object().expect("properties") {
                let value = match (tool.name, name.as_str()) {
                    (_, "url") => json!("https://example.com/"),
                    (_, "direction") => continue,
                    ("press_key", "key") => json!("Enter"),
                    ("run_command", "name") => json!("reload"),
                    (_, "id") => json!("my-mod"),
                    (_, "path") => json!("mod.json"),
                    ("wait_for", "ms") => continue,
                    _ => match property["type"].as_str() {
                        Some("integer") => json!(3),
                        Some("number") => json!(1.5),
                        Some("boolean") => json!(true),
                        _ => json!("text"),
                    },
                };
                arguments.insert(name.clone(), value);
            }
            if tool.name == "scroll" {
                arguments.remove("amount");
            }
            let read = ToolCall::read(tool.name, Some(Value::Object(arguments)));
            assert!(read.is_ok(), "{}: {read:?}", tool.name);
            assert_eq!(read.expect("read").name(), tool.name);
        }
    }

    #[test]
    fn what_a_schema_does_not_name_is_refused() {
        assert!(ToolCall::read("list_tabs", Some(json!({ "all": true }))).is_err());
        assert!(ToolCall::read("click", Some(json!({}))).is_err());
        assert!(ToolCall::read("click", Some(json!({ "ref": "3" }))).is_err());
        assert!(ToolCall::read("click", Some(json!([1]))).is_err());
        assert!(ToolCall::read("teleport", None).is_err());
        assert_eq!(ToolCall::read("list_tabs", None), Ok(ToolCall::ListTabs));
    }

    #[test]
    fn private_passwords_and_settings_are_out_of_the_commands() {
        for refused in [
            "new-private-tab",
            "new-private-window",
            "fill-password",
            "show-passwords",
            "toggle-blocking",
        ] {
            assert!(
                ToolCall::read("run_command", Some(json!({ "name": refused }))).is_err(),
                "{refused}"
            );
        }
        assert_eq!(
            ToolCall::read("run_command", Some(json!({ "name": "reload" }))),
            Ok(ToolCall::RunCommand {
                command: Command::Reload,
                window: None,
            })
        );
        assert!(commands().all(|command| !REFUSED_COMMANDS.contains(&command)));
    }

    #[test]
    fn scrolling_and_waiting_take_one_way_each() {
        assert_eq!(
            ToolCall::read("scroll", Some(json!({ "direction": "down" }))),
            Ok(ToolCall::Scroll {
                tab: None,
                scroll: Scroll::By(Direction::Down, 0.8)
            })
        );
        assert!(ToolCall::read("scroll", Some(json!({ "direction": "down", "ref": 2 }))).is_err());
        assert!(
            ToolCall::read("scroll", Some(json!({ "direction": "down", "amount": -1 }))).is_err()
        );
        assert_eq!(
            ToolCall::read("wait_for", Some(json!({ "ms": 99_999 }))),
            Ok(ToolCall::WaitFor {
                tab: None,
                wait: Wait::Time(WAIT_AT_MOST)
            })
        );
        assert!(ToolCall::read("wait_for", Some(json!({ "text": "a", "ms": 3 }))).is_err());
    }

    #[test]
    fn a_result_goes_through_mcp_and_back() {
        let result = ToolResult {
            content: vec![
                Content::Text("hi".into()),
                Content::Image {
                    data: "iVBO".into(),
                    mime: "image/png",
                },
            ],
            is_error: false,
        };
        let mcp = result.to_mcp();
        assert_eq!(mcp["content"][1]["mimeType"], "image/png");
        assert_eq!(ToolResult::from_mcp(&mcp), Some(result));
    }

    #[test]
    fn asking_the_user_reads_a_question_or_claude_code_s_permission_request() {
        assert_eq!(
            ToolCall::read(
                "ask_user",
                Some(json!({ "question": " Buy 2 tickets on example.com " }))
            ),
            Ok(ToolCall::AskUser(Ask::Action(
                "Buy 2 tickets on example.com".into()
            )))
        );
        // As Claude Code calls its permission prompt tool, with a field
        // more than the schema names.
        let asked = ToolCall::read(
            PERMISSION_PROMPT,
            Some(json!({
                "tool_name": "Write",
                "input": { "file_path": "a.txt", "content": "x" },
                "tool_use_id": "toolu_1",
                "permission_suggestions": []
            })),
        )
        .expect("read");
        let ToolCall::AskUser(ask) = asked else {
            panic!("an ask");
        };
        let allowed = ask.answer(true);
        let Content::Text(text) = &allowed.content[0] else {
            panic!("text");
        };
        let decision: Value = serde_json::from_str(text).expect("JSON");
        assert_eq!(decision["behavior"], "allow");
        assert_eq!(decision["updatedInput"]["file_path"], "a.txt");
        let Content::Text(text) = &ask.answer(false).content[0] else {
            panic!("text");
        };
        let decision: Value = serde_json::from_str(text).expect("JSON");
        assert_eq!(decision["behavior"], "deny");
        assert!(decision["message"].is_string());
        assert!(ToolCall::read("ask_user", Some(json!({ "question": " " }))).is_err());
        // Listed to the chat alone.
        assert!(tool("ask_user").is_none());
        assert!(chat_tool("ask_user").is_some());
        assert!(chat_tool(PERMISSION_PROMPT).is_some());
        assert!(chat_tool("read_page").is_some());
        assert!(
            ToolCall::read(
                "ask_user",
                Some(json!({ "question": "x", "tool_name": "Write" }))
            )
            .is_err()
        );
    }

    #[test]
    fn a_call_names_the_tab_or_the_window_it_acts_in() {
        let moved =
            ToolCall::read("move_tab", Some(json!({ "tab": 4, "window": 9 }))).expect("read");
        assert_eq!(
            moved,
            ToolCall::MoveTab {
                tab: 4,
                window: Some(9)
            }
        );
        // It acts where the tab is: the window named is where it goes.
        assert_eq!((moved.tab(), moved.window()), (Some(4), None));
        assert_eq!(
            ToolCall::read("move_tab", Some(json!({ "tab": 4 }))),
            Ok(ToolCall::MoveTab {
                tab: 4,
                window: None
            })
        );
        assert!(ToolCall::read("move_tab", Some(json!({ "window": 9 }))).is_err());
        let opened = ToolCall::read(
            "open_tab",
            Some(json!({ "url": "https://a.example/", "window": 2 })),
        )
        .expect("read");
        assert_eq!((opened.tab(), opened.window()), (None, Some(2)));
        assert_eq!(
            ToolCall::read("list_spaces", None),
            Ok(ToolCall::ListSpaces { window: None })
        );
        assert_eq!(
            ToolCall::read("click", Some(json!({ "ref": 1, "tab": 6 })))
                .expect("read")
                .tab(),
            Some(6)
        );
        assert!(ToolCall::read("list_windows", Some(json!({ "window": 1 }))).is_err());
    }

    #[test]
    fn the_log_never_holds_what_is_typed() {
        let call = ToolCall::read(
            "type",
            Some(json!({ "ref": 4, "text": "hunter2", "submit": true })),
        )
        .expect("read");
        assert!(!call.logged().contains("hunter2"));
    }
}
