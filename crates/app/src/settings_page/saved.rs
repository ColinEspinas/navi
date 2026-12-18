//! The card of the settings that leads to what the browser keeps to fill
//! forms: the saved passwords, and the saved addresses and cards. Each has
//! a page of its own, where its switches are.

use super::{SettingsPage, card, group::Group};
use crate::{setting_row::SettingRow, shell::Intent};
use browser_core::Command;
use fndn::{Button, ButtonSize, Shape};
use gpui::AnyElement;

impl SettingsPage {
    pub(super) fn passwords_and_autofill(&self) -> AnyElement {
        let open = |id: &'static str, command: Command| {
            let on_intent = self.on_intent.clone();
            Button::new(id)
                .label("Open")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, window, cx| on_intent(Intent::Run(command), window, cx))
        };
        card(
            Group::new().title("Passwords and autofill"),
            vec![
                SettingRow::new(
                    "Passwords",
                    "Saved logins, and the password managers read.",
                    open("open-passwords", Command::ShowPasswords),
                ),
                SettingRow::new(
                    "Addresses and cards",
                    "Fills checkout forms. Card numbers stay hidden.",
                    open("open-autofill", Command::ShowAutofill),
                ),
            ],
        )
    }
}
