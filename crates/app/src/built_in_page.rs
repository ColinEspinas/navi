//! What the built-in pages are laid out with, so that they read as one
//! product: a column in the middle of the page that scrolls, fndn's page
//! header first in it, and fndn's cards under it, each a header over its
//! rows. What a page has nothing to list in is said in a card too:
//! [`empty`].
//!
//! The rules, for a page made anew:
//!
//! - its ground is the page area's (`page_area::Content::BuiltIn`), never
//!   the page's own: a fill of its own would square the area's corners;
//! - its column is [`column`], or [`wide_column`] for pictures side by
//!   side. The history, whose table scrolls under a header that stays, has
//!   [`still_column`]; the settings set their list of sections beside a
//!   column of the same width;
//! - its first child is a `PageHeader`; the welcome has its steps over it.
//!
//! The new tab page is not one of these: it stands where a site's page
//! will be, and so does what is said of a page that failed or stopped.

use crate::setting_row::SettingRow;
use fndn::{Card, CardBody, EmptyState, EmptyStateSize, ScrollArea, tokens};
use gpui::{
    AnyElement, App, Div, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    ScrollHandle, StatefulInteractiveElement as _, Styled as _, Window, div, px,
};

/// How wide the column is, at most, its margins included: fndn's settings
/// page, `max-w-[720px]` with `px-6`. Rows of a name, a hint and a control
/// read as one line at this width. Every page of the browser's own that
/// sets a list or a form in a column takes it, so going from one to another
/// moves nothing aside.
pub const COLUMN_WIDTH: f32 = 720.;
/// The room on each side of the column, inside [`COLUMN_WIDTH`].
pub const COLUMN_MARGIN: f32 = tokens::SPACE_6;
/// How wide the cards of the column are.
pub const CONTENT_WIDTH: f32 = COLUMN_WIDTH - 2. * COLUMN_MARGIN;
/// The room over the page's header, and under the last card.
pub const COLUMN_TOP: f32 = 32.;
/// The room between the header, the cards and what else is in the column.
pub const COLUMN_GAP: f32 = tokens::SPACE_4;
/// The column of a page that shows pictures side by side, as What's new
/// does: two of them a row, each wide enough to read.
pub const WIDE_COLUMN_WIDTH: f32 = 1040.;

/// The page: `children` one under the other in the column, the page
/// scrolling when they are taller than it, wherever the pointer is on it,
/// with fndn's bar at the window's edge.
///
/// Where it is scrolled to is kept with `id` from one frame to the next:
/// a handle made anew each frame would bring it back to its top.
pub fn column(
    window: &mut Window,
    cx: &mut App,
    id: impl Into<ElementId>,
    children: Vec<AnyElement>,
) -> impl IntoElement {
    let id = id.into();
    let scroll = kept_scroll(&id, window, cx);
    page(id, scroll, COLUMN_WIDTH, children)
}

/// `column`, [`WIDE_COLUMN_WIDTH`] wide.
pub fn wide_column(
    window: &mut Window,
    cx: &mut App,
    id: impl Into<ElementId>,
    children: Vec<AnyElement>,
) -> impl IntoElement {
    let id = id.into();
    let scroll = kept_scroll(&id, window, cx);
    page(id, scroll, WIDE_COLUMN_WIDTH, children)
}

/// `column`, scrolled by `scroll`: a page that takes the reader back to
/// what it opens at its top.
pub fn column_scrolled(
    id: impl Into<ElementId>,
    scroll: ScrollHandle,
    children: Vec<AnyElement>,
) -> impl IntoElement {
    page(id, scroll, COLUMN_WIDTH, children)
}

/// `column` for a page that does not scroll itself: it is as tall as the
/// page area, and the last of `children`, a table of thousands of rows,
/// scrolls in the room the others leave it.
pub fn still_column(children: Vec<AnyElement>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .size_full()
        .text_size(px(tokens::TEXT_MD))
        .child(blocks(COLUMN_WIDTH, children).h_full().min_h_0())
}

/// Where the page `id` is scrolled to, kept while it is shown.
fn kept_scroll(id: &ElementId, window: &mut Window, cx: &mut App) -> ScrollHandle {
    window
        .use_keyed_state(ElementId::from((id.clone(), "scroll")), cx, |_, _| {
            ScrollHandle::new()
        })
        .read(cx)
        .clone()
}

/// The column itself, `width` wide at most, its margins included.
fn blocks(width: f32, children: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .w(px(width))
        .max_w_full()
        .px(px(COLUMN_MARGIN))
        .py(px(COLUMN_TOP))
        .gap(px(COLUMN_GAP))
        .children(children)
}

fn page(
    id: impl Into<ElementId>,
    scroll: ScrollHandle,
    width: f32,
    children: Vec<AnyElement>,
) -> impl IntoElement {
    let page = div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .size_full()
        .overflow_y_scroll()
        .text_size(px(tokens::TEXT_MD))
        .child(blocks(width, children).flex_none())
        // The control the keys go to is brought into view.
        .child(fndn::focus::keep_in_view(&scroll));
    ScrollArea::element("page-scroll", page)
        .tracking(&scroll)
        .fill()
}

/// What stands where a list would be while there is nothing in it: `said`
/// as a block, in a card as the list would be.
pub fn empty(said: EmptyState) -> AnyElement {
    Card::new()
        .child(CardBody::new().child(said.size(EmptyStateSize::Block)))
        .into_any_element()
}

/// `card` with a row for each setting, a soft line between them.
pub fn card(card: Card, rows: Vec<SettingRow>) -> AnyElement {
    let last = rows.len().saturating_sub(1);
    card.children(
        rows.into_iter()
            .enumerate()
            .map(|(place, row)| row.divided(place < last)),
    )
    .into_any_element()
}
