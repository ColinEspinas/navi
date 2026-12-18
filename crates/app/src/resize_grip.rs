//! What shows on a band that resizes what is beside it (the sidebar's
//! edge, the gutter of a split, the edge of the chat, of the notes, of a
//! web panel): a short rounded bar in the middle of the band, as the panes
//! of iPadOS and of Chrome's side panel have it. A rule along the whole
//! band would run past the rounded corners of the cards on each side of it.
//!
//! Nothing at rest: the cards' own gap says where the band is. Under the
//! pointer the bar fades in, as fndn's splitter darkens; while dragged it
//! takes the accent at once.

use fndn::ActiveTheme as _;
use gpui::{AnyElement, App, IntoElement, ParentElement as _, Styled as _, div, px};

/// How thick the bar is: half a gutter, so a pixel or two of the gutter
/// stays on each side of it.
const THICKNESS: f32 = 4.;
/// How long it is along the band.
const LENGTH: f32 = 32.;

/// The grip of a band that runs `upright` (a column's edge) or across (a
/// row's): `hovered` is how far the pointer's hover has faded in, from 0 to
/// 1. To be put in the band, which is positioned.
pub fn grip(upright: bool, hovered: f32, dragging: bool, cx: &App) -> Option<AnyElement> {
    let colors = cx.theme().colors();
    let (color, opacity) = if dragging {
        (colors.accent, 1.)
    } else if hovered > 0. {
        (colors.ink_3, hovered)
    } else {
        return None;
    };
    let bar = div().flex_none().rounded_full().bg(color).opacity(opacity);
    let bar = if upright {
        bar.w(px(THICKNESS)).h(px(LENGTH))
    } else {
        bar.w(px(LENGTH)).h(px(THICKNESS))
    };
    Some(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right_0()
            .flex()
            .items_center()
            .justify_center()
            .child(bar)
            .into_any_element(),
    )
}
