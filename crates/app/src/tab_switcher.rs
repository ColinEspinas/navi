//! The list Ctrl+Tab shows while it is held: the tabs of the space shown,
//! the one last used first, each with its icon and its title, and the one
//! the keys reached lit.
//!
//! It stands in the middle of the window, over the page, as fndn's palette
//! does, and comes and goes at once: the keys brought it, and they move in
//! it faster than any motion would follow. The pointer lights the row it
//! is over, and a press goes to that tab.

use crate::{sidebar::ROW_RADIUS, tab_face::TabFace};
use browser_core::TabId;
use fndn::{ActiveTheme as _, Elevated as _, elevation, tokens};
use gpui::{
    App, Bounds, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels,
    RenderOnce, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// The corners of the card.
pub const RADIUS: f32 = tokens::RADIUS_CARD;
const WIDTH: f32 = 360.;
const ROW_HEIGHT: f32 = 32.;
const ICON: f32 = 16.;
/// The most rows shown at once: past them, the list shows the rows around
/// the one reached.
const MOST_ROWS: usize = 10;

pub type TabHandler = Rc<dyn Fn(TabId, &mut Window, &mut App)>;
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct TabSwitcher {
    faces: Vec<TabFace>,
    /// The row reached.
    at: usize,
    on_point: TabHandler,
    on_choose: TabHandler,
    /// Told where the card is, each time it is drawn: the page under it
    /// leaves the pointer to it there.
    on_bounds: BoundsHandler,
}

impl TabSwitcher {
    pub fn new(
        faces: Vec<TabFace>,
        at: usize,
        on_point: TabHandler,
        on_choose: TabHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            faces,
            at,
            on_point,
            on_choose,
            on_bounds,
        }
    }
}

/// The rows shown of `count`, as a range: all of them, or the most there is
/// room for, with the one `at` among them, as near the middle as the ends
/// allow.
fn window_of(count: usize, at: usize) -> std::ops::Range<usize> {
    if count <= MOST_ROWS {
        return 0..count;
    }
    let start = at.saturating_sub(MOST_ROWS / 2).min(count - MOST_ROWS);
    start..start + MOST_ROWS
}

impl RenderOnce for TabSwitcher {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let Self {
            faces,
            at,
            on_point,
            on_choose,
            on_bounds,
        } = self;
        let shown = window_of(faces.len(), at);
        let rows = faces
            .into_iter()
            .enumerate()
            .skip(shown.start)
            .take(shown.len())
            .map(|(index, face)| {
                let tab = face.id;
                let (on_point, on_choose) = (on_point.clone(), on_choose.clone());
                div()
                    .id(face.key("switcher-row"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .h(px(ROW_HEIGHT))
                    .px(px(tokens::SPACE_2))
                    .rounded(px(ROW_RADIUS))
                    .when(index == at, |row| row.bg(colors.hover))
                    .text_size(px(tokens::TEXT_DENSE))
                    .text_color(colors.ink)
                    .cursor_pointer()
                    // Lit when the pointer moves over it, not when the list
                    // comes under a pointer at rest: the keys chose then.
                    .on_mouse_move(move |_, window, cx| on_point(tab, window, cx))
                    .on_click(move |_, window, cx| on_choose(tab, window, cx))
                    .child(
                        div()
                            .flex_none()
                            .size(px(ICON))
                            .child(face.icon(ICON, window, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(face.title.clone()),
                    )
            });
        // It stands in the middle of the window, over everything.
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("tab-switcher")
                    .relative()
                    .flex()
                    .flex_col()
                    .w(px(WIDTH))
                    .max_w_full()
                    .p(px(tokens::SPACE_1))
                    .gap(px(1.))
                    .rounded(px(RADIUS))
                    .bg(colors.surface)
                    .elevated_around(px(RADIUS), elevation(shadows.overlay))
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                        )
                        .absolute()
                        .size_full(),
                    )
                    .children(rows),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_list_is_shown_whole() {
        assert_eq!(window_of(4, 3), 0..4);
    }

    #[test]
    fn a_long_list_shows_the_rows_around_the_one_reached() {
        assert_eq!(window_of(30, 0), 0..MOST_ROWS);
        assert_eq!(window_of(30, 15), 10..20);
        assert_eq!(window_of(30, 29), 20..30);
    }
}
