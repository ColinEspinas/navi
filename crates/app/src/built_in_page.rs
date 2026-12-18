//! What the built-in pages of the passwords, the mods and the privacy report
//! are laid out with: a column in the middle of the page that scrolls, and
//! fndn's cards in it, each a header over rows of a setting each.

use crate::setting_row::SettingRow;
use fndn::{Card, tokens};
use gpui::{
    AnyElement, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, ScrollHandle,
    StatefulInteractiveElement as _, Styled as _, div, px,
};

/// How wide the column is, at most: rows of a name, a hint and a control
/// read as one line at this width.
pub const COLUMN_WIDTH: f32 = 720.;

/// The page: `children` one under the other in the column, the page
/// scrolling when they are taller than it.
pub fn column(id: impl Into<ElementId>, children: Vec<AnyElement>) -> impl IntoElement {
    column_scrolled(id, ScrollHandle::new(), children)
}

/// `column`, scrolled by `scroll`: a page that takes the reader back to
/// what it opens at its top.
pub fn column_scrolled(
    id: impl Into<ElementId>,
    scroll: ScrollHandle,
    children: Vec<AnyElement>,
) -> impl IntoElement {
    div()
        .id(id)
        .track_scroll(&scroll)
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
                .w(px(COLUMN_WIDTH))
                .max_w_full()
                .px(px(tokens::SPACE_6))
                .py(px(32.))
                .gap(px(tokens::SPACE_4))
                .children(children),
        )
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
