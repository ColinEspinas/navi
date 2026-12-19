//! The welcome: the page a new profile opens on, to make coming from
//! another browser painless. A few short steps, each skippable: bring the
//! tabs over, make it the default browser, pick a layout and a theme. Then
//! a line of the keys worth knowing, and the browser.
//!
//! It is laid out as fndn's steps recipe has a flow: the numbered markers
//! joined by a rail over the step, the step's title and what it is for
//! under them, then a card with what it offers and its actions in the
//! card's footer.
//!
//! The page shows what the shell gives it and reports each choice as an
//! [`Intent`]: the shell imports, asks the system, changes the settings.
//! A layout or a theme chosen here is taken at once, by the window around
//! the page.

use crate::{
    built_in_page,
    setting_row::SettingRow,
    settings_page::choices::{Choices, window_picture},
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    import::{Bring, Counts},
    layouts::{Arranged, OptionKind, OptionValue, WindowLayout},
    settings::Appearance,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardBody, CardFooter, EmptyState,
    EmptyStateSize, Icon, IconName, Kbd, Mode, PageHeader, Shape, Switch,
    motion::{self, Timing, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

/// How wide the column of the page is: room for the four layouts side by
/// side in the card, and no wider, so that a step reads at a glance.
const COLUMN_WIDTH: f32 = 600.;
/// The room above the markers.
const TOP: f32 = 48.;
/// The markers of the steps, as fndn's: a 24px circle, the rail through
/// their middle.
const MARKER: f32 = 24.;
/// How far the content of a step that comes travels up into place.
const ENTRANCE_RISE: f32 = 8.;
/// The option of a layout that hides the sidebar, or the bar at the top:
/// what Arc and Zen users know as their compact mode.
const AUTOHIDE: &str = "autohide";

/// A step of the welcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Bring what another browser has.
    Import,
    /// Make it the browser links from other apps open in.
    Default,
    /// Choose the layout and the theme.
    Layout,
    /// What is worth knowing, and on to the browser.
    Done,
}

impl Step {
    fn marker(self) -> &'static str {
        match self {
            Step::Import => "Import",
            Step::Default => "Default browser",
            Step::Layout => "Layout",
            Step::Done => "Done",
        }
    }
}

/// What the welcome asks of the shell.
#[derive(Clone, Debug, PartialEq)]
pub enum WelcomeAsk {
    /// Bring everything the browser found at this place has.
    Import(usize),
    /// On to the next step, whether or not this one was done.
    Next,
    Back,
    /// Offer the browser to the system as its browser.
    MakeDefault,
    /// Leave the welcome, for a new tab.
    Finish,
}

/// What came of importing one browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brought {
    /// Not asked yet.
    Not,
    Working,
    Came(Counts),
    Failed,
}

/// A browser found on the computer, as the import step lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Its name, and its profile's when it has several.
    pub label: String,
    /// What it has to bring.
    pub offers: Bring,
    pub brought: Brought,
}

/// What the step that asks for the default browser knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DefaultAsked {
    /// Whether the browser is the system's now; `None` where it cannot be
    /// told.
    pub is_default: Option<bool>,
    /// The user was sent to the system's settings once already.
    pub asked: bool,
}

#[derive(IntoElement)]
pub struct WelcomePage {
    /// The steps that have a marker, in order: the import, the default
    /// browser when it is to be asked, the layout.
    steps: Vec<Step>,
    step: Step,
    /// How many times a step was entered: each entrance plays once, and
    /// the first step does not play on the page's first paint.
    entered: u64,
    found: Vec<Found>,
    default: DefaultAsked,
    /// How many spaces were brought, which the last step names.
    spaces_brought: usize,
    settings: Settings,
    /// The layouts the mods give, each with the values the user gave its
    /// options, and the place of the one in force.
    layouts: Vec<(Arc<WindowLayout>, Arranged)>,
    layout: usize,
    /// The keys worth knowing, each with what it does.
    keys: Vec<(SharedString, &'static str)>,
    on_intent: IntentHandler,
}

impl WelcomePage {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        steps: Vec<Step>,
        step: Step,
        entered: u64,
        found: Vec<Found>,
        default: DefaultAsked,
        spaces_brought: usize,
        settings: &Settings,
        mods: &browser_core::mods::Mods,
        keys: Vec<(SharedString, &'static str)>,
        on_intent: IntentHandler,
    ) -> Self {
        let chosen = mods.layout(&settings.layout);
        let layouts: Vec<_> = mods
            .layouts()
            .into_iter()
            .map(|layout| {
                let arranged = mods.arrange(layout.id(), &settings.layout_values(&layout));
                (layout, arranged)
            })
            .collect();
        Self {
            steps,
            step,
            entered,
            found,
            default,
            spaces_brought,
            settings: settings.clone(),
            layout: layouts
                .iter()
                .position(|(layout, _)| layout.id() == chosen.id())
                .unwrap_or(0),
            layouts,
            keys,
            on_intent,
        }
    }

