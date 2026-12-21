//! The Agents section of the settings: the chat's card (the coding agent
//! it runs, the API key it may use instead, its model), the prompts the
//! user saved, the helpers (see [`super::claude_helpers`]), and the
//! control of the browser by AI tools outside it: whether they may, the
//! line that adds it to the chat's agent, the clients connected or
//! allowed.

use super::{SELECT_WIDTH, SettingsPage, card, group::Group};
use crate::{
    chat::{AgentKind, AgentSetup, ApiKeyStore, Way, kept_where, way_among},
    setting_row::SettingRow,
    shell::Intent,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, EmptyState, EmptyStateSize, Icon,
    IconName, InputGroup, PasswordInput, Select, Shape, Spinner, Switch, TextField, tokens,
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
    /// The models each agent offers, where they are known.
    /// `None` for an agent that offers no choice.
    pub agent_models: Vec<(AgentKind, Option<crate::chat::ConfigOption>)>,
    /// The agents whose models are being found out.
    pub finding_models: Vec<AgentKind>,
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

/// How one thing of an agent stands, in its status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// Done: a green check.
    Done,
    /// Needs the user: an orange mark.
    Warn,
    /// Not there: quiet words alone.
    Missing,
    /// Under way: a spinner.
    Busy,
}

/// A status line: each thing with its mark, side by side.
fn marks_line(id: &str, marks: Vec<(Mark, String)>, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(tokens::SPACE_3))
        .gap_y(px(2.))
        .text_size(px(tokens::TEXT_SM))
        .children(marks.into_iter().enumerate().map(|(at, (mark, words))| {
            let (icon, ink): (Option<AnyElement>, _) = match mark {
                Mark::Done => (
                    Some(
                        Icon::new(IconName::CheckCircle)
                            .size(px(14.))
                            .color(colors.green)
                            .into_any_element(),
                    ),
                    colors.ink_2,
                ),
                Mark::Warn => (
                    Some(
                        Icon::new(IconName::WarningCircle)
                            .size(px(14.))
                            .color(colors.orange)
                            .into_any_element(),
                    ),
                    colors.ink_2,
                ),
                Mark::Busy => (
                    Some(
                        Spinner::new(ElementId::Name(format!("{id}-busy-{at}").into()))
                            .into_any_element(),
                    ),
                    colors.ink_2,
                ),
                Mark::Missing => (None, colors.ink_3),
            };
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_1))
                .text_color(ink)
                .children(icon)
                .child(words)
        }))
        .into_any_element()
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
                    .description("Install the agents you want to chat with, then sign in."),
                {
                    let mut rows = self.agent_rows(cx);
                    rows.push(self.api_key_row(window, cx));
                    rows
                },
            )
            .into_any_element(),
            card(Group::new().title("Chat"), vec![self.chat_agent_row()]).into_any_element(),
            self.claude_helpers_card(),
            self.browser_control_card(cx),
            self.saved_prompts_card(window, cx),
        ]
    }

    /// A row for each agent: how it stands, in marks (installed, signed
    /// in), and what can be done now, from installing it to signing in.
    fn agent_rows(&self, cx: &App) -> Vec<SettingRow> {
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
                let remove = || {
                    intent("remove", "Remove", None, Intent::RemoveAgent(kind))
                        .variant(ButtonVariant::Ghost)
                };
                let signed_mark = match signed_in {
                    Some(true) => Some((Mark::Done, "Signed in".to_string())),
                    Some(false) => Some((Mark::Warn, "Not signed in".to_string())),
                    None => None,
                };
                let installed = (Mark::Done, "Installed".to_string());
                let (marks, controls, problem): (Vec<(Mark, String)>, Vec<Button>, Option<String>) =
                    match setup {
                        AgentSetup::Installed(_) => (
                            std::iter::once(installed).chain(signed_mark).collect(),
                            sign_in.into_iter().chain([remove()]).collect(),
                            None,
                        ),
                        AgentSetup::Found => (
                            std::iter::once(installed).chain(signed_mark).collect(),
                            sign_in.into_iter().collect(),
                            None,
                        ),
                        AgentSetup::SigningIn => (
                            vec![
                                installed,
                                (Mark::Busy, "Finish signing in in your browser".to_string()),
                            ],
                            vec![
                                intent("stop-sign-in", "Cancel", None, Intent::StopSigningIn(kind))
                                    .variant(ButtonVariant::Ghost),
                            ],
                            None,
                        ),
                        AgentSetup::Missing => (
                            std::iter::once((Mark::Missing, "Not installed".to_string()))
                                .chain(
                                    (!kind.install_note().is_empty())
                                        .then(|| (Mark::Missing, kind.install_note().to_string())),
                                )
                                .collect(),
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
                            vec![(
                                Mark::Busy,
                                if *unpacking {
                                    "Installing".to_string()
                                } else {
                                    format!("Downloading, {} MB", received / 1_000_000)
                                },
                            )],
                            Vec::new(),
                            None,
                        ),
                        AgentSetup::Failed(why) => (
                            vec![(Mark::Missing, "Not installed".to_string())],
                            vec![intent(
                                "install",
                                "Try again",
                                Some(IconName::ArrowClockwise),
                                Intent::InstallAgent(kind),
                            )],
                            Some(why.clone()),
                        ),
                    };
                SettingRow::named(
                    kind.name(),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .children(controls),
                )
                .glyph(kind.logo())
                .detail(marks_line(&format!("agent-{}", kind.id()), marks, cx))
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
                "Apps like Claude Desktop can open tabs, read pages, click and type. Each one asks you first, and private tabs stay off limits.",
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
                "Connected apps",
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
                "Allowed without asking.",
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
                .description("Let AI apps outside the browser use it."),
            rows,
        )
        .into_any_element()
    }

    /// The Claude API, set up as the agents are: the key saved, or the
    /// field to save one, and where to get one.
    fn api_key_row(&self, window: &mut Window, cx: &mut App) -> SettingRow {
        let store = self.ai_tools.chat_key.clone();
        let kept = store.is_kept();
        let field = window.use_keyed_state("chat-api-key", cx, |window, cx| {
            TextField::new(window, cx)
                .placeholder("sk-ant-…")
                .masked(true)
        });
        let problem = window.use_keyed_state("chat-api-key-problem", cx, |_, _| None::<String>);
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
            SettingRow::named(
                "Claude API",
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
            SettingRow::named(
                "Claude API",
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
        let marks = if kept {
            vec![(Mark::Done, format!("Key saved in {}", kept_where()))]
        } else {
            vec![
                (Mark::Missing, "Not set up".to_string()),
                (
                    Mark::Missing,
                    "Billed to your Anthropic API account".to_string(),
                ),
            ]
        };
        key_row
            .detail(marks_line("claude-api", marks, cx))
            .glyph(AgentKind::ClaudeCode.logo())
            .problem(problem.read(cx).clone())
    }

    /// What new chats go to, among what is set up: the agents installed,
    /// and the Claude API once its key is saved. With no choice, or one no
    /// longer set up, the first set up.
    fn chat_agent_row(&self) -> SettingRow {
        let mut ways: Vec<Way> = self
            .ai_tools
            .chat_agents
            .iter()
            .filter(|(_, installed)| *installed)
            .map(|(kind, _)| Way::Agent(*kind))
            .collect();
        if self.ai_tools.chat_key.is_kept() {
            ways.push(Way::ApiKey);
        }
        let default = if self.settings.chat_with_key {
            Some(Way::ApiKey)
        } else {
            self.settings
                .chat_agent
                .as_deref()
                .and_then(AgentKind::of)
                .map(Way::Agent)
        };
        let Some(current) = way_among(None, default, &ways) else {
            return SettingRow::new(
                "Default agent",
                "Install an agent or add an API key above to choose one.",
                div(),
            );
        };
        let selected = ways.iter().position(|way| *way == current).unwrap_or(0);
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let select = ways
            .iter()
            .fold(
                Select::new("chat-agent", selected, px(SELECT_WIDTH)),
                |select, way| select.option(way.name()),
            )
            .on_change({
                let ways = ways.clone();
                move |choice, window, cx| {
                    let Some(way) = ways.get(choice) else {
                        return;
                    };
                    let mut changed = settings.clone();
                    match way {
                        Way::Agent(kind) => {
                            changed.chat_with_key = false;
                            changed.chat_agent = Some(kind.id().to_string());
                        }
                        Way::ApiKey => changed.chat_with_key = true,
                    }
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                }
            });
        let description = "New chats start with this agent. You can switch agents in any chat.";
        SettingRow::new("Default agent", description, select)
    }

    /// The prompts saved from the chat, or fndn's empty state that says
    /// how to save one.
    fn saved_prompts_card(&self, window: &mut Window, cx: &mut App) -> AnyElement {
        let rows = self.saved_prompts(window, cx);
        if rows.is_empty() {
            return Group::new()
                .title("Saved prompts")
                .child(
                    div().py(px(tokens::SPACE_5)).child(
                        EmptyState::new("No saved prompts")
                            .hint("Save a message from a chat with the bookmark below it, then type / to reuse it.")
                            .icon(IconName::BookmarkSimple)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element();
        }
        card(
            Group::new()
                .title("Saved prompts")
                .description("Type / in a chat to reuse one."),
            rows,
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
            return Vec::new();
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
