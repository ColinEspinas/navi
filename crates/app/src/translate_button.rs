//! Translating the page in view, offered at the end of the address field:
//! a quiet button, beside reader view's, on a page in a language the user
//! does not read, and the small panel it opens.
//!
//! The button rings with how far the model is downloaded the first time,
//! and stays pressed while the page shows its translation. The panel says
//! from what into what, translates or shows the original, and keeps what
//! the user says about that language on that site, except in a private
//! tab, which keeps nothing.

use crate::{
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Command,
    translation::{Pair, SiteChoice, name_of},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    IconName, Popover, Shape, Switch, SwitchSize, tokens,
};
use gpui::{
    App, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    Pixels, RenderOnce, SharedString, Styled as _, Window, div, point, prelude::FluentBuilder as _,
    px,
};

/// As wide as the blocker's panel, which opens from the same field.
const WIDTH: f32 = 264.;

/// What the user does with translation, from the address field.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Opens the panel, or closes it.
    TogglePanel,
    DismissPanel,
    /// Translates the page, or shows its original.
    Toggle,
    /// Keeps, or forgets, what the user says about the page's language on
    /// its site.
    Choose(Option<SiteChoice>),
    /// Deletes the model of a pair of languages kept in the profile: from
    /// the settings.
    DeleteModel(Pair),
    /// Shows the folder the models are kept in: from the settings.
    OpenFolder,
}

/// Where translating the page in view is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    /// It is not translated.
    Original,
    /// What it needs is downloading: how far, from 0 to 1.
    Downloading(f32),
    /// Its text is on its way to the translator for the first time.
    Starting,
    /// It shows its translation.
    Translated,
}

/// The page in view, as the button tells it.
#[derive(Clone, Debug)]
pub struct TranslateHere {
    pub from: &'static str,
    pub to: &'static str,
    pub status: Status,
    /// What the user said about the page's language on its site.
    pub choice: Option<SiteChoice>,
    /// The site, as the panel names it.
    pub site: SharedString,
    /// The tab is private: nothing it does is kept.
    pub private: bool,
    pub panel_open: bool,
    /// What went wrong the last time, said in the panel.
    pub problem: Option<SharedString>,
}

#[derive(IntoElement)]
pub struct TranslateButton {
    here: TranslateHere,
    /// How far under the button the panel drops: to under the field.
    drop: Pixels,
    on_intent: IntentHandler,
}

impl TranslateButton {
    pub fn new(here: TranslateHere, drop: Pixels, on_intent: IntentHandler) -> Self {
        Self {
            here,
            drop,
            on_intent,
        }
    }
}

fn name(code: &str) -> &str {
    name_of(code).unwrap_or(code)
}

impl RenderOnce for TranslateButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            here,
            drop,
            on_intent,
        } = self;
        let (from, to) = (name(here.from), name(here.to));
        let progress = match here.status {
            Status::Downloading(progress) => Some(progress),
            _ => None,
        };
        let translated = here.status == Status::Translated;
        let act = |act: Act| {
            let on_intent = on_intent.clone();
            move |window: &mut Window, cx: &mut App| {
                on_intent(Intent::Translation(act.clone()), window, cx)
            }
        };
        let toggle_panel = act(Act::TogglePanel);
        // Pressing outside the open panel closes it, and the button is
        // outside it: what the panel was when the button was pressed says
        // whether releasing it opens the panel, as with the blocker's.
        let panel_open = here.panel_open;
        let pressed_open = window.use_keyed_state("translate-here-press", cx, |_, _| false);
        let note_press = {
            let pressed_open = pressed_open.clone();
            move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                pressed_open.update(cx, |was_open, _| *was_open = panel_open);
            }
        };
        // fndn's button inside a field, as reader view's: ghost, the
        // smallest, quiet until the pointer is on it, pressed while the page
        // is translated or its panel open.
        let button = Button::new("translate-here")
            .icon(IconName::Translate)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .muted()
            .open(translated || here.panel_open)
            .progress(progress)
            .when(!here.panel_open, |button| {
                button.tooltip(
                    if translated {
                        format!("Translated from {from}")
                    } else {
                        format!("Translate from {from}")
                    },
                    None::<SharedString>,
                )
            })
            .on_click(move |_, window, cx| {
                if !*pressed_open.read(cx) {
                    toggle_panel(window, cx)
                }
            });

        let status: SharedString = match here.status {
            Status::Original => format!("{from} to {to}.").into(),
            Status::Downloading(progress) => format!(
                "Downloading {from} once, then it works offline. {}%",
                (progress * 100.).round() as u32
            )
            .into(),
            Status::Starting => "Translating…".into(),
            Status::Translated => format!("Translated from {from} to {to}.").into(),
        };
        let body = CardBody::new()
            .divided(true)
            .child(
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_2)
                    .child(status),
            )
            .when_some(here.problem.clone(), |body, problem| {
                body.child(
                    div()
                        .pt(px(tokens::SPACE_1))
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.red)
                        .child(problem),
                )
            });
        // What the user says of the language on the site: one or the other,
        // or neither. A private tab keeps nothing, so it offers neither.
        let rows = (!here.private).then(|| {
            let switch = |id: &'static str, choice: SiteChoice| {
                let chosen = here.choice == Some(choice);
                let choose = act(Act::Choose((!chosen).then_some(choice)));
                Switch::new(id, chosen)
                    .size(SwitchSize::Sm)
                    .on_change(move |_, window, cx| choose(window, cx))
            };
            [
                SettingRow::named(
                    format!("Always translate {from} here"),
                    switch("translate-always", SiteChoice::Always),
                )
                .dense()
                .divided(true),
                SettingRow::named(
                    format!("Never translate {from} here"),
                    switch("translate-never", SiteChoice::Never),
                )
                .dense(),
            ]
        });
        let toggle = act(Act::Toggle);
        let settings = {
            let on_intent = on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(Command::OpenSettings), window, cx)
            }
        };
        let busy = matches!(here.status, Status::Downloading(_) | Status::Starting);
        let footer = CardFooter::new()
            .child(
                Button::new("translate-toggle")
                    .label(if translated || busy {
                        "Show original"
                    } else {
                        "Translate"
                    })
                    .variant(if translated || busy {
                        ButtonVariant::Outline
                    } else {
                        ButtonVariant::Primary
                    })
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| toggle(window, cx)),
            )
            .child(
                Button::new("translate-settings")
                    .label("Settings")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(settings),
            );
        let dismiss = act(Act::DismissPanel);
        let panel = Popover::new("translate-panel", here.panel_open)
            .takes_keys(true)
            .end()
            .flush()
            .offset(point(px(0.), drop))
            .width(px(WIDTH))
            .on_dismiss(dismiss)
            .child(CardHeader::new("Translate").description(here.site.clone()))
            .child(body)
            .children(rows.into_iter().flatten())
            .child(footer);

        div()
            .relative()
            .flex_none()
            .child(
                div()
                    .on_mouse_down(MouseButton::Left, note_press)
                    .child(button),
            )
            .child(panel)
    }
}