    fn ask(&self, ask: WelcomeAsk) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let on_intent = self.on_intent.clone();
        move |_, window, cx| on_intent(Intent::Welcome(ask.clone()), window, cx)
    }

    fn button(&self, id: &'static str, label: &'static str, variant: ButtonVariant) -> Button {
        Button::new(id)
            .label(label)
            .variant(variant)
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
    }

    /// The footer of a step's card: going back at its start, skipping and
    /// going on at its end.
    fn footer(&self, end: Vec<AnyElement>) -> CardFooter {
        let back = (self.step != self.steps[0] && self.step != Step::Done).then(|| {
            self.button("welcome-back", "Back", ButtonVariant::Ghost)
                .on_click(self.ask(WelcomeAsk::Back))
        });
        CardFooter::new()
            .children(back)
            .child(div().flex_1())
            .children(end)
    }

    /// The title of the step and what it is for, and its card.
    fn content(&self, cx: &App) -> (PageHeader, AnyElement) {
        match self.step {
            Step::Import => (
                PageHeader::new("Bring your tabs over")
                    .description("Spaces, favorites, pinned tabs, bookmarks and history."),
                self.import(cx),
            ),
            Step::Default => (
                PageHeader::new("Make it your default browser")
                    .description("Links from mail, chat and other apps open here."),
                self.default_browser(cx),
            ),
            Step::Layout => (
                PageHeader::new("Pick a layout")
                    .description("Change it any time in Settings, under Appearance."),
                self.layout(cx),
            ),
            Step::Done => (
                PageHeader::new("All set").description(match self.spaces_brought {
                    0 => "A few keys worth knowing.".to_string(),
                    1 => "Your space is ready.".to_string(),
                    spaces => format!("Your {spaces} spaces are ready."),
                }),
                self.done(cx),
            ),
        }
    }

