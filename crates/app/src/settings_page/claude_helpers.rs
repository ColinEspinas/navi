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
use gpui::{AnyElement, IntoElement as _, ParentElement as _, div, px};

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
        let problem =
            (any_on && way.is_none()).then_some("Install an agent or add an API key above.");
        // Only what is set up is offered.
        let mut ways: Vec<Way> = AgentKind::ALL
            .into_iter()
            .filter(|kind| installed(*kind))
            .map(Way::Agent)
            .collect();
        if key_kept {
            ways.push(Way::ApiKey);
        }
        let selected = way
            .and_then(|way| ways.iter().position(|of| *of == way))
            .unwrap_or(0);
        let select = (!ways.is_empty()).then(|| {
            let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
            ways.iter()
                .fold(
                    Select::new("helpers-agent", selected, px(SELECT_WIDTH)),
                    |select, way| select.option(way.name()),
                )
                .on_change({
                    let ways = ways.clone();
                    move |choice, window, cx| {
                        let Some(way) = ways.get(choice) else {
                            return;
                        };
                        let mut changed = settings.clone();
                        changed.helpers_agent = Some(match way {
                            Way::Agent(kind) => kind.id().to_string(),
                            Way::ApiKey => HELPERS_WITH_KEY.to_string(),
                        });
                        on_intent(Intent::ChangeSettings(changed), window, cx);
                    }
                })
        });
        // They answer in the background, often: a quick way serves them
        // best, and the key starts no program.
        let asks = match way {
            Some(Way::Agent(kind)) => format!(
                "Questions go to {}, with no tools. Pick a fast one: an API key with Claude Haiku is fastest.",
                kind.name()
            ),
            Some(Way::ApiKey) => {
                "Questions go to the Claude API, on Claude Haiku: the fastest.".to_string()
            }
            None => "Pick a fast one: an API key with Claude Haiku is fastest.".to_string(),
        };
        let rows = vec![
            SettingRow::new("Agent", asks, div().children(select)),
            SettingRow::new(
                "Tidy tab titles",
                "Shortens long tab titles. Sends titles and sites.",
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
                "Suggests clear names for files like IMG_2381.pdf. Sends the file name, page title and site.",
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
                "Adds Summarize to peeks. Sends the page text when you press it.",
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
