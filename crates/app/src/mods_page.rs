//! The mods page: the user's mods, then the ones the browser comes with,
//! and the gallery of those other people publish.
//!
//! Each mod is turned on or off here and says what it adds; the options
//! its manifest declares are under it. A mod whose mod.json cannot be
//! followed, or whose view stopped, says why in red. A mod is added from a
//! link, and reviewed before anything of it is written; one added that
//! way can be checked for an update, and its link copied to share it.
//!
//! The page reads the browser's settings and mods as it draws, and reports
//! each change of the settings as an [`Intent`]: the shell keeps them, and
//! reads the mods again whenever the page is opened. What is fetched for
//! it is [`ModSharing`]'s.

use crate::{
    browser::Browser,
    built_in_page,
    mod_gallery::{Gallery, Listing, TOPIC},
    mod_install::{self, Clash, Placement},
    mod_sharing::{Adding, Check, ModSharing, Preview},
    profile_mods,
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    mods::{
        Mod, Mods, Origin,
        options::{self, Kind, ModOption},
    },
};
use fndn::{
    ActiveTheme as _, Alert, AlertTone, Button, ButtonSize, ButtonVariant, Card, CardBody,
    CardFooter, EmptyState, EmptyStateSize, Icon, IconName, InputGroup, NumberInput, PageHeader,
    Select, Shape, Spinner, Switch, Tabs, TextField, tabular_figures, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, ElementId, Entity, FocusHandle,
    Focusable as _, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, ObjectFit,
    ParentElement as _, Render, ScrollHandle, SharedString, Styled as _, StyledImage as _, Window,
    div, img, point, prelude::FluentBuilder as _, px,
};
use serde_json::Value;
use std::collections::HashMap;

/// The parts of the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Part {
    #[default]
    Installed,
    Gallery,
}

/// How wide the controls of options are.
const SELECT_WIDTH: f32 = 160.;
const NUMBER_WIDTH: f32 = 132.;
const TEXT_WIDTH: f32 = 200.;
/// How wide a mod of the gallery is: two to a row of the column.
const LISTING_WIDTH: f32 = 328.;
const PREVIEW_HEIGHT: f32 = 164.;
/// The height of a line of a description in the gallery, which shows two.
const DESCRIPTION_LINE: f32 = 20.;

pub struct ModsPage {
    browser: Entity<Browser>,
    sharing: Entity<ModSharing>,
    on_intent: Option<IntentHandler>,
    part: Part,
    /// Where the link of a mod to add is pasted.
    link: Entity<TextField>,
    /// The card that adds a mod from a link is open.
    adding_open: bool,
    /// The fields of the options that are typed, by the mod's id and the
    /// option's key.
    fields: HashMap<(String, String), Entity<TextField>>,
    scroll: ScrollHandle,
}

impl ModsPage {
    pub fn new(browser: Entity<Browser>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let sharing = browser.read(cx).mod_sharing().clone();
        cx.observe(&browser, |_, _, cx| cx.notify()).detach();
        cx.observe(&sharing, |_, _, cx| cx.notify()).detach();
        let link = cx.new(|cx| {
            TextField::new(window, cx).placeholder("github.com/owner/repository, or a .zip link")
        });
        Self {
            browser,
            sharing,
            on_intent: None,
            part: Part::Installed,
            link,
            adding_open: false,
            fields: HashMap::new(),
            scroll: ScrollHandle::new(),
        }
    }

    /// What the page reports its changes to.
    pub fn follow(&mut self, on_intent: IntentHandler) {
        self.on_intent = Some(on_intent);
    }

    /// Opens the card that adds a mod from a link, with the keys in its
    /// field.
    pub fn open_adding(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.part = Part::Installed;
        self.adding_open = true;
        self.to_top();
        let focus = self.link.focus_handle(cx);
        window.focus(&focus, cx);
        cx.notify();
    }

    /// Takes the page back to its top, where the card that adds a mod is.
    fn to_top(&self) {
        self.scroll.set_offset(point(px(0.), px(0.)));
    }

    fn intent(&self, intent: Intent, window: &mut Window, cx: &mut App) {
        if let Some(on_intent) = &self.on_intent {
            on_intent(intent, window, cx);
        }
    }