    fn import(&self, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let any_came = self
            .found
            .iter()
            .any(|found| matches!(found.brought, Brought::Came(_)));
        let working = self
            .found
            .iter()
            .any(|found| found.brought == Brought::Working);
        let body: Vec<AnyElement> = if self.found.is_empty() {
            vec![
                CardBody::new()
                    .child(
                        EmptyState::new("No other browser found")
                            .hint("Import later from Settings, under General.")
                            .icon(IconName::DownloadSimple)
                            .size(EmptyStateSize::Block),
                    )
                    .into_any_element(),
            ]
        } else {
            let last = self.found.len() - 1;
            self.found
                .iter()
                .enumerate()
                .map(|(at, found)| {
                    let (hint, problem): (String, Option<&str>) = match found.brought {
                        Brought::Came(counts) => (counts.told(), None),
                        Brought::Failed => (
                            offered(found.offers),
                            Some("Couldn't import from this browser."),
                        ),
                        Brought::Not | Brought::Working => (offered(found.offers), None),
                    };
                    let control = match found.brought {
                        Brought::Came(_) => div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SPACE_1))
                            .text_size(px(tokens::TEXT_SM))
                            .text_color(colors.ink_2)
                            .child(Icon::new(IconName::CheckCircle).color(colors.green))
                            .child("Imported")
                            .into_any_element(),
                        brought => Button::new(("welcome-import", at))
                            .label(match brought {
                                Brought::Working => "Importing…",
                                Brought::Failed => "Try again",
                                _ => "Import",
                            })
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            // One at a time: each adds to the same spaces.
                            .disabled(working)
                            .on_click(self.ask(WelcomeAsk::Import(at)))
                            .into_any_element(),
                    };
                    SettingRow::new(found.label.clone(), hint, control)
                        .problem(problem)
                        .divided(at < last)
                        .into_any_element()
                })
                .collect()
        };
        let next = if any_came {
            self.button("welcome-next", "Continue", ButtonVariant::Primary)
        } else {
            self.button("welcome-next", "Skip", ButtonVariant::Ghost)
        }
        .disabled(working)
        .on_click(self.ask(WelcomeAsk::Next));
        Card::new()
            .children(body)
            .child(self.footer(vec![next.into_any_element()]))
            .into_any_element()
    }

    fn default_browser(&self, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let is_default = self.default.is_default == Some(true);
        let said = if is_default {
            "Done. Links from other apps open here now."
        } else if self.default.asked {
            if cfg!(target_os = "macos") {
                "Choose this browser in the question macOS shows."
            } else {
                "Finish in the Settings window, then come back here."
            }
        } else if cfg!(target_os = "macos") {
            "macOS asks you to confirm."
        } else {
            "Windows Settings opens on this browser's page, to set it as default."
        };
        let line = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink_2)
            .when(is_default, |line| {
                line.child(Icon::new(IconName::CheckCircle).color(colors.green))
            })
            .child(said);
        let end = if is_default {
            vec![
                self.button("welcome-next", "Continue", ButtonVariant::Primary)
                    .on_click(self.ask(WelcomeAsk::Next))
                    .into_any_element(),
            ]
        } else if self.default.asked {
            vec![
                self.button(
                    "welcome-make-default",
                    "Open Settings again",
                    ButtonVariant::Ghost,
                )
                .on_click(self.ask(WelcomeAsk::MakeDefault))
                .into_any_element(),
                self.button("welcome-next", "Continue", ButtonVariant::Primary)
                    .on_click(self.ask(WelcomeAsk::Next))
                    .into_any_element(),
            ]
        } else {
            vec![
                self.button("welcome-next", "Not now", ButtonVariant::Ghost)
                    .on_click(self.ask(WelcomeAsk::Next))
                    .into_any_element(),
                self.button(
                    "welcome-make-default",
                    "Make default",
                    ButtonVariant::Primary,
                )
                .on_click(self.ask(WelcomeAsk::MakeDefault))
                .into_any_element(),
            ]
        };
        Card::new()
            .child(CardBody::new().child(line))
            .child(self.footer(end))
            .into_any_element()
    }

    fn layout(&self, cx: &App) -> AnyElement {
        let (light, dark) = (
            cx.theme().palette(Mode::Light),
            cx.theme().palette(Mode::Dark),
        );
        let current = cx.theme().colors();
        let (layout, arranged) = &self.layouts[self.layout];
        let ids: Vec<String> = self
            .layouts
            .iter()
            .map(|(layout, _)| layout.id().to_string())
            .collect();
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let layouts = self
            .layouts
            .iter()
            .fold(
                Choices::new("welcome-layout", self.layout),
                |choices, (layout, arranged)| {
                    choices.option(
                        window_picture(current, current, arranged.frame),
                        layout.name().to_string(),
                    )
                },
            )
            .on_change(move |choice, window, cx| {
                let mut changed = settings.clone();
                if let Some(id) = ids.get(choice) {
                    changed.layout = id.clone();
                }
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
        let mut rows = vec![
            SettingRow::new("Layout", layout_description(layout), layouts)
                .tall()
                .divided(true),
        ];
        // Arc's hidden sidebar and Zen's compact mode, where the layout has
        // one.
        if let Some(option) = layout.options().iter().find(|option| {
            option.key == AUTOHIDE && matches!(option.kind, OptionKind::Switch { .. })
        }) {
            let on = arranged.options.get(AUTOHIDE) == Some(&OptionValue::Switch(true));
            let (settings, on_intent, layout) = (
                self.settings.clone(),
                self.on_intent.clone(),
                layout.clone(),
            );
            let switch = Switch::new("welcome-autohide", on).on_change(move |on, window, cx| {
                let mut changed = settings.clone();
                changed.set_layout_option(&layout, AUTOHIDE, OptionValue::Switch(on));
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
            rows.push(
                SettingRow::new(option.label.clone(), option.description.clone(), switch)
                    .divided(true),
            );
        }
        let frame = arranged.frame;
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        let theme = Appearance::ALL
            .iter()
            .fold(
                Choices::new(
                    "welcome-theme",
                    Appearance::ALL
                        .iter()
                        .position(|appearance| *appearance == self.settings.appearance)
                        .unwrap_or(0),
                ),
                |choices, appearance| {
                    let picture = match appearance {
                        Appearance::System => window_picture(light, dark, frame),
                        Appearance::Light => window_picture(light, light, frame),
                        Appearance::Dark => window_picture(dark, dark, frame),
                    };
                    choices.option(picture, appearance.label())
                },
            )
            .on_change(move |choice, window, cx| {
                let mut changed = settings.clone();
                changed.appearance = Appearance::ALL[choice];
                on_intent(Intent::ChangeSettings(changed), window, cx);
            });
        rows.push(SettingRow::new("Theme", "Sites with a dark mode follow it.", theme).tall());
        let next = self
            .button("welcome-next", "Continue", ButtonVariant::Primary)
            .on_click(self.ask(WelcomeAsk::Next));
        Card::new()
            .children(rows)
            .child(self.footer(vec![next.into_any_element()]))
            .into_any_element()
    }

    fn done(&self, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        // What it does, then its keys, as a palette's row has them.
        let key = |keys: AnyElement, what: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(
                    div()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink)
                        .child(what),
                )
                .child(keys)
        };
        let mut keys: Vec<_> = self
            .keys
            .iter()
            .map(|(chord, what)| key(Kbd::new(chord.clone()).into_any_element(), what))
            .collect();
        // A peek has no key: a link is clicked with Shift held.
        keys.push(key(
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_1))
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2)
                .child(Kbd::new("Shift"))
                .child("click")
                .into_any_element(),
            "Peek at a link",
        ));
        let start = self
            .button("welcome-finish", "Start browsing", ButtonVariant::Primary)
            .on_click(self.ask(WelcomeAsk::Finish));
        Card::new()
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(tokens::SPACE_6))
                        .gap_y(px(tokens::SPACE_3))
                        .children(keys),
                ),
            )
            .child(self.footer(vec![start.into_any_element()]))
            .into_any_element()
    }
}

