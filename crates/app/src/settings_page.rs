//! The settings page: what the user can choose about the browser.
//!
//! It follows fndn's settings screen: the page's title, a strip of tabs that
//! sorts the settings by what they are about, and under it cards whose rows
//! each name a setting, say what it does and end with its control. What is
//! easier shown than named, the theme and the layout, is chosen from small
//! pictures of the window.
//!
//! The page shows the settings it is given and reports each change as an
//! [`Intent`]; the shell keeps them, applies them and saves them. A change
//! takes effect at once: there is nothing to confirm or to save, except
//! forgetting the history, which cannot be undone and asks first.

mod choices;

use crate::{
    blocking::{Blocking, Status},
    history_page, page_area,
    shell::{Intent, IntentHandler},
};
use blocker::DEFAULT_LISTS;
use browser_core::{
    Command, Keymap, Settings,
    address::SEARCH_ENGINES,
    calendar::Clock,
    settings::{Appearance, Layout, Motion},
};
use choices::{Choices, window_picture};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, Kbd,
    SegmentedControl, Select, Shape, Switch, Tabs, tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

const SELECT_WIDTH: f32 = 176.;
/// How many chords are shown for a command that has several.
const CHORDS_SHOWN: usize = 2;

/// What the settings are sorted by.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    General,
    Appearance,
    Privacy,
    Shortcuts,
}

impl Section {
    const ALL: [Section; 4] = [
        Section::General,
        Section::Appearance,
        Section::Privacy,
        Section::Shortcuts,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Privacy => "Privacy",
            Section::Shortcuts => "Shortcuts",
        }
    }
}

/// Where blocking stands, as the settings tell it.
pub struct BlockingReport {
    status: Status,
    /// When the lists were fetched, in the user's words.
    fetched: Option<SharedString>,
    /// How many requests were refused since the browser started.
    refused: u64,
}

impl BlockingReport {
    pub fn of(blocking: &Blocking, clock: &Clock) -> Self {
        let status = blocking.status();
        Self {
            status,
            fetched: match status {
                Status::Following {
                    fetched: Some(fetched),
                } => Some(clock.when(fetched).into()),
                _ => None,
            },
            refused: blocking.refused(),
        }
    }

    /// The state of blocking in a few words.
    fn summary(&self) -> SharedString {
        let lists = DEFAULT_LISTS
            .iter()
            .map(|list| list.name)
            .collect::<Vec<_>>()
            .join(" and ");
        match (self.status, &self.fetched) {
            (Status::Off, _) => "Off.".into(),
            (Status::Preparing, _) => "Getting the filter lists…".into(),
            (Status::Following { .. }, Some(fetched)) => {
                format!("Following {lists}, fetched {fetched}.").into()
            }
            (Status::Following { .. }, None) => format!("Following {lists}.").into(),
            (Status::Unavailable, _) => {
                "The filter lists could not be fetched. Nothing is blocked.".into()
            }
        }
    }
}

#[derive(IntoElement)]
pub struct SettingsPage {
    settings: Settings,
    pages_remembered: usize,
    blocking: BlockingReport,
    shortcuts: Vec<Shortcut>,
    on_intent: IntentHandler,
}

struct Shortcut {
    command: SharedString,
    chords: Vec<SharedString>,
}

