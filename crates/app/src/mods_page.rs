//! The mods page: the user's mods, then the ones the browser comes with.
//! Each is turned on or off here and says what it adds. A mod whose
//! mod.json cannot be followed, or whose view stopped, says why in red.
//!
//! The page shows what the shell gives it and reports each change as an
//! [`Intent`]: the shell keeps the settings, and reads the mods again
//! whenever the page is opened.

use crate::{
    built_in_page::{self, card},
    profile_mods::{self, StoppedViews},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    mods::{Mod, Mods, Origin, ViewPlace},
};
use fndn::{
    Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState, EmptyStateSize, IconName,
    PageHeader, Shape, Switch, tokens,
};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, px,
};

#[derive(IntoElement)]
pub struct ModsPage {
    settings: Settings,
    /// Every mod, the shipped ones first.
    mods: Vec<Mod>,
    /// Why the views of mods stopped.
    stopped_views: StoppedViews,
    on_intent: IntentHandler,
}

impl ModsPage {
    pub fn new(
        settings: &Settings,
        mods: &Mods,
        stopped_views: &StoppedViews,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            settings: settings.clone(),
            mods: mods.list().to_vec(),
            stopped_views: stopped_views.clone(),
            on_intent,
        }
    }

    /// The row of `one`, the mod at `place` among them all: its name, what
    /// it adds, what is wrong with it, and its switch.
    fn row(&self, place: usize, one: &Mod) -> SettingRow {
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let id = one.id().to_string();
        let switch =
            Switch::new(("mod-on", place), one.is_on()).on_change(move |on, window, cx| {
                let mut changed = settings.clone();
                changed.set_mod_on(&id, on);
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
        let control = match one.origin() {
            Origin::User => switch.into_any_element(),
            // One the browser comes with is changed in a copy of it, which
            // then stands in its place.
            Origin::Shipped => {
                let (id, on_intent) = (one.id().to_string(), self.on_intent.clone());
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .child(
                        Button::new(("copy-mod", place))
                            .label("Edit a copy")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tooltip("Copies it to your mods folder", None::<SharedString>)
                            .on_click(move |_, window, cx| {
                                on_intent(Intent::CopyShippedMod(id.clone()), window, cx)
                            }),
                    )
                    .child(switch)
                    .into_any_element()
            }
        };
        let problem = match one.problem() {
            Some(problem) => Some(format!("mod.json has an error: {problem}")),
            None => profile_mods::stopped_said(&self.stopped_views, one, false),
        };
        SettingRow::new(one.name().to_string(), hint(one), control).problem(problem)
    }

    fn rows_of(&self, origin: Origin) -> Vec<SettingRow> {
        self.mods
            .iter()
            .enumerate()
            .filter(|(_, one)| one.origin() == origin)
            .map(|(place, one)| self.row(place, one))
            .collect()
    }
}

impl RenderOnce for ModsPage {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let on_intent = self.on_intent.clone();
        let header = PageHeader::new("Mods")
            .description(
                "Each mod is a folder with a mod.json file. Changes apply when you switch back \
                 to Navi.",
            )
            .action(
                Button::new("open-mods-folder")
                    .icon(IconName::FolderOpen)
                    .label("Open mods folder")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .on_click(move |_, window, cx| on_intent(Intent::OpenModsFolder, window, cx)),
            );
        let yours = self.rows_of(Origin::User);
        let yours = if yours.is_empty() {
            Card::new()
                .title("Your mods")
                .child(
                    CardBody::new().child(
                        EmptyState::new("No mods yet")
                            .hint("Add search engines, keys, themes or a sidebar view.")
                            .icon(IconName::Package)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element()
        } else {
            card(Card::new().title("Your mods"), yours)
        };
        let shipped = card(Card::new().title("Built in"), self.rows_of(Origin::Shipped));
        built_in_page::column("mods-page", vec![header.into_any_element(), yours, shipped])
    }
}

/// What a mod does, in the words under its name: what its author says of
/// it, or else what it adds.
fn hint(one: &Mod) -> String {
    let mut hint = match one.description() {
        "" => adds(one),
        description => description.to_string(),
    };
    // A copy of a shipped mod: the user sees which one it replaced.
    if one.origin() == Origin::User && Mods::shipped_manifest(one.id()).is_some() {
        hint.push_str(" Replaces the built-in mod.");
    }
    hint
}

/// What `one` adds to the browser, in a sentence.
fn adds(one: &Mod) -> String {
    let adds = one.adds();
    let counted = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {many}")),
    };
    let parts: Vec<String> = [
        counted(adds.search().len(), "search engine", "search engines"),
        counted(
            adds.tracking().len(),
            "tracking parameter to remove",
            "tracking parameters to remove",
        ),
        counted(adds.keys(), "key", "keys"),
        counted(adds.themes().len(), "theme", "themes"),
        counted(adds.scripted_sites().count(), "site script", "site scripts"),
        counted(adds.styled_sites().count(), "site style", "site styles"),
    ]
    .into_iter()
    .flatten()
    .chain(
        adds.view(ViewPlace::Sidebar)
            .map(|_| "a sidebar view".to_string()),
    )
    .chain(
        adds.view(ViewPlace::NewTab)
            .map(|_| "a new tab view".to_string()),
    )
    .collect();
    match parts.as_slice() {
        [] => "Adds nothing.".to_string(),
        [one] => format!("Adds {one}."),
        [first @ .., last] => format!("Adds {} and {last}.", first.join(", ")),
    }
}
