//! The Agents section of the settings: the chat's card (the coding agent
//! it runs, the API key it may use instead, its model), the prompts the
//! user saved, the helpers (see [`super::claude_helpers`]), and the
//! control of the browser by AI tools outside it: whether they may, the
//! line that adds it to the chat's agent, the clients connected or
//! allowed.

use super::{SELECT_WIDTH, SettingsPage, card, group::Group};
use crate::{
    chat::{AgentKind, AgentSetup, ApiKeyStore, DEFAULT_MODEL, MODELS, kept_where},
    setting_row::SettingRow,
    shell::Intent,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, InputGroup, PasswordInput,
    Select, Shape, Switch, TextField, tokens,
};
use gpui::{
    AnyElement, App, ClipboardItem, ElementId, Entity, Focusable as _, IntoElement,
    ParentElement as _, Styled as _, Window, div, px,
};

/// What the card says of the AI tools, as the browser has them now.
#[derive(Clone, Debug, Default)]
pub struct AiTools {
    /// The profile `navi mcp` is to open, when it is one for trying.
    pub trying_profile: Option<std::path::PathBuf>,
    /// The clients connected now, by name.
    pub connected: Vec<String>,
    /// Why the browser couldn't listen for them.
    pub problem: Option<String>,
    /// Where the chat's API key is kept.
    pub chat_key: ApiKeyStore,
    /// The coding agents the chat can run, and whether each is installed.
    pub chat_agents: Vec<(AgentKind, bool)>,
    /// How each agent stands: installed by the browser or the user,
    /// missing, or installing.
    pub agent_setups: Vec<(AgentKind, AgentSetup)>,
    /// Why an agent's last sign-in failed.
    pub agent_problems: Vec<(AgentKind, String)>,
    /// Whether each agent is signed in, where it is known.
    pub agent_signed_in: Vec<(AgentKind, bool)>,
}

impl AiTools {
    /// With which agents are installed, read from how each stands.
    pub fn with_agents(mut self) -> Self {
        self.chat_agents = self
            .agent_setups
            .iter()
            .map(|(kind, setup)| {
                (
                    *kind,
                    matches!(
                        setup,
                        AgentSetup::Installed(_) | AgentSetup::Found | AgentSetup::SigningIn
                    ),
                )
            })
            .collect();
        self
    }
}

/// Where Anthropic gives API keys.
const API_KEYS: &str = "https://platform.claude.com/settings/keys";

/// The longest a saved prompt is shown in its row, in characters.
const PROMPT_SHOWN: usize = 120;

impl SettingsPage {
    /// The cards of the Agents section.
    pub(super) fn agents(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        vec![
            card(
                Group::new()
                    .title("Agents")
                    .description("Install one, then sign in."),
                self.agent_rows(),
            )
            .into_any_element(),
            card(Group::new().title("Chat"), self.chat_rows(window, cx)).into_any_element(),
            card(
                Group::new()
                    .title("Saved prompts")
                    .description("Type / in the chat to use one."),
                self.saved_prompts(window, cx),
            )
            .into_any_element(),
            self.claude_helpers_card(),
            self.browser_control_card(cx),
        ]
    }

