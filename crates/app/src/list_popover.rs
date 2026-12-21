//! The popover a tool beside the address drops with a list in it: the
//! extensions, the downloads. Both are drawn here alike, as a card is, the
//! way the panels of the blocker, the site and translation are: a header
//! that names it, the list, and a footer on the inset fill with what is
//! done with the list as a whole.
//!
//! The list is fndn's glide list, its rows sharing one highlight, inset by
//! the room a menu keeps round its rows. With nothing in it, the list is
//! fndn's empty state as a block: the icon in its tile, what is not there
//! and the next step.
//!
//! The popover drops 6px under its tool, as every popover, and takes the
//! keys as it opens: Tab goes through its rows and buttons, and Escape
//! closes it.

use crate::tab_face::TOOL;
use fndn::{
    Button, ButtonSize, ButtonVariant, CardFooter, CardHeader, EmptyState, EmptyStateSize,
    GlideList, IconName, OptionRow, Popover, Shape, tokens,
};
use gpui::{
    AnyElement, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, div, point,
    prelude::FluentBuilder as _, px,
};

/// The width of the popover: the widest fndn gives a popover of its own
/// accord, which a download's line on how far it has come fits in.
pub const WIDTH: f32 = 320.;
/// How tall the list grows before it scrolls: about six downloads, or
/// nine extensions.
const LIST_HEIGHT: f32 = 320.;
/// What separates the popover from its tool, as every popover.
const GAP: f32 = 6.;

/// The popover `id`, open or not, named `title` and with a few words at
/// the header's end when there are any, holding `body`: a [`list`] or an
/// [`empty`] state. `footer` are its buttons, as [`action`] makes them.
pub fn popover(
    id: impl Into<ElementId>,
    open: bool,
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    body: impl IntoElement,
    footer: impl IntoIterator<Item = AnyElement>,
) -> Popover {
    Popover::new(id, open)
        .takes_keys(true)
        .flush()
        .width(px(WIDTH))
        .offset(point(px(0.), px(TOOL + GAP)))
        .child(CardHeader::new(title).when_some(description, CardHeader::description))
        .child(body)
        .child(CardFooter::new().children(footer))
}

/// The popover of `id` without its card: for what fills it edge to edge,
/// an extension's popup, in place of the list it showed. Its id is the
/// list's, so that the popover stays where it is and keeps the keys.
pub fn bare(id: impl Into<ElementId>, open: bool) -> Popover {
    Popover::new(id, open)
        .takes_keys(true)
        .flush()
        .offset(point(px(0.), px(TOOL + GAP)))
}

/// An empty glide list of rows `row_height` tall, which scrolls past the
/// list's height: rows are added to it, then it is put in [`list`].
pub fn rows(id: impl Into<ElementId>, row_height: f32) -> GlideList {
    GlideList::new(id, px(row_height))
        .radius(px(OptionRow::RADIUS))
        .max_height(px(LIST_HEIGHT))
}

/// The list in the popover, inset as a menu's rows are.
pub fn list(rows: GlideList) -> impl IntoElement {
    div().p(px(tokens::SPACE_1)).child(rows)
}

/// What the popover says with nothing in its list: `title`, what is not
/// there, with `icon` for it, and `hint`, the next step.
pub fn empty(icon: IconName, title: &'static str, hint: &'static str) -> impl IntoElement {
    EmptyState::new(title)
        .hint(hint)
        .icon(icon)
        .size(EmptyStateSize::Block)
}

/// A button of the footer: the first one says what the popover is mostly
/// for, outlined; the others are quieter, `ghost`.
pub fn action(id: impl Into<ElementId>, label: &'static str, ghost: bool) -> Button {
    Button::new(id)
        .label(label)
        .size(ButtonSize::Sm)
        .shape(Shape::Rounded)
        .when(ghost, |button| button.variant(ButtonVariant::Ghost))
}
