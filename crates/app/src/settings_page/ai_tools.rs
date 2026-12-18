//! The card of the settings about AI tools: whether they may control the
//! browser, the line that adds it to Claude Code, and the clients
//! connected or allowed.

use super::{SettingsPage, card, group::Group};
use crate::{setting_row::SettingRow, shell::Intent};
use fndn::{ActiveTheme as _, Button, ButtonSize, IconName, Shape, Switch, tokens};
use gpui::{AnyElement, App, ClipboardItem, IntoElement, ParentElement as _, Styled as _, div, px};

/// What the card says of the AI tools, as the browser has them now.
#[derive(Clone, Debug, Default)]
pub struct AiTools {
    /// The line that adds the browser to Claude Code.
    pub setup: String,
    /// The clients connected now, by name.
    pub connected: Vec<String>,
    /// Why the browser couldn't listen for them.
    pub problem: Option<String>,
}

impl SettingsPage {
    pub(super) fn ai_tools_card(&self, cx: &App) -> AnyElement {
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
        card(
            Group::new()
                .title("Claude and AI tools")
                .description("Off unless you turn it on."),
            rows,
        )
        .into_any_element()
    }
}