impl SettingsPage {
    pub fn new(
        settings: &Settings,
        pages_remembered: usize,
        blocking: BlockingReport,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            settings: settings.clone(),
            pages_remembered,
            blocking,
            shortcuts: Command::LISTED
                .iter()
                .map(|command| Shortcut {
                    command: command.label().into(),
                    chords: keymap
                        .chords_for(*command)
                        .take(CHORDS_SHOWN)
                        .map(|chord| chord.to_string().into())
                        .collect(),
                })
                .filter(|shortcut| !shortcut.chords.is_empty())
                .collect(),
            on_intent,
        }
    }

    /// What a control calls with the choice made on it: the settings are
    /// changed by `edit` and handed to the shell.
    fn change(
        &self,
        edit: fn(&mut Settings, usize),
    ) -> impl Fn(usize, &mut Window, &mut App) + 'static {
        let (settings, on_intent) = (self.settings.clone(), self.on_intent.clone());
        move |choice, window, cx| {
            let mut changed = settings.clone();
            edit(&mut changed, choice);
            on_intent(Intent::ChangeSettings(changed), window, cx);
        }
    }

    fn general(&self) -> Vec<AnyElement> {
        let reopen = self.change(|settings, on| settings.restore_tabs = on == 1);
        let engine = self.settings.search_engine();
        let engines = SEARCH_ENGINES
            .iter()
            .fold(
                Select::new(
                    "search-engine",
                    SEARCH_ENGINES
                        .iter()
                        .position(|candidate| candidate == engine)
                        .unwrap_or(0),
                    px(SELECT_WIDTH),
                ),
                |select, engine| select.option(engine.name),
            )
            .on_change(
                self.change(|settings, choice| settings.set_search_engine(&SEARCH_ENGINES[choice])),
            );
        vec![
            card(
                Card::new().title("Startup"),
                vec![Row::new(
                    "Reopen tabs",
                    "Start with the tabs that were open last time.",
                    Switch::new("restore-tabs", self.settings.restore_tabs)
                        .on_change(move |on, window, cx| reopen(usize::from(on), window, cx)),
                )],
            ),
            card(
                Card::new()
                    .title("Search")
                    .description("From the command bar."),
                vec![Row::new(
                    "Search engine",
                    format!(
                        "Where a search goes. A bang sends one search elsewhere: !{} for {}.",
                        engine.bang, engine.name
                    ),
                    engines,
                )],
            ),
        ]
    }

    fn appearance(&self, cx: &App) -> Vec<AnyElement> {
        let (light, dark) = (&tokens::LIGHT, &tokens::DARK);
        let current = cx.theme().colors();
        let layout = self.settings.layout;
        let theme = Appearance::ALL
            .iter()
            .fold(
                Choices::new(
                    "theme",
                    position(&Appearance::ALL, self.settings.appearance),
                ),
                |choices, appearance| {
                    let picture = match appearance {
                        // Half of each: it is one or the other with the system.
                        Appearance::System => window_picture(light, dark, layout),
                        Appearance::Light => window_picture(light, light, layout),
                        Appearance::Dark => window_picture(dark, dark, layout),
                    };
                    choices.option(picture, appearance.label())
                },
            )
            .on_change(
                self.change(|settings, choice| settings.appearance = Appearance::ALL[choice]),
            );
        let layouts = Layout::ALL
            .iter()
            .fold(
                Choices::new("layout", position(&Layout::ALL, layout)),
                |choices, layout| {
                    choices.option(window_picture(current, current, *layout), layout.label())
                },
            )
            .on_change(self.change(|settings, choice| settings.layout = Layout::ALL[choice]));
        let motion = Motion::ALL
            .iter()
            .fold(
                SegmentedControl::new("motion", position(&Motion::ALL, self.settings.motion)),
                |control, choice| control.option(choice.label()),
            )
            .shape(Shape::Rounded)
            .on_change(self.change(|settings, choice| settings.motion = Motion::ALL[choice]));
        vec![card(
            Card::new()
                .title("Appearance")
                .description("How the browser looks, and the sites in it."),
            vec![
                Row::new(
                    "Theme",
                    "Light, dark, or as your system is. Sites that have both follow.",
                    theme,
                )
                .tall(),
                Row::new(
                    "Sidebar",
                    "Which side of the window the sidebar stands on.",
                    layouts,
                )
                .tall(),
                Row::new(
                    "Motion",
                    "Reduced keeps fades and drops what travels across the screen.",
                    motion,
                ),
            ],
        )]
    }

    /// The card of the blocker: whether it is on, what it did, and the
    /// sites it leaves alone.
    fn blocking(&self, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let toggle = self.change(|settings, on| settings.blocking = on == 1);
        let mut rows = vec![Row::new(
            "Block ads and trackers",
            format!(
                "Requests for ads and trackers are refused before they leave your computer. \
                 To leave a site alone, run “{}” from the command bar.",
                Command::ToggleBlocking.label()
            ),
            Switch::new("blocking", self.settings.blocking)
                .on_change(move |on, window, cx| toggle(usize::from(on), window, cx)),
        )];
        if self.settings.blocking {
            rows.push(Row::new(
                "Refused requests",
                "Since the browser started.",
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink_2)
                    .child(grouped(self.blocking.refused)),
            ));
            // An exempt site is named by its place among them: the settings
            // hold them in the order they are shown.
            let block_again = Rc::new(self.change(|settings, place| {
                let site = settings.exempt_sites().nth(place).map(str::to_string);
                if let Some(site) = site {
                    settings.set_exempt(&site, false);
                }
            }));
            for (place, site) in self.settings.exempt_sites().enumerate() {
                let block_again = block_again.clone();
                rows.push(Row::new(
                    site.to_string(),
                    "Nothing is blocked on this site.",
                    Button::new(("block-again", place))
                        .label("Block again")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(move |_, window, cx| block_again(place, window, cx)),
                ));
            }
        }
        card(
            Card::new()
                .title("Ads and trackers")
                .description(self.blocking.summary()),
            rows,
        )
    }

    fn privacy(&self, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let remembered = self.pages_remembered;
        let confirming = window.use_keyed_state("confirming-clear-history", cx, |_, _| false);
        let is_confirming = *confirming.read(cx);
        let confirm = |to: bool| {
            let confirming = confirming.clone();
            move |cx: &mut App| {
                confirming.update(cx, |confirming, cx| {
                    *confirming = to;
                    cx.notify();
                })
            }
        };
        let show_history = {
            let on_intent = self.on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(Command::ShowHistory), window, cx)
            }
        };
        let dialog = AlertDialog::new("confirm-clear-history", is_confirming)
            .title("Clear history?")
            .description(history_page::clearing_does(remembered))
            .action("Clear history")
            .danger()
            .on_cancel({
                let close = confirm(false);
                move |_, cx| close(cx)
            })
            .on_action({
                let (close, on_intent) = (confirm(false), self.on_intent.clone());
                move |window, cx| {
                    close(cx);
                    on_intent(Intent::ClearHistory, window, cx);
                }
            });
        vec![
            self.blocking(cx),
            card(
                Card::new()
                    .title("History")
                    .description("Kept on this computer only."),
                vec![Row::new(
                    "Visited pages",
                    match remembered {
                        0 => "No page is remembered yet.".to_string(),
                        1 => "1 page is remembered, to complete what you type.".to_string(),
                        pages => {
                            format!("{pages} pages are remembered, to complete what you type.")
                        }
                    },
                    Button::new("show-history")
                        .label("Show history")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(show_history),
                )],
            ),
            // The zone says what it is by its title and its red-edged button.
            // The filled red is kept for the dialog, where it is decided.
            card(
                Card::new().title("Danger zone").danger().child(dialog),
                vec![Row::new(
                    "Clear history",
                    "Forget every page you visited. Open tabs, cookies and site data stay.",
                    Button::new("clear-history")
                        .label("Clear history")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .variant(ButtonVariant::DangerOutline)
                        .disabled(remembered == 0)
                        .on_click({
                            let open = confirm(true);
                            move |_, _, cx| open(cx)
                        }),
                )],
            ),
        ]
    }

    fn shortcuts(&self, cx: &App) -> Vec<AnyElement> {
        let line = cx.theme().colors().line_soft;
        let last = self.shortcuts.len().saturating_sub(1);
        vec![
            Card::new()
                .title("Keyboard shortcuts")
                .description("They cannot be changed yet.")
                .children(self.shortcuts.iter().enumerate().map(|(index, shortcut)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_4))
                        .min_h(px(36.))
                        .px(px(tokens::SPACE_3))
                        .text_size(px(tokens::TEXT_SM))
                        .border_color(line)
                        .when(index < last, |row| row.border_b_1())
                        .child(div().flex_1().min_w_0().child(shortcut.command.clone()))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(tokens::SPACE_2))
                                .children(shortcut.chords.iter().cloned().map(Kbd::new)),
                        )
                }))
                .into_any_element(),
        ]
    }
}

