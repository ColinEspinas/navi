//! The settings page: what the user can choose about the browser.
//!
//! The page's title, a strip of tabs that sorts the settings by what they
//! are about, and under it groups of settings. A group says what it is about
//! and has a row for each setting: its name and what it does in a column on
//! the left, its control in a column on the right, a line between rows.
//! What is easier shown than named is chosen from small pictures.
//!
//! The page shows the settings it is given and reports each change as an
//! [`Intent`]; the shell keeps them, applies them and saves them. A change
//! takes effect at once: there is nothing to confirm or to save, except
//! forgetting the history, which cannot be undone and asks first.

mod choices;

use crate::{
    blocking::{Blocking, Status},
    history_page,
    shell::{Intent, IntentHandler},
};
use blocker::DEFAULT_LISTS;
use browser_core::{
    Command, Keymap, Settings,
    address::SEARCH_ENGINES,
    calendar::Clock,
    settings::{Appearance, Layout, Motion},
};
use choices::{Choices, system_picture, window_picture};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Kbd, SegmentedControl,
    Select, Shape, Switch, Tabs, tokens,
};
use gpui::{
    AnyElement, App, ClickEvent, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// The widths of the page, of the column that names the settings, and the
/// least the column of their controls keeps before it goes under the names.
const WIDTH: f32 = 880.;
const NAMES_WIDTH: f32 = 280.;
const CONTROLS_MIN_WIDTH: f32 = 240.;
const SELECT_WIDTH: f32 = 200.;
/// How wide the list of exempt sites gets.
const SITES_WIDTH: f32 = 360.;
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

    fn general(&self) -> Vec<Group> {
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
            Group::new("Startup")
                .description("What the browser opens with.")
                .row(Row::new(
                    "Reopen tabs",
                    "Start with the tabs that were open last time.",
                    Switch::new("restore-tabs", self.settings.restore_tabs)
                        .on_change(move |on, window, cx| reopen(usize::from(on), window, cx)),
                )),
            Group::new("Search")
                .description("What you type in the command bar that is not an address.")
                .row(Row::new(
                    "Search engine",
                    format!(
                        "Where a search goes. A bang sends one search elsewhere: !{} for {}.",
                        engine.bang, engine.name
                    ),
                    engines,
                )),
        ]
    }

    fn appearance(&self, cx: &App) -> Vec<Group> {
        let layout = self.settings.layout;
        let theme = Appearance::ALL
            .iter()
            .fold(
                Choices::new(
                    "theme",
                    position(&Appearance::ALL, self.settings.appearance),
                ),
                |choices, appearance| {
                    let (picture, hint) = match appearance {
                        Appearance::System => (system_picture(layout), "As your system is."),
                        Appearance::Light => (
                            window_picture(&tokens::LIGHT, layout),
                            "Bright, for the day.",
                        ),
                        Appearance::Dark => {
                            (window_picture(&tokens::DARK, layout), "Dim, easy at night.")
                        }
                    };
                    choices.option(picture, appearance.label(), hint)
                },
            )
            .on_change(
                self.change(|settings, choice| settings.appearance = Appearance::ALL[choice]),
            );
        let palette = cx.theme().colors();
        let layouts = Layout::ALL
            .iter()
            .fold(
                Choices::new("layout", position(&Layout::ALL, layout)),
                |choices, layout| {
                    choices.option(
                        window_picture(palette, *layout),
                        layout.label(),
                        layout.hint(),
                    )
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
        vec![
            Group::new("Appearance")
                .description("How the browser looks, and the sites in it.")
                .row(Row::new(
                    "Theme",
                    "Sites that have a light and a dark look follow the browser.",
                    theme,
                ))
                .row(Row::new(
                    "Layout",
                    "Where the sidebar stands in the window.",
                    layouts,
                ))
                .row(Row::new(
                    "Motion",
                    "Reduced keeps fades and drops what travels across the screen.",
                    motion,
                )),
        ]
    }

    /// The blocker: whether it is on, what it did, and the sites it leaves
    /// alone.
    fn blocking(&self, cx: &App) -> Group {
        let colors = cx.theme().colors();
        let toggle = self.change(|settings, on| settings.blocking = on == 1);
        // An exempt site is named by its place among them: the settings hold
        // them in the order they are shown.
        let block_again = Rc::new(self.change(|settings, place| {
            let site = settings.exempt_sites().nth(place).map(str::to_string);
            if let Some(site) = site {
                settings.set_exempt(&site, false);
            }
        }));
        let sites = self
            .settings
            .exempt_sites()
            .enumerate()
            .map(|(place, site)| {
                let block_again = block_again.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_4))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(SharedString::from(site.to_string())),
                    )
                    .child(
                        Button::new(("block-again", place))
                            .label("Block again")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(move |_, window, cx| block_again(place, window, cx)),
                    )
            })
            .collect::<Vec<_>>();
        let sites = if sites.is_empty() {
            div().text_color(colors.ink_3).child("None")
        } else {
            div()
                .flex()
                .flex_col()
                .w(px(SITES_WIDTH))
                .max_w_full()
                .gap(px(tokens::SPACE_2))
                .children(sites)
        };

        Group::new("Ads and trackers")
            .description(self.blocking.summary())
            .row(Row::new(
                "Block ads and trackers",
                "What the filter lists name as an ad or a tracker is refused before it leaves \
                 your computer.",
                Switch::new("blocking", self.settings.blocking)
                    .on_change(move |on, window, cx| toggle(usize::from(on), window, cx)),
            ))
            .when(self.settings.blocking, |group| {
                group
                    .row(Row::new(
                        "Refused requests",
                        "Since the browser started.",
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(grouped(self.blocking.refused)),
                    ))
                    .row(Row::new(
                        "Allowed sites",
                        format!(
                            "Nothing is blocked on these sites. Add the one you are on with \
                             “{}” in the command bar.",
                            Command::ToggleBlocking.label()
                        ),
                        sites,
                    ))
            })
    }

    fn privacy(&self, window: &mut Window, cx: &mut App) -> Vec<Group> {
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
            Group::new("History")
                .description("Kept on this computer only.")
                .row(Row::new(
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
                ))
                // The red-edged button says what the row is. The filled red
                // is kept for the dialog, where it is decided.
                .row(Row::new(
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
                ))
                .child(dialog),
        ]
    }

    fn shortcuts(&self) -> Vec<Group> {
        vec![self.shortcuts.iter().fold(
            Group::new("Keyboard shortcuts").description("They cannot be changed yet."),
            |group, shortcut| {
                group.row(Row::short(
                    shortcut.command.clone(),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .children(shortcut.chords.iter().cloned().map(Kbd::new)),
                ))
            },
        )]
    }
}