    fn change_settings(&self, edit: impl FnOnce(&mut Settings), window: &mut Window, cx: &mut App) {
        let mut changed = self.browser.read(cx).settings().clone();
        edit(&mut changed);
        self.intent(Intent::ChangeSettings(changed), window, cx);
    }

    /// Gives an option of the mod `id` a value: the default is kept as no
    /// choice at all, so the mod's later default applies.
    fn set_option(
        &self,
        id: &str,
        option: &ModOption,
        value: Value,
        window: &mut Window,
        cx: &mut App,
    ) {
        let chosen = (value != option.default).then_some(value);
        self.change_settings(
            |settings| settings.set_mod_option(id, &option.key, chosen),
            window,
            cx,
        );
    }

    /// Settles what was typed in the field of the option `key` of the mod
    /// `id`: a number within its bounds, or a short text. What cannot be
    /// read gives the field back its value.
    fn settle_field(&mut self, id: &str, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(&(id.to_string(), key.to_string())).cloned() else {
            return;
        };
        let mods = self.browser.read(cx).mods().mods();
        let Some(one) = mods.list().iter().find(|one| one.id() == id) else {
            return;
        };
        let Some(option) = one.adds().options().get(key).cloned() else {
            return;
        };
        let current = one.options().get(key).cloned().unwrap_or(Value::Null);
        let typed = field.read(cx).text().trim().to_string();
        let value = match &option.kind {
            Kind::Number { min, max, .. } => typed
                .parse::<f64>()
                .ok()
                .filter(|number| number.is_finite())
                .map(|number| {
                    let number = min.map_or(number, |min| number.max(min));
                    options::number(max.map_or(number, |max| number.min(max)))
                }),
            Kind::Text { .. } => Some(Value::String(
                typed.chars().take(options::TEXT_LENGTH).collect(),
            )),
            Kind::Switch | Kind::Choice { .. } => None,
        };
        match value {
            Some(value) if value != current => self.set_option(id, &option, value, window, cx),
            _ => field.update(cx, |field, cx| field.set_text(shown(&current), cx)),
        }
    }