impl RenderOnce for SettingsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = window.use_keyed_state("settings-section", cx, |_, _| Section::General);
        let section = *shown.read(cx);
        let cards = match section {
            Section::General => self.general(),
            Section::Appearance => self.appearance(cx),
            Section::Privacy => self.privacy(window, cx),
            Section::Shortcuts => self.shortcuts(cx),
        };
        let tabs = Section::ALL
            .iter()
            .fold(
                Tabs::new("settings-tabs", position(&Section::ALL, section)),
                |tabs, section| tabs.tab(section.label()),
            )
            .on_change(move |choice, _, cx| {
                shown.update(cx, |shown, cx| {
                    *shown = Section::ALL[choice];
                    cx.notify();
                })
            });

        div()
            .id("settings-page")
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .overflow_y_scroll()
            .text_size(px(tokens::TEXT_MD))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(page_area::COLUMN_WIDTH))
                    .max_w_full()
                    .px(px(tokens::SPACE_6))
                    .py(px(32.))
                    .gap(px(tokens::SPACE_4))
                    // The page's one title.
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_XL))
                            .line_height(px(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(tabs)
                    .children(cards),
            )
    }
}

/// A count with its thousands set apart: 12,480.
fn grouped(count: u64) -> String {
    let digits = count.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && (digits.len() - place).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// Where `choice` is among `choices`.
fn position<T: PartialEq>(choices: &[T], choice: T) -> usize {
    choices
        .iter()
        .position(|candidate| *candidate == choice)
        .unwrap_or(0)
}

/// `card` with a row for each setting, a line between them.
fn card(card: Card, rows: Vec<Row>) -> AnyElement {
    let last = rows.len().saturating_sub(1);
    card.children(
        rows.into_iter()
            .enumerate()
            .map(|(place, row)| row.divided(place < last)),
    )
    .into_any_element()
}

/// A setting: its name and what it does, and its control at the end.
#[derive(IntoElement)]
struct Row {
    title: SharedString,
    hint: SharedString,
    control: AnyElement,
    /// A line parts the row from the next.
    divided: bool,
    /// The control is taller than the name and what it does: they start at
    /// its top, and are not centred beside it.
    tall: bool,
}

impl Row {
    fn new(
        title: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            title: title.into(),
            hint: hint.into(),
            control: control.into_any_element(),
            divided: false,
            tall: false,
        }
    }

    fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    fn divided(mut self, divided: bool) -> Self {
        self.divided = divided;
        self
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        CardBody::new().divided(self.divided).child(
            div()
                .flex()
                .flex_wrap()
                .map(|row| {
                    if self.tall {
                        row.items_start()
                    } else {
                        row.items_center()
                    }
                })
                .justify_between()
                .gap_x(px(tokens::SPACE_6))
                .gap_y(px(tokens::SPACE_2))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(200.))
                        .gap(px(2.))
                        .child(self.title)
                        .child(
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(cx.theme().colors().ink_2)
                                .child(self.hint),
                        ),
                )
                .child(div().flex_none().child(self.control)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::grouped;

    #[test]
    fn thousands_are_set_apart() {
        assert_eq!(grouped(0), "0");
        assert_eq!(grouped(999), "999");
        assert_eq!(grouped(1_000), "1,000");
        assert_eq!(grouped(12_480), "12,480");
        assert_eq!(grouped(1_234_567), "1,234,567");
    }
}