impl RenderOnce for SettingsPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = window.use_keyed_state("settings-section", cx, |_, _| Section::General);
        let section = *shown.read(cx);
        let groups = match section {
            Section::General => self.general(),
            Section::Appearance => self.appearance(cx),
            Section::Privacy => self.privacy(window, cx),
            Section::Shortcuts => self.shortcuts(),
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
                    .w(px(WIDTH))
                    .max_w_full()
                    .px(px(tokens::SPACE_6))
                    .py(px(32.))
                    .gap(px(tokens::SPACE_5))
                    // The page's one title.
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_XL))
                            .line_height(px(28.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(tabs)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .pt(px(tokens::SPACE_2))
                            .gap(px(tokens::SPACE_6))
                            .children(groups),
                    ),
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

/// Settings that go together: what they are about, then a row for each,
/// with a line under the heading and between the rows.
#[derive(IntoElement)]
struct Group {
    title: &'static str,
    description: Option<SharedString>,
    rows: Vec<Row>,
    /// What belongs with the group and has no place of its own: a dialog.
    others: Vec<AnyElement>,
}

impl Group {
    fn new(title: &'static str) -> Self {
        Self {
            title,
            description: None,
            rows: Vec::new(),
            others: Vec::new(),
        }
    }

    fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    fn child(mut self, other: impl IntoElement) -> Self {
        self.others.push(other.into_any_element());
        self
    }

    fn when(self, condition: bool, then: impl FnOnce(Self) -> Self) -> Self {
        if condition { then(self) } else { self }
    }
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let last = self.rows.len().saturating_sub(1);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .pb(px(tokens::SPACE_4))
                    .border_b_1()
                    .border_color(colors.line_soft)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title))
                    .when_some(self.description, |heading, description| {
                        heading.child(
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(colors.ink_2)
                                .child(description),
                        )
                    }),
            )
            .children(self.rows.into_iter().enumerate().map(|(place, row)| {
                div()
                    .border_color(colors.line_soft)
                    .when(place < last, |line| line.border_b_1())
                    .child(row)
            }))
            .children(self.others)
    }
}

/// A setting: its name and what it does on the left, its control on the
/// right. In a window too narrow for both, the control goes under the name.
#[derive(IntoElement)]
struct Row {
    title: SharedString,
    hint: Option<SharedString>,
    control: AnyElement,
}

impl Row {
    fn new(
        title: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            title: title.into(),
            hint: Some(hint.into()),
            control: control.into_any_element(),
        }
    }

    /// A row of a list of many: one line, with nothing to explain.
    fn short(title: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            title: title.into(),
            hint: None,
            control: control.into_any_element(),
        }
    }
}

impl RenderOnce for Row {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let short = self.hint.is_none();
        div()
            .flex()
            .flex_wrap()
            .gap_x(px(tokens::SPACE_6))
            .gap_y(px(tokens::SPACE_3))
            .map(|row| {
                if short {
                    row.items_center()
                        .py(px(tokens::SPACE_2))
                        .text_size(px(tokens::TEXT_SM))
                } else {
                    row.items_start().py(px(tokens::SPACE_5))
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(NAMES_WIDTH))
                    .max_w_full()
                    .gap(px(2.))
                    .child(
                        div()
                            .when(!short, |title| title.font_weight(FontWeight::MEDIUM))
                            .child(self.title),
                    )
                    .when_some(self.hint, |names, hint| {
                        names.child(
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(cx.theme().colors().ink_2)
                                .child(hint),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w(px(CONTROLS_MIN_WIDTH))
                    .child(self.control),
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
