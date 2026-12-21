//! The card of the settings about AI tools: whether they may control the
//! browser, the line that adds it to Claude Code, the clients connected or
//! allowed; and the chat's: the coding agent it runs, the API key it may
//! use instead, its model, and the prompts the user saved.

use super::{SELECT_WIDTH, SettingsPage, card, group::Group};
use crate::{
    chat::{AgentKind, ApiKeyStore, DEFAULT_MODEL, MODELS, kept_where},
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
    /// The line that adds the browser to Claude Code.
    pub setup: String,
    /// The clients connected now, by name.
    pub connected: Vec<String>,
    /// Why the browser couldn't listen for them.
    pub problem: Option<String>,
    /// Where the chat's API key is kept.
    pub chat_key: ApiKeyStore,
    /// The coding agents the chat can run, and whether each is installed.
    pub chat_agents: Vec<(AgentKind, bool)>,
}

/// The longest a saved prompt is shown in its row, in characters.
const PROMPT_SHOWN: usize = 120;

impl SettingsPage {
    pub(super) fn ai_tools_card(&self, window: &mut Window, cx: &mut App) -> AnyElement {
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
                "Claude Code, Claude Desktop and other MCP clients can open tabs, read pages, click and type. Each asks you first. Private tabs stay out of reach.",
                switch,
            )
            .problem(self.ai_tools.problem.clone().filter(|_| on)),
        ];
        if on {
            let line = self.ai_tools.setup.clone();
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
                        .child(self.ai_tools.setup.clone()),
                )
                .child(copy);
            rows.push(
                SettingRow::new(
                    "Add to Claude Code",
                    "Run this once in a terminal. For Claude Desktop, add the same command to its MCP servers.",
                    setup,
                )
                .tall(),
            );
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
                "Allowed. It doesn't ask again.",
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
        rows.extend(self.chat_rows(window, cx));
        card(
            Group::new()
                .title("Claude and AI tools")
                .description("Off unless you turn it on."),
            rows,
        )
        .into_any_element()
    }

    /// The rows of the chat: its API key, its model, the prompts saved.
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
        let mut rows = vec![self.chat_agent_row()];
        let switch = {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            Switch::new("chat-with-key", with_key).on_change(move |on, window, cx| {
                let mut changed = settings.clone();
                changed.chat_with_key = on;
                on_intent(Intent::ChangeSettings(changed), window, cx);
            })
        };
        rows.push(SettingRow::new(
            "Use an API key instead",
            "The chat runs on your coding agent when one is installed. With a key, messages and the pages you share go straight to Anthropic, billed to your API account.",
            switch,
        ));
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
                format!("Saved in {}. It never goes in your profile.", kept_where()),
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
                format!(
                    "From the Claude Console. Saved in {}, never in your profile.",
                    kept_where()
                ),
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
                    ),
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
            rows.push(SettingRow::new(
                "Model",
                "The model the chat uses with your API key.",
                select,
            ));
        }
        rows.extend(self.saved_prompts(window, cx));
        rows
    }

    /// The coding agent the chat runs: the first installed, or the one the
    /// user chose, with what to do when it isn't installed.
    fn chat_agent_row(&self) -> SettingRow {
        let agents = &self.ai_tools.chat_agents;
        let chosen = self.settings.chat_agent.as_deref().and_then(AgentKind::of);
        let selected = chosen
            .and_then(|chosen| agents.iter().position(|(kind, _)| *kind == chosen))
            .map_or(0, |at| at + 1);
        let first = agents.iter().find(|(_, installed)| *installed);
        let automatic = match first {
            Some((kind, _)) => format!("Automatic ({})", kind.name()),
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
            .on_change(move |choice, window, cx| {
                let mut changed = settings.clone();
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
            Some(kind) if installed(kind) => format!(
                "The chat runs {}, signed in as you. Messages and the pages you share go to its maker.",
                kind.name()
            ),
            Some(kind) => kind.setup_steps().to_string(),
            None => "None is installed. Install one, such as Claude Code, Gemini CLI or Cursor, and sign in once in a terminal.".to_string(),
        };
        let install = running.filter(|kind| !installed(*kind)).map(|kind| {
            let on_intent = self.on_intent.clone();
            Button::new("chat-agent-install")
                .label("Install")
                .icon(IconName::ArrowSquareOut)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, window, cx| {
                    on_intent(
                        Intent::OpenInNewTab(kind.install_url().to_string()),
                        window,
                        cx,
                    );
                })
        });
        SettingRow::new(
            "Chat agent",
            description,
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .children(install)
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
                "Saved prompts",
                "None yet. Save a message you sent in the chat, then type / to send it again.",
                div(),
            )];
        }
        let renamed = *renaming.read(cx);
        let mut rows = vec![SettingRow::new(
            "Saved prompts",
            "Type / in the chat to send one again.",
            div(),
        )];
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
