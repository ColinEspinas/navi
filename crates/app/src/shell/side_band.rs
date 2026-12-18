//! The band a panel of the browser's own stands in beside the page, the
//! notes' or the downloads': in the place of a web panel and as wide, its
//! edge on its left, with fndn's splitter handle, dragged to resize it. The
//! width it is let go at is kept for every window and for the web panels
//! too; a double click on the edge gives back the width it first had.

use super::{GUTTER, Shell};
use browser_core::web_panels::{LEAST_WIDTH, MOST_WIDTH};
use fndn::motion;
use gpui::{
    AnyElement, AppContext as _, Context, DragMoveEvent, Empty, FocusHandle,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

/// The band at the edge that is dragged to resize it.
const EDGE: f32 = GUTTER;

/// Where the width a band's edge is dragged to is kept while it is.
pub(super) type Dragged = fn(&mut Shell) -> &mut Option<f32>;

impl Shell {
    /// `content` in the band, with the edge `id` on its left. `E` is what
    /// GPUI's drag carries while the edge is dragged, one for each band;
    /// `dragged` where the width it is dragged to is kept meanwhile. The
    /// keys of what is in the band are tracked by `focus`.
    pub(super) fn side_band<E: Default + 'static>(
        &mut self,
        id: &'static str,
        dragged: Dragged,
        focus: &FocusHandle,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // The edge was let go: the width it was dragged to is kept.
        let resizing = cx.has_active_drag() && dragged(self).is_some();
        if !resizing && let Some(width) = dragged(self).take() {
            let mut settings = self.browser.read(cx).settings().clone();
            settings.web_panels.set_width(Some(width));
            cx.defer_in(window, move |shell, _, cx| {
                shell.change_settings(settings, cx)
            });
        }
        let width =
            dragged(self).unwrap_or_else(|| self.browser.read(cx).settings().web_panels.width());
        let (hovered, on_hover) = motion::hover_after(id, fndn::SplitterHandle::REST, window, cx);
        let grip = fndn::SplitterHandle::upright(hovered, resizing);
        let edge = div()
            .id(id)
            .flex_none()
            .w(px(EDGE))
            .h_full()
            .relative()
            // As the gutters, which follow the window's material.
            .bg(crate::material::canvas(cx))
            .cursor_col_resize()
            .on_hover(on_hover)
            .child(grip)
            .on_drag(E::default(), |_, _, _, cx| cx.new(|_| Empty))
            .on_click(cx.listener(|shell, event: &gpui::ClickEvent, _, cx| {
                // Twice, it is as wide as it first was.
                if event.click_count() == 2 {
                    let mut settings = shell.browser.read(cx).settings().clone();
                    settings.web_panels.set_width(None);
                    shell.change_settings(settings, cx);
                }
            }));
        // Short of room, it narrows: the page keeps its own (see the page
        // row in the shell).
        div()
            .flex()
            .flex_shrink(1.)
            .min_w_0()
            .h_full()
            .when(resizing, |column| column.cursor_col_resize())
            // The edge follows the pointer, wherever it goes while it is
            // dragged.
            .on_drag_move::<E>(cx.listener(move |shell, event: &DragMoveEvent<E>, _, cx| {
                let reach = event.bounds.right() - event.event.position.x;
                let width = (f32::from(reach) - EDGE / 2.).clamp(LEAST_WIDTH, MOST_WIDTH);
                *dragged(shell) = Some(width);
                cx.notify();
            }))
            .child(edge)
            .child(
                div()
                    .flex_shrink(1.)
                    .min_w_0()
                    .overflow_hidden()
                    .w(px(width))
                    .h_full()
                    // The shell has no background of its own: without the
                    // canvas, the panel's rounded corners would show what is
                    // behind the pages, the colour of the page in view.
                    .bg(crate::material::canvas(cx))
                    .track_focus(focus)
                    .child(content),
            )
            .into_any_element()
    }
}
