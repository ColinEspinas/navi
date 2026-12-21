//! The card of the helpers: a switch for each, off until the user turns
//! it on, and one line on what it sends to the chat's agent.

use super::{SettingsPage, card, group::Group};
use crate::{chat, setting_row::SettingRow, shell::Intent};
use browser_core::settings::ClaudeHelpers;
use fndn::Switch;
use gpui::{AnyElement, IntoElement as _};

impl SettingsPage {
    pub(super) fn claude_helpers_card(&self) -> AnyElement {
        let helpers = self.settings.claude_helpers;
        let switch = |id: &'static str, on: bool, set: fn(&mut ClaudeHelpers, bool)| {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            Switch::new(id, on).on_change(move |on, window, cx| {
                let mut changed = settings.clone();
                set(&mut changed.claude_helpers, on);
                on_intent(Intent::ChangeSettings(changed), window, cx);
            })
        };
        let any_on = helpers.tidy_tab_titles || helpers.name_downloads || helpers.summarize_links;
        // Turned on with no way to a model, they do nothing: the card says
        // so where the switches are.
        let no_way = any_on
            && chat::way(
                self.settings.chat_with_key,
                self.ai_tools.chat_key.is_kept(),
                self.installed_chat_agent(),
            )
            .is_none();
        let rows = vec![
            SettingRow::new(
                "Tidy tab titles",
                "Gives tabs with long titles a short name. Sends their titles and sites.",
                switch(
                    "helper-tab-titles",
                    helpers.tidy_tab_titles,
                    |helpers, on| {
                        helpers.tidy_tab_titles = on;
                    },
                ),
            )
            .problem(no_way.then_some("Install a coding agent or add an API key above.")),
            SettingRow::new(
                "Tidy download names",
                "Offers a clear name for files like IMG_2381.pdf. Sends the file name and its page's title and site.",
                switch(
                    "helper-download-names",
                    helpers.name_downloads,
                    |helpers, on| {
                        helpers.name_downloads = on;
                    },
                ),
            ),
            SettingRow::new(
                "Summarize links",
                "Adds Summarize to peeks. Sends the peeked page's text when you press it.",
                switch(
                    "helper-summaries",
                    helpers.summarize_links,
                    |helpers, on| {
                        helpers.summarize_links = on;
                    },
                ),
            ),
        ];
        card(
            // The header holds a short line beside the title: the rows say
            // what each helper sends.
            Group::new()
                .title("Helpers")
                .description(match self.installed_chat_agent() {
                    Some(kind) if !self.settings.chat_with_key => {
                        format!(
                            "Ask {}, as the chat does. Not in private tabs.",
                            kind.name()
                        )
                    }
                    _ => "Ask the chat's agent or your API key. Not in private tabs.".to_string(),
                }),
            rows,
        )
        .into_any_element()
    }
}
