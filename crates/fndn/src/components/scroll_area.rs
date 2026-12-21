//! scroll-area — a region that scrolls with fndn's overlay scrollbar.
//!
//! The region scrolls as the system scrolls it; the bar is laid over its end
//! edge and takes no room. It is 10px wide with 2px of padding around a 6px
//! thumb, a pill of `ink-3` at 45%, 65% under the pointer and 80% while it
//! is dragged, so it reads on any surface, light or dark. It shows while the
//! pointer is over the region, while the region scrolls (and a moment
//! after) and while the thumb is dragged, and fades in and out as fndn's
//! small state changes do. A region that does not overflow has no bar.
//!
//! The thumb is dragged to scroll; a press on the track beside it scrolls a
//! page towards the press. The wheel scrolls the region over the bar too.
//!
//! The region clips what it holds at its four edges (GPUI cuts the sides of
//! an area that scrolls up and down too), the focus ring of a control with
//! the rest, and the ring reaches [`RING_REACH`](crate::focus::RING_REACH)
//! past its control. So what the region holds stands at least that far from
//! its edges: a page's padding does it. A region whose content runs up to
//! its edge is given the room with [`focus::ring_room`](crate::focus::ring_room),
//! which moves its edges out and leaves what it holds where it was; a row
//! that fills it edge to edge wears its ring inside its edge instead
//! ([`focus::inset_ring`](crate::focus::inset_ring)). The control the keys
//! go to out of sight is brought into view by
//! [`focus::keep_in_view`](crate::focus::keep_in_view), put last in the
//! region. See [`focus`](crate::focus) for the whole rule.

use crate::{
    ActiveTheme as _,
    motion::{self, Timing},
};
use gpui::{
    App, DispatchPhase, ElementId, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, RenderOnce, Rgba,
    ScrollHandle, Stateful, StatefulInteractiveElement as _, Styled as _, UniformList,
    UniformListScrollHandle, Window, canvas, div, point, prelude::FluentBuilder as _, px,
};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

/// The bar's width, its padding around the thumb included.
const BAR: f32 = 10.;
const PADDING: f32 = 2.;
/// The shortest the thumb gets, however long the region's content.
const MIN_THUMB: f32 = 18.;
/// How long the bar stays once the region stopped scrolling.
const LINGER: Duration = Duration::from_millis(900);

/// What scrolls: a list that makes the rows in view, or any element.
enum Content {
    List(Box<UniformList>),
    Element(Stateful<gpui::Div>),
}

/// fndn's scroll area. Give it the region that scrolls, sized as it should
/// be: the area takes the region's size, and lays the bar over it.
#[derive(IntoElement)]
pub struct ScrollArea {
    id: ElementId,
    content: Content,
    /// The handle the element is scrolled by, when the caller keeps one.
    handle: Option<ScrollHandle>,
    /// The area fills what holds it.
    fill: bool,
}

impl ScrollArea {
    /// A long list, of which only the rows in view are made.
    pub fn list(id: impl Into<ElementId>, list: UniformList) -> Self {
        Self {
            id: id.into(),
            content: Content::List(Box::new(list)),
            handle: None,
            fill: false,
        }
    }

    /// An element that scrolls (`overflow_y_scroll`).
    pub fn element(id: impl Into<ElementId>, element: Stateful<gpui::Div>) -> Self {
        Self {
            id: id.into(),
            content: Content::Element(element),
            handle: None,
            fill: false,
        }
    }

    /// The element is scrolled by `handle`, which the caller keeps: to
    /// scroll it back to the top, or bring something into view. A list
    /// keeps its own.
    pub fn tracking(mut self, handle: &ScrollHandle) -> Self {
        self.handle = Some(handle.clone());
        self
    }

    /// The area takes all the room of what holds it, a page's height above
    /// all, rather than its region's size.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
}

/// What the bar keeps from one frame to the next.
#[derive(Default)]
struct Bar {
    /// The pointer is over the region.
    over: bool,
    /// Where the region was scrolled to, and when that last changed.
    offset: Pixels,
    scrolled: Option<Instant>,
    /// The thumb is dragged: where the pointer and the region were as it
    /// was pressed.
    dragged: Option<(Pixels, Pixels)>,
}

