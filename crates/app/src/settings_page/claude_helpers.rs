//! The card of the helpers: what they ask, chosen apart from the chat (an
//! agent, or the API key), and a switch for each, off until the user turns
//! it on, with one line on what it sends.

use super::{SELECT_WIDTH, SettingsPage, card, group::Group};
use crate::{
    chat::{AgentKind, Way},
    helpers::model,
    setting_row::SettingRow,
    shell::Intent,
};
use browser_core::settings::{ClaudeHelpers, HELPERS_WITH_KEY};
use fndn::{Select, Switch};
use gpui::{AnyElement, IntoElement as _, px};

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
        let installed = |kind: AgentKind| {
            self.ai_tools
                .chat_agents
                .iter()
                .any(|(of, installed)| *of == kind && *installed)
        };
        let choice = self.settings.helpers_agent.as_deref();
        let key_kept = self.ai_tools.chat_key.is_kept();
        let way = model::way(choice, key_kept, installed);
        // Turned on with no way to a model, they do nothing: the card says
        // so where the switches are.
        let problem = (any_on && way.is_none()).then(|| match choice {
            Some(HELPERS_WITH_KEY) => "Add an API key in the Chat card above.".to_string(),
            Some(id) => AgentKind::of(id).map_or_else(
                || "Install a coding agent or add an API key above.".to_string(),
                |kind| kind.setup_steps().to_string(),
            ),
            None => "Install a coding agent or add an API key above.".to_string(),
        });
        let automatic = match model::way(None, key_kept, installed) {
            Some(Way::Agent(kind)) => format!("Automatic ({})", kind.name()),
            Some(Way::ApiKey) => "Automatic (API key)".to_string(),
            None => "Automatic".to_string(),
        };
        let selected = match choice {
            None => 0,
            Some(HELPERS_WITH_KEY) => AgentKind::ALL.len() + 1,
            Some(id) => AgentKind::ALL
                .iter()
                .position(|kind| kind.id() == id)
                .map_or(0, |at| at + 1),
        };
        let select = AgentKind::ALL
            .into_iter()
            .fold(
                Select::new("helpers-agent", selected, px(SELECT_WIDTH)).option(automatic),
                |select, kind| {
                    select.option(if installed(kind) {
                        kind.name().to_string()
                    } else {
                        format!("{} (not installed)", kind.name())
                    })
                },
            )
            .option("API key")
            .on_change({
                let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
                move |choice, window, cx| {
                    let mut changed = settings.clone();
                    changed.helpers_agent = match choice {
                        0 => None,
                        at => Some(
                            AgentKind::ALL
                                .get(at - 1)
                                .map_or(HELPERS_WITH_KEY.to_string(), |kind| kind.id().to_string()),
                        ),
                    };
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                }
            });
        // They answer in the background, often: a quick way serves them
        // best, and the key starts no program.
        let asks = match way {
            Some(Way::Agent(kind)) => format!(
                "Each question goes to {}, signed in as you, with no tool. A quick one works best: the API key, on Claude Haiku, answers fastest.",
                kind.name()
            ),
            Some(Way::ApiKey) => {
                "Each question goes to Claude Haiku with your API key, the quickest way.".to_string()
            }
            None => "Apart from the chat's. A quick one works best: the API key, on Claude Haiku, answers fastest.".to_string(),
        };
        let rows = vec![
            SettingRow::new("Agent", asks, select),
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
            .problem(problem),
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
                .description("Not in private tabs."),
            rows,
        )
        .into_any_element()
    }
}