/// What a browser has to bring, in a few words.
fn offered(offers: Bring) -> String {
    let mut parts = Vec::new();
    if offers.spaces {
        parts.push("spaces");
        parts.push("favorites");
    }
    if offers.bookmarks {
        parts.push("bookmarks");
    }
    if offers.history {
        parts.push("history");
    }
    if offers.addresses {
        parts.push("addresses");
    }
    let said = match parts.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
    let mut letters = said.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => said,
    }
}

/// What a layout is, in a line: its own words, or the shipped ones'.
fn layout_description(layout: &WindowLayout) -> String {
    match layout.description() {
        "" => "Tabs in a sidebar or along the top.".to_string(),
        description => description.to_string(),
    }
}

impl RenderOnce for WelcomePage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let markers = Markers {
            steps: self.steps.clone(),
            step: self.step,
        }
        .render(window, cx);
        // A step that comes rises into place as it fades in: shown rarely,
        // and it says the page moved on. Under reduced motion it only
        // fades. The first step is there on the page's first paint.
        let shown = motion::follow_from(
            ("welcome-step", self.entered),
            if self.entered == 0 { 1. } else { 0. },
            1.,
            Timing::SLOW,
            window,
            cx,
        );
        let rise = if cx.theme().reduced_motion() {
            0.
        } else {
            ENTRANCE_RISE * (1. - shown)
        };
        let (header, card) = self.content(cx);
        let note = (self.step == Step::Import && !self.found.is_empty()).then(|| {
            div()
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_3)
                .child("To bring passwords, export them from that browser and import the file in Passwords.")
        });
        let scroll = gpui::ScrollHandle::new();
        div()
            .id("welcome")
            .track_scroll(&scroll)
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .overflow_y_scroll()
            // The darker ground the settings' cards stand on.
            .bg(colors.page)
            .text_size(px(tokens::TEXT_MD))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(COLUMN_WIDTH + 2. * built_in_page::COLUMN_MARGIN))
                    .max_w_full()
                    .px(px(built_in_page::COLUMN_MARGIN))
                    .pt(px(TOP))
                    .pb(px(32.))
                    .gap(px(tokens::SPACE_6))
                    .child(markers)
                    .child(
                        div()
                            .relative()
                            .top(px(rise))
                            .opacity(shown)
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SPACE_4))
                            .child(header)
                            .child(card)
                            .children(note),
                    ),
            )
            // The control the keys go to is brought into view.
            .child(fndn::focus::keep_in_view(&scroll))
    }
}

