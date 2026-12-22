//! The search section of the settings: which engine is searched, for words
//! and for images, and every engine there is, the user's own first, with its
//! bang and what it can do.

use super::{Group, SELECT_WIDTH, SettingsPage, card, suggestions_hint};
use crate::{setting_row::SettingRow, shell::Intent, site_icons};
use browser_core::address::{self, EngineFrom, SearchEngine};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Menu, MenuItem, Select, Shape,
    Switch, Tag, TagSize, tokens,
};
use gpui::{
    AnyElement, App, FontWeight, Image, IntoElement as _, ParentElement as _, SharedString,
    Styled as _, div, prelude::FluentBuilder as _, px,
};
use std::{collections::HashMap, sync::Arc};

/// The row of an engine, the same with a menu and without.
const ENGINE_HEIGHT: f32 = 44.;
/// The least room of a bang, so that the menus are one under the other.
const BANG_WIDTH: f32 = 64.;
/// The mark of an engine: its icon, or a tile with its first letter.
const MARK: f32 = 20.;
const ICON: f32 = 16.;
/// The choice of no engine for images: the default one, or, when that one
/// takes none, none before the user is asked.
const SAME: &str = "Same as default";
const ASK: &str = "Ask each time";

/// The icons known of the sites that can be searched, by their site.
pub type EngineIcons = HashMap<String, Arc<Image>>;

/// What the choice of the engine for images says.
fn images_hint(chosen: &SearchEngine, for_images: Option<&Arc<SearchEngine>>) -> String {
    if for_images.is_none() && chosen.images().is_none() {
        return format!(
            "{} can't search by image. Pick an engine for images.",
            chosen.name
        );
    }
    "Used when you paste or drop an image in the command bar.".into()
}

/// How bangs work, with one as the list writes them.
fn bangs_hint(cx: &App) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(tokens::SPACE_1))
        .child("Type a bang to search a site once, like")
        .child(
            div()
                .font_family(cx.theme().mono_family())
                .text_size(px(tokens::TEXT_XS))
                .child("!w lighthouse"),
        )
        .into_any_element()
}

/// Where an engine goes in the list: the user's own first, those of mods
/// last.
fn rank(from: &EngineFrom) -> u8 {
    match from {
        EngineFrom::User => 0,
        EngineFrom::Browser => 1,
        EngineFrom::Mod(_) => 2,
    }
}

/// What an engine can do beside searching, and the mod that gives it, in a
/// few quiet words.
fn about(engine: &SearchEngine, from: &EngineFrom) -> Option<String> {
    let does = match (engine.suggests(), engine.images().is_some()) {
        (true, true) => Some("Suggestions, images".to_string()),
        (true, false) => Some("Suggestions".to_string()),
        (false, true) => Some("Images".to_string()),
        (false, false) => None,
    };
    let given = match from {
        EngineFrom::Mod(name) => Some(format!("From {name}")),
        EngineFrom::Browser | EngineFrom::User => None,
    };
    let words: Vec<_> = does.into_iter().chain(given).collect();
    (!words.is_empty()).then(|| words.join(" · "))
}

impl SettingsPage {
    /// Gives the icons of the sites that can be searched.
    pub fn engine_icons(mut self, icons: EngineIcons) -> Self {
        self.engine_icons = icons;
        self
    }

    pub(super) fn searching(&self, cx: &App) -> Vec<AnyElement> {
        let mut listed: Vec<_> = self.search.listed().collect();
        // Stable: each kind keeps its own order.
        listed.sort_by_key(|(_, from)| rank(from));
        let last = listed.len().saturating_sub(1);
        let rows: Vec<_> = listed
            .iter()
            .enumerate()
            .map(|(place, (engine, from))| self.engine_row(engine, from, place < last, cx))
            .collect();
        let on_intent = self.on_intent.clone();
        let add = Button::new("add-engine")
            .icon(IconName::Plus)
            .label("Add engine")
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
            .on_click(move |_, window, cx| on_intent(Intent::EditEngine(None), window, cx));
        vec![
            card(Group::new().title("Search"), self.search_choices()),
            Group::new()
                .title("Engines")
                .description(bangs_hint(cx))
                .action(add)
                .children(rows)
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
            Some(_) => SAME,
            None => ASK,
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
            SettingRow::new(
                "Default engine",
                "Used when you search without a bang.",
                engines,
            ),
            SettingRow::new(
                "Default for images",
                images_hint(&chosen, for_images),
                images,
            ),
            SettingRow::new(
                "Suggestions",
                suggestions_hint(&chosen),
                Switch::new("search-suggestions", self.settings.search_suggestions)
                    .on_change(move |on, window, cx| suggest(usize::from(on), window, cx)),
            ),
        ]
    }

