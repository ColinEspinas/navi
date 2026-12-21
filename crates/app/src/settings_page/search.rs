//! The search section of the settings: which engine is searched, for words
//! and for images, the engines the user added, and every other one with its
//! bang and what it can do.

use super::{Group, SELECT_WIDTH, SettingsPage, card, suggestions_hint};
use crate::{setting_row::SettingRow, shell::Intent, site_icons};
use browser_core::address::{self, EngineFrom, SearchEngine};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Select, Shape, Switch, Tag,
    TagSize, tokens,
};
use gpui::{
    AnyElement, App, Div, Image, IntoElement as _, ParentElement as _, Styled as _, div,
    prelude::FluentBuilder as _, px,
};
use std::{collections::HashMap, sync::Arc};

/// How wide the names and the bangs are, one under the other.
const NAME_WIDTH: f32 = 150.;
const BANG_WIDTH: f32 = 72.;
/// A row of an engine: that of its buttons, for those that have none too.
const ENGINE_HEIGHT: f32 = 28.;
/// The choice of no engine for images, when the one searched takes none.
const ASK: &str = "Ask each time";

/// The icons known of the sites that can be searched, by their site.
pub type EngineIcons = HashMap<String, Arc<Image>>;

/// What the choice of the engine for images says.
fn images_hint(chosen: &SearchEngine, for_images: Option<&Arc<SearchEngine>>) -> String {
    let name = &chosen.name;
    match (for_images, chosen.images().is_some()) {
        (Some(engine), _) => format!(
            "Paste or drop an image in the command bar to search it on {}.",
            engine.name
        ),
        (None, true) => {
            format!("Paste or drop an image in the command bar to search it on {name}.")
        }
        (None, false) => format!("{name} can't search by image. Pick an engine for images."),
    }
}

impl SettingsPage {
    /// Gives the icons of the sites that can be searched.
    pub fn engine_icons(mut self, icons: EngineIcons) -> Self {
        self.engine_icons = icons;
        self
    }

    pub(super) fn searching(&self, cx: &App) -> Vec<AnyElement> {
        let (own, others): (Vec<_>, Vec<_>) = self
            .search
            .listed()
            .partition(|(_, from)| **from == EngineFrom::User);
        let own_rows: Vec<_> = own
            .iter()
            .map(|(engine, from)| self.engine_row(engine, from, true, cx))
            .collect();
        let last = others.len().saturating_sub(1);
        let other_rows: Vec<_> = others
            .iter()
            .enumerate()
            .map(|(place, (engine, from))| self.engine_row(engine, from, place < last, cx))
            .collect();
        vec![
            card(Group::new().title("Search"), self.search_choices()),
            Group::new()
                .title("Your engines")
                .children(own_rows)
                .child(self.add_row(cx))
                .into_any_element(),
            Group::new()
                .title("Search engines")
                .description("Type a bang anywhere to search that site once: !w lighthouse")
                .children(other_rows)
                .into_any_element(),
        ]
    }

    /// The engine searched, the one for images, and the suggestions.
    fn search_choices(&self) -> Vec<SettingRow> {
        let suggest = self.change(|settings, on| settings.search_suggestions = on == 1);
        let chosen = self.search.chosen().clone();
        let offered = self.search.engines().to_vec();
        let place = |of: &SearchEngine, among: &[Arc<SearchEngine>]| {
            among.iter().position(|engine| **engine == *of)
        };
        let engines = offered
            .iter()
            .fold(
                Select::new(
                    "search-engine",
                    place(&chosen, &offered).unwrap_or(0),
                    px(SELECT_WIDTH),
                ),
                |select, engine| select.option(engine.name.clone()),
            )
            .on_change({
                let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
                move |choice, window, cx| {
                    let Some(chosen) = offered.get(choice) else {
                        return;
                    };
                    let mut changed = settings.clone();
                    changed.set_search_engine(chosen);
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                }
            });
        // The first choice follows the engine searched, or has the bar ask
        // when that one takes no image.
        let taking: Vec<_> = self
            .search
            .engines()
            .iter()
            .filter(|engine| engine.images().is_some())
            .cloned()
            .collect();
        let for_images = self.search.chosen_for_images();
        let unsettled = match chosen.images() {
            Some(_) => format!("Same ({})", chosen.name),
            None => ASK.to_string(),
        };
        let images = taking
            .iter()
            .fold(
                Select::new(
                    "image-search-engine",
                    for_images
                        .and_then(|engine| place(engine, &taking))
                        .map_or(0, |place| place + 1),
                    px(SELECT_WIDTH),
                )
                .option(unsettled),
                |select, engine| select.option(engine.name.clone()),
            )
            .on_change({
                let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
                let taking = taking.clone();
                move |choice, window, cx| {
                    let engine = choice.checked_sub(1).and_then(|place| taking.get(place));
                    let mut changed = settings.clone();
                    changed.set_image_search_engine(engine.map(|engine| &**engine));
                    on_intent(Intent::ChangeSettings(changed), window, cx);
                }
            });
        vec![
            SettingRow::new("Search engine", "Where the command bar searches.", engines),
            SettingRow::new("Search by image", images_hint(&chosen, for_images), images),
            SettingRow::new(
                "Search suggestions",
                suggestions_hint(&chosen),
                Switch::new("search-suggestions", self.settings.search_suggestions)
                    .on_change(move |on, window, cx| suggest(usize::from(on), window, cx)),
            ),
        ]
    }