/// The markers of the steps, in a row of equal columns, each step's name
/// under its marker, joined by a rail at the markers' middle: the steps
/// recipe's horizontal flow, not pressable. A step done is a green check,
/// the one shown is filled with ink, those to come are rings.
struct Markers {
    steps: Vec<Step>,
    step: Step,
}

impl Markers {
    fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let colors = cx.theme().colors();
        let at = self
            .steps
            .iter()
            .position(|step| *step == self.step)
            .unwrap_or(self.steps.len());
        let count = self.steps.len();
        div()
            .flex()
            .items_start()
            .min_w_0()
            .children(self.steps.iter().enumerate().map(|(place, step)| {
                // The colours change over `base`, as the recipe's do.
                let current = motion::follow(
                    ("welcome-marker-current", place),
                    if place == at { 1. } else { 0. },
                    Timing::BASE,
                    window,
                    cx,
                );
                let complete = motion::follow(
                    ("welcome-marker-complete", place),
                    if place < at { 1. } else { 0. },
                    Timing::BASE,
                    window,
                    cx,
                );
                // The rail after a step done leads on from it: green with
                // its marker.
                let rail_complete = complete;
                let fill = mix(
                    mix(faded(colors.ink, 0.), colors.ink, current),
                    colors.green,
                    complete,
                );
                let edge = mix(
                    mix(colors.line_strong, colors.ink, current),
                    colors.green,
                    complete,
                );
                let figure = mix(colors.ink_2, colors.on_ink, current);
                let marker = div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(MARKER))
                    .rounded_full()
                    .border_1()
                    .border_color(edge)
                    .bg(fill)
                    .child(
                        div()
                            .absolute()
                            .text_size(px(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(figure)
                            .opacity(1. - complete)
                            .child(SharedString::from((place + 1).to_string())),
                    )
                    .child(
                        div().absolute().opacity(complete).child(
                            Icon::new(IconName::Check)
                                .size(px(13.))
                                .color(colors.on_accent),
                        ),
                    );
                let rail = (place + 1 < count).then(|| {
                    div()
                        .absolute()
                        .top(px(MARKER / 2. - 0.5))
                        .left(px(MARKER + 6.))
                        .right(px(6.))
                        .h(px(1.))
                        .bg(mix(colors.line, colors.green, rail_complete))
                });
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .flex_basis(px(0.))
                    .min_w_0()
                    .gap(px(6.))
                    .child(marker)
                    .children(rail)
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(mix(colors.ink_2, colors.ink, current.max(complete)))
                            .child(step.marker()),
                    )
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_says_what_it_has_to_bring() {
        let arc = Bring {
            spaces: true,
            bookmarks: false,
            history: true,
            addresses: false,
        };
        assert_eq!(offered(arc), "Spaces, favorites and history");
        let chrome = Bring {
            spaces: false,
            bookmarks: true,
            history: true,
            addresses: true,
        };
        assert_eq!(offered(chrome), "Bookmarks, history and addresses");
        let bookmarks = Bring {
            bookmarks: true,
            ..Bring::default()
        };
        assert_eq!(offered(bookmarks), "Bookmarks");
    }
}
