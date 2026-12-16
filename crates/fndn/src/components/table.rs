//! fndn's table: records on one quiet surface, a row each, with precise
//! rules between rows and columns.
//!
//! Only the rows in view are built, so a table may hold thousands of them.
//! It is as tall as its rows, up to the room its parent leaves it; past
//! that, the rows scroll under the header.

use crate::{ActiveTheme as _, Elevated as _, elevation, tokens};
use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, RenderOnce, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, uniform_list,
};
use std::{ops::Range, rc::Rc};

const ROW_HEIGHT: f32 = 35.;
const INSET: f32 = 12.;

/// A column: its label, and how its cells are laid out.
#[derive(Clone)]
pub struct Column {
    label: SharedString,
    width: Option<Pixels>,
    numeric: bool,
}

impl Column {
    /// A column that takes the room the others leave.
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            width: None,
            numeric: false,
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
fn cell(column: &Column, last_column: bool, ruled_below: bool, cx: &App) -> gpui::Div {
    let line = cx.theme().colors().line;
    div()
        .flex()
        .items_center()
        .min_w_0()
        .h_full()
        .px(px(INSET))
        .border_color(line)
        .when(ruled_below, |cell| cell.border_b_1())
        .when(!last_column, |cell| cell.border_r_1())
        .map(|cell| match column.width {
            Some(width) => cell.flex_none().w(width),
            None => cell.flex_1(),
        })
        .when(column.numeric, |cell| cell.justify_end())
}

impl RenderOnce for Table {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let columns: Rc<[Column]> = self.columns.into();
        let last_column = columns.len().saturating_sub(1);

        let header = div()
            .flex()
            .flex_none()
            .h(px(ROW_HEIGHT))
            .text_size(px(tokens::TEXT_DENSE))
            .text_color(colors.ink_2)
            .children(columns.iter().enumerate().map(|(index, column)| {
                cell(column, index == last_column, true, cx).child(column.label.clone())
            }));

        let row_count = self.row_count;
        let body = self.rows.map(|build| {
            let columns = columns.clone();
            uniform_list(self.id.clone(), row_count, move |range, window, cx| {
                let first = range.start;
                let hover = cx.theme().colors().hover;
                build(range, window, cx)
                    .into_iter()
                    .enumerate()
                    .map(|(offset, cells)| {
                        // The last row draws no rule: the card's edge ends it.
                        let ruled_below = first + offset + 1 < row_count;
                        div()
                            .id(("row", first + offset))
                            .flex()
                            .w_full()
                            .h(px(ROW_HEIGHT))
                            // Rows are data: their hover is at once, both ways.
                            .hover(|row| row.bg(hover))
                            // The last row ends in the card's corners.
                            .when(!ruled_below, |row| row.rounded_b(px(tokens::RADIUS_CARD)))
                            .children(cells.into_iter().zip(columns.iter()).enumerate().map(
                                |(index, (content, column))| {
                                    cell(column, index == last_column, ruled_below, cx)
                                        .child(content)
                                },
                            ))
                    })
                    .collect()
            })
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
            .elevated(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().card),
            )
            .text_size(px(tokens::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .text_color(colors.ink)
            .child(header)
            .children(body)
    }
}