    /// The field of a typed option, made the first time it is drawn, and
    /// showing its value whenever it does not have the keys.
    fn field(
        &mut self,
        id: &str,
        option: &ModOption,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TextField> {
        let key = (id.to_string(), option.key.clone());
        let field = match self.fields.get(&key) {
            Some(field) => field.clone(),
            None => {
                let placeholder = match &option.kind {
                    Kind::Text { placeholder } => placeholder.clone().unwrap_or_default(),
                    _ => String::new(),
                };
                let field = cx.new(|cx| TextField::new(window, cx).placeholder(placeholder));
                let focus: FocusHandle = field.focus_handle(cx);
                let (id, option_key) = key.clone();
                cx.on_blur(&focus, window, move |page, window, cx| {
                    page.settle_field(&id, &option_key, window, cx)
                })
                .detach();
                self.fields.insert(key, field.clone());
                field
            }
        };
        let text = shown(value);
        if !field.focus_handle(cx).is_focused(window) && field.read(cx).text() != text {
            field.update(cx, |field, cx| field.set_text(text, cx));
        }
        field
    }

    /// The control of one option of the mod `id`.
    fn option_control(
        &mut self,
        id: &str,
        at: usize,
        option: &ModOption,
        value: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let element_id =
            |name: &str| ElementId::Name(format!("mod-option-{name}-{id}-{at}").into());
        let page = cx.weak_entity();
        let setter = {
            let (id, option) = (id.to_string(), option.clone());
            move |value: Value, window: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| {
                    page.set_option(&id, &option, value, window, cx)
                });
            }
        };
        match &option.kind {
            Kind::Switch => Switch::new(element_id("switch"), value.as_bool().unwrap_or(false))
                .on_change(move |on, window, cx| setter(Value::Bool(on), window, cx))
                .into_any_element(),
            Kind::Choice { choices } => {
                let selected = choices
                    .iter()
                    .position(|choice| value.as_str() == Some(choice))
                    .unwrap_or(0);
                let words = choices.clone();
                choices
                    .iter()
                    .fold(
                        Select::new(element_id("choice"), selected, px(SELECT_WIDTH)),
                        |select, choice| select.option(choice.clone()),
                    )
                    .on_change(move |at, window, cx| {
                        if let Some(word) = words.get(at) {
                            setter(Value::String(word.clone()), window, cx);
                        }
                    })
                    .into_any_element()
            }
            Kind::Number {
                min,
                max,
                step,
                unit,
            } => {
                let field = self.field(id, option, value, window, cx);
                let settle = self.settles_on_enter(id, &option.key, cx);
                let shows = field.clone();
                let input = NumberInput::new(
                    element_id("number"),
                    field,
                    value.as_f64().unwrap_or(0.),
                    px(NUMBER_WIDTH),
                )
                .range(*min, *max)
                .step(*step)
                .on_step(move |next, window, cx| {
                    // The field may have the keys: it shows the new value
                    // at once, and settles on it when it loses them.
                    let next = options::number(next);
                    shows.update(cx, |field, cx| field.set_text(shown(&next), cx));
                    setter(next, window, cx);
                });
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .on_key_down(settle)
                    .child(input)
                    .when_some(unit.clone(), |row, unit| {
                        row.child(
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(cx.theme().colors().ink_2)
                                .child(unit),
                        )
                    })
                    .into_any_element()
            }
            Kind::Text { .. } => {
                let field = self.field(id, option, value, window, cx);
                let settle = self.settles_on_enter(id, &option.key, cx);
                div()
                    .w(px(TEXT_WIDTH))
                    .on_key_down(settle)
                    .child(InputGroup::new(element_id("text"), field))
                    .into_any_element()
            }
        }
    }

    /// What settles the field of an option when Enter is pressed in it.
    fn settles_on_enter(
        &self,
        id: &str,
        key: &str,
        cx: &mut Context<Self>,
    ) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
        let (id, key) = (id.to_string(), key.to_string());
        cx.listener(move |page, event: &KeyDownEvent, window, cx| {
            if event.keystroke.key == "enter" {
                page.settle_field(&id, &key, window, cx);
            }
        })
    }

    /// The options of `one`, under its row: a quiet panel with a row each.
    fn options_of(
        &mut self,
        one: &Mod,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let declared = one.adds().options();
        if declared.is_empty() || !one.is_on() {
            return None;
        }
        let colors = cx.theme().colors();
        let count = declared.iter().count();
        let mut rows = Vec::new();
        for (at, option) in declared.iter().enumerate() {
            let value = one
                .options()
                .get(&option.key)
                .cloned()
                .unwrap_or(Value::Null);
            let control = self.option_control(one.id(), at, option, &value, window, cx);
            rows.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap_x(px(tokens::SPACE_4))
                    .gap_y(px(tokens::SPACE_2))
                    .py(px(tokens::SPACE_2))
                    .when(at + 1 < count, |row| {
                        row.border_b_1().border_color(colors.line_soft)
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(140.))
                            .child(
                                div()
                                    .text_size(px(tokens::TEXT_SM))
                                    .text_color(colors.ink)
                                    .child(option.label.clone()),
                            )
                            .when_some(option.hint.clone(), |name, hint| {
                                name.child(
                                    div()
                                        .text_size(px(tokens::TEXT_XS))
                                        .text_color(colors.ink_2)
                                        .child(hint),
                                )
                            }),
                    )
                    .child(div().flex_none().child(control))
                    .into_any_element(),
            );
        }
        Some(
            div()
                .mx(px(tokens::SPACE_3))
                .mb(px(tokens::SPACE_3))
                .px(px(tokens::SPACE_3))
                .py(px(tokens::SPACE_1))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.inset)
                .children(rows)
                .into_any_element(),
        )
    }

    /// The controls at the end of the row of `one`, the mod at `place`
    /// among them all.
    fn controls(&self, place: usize, one: &Mod, cx: &mut Context<Self>) -> AnyElement {
        let id = one.id().to_string();
        let switch = Switch::new(("mod-on", place), one.is_on()).on_change({
            let (page, id) = (cx.weak_entity(), id.clone());
            move |on, window, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.change_settings(|settings| settings.set_mod_on(&id, on), window, cx)
                });
            }
        });
        let mut row = div().flex().items_center().gap(px(tokens::SPACE_2));
        match one.origin() {
            // One the browser comes with is changed in a copy of it, which
            // then stands in its place.
            Origin::Shipped => {
                let page = cx.weak_entity();
                row = row.child(
                    Button::new(("copy-mod", place))
                        .label("Edit a copy")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .tooltip("Copies it to your mods folder", None::<SharedString>)
                        .on_click(move |_, window, cx| {
                            let id = id.clone();
                            let _ = page.update(cx, |page, cx| {
                                page.intent(Intent::CopyShippedMod(id), window, cx)
                            });
                        }),
                );
            }
            Origin::User => {
                let folder = self
                    .browser
                    .read(cx)
                    .profile()
                    .mods_directory()
                    .join(one.id());
                if let Some(source) = mod_install::source_of(&folder) {
                    row = row.children(self.source_controls(place, one, &source.link, cx));
                }
            }
        }
        row.child(switch).into_any_element()
    }

    /// The controls of a mod added from a link: its update, and its link
    /// to share.
    fn source_controls(
        &self,
        place: usize,
        one: &Mod,
        link: &str,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let id = one.id().to_string();
        let page = cx.weak_entity();
        let check = self.sharing.read(cx).check(&id);
        let update: AnyElement = match check {
            Some(Check::Checking) => div()
                .px(px(4.))
                .child(Spinner::new(("mod-checking", place)).size(px(14.)))
                .into_any_element(),
            Some(Check::Available { version, .. }) => Button::new(("mod-update", place))
                .label(match version {
                    Some(version) => format!("Update to {version}"),
                    None => "Update".to_string(),
                })
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(move |_, _, cx| {
                    let id = id.clone();
                    let _ = page.update(cx, |page, cx| {
                        let mods = page.browser.read(cx).mods().mods().clone();
                        page.adding_open = true;
                        page.part = Part::Installed;
                        page.sharing
                            .update(cx, |sharing, cx| sharing.review_update(&id, &mods, cx));
                    });
                })
                .into_any_element(),
            _ => {
                let tooltip = match check {
                    Some(Check::Current) => "Up to date. Check again",
                    _ => "Check for update",
                };
                Button::new(("mod-check", place))
                    .icon(IconName::ArrowsClockwise)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .muted()
                    .tooltip(tooltip, None::<SharedString>)
                    .on_click(move |_, _, cx| {
                        let id = id.clone();
                        let _ = page.update(cx, |page, cx| {
                            page.sharing
                                .update(cx, |sharing, cx| sharing.check_for_update(&id, cx))
                        });
                    })
                    .into_any_element()
            }
        };
        let link = link.to_string();
        let copy = Button::new(("mod-copy-link", place))
            .icon(IconName::Link)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
            .muted()
            .tooltip("Copy link to share", None::<SharedString>)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()))
            })
            .into_any_element();
        vec![update, copy]
    }

    /// The row of `one`, the mod at `place` among them all, with its
    /// options under it.
    fn row(
        &mut self,
        place: usize,
        one: &Mod,
        last: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let stopped = self.browser.read(cx).mods().stopped_views().clone();
        let problem = match one.problem() {
            Some(problem) => Some(format!("mod.json has an error: {problem}")),
            None => profile_mods::stopped_said(&stopped, one, false),
        };
        let problem = problem.or_else(|| match self.sharing.read(cx).check(one.id()) {
            Some(Check::Failed(problem)) => Some(format!("The update check failed: {problem}")),
            _ => None,
        });
        let controls = self.controls(place, one, cx);
        let options = self.options_of(one, window, cx);
        let colors = cx.theme().colors();
        div()
            .when(!last, |row| row.border_b_1().border_color(colors.line_soft))
            .child(SettingRow::new(one.name().to_string(), hint(one), controls).problem(problem))
            .children(options)
            .into_any_element()
    }

    fn rows_of(
        &mut self,
        mods: &[Mod],
        origin: Origin,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let shown: Vec<(usize, &Mod)> = mods
            .iter()
            .enumerate()
            .filter(|(_, one)| one.origin() == origin)
            .collect();
        let count = shown.len();
        shown
            .into_iter()
            .enumerate()
            .map(|(at, (place, one))| self.row(place, one, at + 1 == count, window, cx))
            .collect()
    }

    /// The card that adds a mod from a link, or reviews the one that came.
    fn adding(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let colors = cx.theme().colors();
        let page = cx.weak_entity();
        let adding = self.sharing.read(cx).adding().clone();
        if let Adding::Reviewing(review) = &adding {
            return Some(self.review(review, cx));
        }
        if !self.adding_open && matches!(adding, Adding::Idle) {
            return None;
        }
        let fetching = matches!(&adding, Adding::Fetching);
        let add = {
            let page = page.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| page.add(cx));
            }
        };
        let field = InputGroup::new("mod-link", self.link.clone())
            .start(IconName::Link)
            .when(fetching, |group| {
                group.end(
                    div()
                        .px(px(6.))
                        .child(Spinner::new("mod-link-fetching").size(px(14.))),
                )
            });
        let said: Option<AnyElement> = match &adding {
            Adding::Failed(problem) => Some(
                div().text_size(px(tokens::TEXT_SM)).text_color(colors.red).child(problem.clone()).into_any_element(),
            ),
            Adding::Installed { name, updated } => Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_2)
                    .child(Icon::new(IconName::CheckCircle).size(px(14.)).color(colors.green))
                    .child(if *updated {
                        format!("{name} is updated.")
                    } else {
                        format!("{name} is installed.")
                    })
                    .into_any_element(),
            ),
            _ => Some(
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_2)
                    .child("A GitHub repository or folder, or a .zip file. You review it before it is installed.")
                    .into_any_element(),
            ),
        };
        let close = {
            let page = page.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| {
                    page.adding_open = false;
                    page.link.update(cx, |field, cx| field.set_text("", cx));
                    page.sharing.update(cx, |sharing, cx| sharing.cancel(cx));
                });
            }
        };
        let enter = cx.listener(|page, event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "enter" {
                page.add(cx);
            }
        });
        Some(
            Card::new()
                .title("Add a mod")
                .child(
                    CardBody::new().child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SPACE_2))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(tokens::SPACE_2))
                                    .on_key_down(enter)
                                    .child(div().flex_1().min_w_0().child(field))
                                    .child(
                                        Button::new("mod-link-add")
                                            .label("Review")
                                            .size(ButtonSize::Md)
                                            .shape(Shape::Rounded)
                                            .disabled(fetching)
                                            .on_click(add),
                                    )
                                    .child(
                                        Button::new("mod-link-close")
                                            .icon(IconName::X)
                                            .variant(ButtonVariant::Ghost)
                                            .size(ButtonSize::Md)
                                            .shape(Shape::Rounded)
                                            .muted()
                                            .tooltip("Close", None::<SharedString>)
                                            .on_click(close),
                                    ),
                            )
                            .children(said),
                    ),
                )
                .into_any_element(),
        )
    }

    /// Adds the mod at the link in the field.
    fn add(&mut self, cx: &mut Context<Self>) {
        let text = self.link.read(cx).text().to_string();
        self.sharing
            .update(cx, |sharing, cx| sharing.add(&text, cx));
    }

    /// The card that shows what a mod is before it is installed.
    fn review(&self, review: &mod_install::Review, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let one = &review.one;
        let page = cx.weak_entity();
        let installs = |placement: Placement| {
            let page = page.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                let placement = placement.clone();
                let _ = page.update(cx, |page, cx| page.install(&placement, window, cx));
            }
        };
        let by: Vec<String> = [
            (!one.version().is_empty()).then(|| format!("Version {}", one.version())),
            (!one.author().is_empty()).then(|| format!("by {}", one.author())),
        ]
        .into_iter()
        .flatten()
        .collect();
        let line = |label: &'static str, text: String| {
            div()
                .flex()
                .gap(px(tokens::SPACE_3))
                .text_size(px(tokens::TEXT_SM))
                .child(
                    div()
                        .w(px(96.))
                        .flex_none()
                        .text_color(colors.ink_2)
                        .child(label),
                )
                .child(div().flex_1().min_w_0().text_color(colors.ink).child(text))
        };
        let (scripted, styled) = mod_install::sites(one);
        let details = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .child(line(
                "Adds",
                mod_install::adds(one)
                    .trim_start_matches("Adds ")
                    .trim_end_matches('.')
                    .to_string(),
            ))
            .when(!scripted.is_empty(), |details| {
                details.child(line("Scripts run on", scripted.join(", ")))
            })
            .when(!styled.is_empty(), |details| {
                details.child(line("Restyles", styled.join(", ")))
            })
            .when(!one.adds().options().is_empty(), |details| {
                let labels: Vec<String> = one
                    .adds()
                    .options()
                    .iter()
                    .map(|option| option.label.clone())
                    .collect();
                details.child(line("Options", labels.join(", ")))
            })
            .child(line("From", review.link.address()));
        let mut warnings: Vec<AnyElement> = Vec::new();
        if !scripted.is_empty() {
            warnings.push(
                Alert::new(AlertTone::Orange)
                    .title("Its scripts can read and change those pages")
                    .description(
                        "They see what you type there and act as the account you are signed in with. \
                         Install it only if you trust its author.",
                    )
                    .into_any_element(),
            );
        }
        if !review.edited.is_empty() {
            warnings.push(
                Alert::new(AlertTone::Orange)
                    .title("Your changes will be replaced")
                    .description(format!(
                        "You changed {} since it was installed.",
                        review.edited.join(", ")
                    ))
                    .into_any_element(),
            );
        }
        if let Some(Clash::Taken { name, shipped, .. }) = &review.clash {
            warnings.push(
                Alert::new(AlertTone::Neutral)
                    .title(if *shipped {
                        format!("A built-in mod is named {:?}", review.id)
                    } else {
                        format!("You have a mod named {:?}", review.id)
                    })
                    .description(format!(
                        "Install this one beside {name}, or replace {name} with it."
                    ))
                    .into_any_element(),
            );
        }
        let cancel = {
            let page = page.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = page.update(cx, |page, cx| {
                    page.sharing.update(cx, |sharing, cx| sharing.cancel(cx))
                });
            }
        };
        let footer = CardFooter::new()
            .child(div().flex_1())
            .child(
                Button::new("mod-review-cancel")
                    .label("Cancel")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(cancel),
            )
            .when_some(
                match &review.clash {
                    Some(Clash::Taken { .. }) => Some(review.id.clone()),
                    _ => None,
                },
                |footer, id| {
                    footer.child(
                        Button::new("mod-review-replace")
                            .label("Replace")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(installs(Placement::Replace(id))),
                    )
                },
            )
            .child(
                Button::new("mod-review-install")
                    .label(match (&review.clash, review.placement()) {
                        (Some(Clash::Update), _) => "Update".to_string(),
                        (Some(Clash::Taken { .. }), Placement::New(id)) => {
                            format!("Install as {id}")
                        }
                        _ => "Install".to_string(),
                    })
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(installs(review.placement())),
            );
        Card::new()
            .title(match review.clash {
                Some(Clash::Update) => "Review update",
                _ => "Review mod",
            })
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_3))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .flex_wrap()
                                        .items_baseline()
                                        .gap_x(px(tokens::SPACE_2))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(colors.ink)
                                                .child(one.name().to_string()),
                                        )
                                        .when(!by.is_empty(), |title| {
                                            title.child(
                                                div()
                                                    .text_size(px(tokens::TEXT_SM))
                                                    .text_color(colors.ink_2)
                                                    .child(by.join(" ")),
                                            )
                                        }),
                                )
                                .when(!one.description().is_empty(), |about| {
                                    about.child(
                                        div()
                                            .text_size(px(tokens::TEXT_SM))
                                            .text_color(colors.ink_2)
                                            .child(one.description().to_string()),
                                    )
                                }),
                        )
                        .child(details)
                        .children(warnings),
                ),
            )
            .child(footer)
            .into_any_element()
    }

    /// Installs the mod under review, and reads the mods again.
    fn install(&mut self, placement: &Placement, _window: &mut Window, cx: &mut Context<Self>) {
        let installed = self
            .sharing
            .update(cx, |sharing, cx| sharing.install(placement, cx));
        if installed.is_ok() {
            self.link.update(cx, |field, cx| field.set_text("", cx));
            self.browser
                .update(cx, |browser, cx| browser.reload_mods(cx));
        }
    }

    /// The gallery: the mods published on GitHub.
    fn gallery(&self, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let page = cx.weak_entity();
        let again = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let _ = page.update(cx, |page, cx| {
                page.sharing
                    .update(cx, |sharing, cx| sharing.open_gallery(true, cx))
            });
        };
        let note = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SPACE_2))
            .child(
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_2)
                    .child(format!(
                        "Mods on GitHub with the topic {TOPIC}. Opening this tab contacts GitHub."
                    )),
            )
            .child(
                Button::new("gallery-again")
                    .icon(IconName::ArrowClockwise)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .muted()
                    .tooltip("Load again", None::<SharedString>)
                    .on_click(again.clone()),
            );
        let gallery = self.sharing.read(cx).gallery().clone();
        let body: AnyElement = match &gallery {
            Gallery::Unasked | Gallery::Loading => div()
                .flex()
                .justify_center()
                .py(px(48.))
                .child(Spinner::new("gallery-loading").size(px(16.)))
                .into_any_element(),
            Gallery::Failed(problem) => Alert::new(AlertTone::Red)
                .title("The gallery could not load")
                .description(problem.clone())
                .action(
                    Button::new("gallery-retry")
                        .label("Try again")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(again),
                )
                .into_any_element(),
            Gallery::Listed { mods, .. } if mods.is_empty() => Card::new()
                .child(
                    CardBody::new().child(
                        EmptyState::new("No mods published yet")
                            .hint(format!(
                                "Publish yours on GitHub with the topic {TOPIC} and it shows here."
                            ))
                            .icon(IconName::Storefront)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element(),
            Gallery::Listed { mods, .. } => div()
                .flex()
                .flex_wrap()
                .gap(px(tokens::SPACE_4))
                .children(
                    mods.iter()
                        .enumerate()
                        .map(|(at, listing)| self.listing(at, listing, cx)),
                )
                .into_any_element(),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .child(note)
            .child(body)
            .into_any_element()
    }

    /// One mod of the gallery.
    fn listing(&self, at: usize, listing: &Listing, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let preview: AnyElement = match self.sharing.read(cx).preview(&listing.full_name) {
            Some(Preview::Shown(image)) => img(image.clone())
                .size_full()
                .rounded_t(px(tokens::RADIUS_CARD - 1.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            Some(Preview::Missing) => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Icon::new(IconName::Package)
                        .size(px(24.))
                        .color(colors.ink_3),
                )
                .into_any_element(),
            _ => div().size_full().into_any_element(),
        };
        let page = cx.weak_entity();
        let link = listing.link();
        let add = move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            let link = link.clone();
            let _ = page.update(cx, |page, cx| {
                page.part = Part::Installed;
                page.adding_open = true;
                page.to_top();
                page.sharing
                    .update(cx, |sharing, cx| sharing.add_link(link, cx));
            });
        };
        let card = Card::new()
            .child(
                div()
                    .h(px(PREVIEW_HEIGHT))
                    .overflow_hidden()
                    .rounded_t(px(tokens::RADIUS_CARD))
                    .bg(colors.inset)
                    .border_b_1()
                    .border_color(colors.line_soft)
                    .child(preview),
            )
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_1))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(tokens::SPACE_2))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(colors.ink)
                                        .child(listing.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(4.))
                                        .text_size(px(tokens::TEXT_SM))
                                        .text_color(colors.ink_2)
                                        .font_features(tabular_figures())
                                        .child(
                                            Icon::new(IconName::Star)
                                                .size(px(12.))
                                                .color(colors.ink_3),
                                        )
                                        .child(listing.stars.to_string()),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(tokens::TEXT_XS))
                                .text_color(colors.ink_3)
                                .child(listing.owner.clone()),
                        )
                        .child(
                            div()
                                .h(px(DESCRIPTION_LINE * 2.))
                                .line_height(px(DESCRIPTION_LINE))
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(colors.ink_2)
                                .line_clamp(2)
                                .child(if listing.description.is_empty() {
                                    "No description.".to_string()
                                } else {
                                    listing.description.clone()
                                }),
                        )
                        .child(
                            div().pt(px(tokens::SPACE_2)).child(
                                Button::new(("gallery-add", at))
                                    .label("Add")
                                    .size(ButtonSize::Sm)
                                    .shape(Shape::Rounded)
                                    .on_click(add),
                            ),
                        ),
                ),
            );
        div()
            .w(px(LISTING_WIDTH))
            .flex_none()
            .child(card)
            .into_any_element()
    }
}

