//! A tab carried from the list over the page area joins the tabs in view
//! there, as in Arc and Zen: let go over a pane, nearer its left or its
//! right edge in a row, its top or its bottom in a column, it stands beside
//! that pane on that side; nearer an edge across the line, at that end of
//! the split; over a page alone, at that side of it, or over or under it
//! (see [`browser_core::Session::drop_into_split`]). A tab of the split
//! moves to where it is let go.
//!
//! While it is carried, where it would land is drawn over the page area: a
//! tinted frame where its pane would be, which follows the pointer from one
//! place to another. It fades in and out; reduced motion drops its travel
//! and keeps the fade. Over a split that is full, or for a tab that cannot
//! join it, nothing is drawn, and letting go tells why.
//!
//! A tab picked with others (see [`super::picking`]) carries them all: let
//! go anywhere over the page area, two to four of one kind are shown in a
//! split of their own, and the frame covers the whole area meanwhile.

use super::{
    Intent, IntentHandler, Shell,
    split::{self, Dropping, SplitAsk},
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
        // Where the tab's pane would be, as fractions of the page area. Tabs
        // picked together would take all of it, in a split of their own.
        let picked = self
            .picked_over_page
            .filter(|_| tab_drag::carrying_tab(window, cx));
        let place = match picked {
            Some(true) => Some([0., 0., 1., 1.]),
            Some(false) => None,
            None => self.split_view.dropping.and_then(|dropping| {
                let joined = self.joined_if_dropped(dropping)?;
                let at = joined.tabs().position(|joining| joining == dropping.tab)?;
                split::pane_place(&joined, at)
            }),
        };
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
                        // A tab picked with others carries them over the
                        // page, to be shown together.
                        let picked = at.and_then(|(tab, _, _)| shell.picked_split_fits(tab));
                        if shell.picked_over_page != picked {
                            shell.picked_over_page = picked;
                            cx.notify();
                        }
                        if let Some(fits) = picked {
                            if shell.split_view.dropping.take().is_some() {
                                cx.notify();
                            }
                            return fits;
                        }
                        let dropping = at.and_then(|(tab, pointer, size)| {
                            let active = shell.session.active_id()?;
                            let places = split::pane_places(shell.session.split_of(active), active);
                            let (onto, edge) = split::drop_target(&places, pointer, size)?;
                            Some(Dropping { tab, onto, edge })
                        });
                        if shell.split_view.dropping != dropping {
                            shell.split_view.dropping = dropping;
                            cx.notify();
                        }
                        dropping.is_some_and(|dropping| shell.joined_if_dropped(dropping).is_some())
                    })
                    .unwrap_or(false)
            }
        };
        // Let go where it cannot join, the shell says why.
        let take = move |tab, window: &mut Window, cx: &mut App| {
            // Tabs picked together are shown in a split of their own.
            let picked = shell
                .update(cx, |shell, cx| {
                    let picked = shell.picked_over_page.take().is_some();
                    if picked {
                        shell.drop_picked_on_page(tab, cx);
                        shell.settle(window, cx);
                    }
                    picked
                })
                .unwrap_or(false);
            if picked {
                return;
            }
            let dropping = shell
                .update(cx, |shell, _| shell.split_view.dropping.take())
                .ok()
                .flatten()
                .filter(|dropping| dropping.tab == tab);
            if let Some(dropping) = dropping {
                on_intent(Intent::Split(SplitAsk::Join(dropping)), window, cx);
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

    /// The split the tab carried would make where it is over the page area,
    /// if it may join there.
    fn joined_if_dropped(&self, dropping: Dropping) -> Option<browser_core::Split> {
        let Dropping { tab, onto, edge } = dropping;
        self.session.split_if_dropped(onto, tab, edge).ok()
    }
}
