//! The history page: the pages the user visited, the last first, to find one
//! again, to forget one or a whole site, or to clear browsing data.
//!
//! The page holds what narrows the list (the words typed, the period) and a
//! copy of the history as the shell last gave it. It changes nothing itself:
//! it tells the shell what the user asked for.

use crate::built_in_page::{COLUMN_MARGIN, COLUMN_WIDTH};
use crate::site_icons::{self, SiteIcons};
use browser_core::{
    History, address,
    calendar::{Clock, Period},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardBody, Column, EmptyState,
    EmptyStateSize, Icon, IconName, InputGroup, Menu, MenuItem, PageHeader, Select, Shape, Table,
    TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FontWeight, Image,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::{rc::Rc, sync::Arc};

/// The measure of the column: wide enough for a title beside its site.
const PERIOD_WIDTH: f32 = 176.;
const WHEN_WIDTH: f32 = 150.;
const SITE_ICON: f32 = 16.;

pub enum HistoryPageEvent {
    /// Open this visited page.
    Open(String),
    /// Forget this visited page.
    Forget(String),
    /// Ask whether to forget this site, and forget it.
    ForgetSite(String),
    /// Ask what browsing data to clear.
    Clear,
    /// Show the tabs the archive keeps.
    ShowArchive,
    /// Reopen this, of what was closed.
    Reopen(Reopen),
}

/// What of the recently closed is reopened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reopen {
    /// The tab of the window closed this many tabs before the last one.
    Tab(usize),
    /// The normal window closed this many windows before the last one.
    Window(usize),
}

/// One row of what was closed, as the page lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClosedRow {
    /// A tab of the window, as [`Reopen::Tab`] names it.
    Tab {
        back: usize,
        label: String,
        url: String,
    },
    /// A normal window closed, as [`Reopen::Window`] names it: "Window · 3
    /// tabs", and the names of its spaces.
    Window {
        back: usize,
        label: String,
        spaces: String,
    },
}

pub struct HistoryPage {
    search: Entity<TextField>,
    period: Period,
    history: History,
    /// Which state of the shell's history and icons this page copied.
    revision: Option<u64>,
    icons: SiteIcons,
    clock: Clock,
    /// The rows the table shows: what of the history is left once narrowed.
    rows: Rc<[Row]>,
    /// What was closed and can be reopened, the last first.
    closed: Vec<ClosedRow>,
}

struct Row {
    url: String,
    title: SharedString,
    site: SharedString,
    when: SharedString,
    icon: Option<Arc<Image>>,
}

impl EventEmitter<HistoryPageEvent> for HistoryPage {}

impl HistoryPage {
    pub fn new(clock: Clock, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search history"));
        cx.subscribe(&search, |page, _, event, cx| match event {
            TextFieldEvent::Changed => page.narrow(cx),
        })
        .detach();
        Self {
            search,
            period: Period::default(),
            history: History::new(),
            revision: None,
            icons: SiteIcons::default(),
            clock,
            rows: Rc::new([]),
            closed: Vec::new(),
        }
    }

    /// Shows what was closed and can be reopened, the last first.
    pub fn show_closed(&mut self, closed: Vec<ClosedRow>, cx: &mut Context<Self>) {
        if self.closed != closed {
            self.closed = closed;
            cx.notify();
        }
    }

