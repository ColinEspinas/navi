//! fndn's table: records on one quiet surface, a row each, with precise
//! rules between rows and columns.
//!
//! Only the rows in view are built, so a table may hold thousands of them.
//! It is as tall as its rows, up to the room its parent leaves it; past
//! that, the rows scroll under the header.
//!
//! A table may end in a column of actions: what can be done to a row waits
//! there, and shows on the row under the pointer, or while the keys are on
//! it.
//!
//! Tab goes through the controls of the rows built. The table brings the one
//! the keys go to into view with room around it, which has the next row (or
//! the one before) built too: Tab goes on through the rows past those in
//! view.

use crate::{ActiveTheme as _, Elevated as _, elevation, focus, motion, tokens};
use gpui::{
    AnyElement, App, ElementId, FocusHandle, FontWeight, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, RenderOnce, SharedString,
    StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use std::{ops::Range, rc::Rc};

const ROW_HEIGHT: f32 = 35.;
const INSET: f32 = 12.;
/// The width of the column of actions: an icon button and the room around it.
const ACTIONS_WIDTH: f32 = 44.;

/// A column: its label, and how its cells are laid out.
#[derive(Clone)]
pub struct Column {
    label: SharedString,
    width: Option<Pixels>,
    numeric: bool,
    actions: bool,
}

impl Column {
    /// A column that takes the room the others leave.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            width: None,
            numeric: false,
            actions: false,
        }
    }

    /// The trailing column, for what can be done to a row: an icon button in
    /// each cell, centred. It keeps its room, and shows while its row is
    /// under the pointer.
    pub fn actions() -> Self {
        Self {
            label: SharedString::default(),
            width: Some(px(ACTIONS_WIDTH)),
            numeric: false,
            actions: true,
        }
    }

    /// Gives the column a width of its own.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    /// A column of figures: label and values sit at its end.
    pub fn numeric(mut self) -> Self {
        self.numeric = true;
        self
    }
}

type RowsBuilder = Rc<dyn Fn(Range<usize>, &mut Window, &mut App) -> Vec<Vec<AnyElement>>>;

#[derive(IntoElement)]
pub struct Table {
    id: ElementId,
    columns: Vec<Column>,
    row_count: usize,
    rows: Option<RowsBuilder>,
}

impl Table {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            columns: Vec::new(),
            row_count: 0,
            rows: None,
        }
    }

    pub fn column(mut self, column: Column) -> Self {
        self.columns.push(column);
        self
    }

    /// The table's rows: how many there are, and what builds those of a
    /// range, each as its cells in the order of the columns.
    pub fn rows(
        mut self,
        count: usize,
        build: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<Vec<AnyElement>> + 'static,
    ) -> Self {
        self.row_count = count;
        self.rows = Some(Rc::new(build));
        self
    }
}

/// One cell, sized and ruled as its column is.
fn cell(column: &Column, ruled_after: bool, ruled_below: bool, cx: &App) -> gpui::Div {
    let line = cx.theme().colors().line;
    div()
        .flex()
        .items_center()
        .min_w_0()
        .h_full()
        .border_color(line)
        .when(ruled_below, |cell| cell.border_b_1())
        .when(ruled_after, |cell| cell.border_r_1())
        .map(|cell| match column.width {
            Some(width) => cell.flex_none().w(width),
            None => cell.flex_1(),
        })
        .map(|cell| {
            if column.actions {
                cell.justify_center()
            } else {
                cell.px(px(INSET))
            }
        })
        .when(column.numeric, |cell| cell.justify_end())
}

impl RenderOnce for Table {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let columns: Rc<[Column]> = self.columns.into();
        let scroll = window
            .use_keyed_state(
                ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "scroll".into()),
                cx,
                |_, _| UniformListScrollHandle::new(),
            )
            .read(cx)
            .clone();
        let scrolled = scroll.0.borrow().base_handle.clone();
        // A rule stands between two columns of data. The column of actions
        // is the end of the row and not a column to read: none before it.
        let ruled_after: Rc<[bool]> = (0..columns.len())
            .map(|index| columns.get(index + 1).is_some_and(|next| !next.actions))
            .collect();
        let has_actions = columns.iter().any(|column| column.actions);

        let header = div()
            .flex()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .text_size(px(tokens::TEXT_DENSE))
            .text_color(colors.ink_2)
            .children(columns.iter().enumerate().map(|(index, column)| {
                cell(column, ruled_after[index], true, cx).child(column.label.clone())
            }));

        let row_count = self.row_count;
        let body = self.rows.map(|build| {
            let columns = columns.clone();
            let ruled_after = ruled_after.clone();
            uniform_list(self.id.clone(), row_count, move |range, window, cx| {
                let first = range.start;
                let hover = cx.theme().colors().hover;
                build(range, window, cx)
                    .into_iter()
                    .enumerate()
                    .map(|(offset, cells)| {
                        let at = first + offset;
                        // The last row draws no rule: the card's edge ends it.
                        let ruled_below = at + 1 < row_count;
                        // A row's actions fade in under the pointer, as hover does.
                        let pointed =
                            has_actions.then(|| motion::hover(("row-hover", at), window, cx));
                        let actions_shown = pointed.as_ref().map_or(0., |(amount, _)| *amount);
                        // The actions show too while the keys are on them.
                        let action_keys: FocusHandle = window
                            .use_keyed_state(("row-actions-keys", at), cx, |_, cx| {
                                cx.focus_handle()
                            })
                            .read(cx)
                            .clone();
                        let actions_shown = if action_keys.contains_focused(window, cx)
                            && window.last_input_was_keyboard()
                        {
                            1.
                        } else {
                            actions_shown
                        };
                        div()
                            .id(("row", at))
                            .flex()
                            .w_full()
                            .h(px(ROW_HEIGHT))
                            // Rows are data: their hover is at once, both ways.
                            .hover(|row| row.bg(hover))
                            .when_some(pointed, |row, (_, on_hover)| row.on_hover(on_hover))
                            // The last row ends in the card's corners.
                            .when(!ruled_below, |row| row.rounded_b(px(tokens::RADIUS_CARD)))
                            .children(cells.into_iter().zip(columns.iter()).enumerate().map(
                                |(index, (content, column))| {
                                    let cell = cell(column, ruled_after[index], ruled_below, cx);
                                    if column.actions {
                                        cell.child(
                                            div()
                                                .id(("row-actions", at))
                                                .track_focus(&action_keys)
                                                // A press leaves the keys where
                                                // they were.
                                                .on_mouse_down(MouseButton::Left, |_, window, _| {
                                                    window.prevent_default()
                                                })
                                                .flex_none()
                                                .opacity(actions_shown)
                                                .child(content),
                                        )
                                    } else {
                                        cell.child(content)
                                    }
                                },
                            ))
                    })
                    .collect()
            })
            .track_scroll(&scroll)
            .h(px(ROW_HEIGHT * row_count as f32))
            .flex_shrink(1.)
            .min_h_0()
        });

        div()
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .flex_shrink(1.)
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.ink)
            .child(header)
            .children(body)
            // The control the keys go to is brought into view.
            .child(focus::keep_in_view(&scrolled))
            // Over the rows: a hovered row's fill stops at the ring.
            .elevated(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().card),
            )
    }
}