    /// An engine: its mark, its name, whether it is the default, what it can
    /// do, and its bang at the end. One of the user's has a menu too.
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
        let default = if *engine == **self.search.chosen() {
            Some("Default")
        } else if self
            .search
            .chosen_for_images()
            .is_some_and(|for_images| **for_images == *engine)
        {
            Some("Default for images")
        } else {
            None
        };
        div()
            .flex()
            .items_center()
            .h(px(ENGINE_HEIGHT))
            .px(px(tokens::SPACE_3))
            .gap(px(10.))
            .when(divided, |row| {
                row.border_b_1().border_color(colors.line_soft)
            })
            .child(mark(icon, &engine.name, cx))
            .child(div().min_w_0().truncate().child(engine.name.clone()))
            .children(default.map(|words| Tag::new(words).size(TagSize::Sm)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_3)
                    .children(about(engine, from)),
            )
            .when(*from == EngineFrom::User, |row| {
                row.child(self.engine_menu(engine))
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .justify_end()
                    .min_w(px(BANG_WIDTH))
                    .font_family(cx.theme().mono_family())
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(format!("!{}", engine.bang)),
            )
            .into_any_element()
    }

    /// The menu of one of the user's engines, on a quiet button.
    fn engine_menu(&self, engine: &SearchEngine) -> Menu {
        let name = |part: &str| SharedString::from(format!("{part}-{}", engine.bang));
        Menu::new(
            name("engine-menu"),
            Button::new(name("engine-more"))
                .icon(IconName::DotsThree)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .muted(),
        )
        .item(MenuItem::new("Edit").icon(Some(IconName::PencilSimple)))
        .item(
            MenuItem::new("Remove")
                .icon(Some(IconName::Trash))
                .danger(true),
        )
        .on_choose({
            let (on_intent, bang) = (self.on_intent.clone(), engine.bang.clone());
            move |action, window, cx| {
                let intent = match action {
                    0 => Intent::EditEngine(Some(bang.clone())),
                    _ => Intent::RemoveEngine(bang.clone()),
                };
                on_intent(intent, window, cx);
            }
        })
    }
}

/// The icon of an engine, or, until its site was visited, a tile with the
/// first letter of its name: a list of globes would tell none from another.
fn mark(icon: Option<Arc<Image>>, name: &str, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let place = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(MARK));
    match icon {
        Some(icon) => place.child(site_icons::mark(Some(icon), ICON, cx)),
        None => place
            .rounded(px(5.))
            .bg(colors.hover_2)
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(colors.ink_2)
            .children(
                name.chars()
                    .next()
                    .map(|first| first.to_uppercase().to_string()),
            ),
    }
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
        let used = "Used when you paste or drop an image in the command bar.";
        assert_eq!(images_hint(&duck, Some(&google)), used);
        assert_eq!(images_hint(&google, None), used);
    }

    #[test]
    fn an_engine_says_what_it_can_do_and_the_mod_it_is_from() {
        let search = Mods::shipped().search("ddg");
        let engine = |bang: &str| search.with_bang(bang).expect("an engine").clone();
        let ours = EngineFrom::Browser;
        assert_eq!(
            about(&engine("g"), &ours).as_deref(),
            Some("Suggestions, images")
        );
        assert_eq!(about(&engine("w"), &ours).as_deref(), Some("Suggestions"));
        assert_eq!(about(&engine("gh"), &ours), None);
        let kit = EngineFrom::Mod("Design kit".into());
        assert_eq!(
            about(&engine("w"), &kit).as_deref(),
            Some("Suggestions · From Design kit")
        );
        assert_eq!(
            about(&engine("gh"), &kit).as_deref(),
            Some("From Design kit")
        );
        assert!(rank(&EngineFrom::User) < rank(&ours) && rank(&ours) < rank(&kit));
    }
}
