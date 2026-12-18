//! A tab carried from the list over the page area joins the tabs in view
//! there, as in Arc and Vivaldi: let go nearer the left or the right edge
//! it stands at that side of them, nearer the top or the bottom over or
//! under them (see [`browser_core::Session::join_split`]).
//!
//! While it is carried, where it would land is drawn over the page area: a
//! tinted frame where its pane would be, which follows the pointer from one
//! edge to another. It fades in and out; reduced motion drops its travel
//! and keeps the fade. Over a split that is full, or for a tab that cannot
//! join it, nothing is drawn and letting go does nothing.

use super::{
    Intent, IntentHandler, Shell,
    split::{self, SplitAsk},
};
use crate::tab_drag;
use fndn::{
    ActiveTheme as _,
    motion::{self, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    Styled as _, WeakEntity, Window, div, px, relative,
};

/// The key the page area takes tabs by, among the elements that do.
const TAKER: u64 = u64::MAX - 1;
/// How far the frame stands in from the pane it shows.
const INSET: f32 = tokens::SPACE_2;
/// How much of the accent tints the frame.
const TINT: f32 = 0.14;

impl Shell {
    /// `page`, the page area, taking a tab carried over it into the tabs in
    /// view, and showing where it would land.
    pub(super) fn split_drop(
        &self,
        page: AnyElement,
        shell: WeakEntity<Shell>,
        on_intent: IntentHandler,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        // Where the tab's pane would be, as fractions of the page area.
        let place = self.split_view.dropping.and_then(|(tab, edge)| {
            let active = self.session.active_id()?;
            let joined = self.session.split_if_joined(active, tab, edge)?;
            let at = joined.tabs().position(|joining| joining == tab)?;
            split::pane_place(&joined, at)
        });
        let shown = motion::follow(
            "split-drop-shown",
            if place.is_some() { 1. } else { 0. },
            Timing::FAST,
            window,
            cx,
        );
        // The frame keeps the place it was at as it fades away, and comes
        // back from nowhere.
        let last = self.split_view.drop_place.get();
        if place.is_some() || shown <= 0. {
            self.split_view.drop_place.set(place);
        }
        let place = place.or(last);
        let frame = place
            .filter(|_| shown > 0.)
            .map(|[left, top, width, height]| {
                let [left, top, width, height] = [
                    ("left", left),
                    ("top", top),
                    ("width", width),
                    ("height", height),
                ]
                .map(|(name, value)| {
                    // From nowhere it is at once where it lands.
                    motion::follow(
                        ElementId::Name(format!("split-drop-{name}").into()),
                        value,
                        Timing::MOVE.unless(last.is_none()),
                        window,
                        cx,
                    )
                });
                let colors = cx.theme().colors();
                div()
                    .absolute()
                    .left(relative(left))
                    .top(relative(top))
                    .w(relative(width))
                    .h(relative(height))
                    .p(px(INSET))
                    .opacity(shown)
                    .child(
                        div()
                            .size_full()
                            .rounded(px(tokens::RADIUS_CARD))
                            .bg(faded(colors.accent, TINT))
                            .border_2()
                            .border_color(colors.accent),
                    )
            });
        let over = {
            let shell = shell.clone();
            move |at: Option<(
                browser_core::TabId,
                gpui::Point<gpui::Pixels>,
                gpui::Size<gpui::Pixels>,
            )>,
                  _: &mut Window,
                  cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        let dropping = at.and_then(|(tab, pointer, size)| {
                            let edge = split::nearest_edge(pointer, size);
                            let active = shell.session.active_id()?;
                            shell
                                .session
                                .split_if_joined(active, tab, edge)
                                .map(|_| (tab, edge))
                        });
                        if shell.split_view.dropping != dropping {
                            shell.split_view.dropping = dropping;
                            cx.notify();
                        }
                        dropping.is_some()
                    })
                    .unwrap_or(false)
            }
        };
        let take = move |tab, window: &mut Window, cx: &mut App| {
            let edge = shell
                .update(cx, |shell, _| shell.split_view.dropping.take())
                .ok()
                .flatten()
                .filter(|(dropped, _)| *dropped == tab)
                .map(|(_, edge)| edge);
            if let Some(edge) = edge {
                on_intent(Intent::Split(SplitAsk::Join(tab, edge)), window, cx);
            }
        };
        let area = div()
            .id("split-drop")
            .relative()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(page)
            .children(frame);
        tab_drag::carried_over(area, TAKER, over, take).into_any_element()
    }
}
