//! The history page: the pages the user visited, the last first, to find one
//! again, to forget one or to forget them all.
//!
//! The page holds what narrows the list (the words typed, the period) and a
//! copy of the history as the shell last gave it. It changes nothing itself:
//! it tells the shell what the user asked for.

use crate::page_area;
use browser_core::{
    History, address,
    calendar::{Clock, Period},
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Column, Elevated as _, Icon,
    IconName, InputGroup, Select, Shape, Table, TextField, TextFieldEvent, elevation, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FontWeight, Image,
    InteractiveElement as _, IntoElement, ObjectFit, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, WeakEntity, Window, div, img,
    px,
};
use std::{collections::HashMap, rc::Rc, sync::Arc};

/// The measure of the column: wide enough for a title beside its site.
const PERIOD_WIDTH: f32 = 176.;
const WHEN_WIDTH: f32 = 150.;
const SITE_ICON: f32 = 16.;

pub enum HistoryPageEvent {
    /// Open this visited page.
    Open(String),
    /// Forget this visited page.
    Forget(String),
    /// Forget every page.
    Clear,
}

pub struct HistoryPage {
    search: Entity<TextField>,
    period: Period,
    history: History,
    /// Which state of the shell's history and icons this page copied.
    revision: Option<u64>,
    icons: HashMap<String, Arc<Image>>,
    clock: Clock,
    /// The rows the table shows: what of the history is left once narrowed.
    rows: Rc<[Row]>,
    /// The user was asked whether to forget everything.
    confirming: bool,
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
            icons: HashMap::new(),
            clock,
            rows: Rc::new([]),
            confirming: false,
        }
    }

    /// Shows the history and the icons of its sites as they are at
    /// `revision`, a number that changes when one of them does: what is
    /// already shown is not copied again.
    pub fn show(
        &mut self,
        history: &History,
        icons: &HashMap<String, Arc<Image>>,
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
        self.confirming = false;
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.weak_entity();
        let remembered = self.history.len();

        let header = div()
            .flex()
            .flex_none()
            .items_start()
            .gap(px(tokens::SPACE_4))
            // The page's one title.
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(tokens::TEXT_XL))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("History"),
            )
            .child(
                Button::new("clear-history")
                    .icon(IconName::Trash)
                    .label("Clear history")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .disabled(remembered == 0)
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.confirming = true;
                        cx.notify();
                    })),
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
                ("No pages match", "Try another word or another period.")
            };
            nothing_to_show(title, hint, cx).into_any_element()
        } else {
            let (rows, page) = (self.rows.clone(), page.clone());
            Table::new("history-table")
                .column(Column::new("Page"))
                .column(Column::new("Visited").width(px(WHEN_WIDTH)).numeric())
                .column(Column::actions())
                .rows(rows.len(), move |range, _, cx| {
                    rows[range.clone()]
                        .iter()
                        .zip(range)
                        .map(|(row, index)| row.cells(index, page.clone(), cx))
                        .collect()
                })
                .into_any_element()
        };

        let confirm = AlertDialog::new("confirm-clear-history", self.confirming)
            .title("Clear history?")
            .description(clearing_does(remembered))
            .action("Clear history")
            .danger()
            .on_cancel({
                let page = page.clone();
                move |_, cx| {
                    page.update(cx, |page, cx| {
                        page.confirming = false;
                        cx.notify();
                    })
                    .ok();
                }
            })
            .on_action({
                let page = page.clone();
                move |_, cx| {
                    page.update(cx, |page, cx| {
                        page.confirming = false;
                        cx.emit(HistoryPageEvent::Clear);
                        cx.notify();
                    })
                    .ok();
                }
            });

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
                    .w(px(page_area::COLUMN_WIDTH))
                    .max_w_full()
                    .h_full()
                    .min_h_0()
                    .px(px(tokens::SPACE_6))
                    .py(px(32.))
                    .gap(px(tokens::SPACE_4))
                    .child(header)
                    .child(filters)
                    .child(list),
            )
            .child(confirm)
    }
}

impl Row {
    /// The row's cells, in the order of the table's columns.
    fn cells(&self, index: usize, page: WeakEntity<HistoryPage>, cx: &App) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let icon = match &self.icon {
            Some(icon) => img(icon.clone())
                .flex_none()
                .size(px(SITE_ICON))
                .rounded(px(3.))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => Icon::new(IconName::Globe)
                .size(px(SITE_ICON))
                .color(colors.ink_3)
                .into_any_element(),
        };
        // The quiet button that closes a tab in the sidebar, here to forget
        // the row's page.
        let forget = Button::new(("forget-page", index))
            .icon(IconName::X)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .muted()
            .tooltip("Remove from history", None::<SharedString>)
            .on_click({
                let (page, url) = (page.clone(), self.url.clone());
                move |_, _, cx| {
                    page.update(cx, |_, cx| cx.emit(HistoryPageEvent::Forget(url.clone())))
                        .ok();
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

/// What the user is told before the history is forgotten.
pub fn clearing_does(pages_remembered: usize) -> String {
    let pages = match pages_remembered {
        1 => "The page you visited is".to_string(),
        pages => format!("The {pages} pages you visited are"),
    };
    format!(
        "{pages} forgotten on this computer. Open tabs, cookies and site data stay. This cannot \
         be undone."
    )
}

/// What stands where the list would be when it has nothing to show.
fn nothing_to_show(title: &'static str, hint: &'static str, cx: &App) -> impl IntoElement {
    let colors = cx.theme().colors();
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(tokens::SPACE_1))
        .py(px(32.))
        .px(px(tokens::SPACE_4))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .size(px(32.))
                .mb(px(tokens::SPACE_2))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.hover)
                .elevated(
                    px(tokens::RADIUS_CONTROL),
                    elevation(cx.theme().shadows().hairline),
                )
                .child(
                    Icon::new(IconName::MagnifyingGlass)
                        .size(px(16.))
                        .color(colors.ink_2),
                ),
        )
        .child(
            div()
                .text_size(px(tokens::TEXT_SM))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(
            div()
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_2)
                .child(hint),
        )
}