    /// The list of what was closed: the windows, then the tabs of this one.
    fn closed_card(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let last = self.closed.len().saturating_sub(1);
        let rows = self.closed.iter().enumerate().map(|(place, row)| {
            let (reopen, icon, label, about) = match row {
                ClosedRow::Tab { back, label, url } => {
                    let site = address::site_of(url);
                    let icon =
                        crate::site_icons::mark(self.icons.get(site).cloned(), SITE_ICON, cx);
                    (Reopen::Tab(*back), icon, label.clone(), site.to_string())
                }
                ClosedRow::Window {
                    back,
                    label,
                    spaces,
                } => (
                    Reopen::Window(*back),
                    Icon::new(IconName::AppWindow)
                        .size(px(SITE_ICON))
                        .color(colors.ink_2)
                        .into_any_element(),
                    label.clone(),
                    spaces.clone(),
                ),
            };
            let emit = move |cx: &mut Context<Self>| cx.emit(HistoryPageEvent::Reopen(reopen));
            CardBody::new()
                .divided(place < last)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(tokens::SPACE_3))
                        .child(icon)
                        .child(
                            div()
                                .id(("closed-link", place))
                                .map(|link| {
                                    fndn::focus::pressable(
                                        link,
                                        &("closed-link", place).into(),
                                        tokens::RADIUS_CHIP,
                                        window,
                                        cx,
                                    )
                                })
                                .min_w_0()
                                .truncate()
                                .cursor_pointer()
                                .hover(|title| title.underline())
                                .on_click(cx.listener(move |_, _, _, cx| emit(cx)))
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(tokens::TEXT_XS))
                                .text_color(colors.ink_2)
                                .child(about),
                        )
                        .child(
                            Button::new(("reopen-closed", place))
                                .icon(IconName::ArrowCounterClockwise)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Xs)
                                .shape(Shape::Rounded)
                                .muted()
                                .tooltip("Reopen", None::<SharedString>)
                                .on_click(cx.listener(move |_, _, _, cx| emit(cx))),
                        ),
                )
                .into_any_element()
        });
        Card::new()
            .title("Recently closed")
            .children(rows.collect::<Vec<_>>())
            .into_any_element()
    }

    /// Shows the history and the icons of its sites as they are at
    /// `revision`, a number that changes when one of them does: what is
    /// already shown is not copied again.
    pub fn show(
        &mut self,
        history: &History,
        icons: &SiteIcons,
        revision: u64,
        clock: Clock,
        cx: &mut Context<Self>,
    ) {
        // The words that say when a page was visited change with the time.
        let same_minute = self.clock.now / 60 == clock.now / 60;
        if self.revision == Some(revision) && same_minute {
            return;
        }
        if self.revision != Some(revision) {
            self.history = history.clone();
            self.icons.clone_from(icons);
            self.revision = Some(revision);
        }
        self.clock = clock;
        self.narrow(cx);
    }

    /// Starts over: nothing typed, every period. For a page opened anew, as
    /// the page itself outlives the tab it is shown in.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.period = Period::default();
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.narrow(cx);
    }

    /// Works out the rows again, from what the user typed and chose.
    fn narrow(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).text().to_string();
        self.rows = self
            .history
            .visited(&query, self.period, &self.clock)
            .into_iter()
            .map(|visited| {
                let site = address::site_of(&visited.url);
                Row {
                    url: visited.url.clone(),
                    title: if visited.title.is_empty() {
                        address::display(&visited.url).to_string().into()
                    } else {
                        visited.title.clone().into()
                    },
                    site: site.to_string().into(),
                    when: self.clock.when(visited.last_visit).into(),
                    icon: self.icons.get(site).cloned(),
                }
            })
            .collect();
        cx.notify();
    }
}