    /// An engine: its icon, its name, its bang and what it can do, then who
    /// gives it, or the buttons of one of the user's.
    fn engine_row(
        &self,
        engine: &SearchEngine,
        from: &EngineFrom,
        divided: bool,
        cx: &App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let icon = self
            .engine_icons
            .get(address::site_of(engine.template()))
            .cloned();
        let tag = |label: &'static str| Tag::new(label).size(TagSize::Sm);
        let button = |what: &'static str, label: &'static str| {
            Button::new(gpui::SharedString::from(format!("{what}-{}", engine.bang)))
                .label(label)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
        };
        let end = match from {
            EngineFrom::Browser => None,
            EngineFrom::Mod(name) => Some(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_3)
                    .child(format!("From the mod {name}"))
                    .into_any_element(),
            ),
            EngineFrom::User => {
                let (edit, remove) = (self.on_intent.clone(), self.on_intent.clone());
                let (edited, removed) = (engine.bang.clone(), engine.bang.clone());
                Some(
                    div()
                        .flex()
                        .flex_none()
                        .gap(px(tokens::SPACE_1))
                        .child(
                            button("edit-engine", "Edit").on_click(move |_, window, cx| {
                                edit(Intent::EditEngine(Some(edited.clone())), window, cx)
                            }),
                        )
                        .child(
                            button("remove-engine", "Remove").on_click(move |_, window, cx| {
                                remove(Intent::RemoveEngine(removed.clone()), window, cx)
                            }),
                        )
                        .into_any_element(),
                )
            }
        };
        let row = div()
            .flex()
            .items_center()
            .min_h(px(ENGINE_HEIGHT))
            .gap(px(tokens::SPACE_3))
            .child(site_icons::mark(icon, 16., cx))
            .child(
                div()
                    .flex_none()
                    .w(px(NAME_WIDTH))
                    .truncate()
                    .child(engine.name.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .w(px(BANG_WIDTH))
                    .truncate()
                    .font_family(cx.theme().mono_family())
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(format!("!{}", engine.bang)),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(6.))
                    .when(engine.suggests(), |tags| tags.child(tag("Suggestions")))
                    .when(engine.images().is_some(), |tags| tags.child(tag("Images"))),
            )
            .children(end);
        line(row, divided, cx)
    }

    /// The end of the user's engines: how to add one.
    fn add_row(&self, cx: &App) -> AnyElement {
        let on_intent = self.on_intent.clone();
        let row = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_3))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(cx.theme().colors().ink_2)
                    .child("Add any site with a search page."),
            )
            .child(
                Button::new("add-engine")
                    .icon(IconName::Plus)
                    .label("Add engine")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| on_intent(Intent::EditEngine(None), window, cx)),
            );
        line(row, false, cx)
    }
}

/// A row of an engine in its card, as dense as a table's.
fn line(row: Div, divided: bool, cx: &App) -> AnyElement {
    div()
        .px(px(tokens::SPACE_3))
        .py(px(tokens::SPACE_2))
        .when(divided, |line| {
            line.border_b_1()
                .border_color(cx.theme().colors().line_soft)
        })
        .child(row)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::mods::Mods;

    #[test]
    fn the_choice_for_images_says_where_they_go() {
        let search = Mods::shipped().search("ddg");
        let engine = |bang: &str| search.with_bang(bang).expect("an engine").clone();
        let (duck, google) = (engine("ddg"), engine("g"));
        assert!(images_hint(&duck, None).starts_with("DuckDuckGo can't search by image."));
        assert!(images_hint(&duck, Some(&google)).ends_with("on Google."));
        assert!(images_hint(&google, None).ends_with("on Google."));
    }
}
