//! What the built-in pages of the passwords, the mods, the downloads and the
//! privacy report are laid out with: a column in the middle of the page that
//! scrolls, and fndn's cards in it, each a header over rows of a setting
//! each. The history and the settings set their own column to the same
//! width.

use crate::setting_row::SettingRow;
use fndn::{Card, ScrollArea, tokens};
use gpui::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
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
    let scroll = window
        .use_keyed_state(ElementId::from((id.clone(), "scroll")), cx, |_, _| {
            ScrollHandle::new()
        })
        .read(cx)
        .clone();
    column_scrolled(id, scroll, children)
}

/// `column`, [`WIDE_COLUMN_WIDTH`] wide.
pub fn wide_column(
    window: &mut Window,
    cx: &mut App,
    id: impl Into<ElementId>,
    children: Vec<AnyElement>,
) -> impl IntoElement {
    let id = id.into();
    let scroll = window
        .use_keyed_state(ElementId::from((id.clone(), "scroll")), cx, |_, _| {
            ScrollHandle::new()
        })
        .read(cx)
        .clone();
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
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(px(width))
                .max_w_full()
                .px(px(COLUMN_MARGIN))
                .py(px(32.))
                .gap(px(tokens::SPACE_4))
                .children(children),
        )
        // The control the keys go to is brought into view.
        .child(fndn::focus::keep_in_view(&scroll));
    ScrollArea::element("page-scroll", page)
        .tracking(&scroll)
        .fill()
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