impl Render for HistoryPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.weak_entity();
        let remembered = self.history.len();

        let header = PageHeader::new("History")
            // The tabs that were closed are found with the pages visited.
            .action(
                Button::new("show-archive")
                    .icon(IconName::Stack)
                    .label("Archived tabs")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryPageEvent::ShowArchive))),
            )
            .action(
                Button::new("clear-browsing-data")
                    .icon(IconName::Trash)
                    .label("Clear browsing data")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(HistoryPageEvent::Clear))),
            );

        let period = Period::ALL
            .iter()
            .fold(
                Select::new(
                    "history-period",
                    Period::ALL
                        .iter()
                        .position(|period| *period == self.period)
                        .unwrap_or(0),
                    px(PERIOD_WIDTH),
                ),
                |select, period| select.option(period.label()),
            )
            .on_change({
                let page = page.clone();
                move |choice, _, cx| {
                    page.update(cx, |page, cx| {
                        page.period = Period::ALL[choice];
                        page.narrow(cx);
                    })
                    .ok();
                }
            });
        let filters = div()
            .flex()
            .flex_none()
            .gap(px(tokens::SPACE_2))
            .child(
                div().flex_1().min_w_0().child(
                    InputGroup::new("history-search", self.search.clone())
                        .start(IconName::MagnifyingGlass),
                ),
            )
            .child(period);

        let list = if self.rows.is_empty() {
            let (title, hint) = if remembered == 0 {
                ("Your history is empty", "Pages you visit appear here.")
            } else {
                ("No pages match", "Try another search or time range.")
            };
            // What stands where the list would be: fndn's empty state.
            EmptyState::new(title)
                .hint(hint)
                .icon(IconName::MagnifyingGlass)
                .size(EmptyStateSize::Block)
                .into_any_element()
        } else {
            let (rows, page) = (self.rows.clone(), page.clone());
            Table::new("history-table")
                .column(Column::new("Page"))
                .column(Column::new("Visited").width(px(WHEN_WIDTH)).numeric())
                .column(Column::actions())
                .rows(rows.len(), move |range, window, cx| {
                    rows[range.clone()]
                        .iter()
                        .zip(range)
                        .map(|(row, index)| row.cells(index, page.clone(), window, cx))
                        .collect()
                })
                .into_any_element()
        };

        // What was closed stands over the pages visited, while nothing is
        // looked for.
        let looking = !self.search.read(cx).text().trim().is_empty();
        let closed = (!self.closed.is_empty() && !looking).then(|| self.closed_card(window, cx));

        div()
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .text_size(px(tokens::TEXT_MD))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(COLUMN_WIDTH))
                    .max_w_full()
                    .h_full()
                    .min_h_0()
                    .px(px(COLUMN_MARGIN))
                    .py(px(32.))
                    .gap(px(tokens::SPACE_4))
                    .child(header)
                    .children(closed)
                    .child(filters)
                    .child(list),
            )
    }
}

impl Row {
    /// The row's cells, in the order of the table's columns.
    fn cells(
        &self,
        index: usize,
        page: WeakEntity<HistoryPage>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let icon = site_icons::mark(self.icon.clone(), SITE_ICON, cx);
        // The row's menu, on a quiet button: forget the page, or its site.
        let forget = Menu::new(
            ("history-row-menu", index),
            Button::new(("history-row-more", index))
                .icon(IconName::DotsThree)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted(),
        )
        .item(MenuItem::new("Remove from history").icon(Some(IconName::X)))
        .item(
            MenuItem::new(format!("Forget {}", self.site))
                .icon(Some(IconName::MinusCircle))
                .danger(true)
                .disabled(self.site.is_empty()),
        )
        .on_choose({
            let (page, url, site) = (page.clone(), self.url.clone(), self.site.to_string());
            move |action, _, cx| {
                let event = match action {
                    0 => HistoryPageEvent::Forget(url.clone()),
                    _ => HistoryPageEvent::ForgetSite(site.clone()),
                };
                page.update(cx, |_, cx| cx.emit(event)).ok();
            }
        });
        let url = self.url.clone();
        let visited = div()
            .flex()
            .items_center()
            .min_w_0()
            .gap(px(tokens::SPACE_2))
            .child(icon)
            // The title is the link: it opens the page.
            .child(
                div()
                    .id(("history-link", index))
                    .map(|link| {
                        fndn::focus::pressable(
                            link,
                            &("history-link", index).into(),
                            tokens::RADIUS_CHIP,
                            window,
                            cx,
                        )
                    })
                    .min_w_0()
                    .truncate()
                    .cursor_pointer()
                    .hover(|title| title.underline())
                    .on_click(move |_, _, cx| {
                        page.update(cx, |_, cx| cx.emit(HistoryPageEvent::Open(url.clone())))
                            .ok();
                    })
                    .child(self.title.clone()),
            )
            .child(
                div()
                    .flex_none()
                    .max_w(px(240.))
                    .truncate()
                    .font_weight(FontWeight::NORMAL)
                    .text_color(colors.ink_2)
                    .child(self.site.clone()),
            );
        let when = div()
            .flex_none()
            .font_weight(FontWeight::NORMAL)
            .text_color(colors.ink_2)
            .child(self.when.clone());
        vec![
            visited.into_any_element(),
            when.into_any_element(),
            forget.into_any_element(),
        ]
    }
}