impl Render for ModsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.weak_entity();
        let header = PageHeader::new("Mods")
            .description("Each mod is a folder with a mod.json file. Changes apply when you switch back to Navi.")
            .action(
                Button::new("add-mod")
                    .icon(IconName::Plus)
                    .label("Add mod")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click({
                        let page = page.clone();
                        move |_, window, cx| {
                            let _ = page.update(cx, |page, cx| page.open_adding(window, cx));
                        }
                    }),
            )
            .action(
                Button::new("open-mods-folder")
                    .icon(IconName::FolderOpen)
                    .label("Open mods folder")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .on_click({
                        let page = page.clone();
                        move |_, window, cx| {
                            let _ = page.update(cx, |page, cx| page.intent(Intent::OpenModsFolder, window, cx));
                        }
                    }),
            );
        let tabs = Tabs::new("mods-parts", self.part as usize)
            .tab("Installed")
            .tab("Gallery")
            .on_change(move |at, _, cx| {
                let _ = page.update(cx, |page, cx| {
                    page.part = if at == 1 {
                        Part::Gallery
                    } else {
                        Part::Installed
                    };
                    if page.part == Part::Gallery {
                        page.sharing
                            .update(cx, |sharing, cx| sharing.open_gallery(false, cx));
                    }
                    cx.notify();
                });
            });
        let mut children = vec![header.into_any_element()];
        children.extend(self.adding(cx));
        children.push(div().child(tabs).into_any_element());
        match self.part {
            Part::Installed => {
                let mods: Vec<Mod> = self.browser.read(cx).mods().mods().list().to_vec();
                let yours = self.rows_of(&mods, Origin::User, window, cx);
                let colors = cx.theme().colors();
                let share = CardFooter::new().child(
                    div()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink_2)
                        .child(format!(
                            "To share a mod, publish its folder on GitHub with the topic {TOPIC}."
                        )),
                );
                let yours = if yours.is_empty() {
                    Card::new()
                        .title("Your mods")
                        .child(
                            CardBody::new().child(
                                EmptyState::new("No mods yet")
                                    .hint("Add one from a link or the gallery, or make a folder with a mod.json.")
                                    .icon(IconName::Package)
                                    .size(EmptyStateSize::Block),
                            ),
                        )
                        .child(share)
                        .into_any_element()
                } else {
                    Card::new()
                        .title("Your mods")
                        .children(yours)
                        .child(share)
                        .into_any_element()
                };
                let shipped = self.rows_of(&mods, Origin::Shipped, window, cx);
                children.push(yours);
                children.push(
                    Card::new()
                        .title("Built in")
                        .children(shipped)
                        .into_any_element(),
                );
            }
            Part::Gallery => children.push(self.gallery(cx)),
        }
        built_in_page::column_scrolled("mods-page", self.scroll.clone(), children)
    }
}

/// A value of an option as its field shows it.
fn shown(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

/// What a mod does, in the words under its name: what its author says of
/// it, or else what it adds.
fn hint(one: &Mod) -> String {
    let mut hint = match one.description() {
        "" => mod_install::adds(one),
        description => description.to_string(),
    };
    // A copy of a shipped mod: the user sees which one it replaced.
    if one.origin() == Origin::User && Mods::shipped_manifest(one.id()).is_some() {
        hint.push_str(" Replaces the built-in mod.");
    }
    hint
}
