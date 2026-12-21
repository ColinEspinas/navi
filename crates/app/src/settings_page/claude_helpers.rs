//! The card of the helpers: what they ask, chosen apart from the chat (an
//! agent, or the API key), and a switch for each, off until the user turns
//! it on, with one line on what it sends.

use super::{SELECT_WIDTH, SettingsPage, card, group::Group};
use crate::{
    chat::{self, AgentKind, Way},
    helpers::model,
    setting_row::SettingRow,
    shell::Intent,
};
use browser_core::settings::{ClaudeHelpers, HELPERS_WITH_KEY};
use fndn::{Button, ButtonSize, IconName, Select, Shape, Spinner, Switch};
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
        let problem = (any_on && way.is_none())
            .then_some("Install an agent or add an API key above to use helpers.");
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
        let asks = "Runs the helpers below, in the background.";
        let model_row = self.helpers_model_row(way);
        let rows = vec![
            SettingRow::new("Agent", asks, div().children(select)),
            SettingRow::new(
                "Tidy tab titles",
                "Shortens long tab titles. Sends tab titles and sites to the agent.",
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
                "Suggests clearer names for files like IMG_2381.pdf. Sends the file name, page title and site.",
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
                "Adds a Summarize button to peeks. Sends the page text when you use it.",
                switch(
                    "helper-summaries",
                    helpers.summarize_links,
                    |helpers, on| {
                        helpers.summarize_links = on;
                    },
                ),
            ),
        ];
        let mut rows = rows;
        if let Some(model_row) = model_row {
            rows.insert(1, model_row);
        }
        card(
            // The header holds a short line beside the title: the rows say
            // what each helper sends.
            Group::new()
                .title("Helpers")
                .description("Small tasks the agent does for you. Never in private tabs."),
            rows,
        )
        .into_any_element()
    }

    /// The model the helpers ask for, among those `way` offers: the API's,
    /// or the agent's, once known. None when they aren't known yet.
    fn helpers_model_row(&self, way: Option<Way>) -> Option<SettingRow> {
        let (key, choices, offered_current) = match way? {
            Way::ApiKey => (
                HELPERS_WITH_KEY.to_string(),
                chat::MODELS
                    .iter()
                    .map(|(id, name)| (id.to_string(), name.to_string()))
                    .collect::<Vec<_>>(),
                chat::QUICK_MODEL.to_string(),
            ),
            Way::Agent(kind) => {
                let Some((_, models)) = self
                    .ai_tools
                    .agent_models
                    .iter()
                    .find(|(of, _)| *of == kind)
                else {
                    return self.ai_tools.finding_models.contains(&kind).then(|| {
                        SettingRow::new(
                            "Model",
                            format!("Loading {}'s models…", kind.name()),
                            Spinner::new("helpers-model-finding"),
                        )
                    });
                };
                let models = match models {
                    chat::Models::Offered(models) => models,
                    chat::Models::NoChoice => {
                        return Some(SettingRow::new(
                            "Model",
                            format!(
                                "{} doesn't offer a choice of model. Helpers use its default.",
                                kind.name()
                            ),
                            div(),
                        ));
                    }
                    chat::Models::Failed => {
                        let on_intent = self.on_intent.clone();
                        return Some(SettingRow::new(
                            "Model",
                            format!("Couldn't load {}'s models.", kind.name()),
                            Button::new("helpers-model-retry")
                                .label("Try again")
                                .icon(IconName::ArrowClockwise)
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(move |_, window, cx| {
                                    on_intent(Intent::FindModels(kind), window, cx)
                                }),
                        ));
                    }
                };
                (
                    kind.id().to_string(),
                    models.choices.clone(),
                    chat::quickest(&models.choices).unwrap_or_else(|| models.current.clone()),
                )
            }
        };
        if choices.is_empty() {
            return None;
        }
        let current = self
            .settings
            .helpers_models
            .get(&key)
            .filter(|chosen| choices.iter().any(|(value, _)| value == *chosen))
            .cloned()
            .unwrap_or(offered_current);
        let names = chat::without_shared_prefix(choices.iter().map(|(_, name)| name.as_str()));
        let selected = choices
            .iter()
            .position(|(value, _)| *value == current)
            .unwrap_or(0);
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let select = names
            .into_iter()
            .fold(
                Select::new("helpers-model", selected, px(SELECT_WIDTH)),
                |select, name| select.option(name),
            )
            .on_change(move |choice, window, cx| {
                let Some((value, _)) = choices.get(choice) else {
                    return;
                };
                let mut changed = settings.clone();
                changed.helpers_models.insert(key.clone(), value.clone());
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
        Some(SettingRow::new(
            "Model",
            "The model helpers ask. A fast one, such as Haiku, keeps them quick.",
            select,
        ))
    }
}