impl RenderOnce for ScrollArea {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let (content, handle) = match self.content {
            Content::List(list) => {
                let handle = window
                    .use_keyed_state(part("list"), cx, |_, _| UniformListScrollHandle::new())
                    .read(cx)
                    .clone();
                let base = handle.0.borrow().base_handle.clone();
                (list.track_scroll(&handle).into_any_element(), base)
            }
            Content::Element(element) => {
                let handle = match self.handle {
                    Some(handle) => handle,
                    None => window
                        .use_keyed_state(part("handle"), cx, |_, _| ScrollHandle::new())
                        .read(cx)
                        .clone(),
                };
                (element.track_scroll(&handle).into_any_element(), handle)
            }
        };
        let bar = window.use_keyed_state(part("bar"), cx, |_, _| Bar::default());

        let region = handle.bounds();
        let most = handle.max_offset().y.max(px(0.));
        let offset = handle.offset().y.clamp(-most, px(0.));
        // The region scrolled since it was last drawn: the bar shows, and
        // hides a moment after it stops.
        if bar.read(cx).offset != offset {
            bar.update(cx, |bar, _| {
                bar.offset = offset;
                bar.scrolled = Some(Instant::now());
            });
            let bar = bar.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(LINGER).await;
                bar.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let state = bar.read(cx);
        let dragged = state.dragged.is_some();
        let recent = state.scrolled.is_some_and(|at| at.elapsed() < LINGER);
        let wanted = most > px(0.) && (state.over || dragged || recent);
        let shown = motion::follow(
            part("shown"),
            if wanted { 1. } else { 0. },
            Timing::BASE,
            window,
            cx,
        );

        let ink = cx.theme().colors().ink_3;
        let tint = |share: f32| Rgba {
            a: ink.a * share,
            ..ink
        };
        // The thumb's share of the track is the region's of its content.
        let track = (region.size.height - px(2. * PADDING)).max(px(0.));
        let content_height = region.size.height + most;
        let thumb = if content_height > px(0.) {
            (track * (region.size.height / content_height)).max(px(MIN_THUMB))
        } else {
            track
        }
        .min(track);
        let travel = track - thumb;
        let along = if most > px(0.) { -offset / most } else { 0. };

        // Where the pointer goes, the bar hears of it, over the region or
        // not: whether it is over the region, and the drag.
        let listener = {
            let (bar, handle) = (bar.clone(), handle.clone());
            canvas(
                |_, _, _| (),
                move |_, _, window, _| {
                    let (moved, released) = (bar.clone(), bar.clone());
                    let handle = handle.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if phase != DispatchPhase::Capture {
                            return;
                        }
                        let over = region.contains(&event.position);
                        let state = moved.read(cx);
                        if let Some((from, start)) = state.dragged {
                            if travel > px(0.) {
                                let to = (start - (event.position.y - from) * (most / travel))
                                    .clamp(-most, px(0.));
                                handle.set_offset(point(handle.offset().x, to));
                                window.refresh();
                            }
                        } else if state.over != over {
                            moved.update(cx, |bar, cx| {
                                bar.over = over;
                                cx.notify();
                            });
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase == DispatchPhase::Capture && released.read(cx).dragged.is_some() {
                            released.update(cx, |bar, cx| {
                                bar.dragged = None;
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        };

        let thumb_part = div()
            .id(part("thumb"))
            .absolute()
            .left(px(PADDING))
            .right(px(PADDING))
            .top(px(PADDING) + travel * along)
            .h(thumb)
            .rounded_full()
            .bg(tint(if dragged { 0.8 } else { 0.45 }))
            .when(!dragged, |thumb| thumb.hover(|style| style.bg(tint(0.65))))
            .on_mouse_down(MouseButton::Left, {
                let bar = bar.clone();
                move |event, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    let at = event.position.y;
                    bar.update(cx, |bar, cx| {
                        bar.dragged = Some((at, offset));
                        cx.notify();
                    });
                }
            });

        let bar_part = (most > px(0.) && shown > 0.).then(|| {
            div()
                .id(part("track"))
                .absolute()
                .top_0()
                .right_0()
                .bottom_0()
                .w(px(BAR))
                .opacity(shown)
                // The wheel still scrolls the region under the bar.
                .block_mouse_except_scroll()
                .on_mouse_down(MouseButton::Left, {
                    let handle = handle.clone();
                    move |event: &MouseDownEvent, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        // A page towards the press.
                        let thumb_top = region.top() + px(PADDING) + travel * along;
                        let page = region.size.height;
                        let to = if event.position.y < thumb_top {
                            offset + page
                        } else {
                            offset - page
                        };
                        handle.set_offset(point(handle.offset().x, to.clamp(-most, px(0.))));
                        window.refresh();
                    }
                })
                .child(thumb_part)
        });

        div()
            .relative()
            .flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .when(self.fill, |area| area.size_full())
            .child(content)
            .child(listener)
            .children(bar_part)
    }
}