    /// A row for each agent: how it stands, and what can be done, from
    /// installing it to signing in.
    fn agent_rows(&self) -> Vec<SettingRow> {
        self.ai_tools
            .agent_setups
            .iter()
            .map(|(kind, setup)| {
                let kind = *kind;
                let intent =
                    |id: &str, label: &'static str, icon: Option<IconName>, intent: Intent| {
                        let on_intent = self.on_intent.clone();
                        let mut button = Button::new(ElementId::Name(
                            format!("agent-{id}-{}", kind.id()).into(),
                        ))
                        .label(label)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded);
                        if let Some(icon) = icon {
                            button = button.icon(icon);
                        }
                        button.on_click(move |_, window, cx| on_intent(intent.clone(), window, cx))
                    };
                let signed_in = self
                    .ai_tools
                    .agent_signed_in
                    .iter()
                    .find(|(of, _)| *of == kind)
                    .map(|(_, signed_in)| *signed_in);
                let sign_in = (kind.signs_in() && signed_in != Some(true)).then(|| {
                    intent(
                        "sign-in",
                        "Sign in",
                        Some(IconName::User),
                        Intent::SignInAgent(kind),
                    )
                });
                let (status, controls, problem): (String, Vec<Button>, Option<String>) = match setup
                {
                    AgentSetup::Installed(version) => (
                        if signed_in == Some(true) {
                            format!("Version {version}. Signed in.")
                        } else {
                            format!("Version {version}.")
                        },
                        sign_in
                            .into_iter()
                            .chain([intent("remove", "Remove", None, Intent::RemoveAgent(kind))
                                .variant(ButtonVariant::Ghost)])
                            .collect(),
                        None,
                    ),
                    AgentSetup::SigningIn => (
                        "Finish signing in in your browser.".to_string(),
                        vec![
                            intent("stop-sign-in", "Cancel", None, Intent::StopSigningIn(kind))
                                .variant(ButtonVariant::Ghost),
                        ],
                        None,
                    ),
                    AgentSetup::Found => (
                        if signed_in == Some(true) {
                            "Installed. Signed in.".to_string()
                        } else {
                            "Installed.".to_string()
                        },
                        sign_in.into_iter().collect(),
                        None,
                    ),
                    AgentSetup::Missing => (
                        kind.install_note().to_string(),
                        vec![intent(
                            "install",
                            "Install",
                            Some(IconName::DownloadSimple),
                            Intent::InstallAgent(kind),
                        )],
                        None,
                    ),
                    AgentSetup::Installing {
                        received,
                        unpacking,
                    } => (
                        if *unpacking {
                            "Unpacking…".to_string()
                        } else {
                            format!("Downloading, {} MB…", received / 1_000_000)
                        },
                        vec![
                            intent(
                                "installing",
                                "Installing…",
                                None,
                                Intent::InstallAgent(kind),
                            )
                            .disabled(true),
                        ],
                        None,
                    ),
                    AgentSetup::Failed(why) => (
                        kind.install_note().to_string(),
                        vec![intent(
                            "install",
                            "Try again",
                            Some(IconName::ArrowClockwise),
                            Intent::InstallAgent(kind),
                        )],
                        Some(why.clone()),
                    ),
                };
                SettingRow::new(
                    kind.name(),
                    [kind.maker(), status.as_str()]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" "),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .children(controls),
                )
                .glyph(kind.logo())
                .problem(problem.or_else(|| {
                    self.ai_tools
                        .agent_problems
                        .iter()
                        .find(|(of, _)| *of == kind)
                        .map(|(_, why)| why.clone())
                }))
            })
            .collect()
    }

    /// The agent the chat runs: the one the user chose, installed or not,
    /// or the first installed.
    pub(super) fn chat_agent(&self) -> Option<AgentKind> {
        self.settings
            .chat_agent
            .as_deref()
            .and_then(AgentKind::of)
            .or_else(|| {
                self.ai_tools
                    .chat_agents
                    .iter()
                    .find(|(_, installed)| *installed)
                    .map(|(kind, _)| *kind)
            })
    }

    fn browser_control_card(&self, cx: &mut App) -> AnyElement {
        let on = self.settings.ai_control;
        let colors = cx.theme().colors();
        let switch = {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            Switch::new("ai-control", on).on_change(move |on, window, cx| {
                let mut changed = settings.clone();
                changed.ai_control = on;
                on_intent(Intent::ChangeSettings(changed), window, cx);
            })
        };
        let mut rows = vec![
            SettingRow::new(
                "Allow AI tools to control the browser",
                "Agents and MCP clients can open tabs, read pages, click and type. Each asks you first. Private tabs stay out of reach.",
                switch,
            )
            .problem(self.ai_tools.problem.clone().filter(|_| on)),
        ];
        if on {
            let kind = self.chat_agent().unwrap_or(AgentKind::ClaudeCode);
            let (how, line) =
                crate::agent::setup_line(kind, self.ai_tools.trying_profile.as_deref());
            let shown = line.clone();
            let copy = Button::new("copy-ai-setup")
                .label("Copy")
                .icon(IconName::Copy)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(line.clone()));
                });
            let setup = div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .w_full()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(tokens::SPACE_3))
                        .py(px(tokens::SPACE_2))
                        .rounded(px(tokens::RADIUS_CONTROL))
                        .bg(colors.inset)
                        .font_family(cx.theme().mono_family())
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink)
                        .child(shown),
                )
                .child(copy);
            rows.push(SettingRow::new(format!("Add to {}", kind.name()), how, setup).tall());
            rows.push(SettingRow::new(
                "Connected now",
                if self.ai_tools.connected.is_empty() {
                    "None.".to_string()
                } else {
                    self.ai_tools.connected.join(", ")
                },
                div(),
            ));
        }
        for client in self.settings.ai_clients() {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            let name = client.to_string();
            rows.push(SettingRow::new(
                crate::agent::display_name(client),
                "Allowed.",
                Button::new(gpui::ElementId::Name(format!("forget-ai-{client}").into()))
                    .label("Forget")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        let mut changed = settings.clone();
                        changed.set_ai_client_allowed(&name, false);
                        on_intent(Intent::ChangeSettings(changed), window, cx);
                    }),
            ));
        }
        card(
            Group::new()
                .title("Browser control")
                .description("For AI tools outside the browser."),
            rows,
        )
        .into_any_element()
    }

    /// The rows of the chat: its agent, its API key, its model.
    fn chat_rows(&self, window: &mut Window, cx: &mut App) -> Vec<SettingRow> {
        let store = self.ai_tools.chat_key.clone();
        let kept = store.is_kept();
        let with_key = self.settings.chat_with_key;
        let field = window.use_keyed_state("chat-api-key", cx, |window, cx| {
            TextField::new(window, cx)
                .placeholder("sk-ant-…")
                .masked(true)
        });
        let problem = window.use_keyed_state("chat-api-key-problem", cx, |_, _| None::<String>);
        let mut rows = vec![self.chat_agent_row(kept)];
        let key_row = if kept {
            let remove = {
                let (store, problem) = (store.clone(), problem.clone());
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    let said = store.forget().err();
                    problem.update(cx, |problem, cx| {
                        *problem = said;
                        cx.notify();
                    });
                    window.refresh();
                }
            };
            SettingRow::new(
                "API key",
                format!("Stored in {}.", kept_where()),
                Button::new("chat-api-key-remove")
                    .label("Remove")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(remove),
            )
        } else {
            let save = {
                let (store, field, problem) = (store.clone(), field.clone(), problem.clone());
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    let typed = field.read(cx).text().to_string();
                    let said = store.keep(&typed).err();
                    if said.is_none() {
                        field.update(cx, |field, cx| field.set_text("", cx));
                    }
                    problem.update(cx, |problem, cx| {
                        *problem = said;
                        cx.notify();
                    });
                    window.refresh();
                }
            };
            SettingRow::new(
                "API key",
                format!("Stored in {}.", kept_where()),
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(
                        div()
                            .w(px(220.))
                            .child(PasswordInput::new("chat-api-key-input", field.clone())),
                    )
                    .child(
                        Button::new("chat-api-key-save")
                            .label("Save")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(save),
                    )
                    .child({
                        let on_intent = self.on_intent.clone();
                        Button::new("chat-api-key-get")
                            .label("Get a key")
                            .icon(IconName::ArrowSquareOut)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(move |_, window, cx| {
                                on_intent(Intent::OpenInNewTab(API_KEYS.to_string()), window, cx);
                            })
                    }),
            )
            .tall()
        };
        rows.push(key_row.problem(problem.read(cx).clone()));
        if kept || with_key {
            let chosen = self.settings.chat_model.as_deref().unwrap_or(DEFAULT_MODEL);
            let selected = MODELS.iter().position(|(id, _)| *id == chosen).unwrap_or(0);
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            let select = MODELS
                .iter()
                .fold(
                    Select::new("chat-model", selected, px(SELECT_WIDTH)),
                    |select, (_, name)| select.option(*name),
                )
                .on_change(move |choice, window, cx| {
                    let mut changed = settings.clone();
                    changed.chat_model = MODELS
                        .get(choice)
                        .filter(|(id, _)| *id != DEFAULT_MODEL)
                        .map(|(id, _)| id.to_string());
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                });
            rows.push(SettingRow::new("Model", "Used with your API key.", select));
        }
        rows
    }

    /// The coding agent the chat runs: the first installed, or the one the
    /// user chose, with what to do when it isn't installed.
    /// What new chats go to: Automatic, an agent, or the Claude API with
    /// the key, one choice for all of them.
    fn chat_agent_row(&self, key_kept: bool) -> SettingRow {
        let agents = &self.ai_tools.chat_agents;
        let with_key = self.settings.chat_with_key;
        let chosen = self.settings.chat_agent.as_deref().and_then(AgentKind::of);
        let api = agents.len() + 1;
        let selected = if with_key {
            api
        } else {
            chosen
                .and_then(|chosen| agents.iter().position(|(kind, _)| *kind == chosen))
                .map_or(0, |at| at + 1)
        };
        let first = agents.iter().find(|(_, installed)| *installed);
        let automatic = match first {
            Some((kind, _)) => format!("Automatic ({})", kind.name()),
            None if key_kept => "Automatic (Claude API)".to_string(),
            None => "Automatic".to_string(),
        };
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let ids: Vec<AgentKind> = agents.iter().map(|(kind, _)| *kind).collect();
        let select = agents
            .iter()
            .fold(
                Select::new("chat-agent", selected, px(SELECT_WIDTH)).option(automatic),
                |select, (kind, installed)| {
                    select.option(if *installed {
                        kind.name().to_string()
                    } else {
                        format!("{} (not installed)", kind.name())
                    })
                },
            )
            .option(if key_kept {
                "Claude API".to_string()
            } else {
                "Claude API (no key)".to_string()
            })
            .on_change(move |choice, window, cx| {
                let mut changed = settings.clone();
                changed.chat_with_key = choice == api;
                changed.chat_agent = choice
                    .checked_sub(1)
                    .and_then(|at| ids.get(at))
                    .map(|kind| kind.id().to_string());
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
        let running = chosen.or(first.map(|(kind, _)| *kind));
        let installed = |kind: AgentKind| {
            agents
                .iter()
                .any(|(of, installed)| *of == kind && *installed)
        };
        let description = match running {
            _ if with_key && key_kept => {
                "New chats use the Anthropic API with your key, billed to your API account."
                    .to_string()
            }
            _ if with_key => "Save an API key below.".to_string(),
            Some(kind) if installed(kind) => format!(
                "New chats use {}. What you send goes to its maker.",
                kind.name()
            ),
            Some(kind) => kind.setup_steps().to_string(),
            None if key_kept => {
                "New chats use the Anthropic API with your key, billed to your API account."
                    .to_string()
            }
            None => "Install an agent above, or add an API key below.".to_string(),
        };
        SettingRow::new(
            "Default agent",
            description,
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(select),
        )
    }

    /// The prompts saved from the chat, each named anew or deleted here.
    fn saved_prompts(&self, window: &mut Window, cx: &mut App) -> Vec<SettingRow> {
        let prompts = self.settings.chat_prompts();
        let renaming: Entity<Option<usize>> =
            window.use_keyed_state("chat-prompt-renaming", cx, |_, _| None);
        let name_field = window.use_keyed_state("chat-prompt-name", cx, |window, cx| {
            TextField::new(window, cx).placeholder("Name")
        });
        if prompts.is_empty() {
            return vec![SettingRow::new(
                "None yet",
                "Save a sent message with the bookmark under it.",
                div(),
            )];
        }
        let renamed = *renaming.read(cx);
        let mut rows = Vec::new();
        for (at, prompt) in prompts.iter().enumerate() {
            let shown: String = prompt.text.chars().take(PROMPT_SHOWN).collect();
            let shown = if prompt.text.chars().count() > PROMPT_SHOWN {
                format!("{shown}…")
            } else {
                shown
            };
            let delete = {
                let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
                Button::new(ElementId::Name(format!("chat-prompt-delete-{at}").into()))
                    .label("Delete")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        let mut changed = settings.clone();
                        changed.remove_chat_prompt(at);
                        on_intent(Intent::ChangeSettings(changed), window, cx);
                    })
            };
            let controls = if renamed == Some(at) {
                let save = {
                    let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
                    let (field, renaming) = (name_field.clone(), renaming.clone());
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        let name = field.read(cx).text().to_string();
                        let mut changed = settings.clone();
                        changed.rename_chat_prompt(at, &name);
                        renaming.update(cx, |renaming, cx| {
                            *renaming = None;
                            cx.notify();
                        });
                        on_intent(Intent::ChangeSettings(changed), window, cx);
                    }
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(div().w(px(180.)).child(InputGroup::new(
                        ElementId::Name(format!("chat-prompt-name-{at}").into()),
                        name_field.clone(),
                    )))
                    .child(
                        Button::new(ElementId::Name(format!("chat-prompt-save-{at}").into()))
                            .label("Save")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(save),
                    )
            } else {
                let rename = {
                    let (field, renaming, name) =
                        (name_field.clone(), renaming.clone(), prompt.name.clone());
                    move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                        field.update(cx, |field, cx| {
                            field.set_text(name.clone(), cx);
                            field.select_all(cx);
                        });
                        window.focus(&field.read(cx).focus_handle(cx), cx);
                        renaming.update(cx, |renaming, cx| {
                            *renaming = Some(at);
                            cx.notify();
                        });
                    }
                };
                div().flex().items_center().gap(px(tokens::SPACE_1)).child(
                    Button::new(ElementId::Name(format!("chat-prompt-rename-{at}").into()))
                        .label("Rename")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(rename),
                )
            };
            rows.push(SettingRow::new(prompt.name.clone(), shown, controls.child(delete)).dense());
        }
        rows
    }
}
