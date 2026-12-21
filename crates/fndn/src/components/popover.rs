//! fndn's popover: a small raised surface anchored to what opened it, with a
//! title, a few words under it and a body.
//!
//! The surface is fndn's popup: it shows over whatever is around its anchor,
//! is kept inside the window, comes with a fade and leaves with a shorter
//! one, under the keyboard as under the pointer. It does not keep whether it is open: it
//! is drawn open or closed as it is told, and says when the pointer was
//! pressed anywhere else.
//!
//! Put it inside the element it is anchored to, which must be positioned
//! (`relative`): the surface drops from that element's top left corner,
//! moved by [`Popover::offset`], or from its top right corner when it is
//! asked to stand at the [end](Popover::end).
//!
//! Or [attach](Popover::attach) it to the bounds of its trigger in the
//! window, when the trigger is drawn elsewhere: the surface then stands 6px
//! from it, as fndn has a popover beside its trigger, under it or, asked
//! to, [above](Popover::above) it. It goes to the other side when it does
//! not fit on its own, and comes from its trigger either way.

use crate::layer::layer;
use crate::{
    ActiveTheme as _, Elevated as _, elevation,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    Anchor, AnyElement, App, Bounds, ElementId, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement, Pixels, Point, RenderOnce, SharedString, Styled as _,
    Window, anchored, div, point, prelude::FluentBuilder as _, px,
};
use std::{rc::Rc, sync::Arc};

/// A popover is never narrower than this.
const MIN_WIDTH: f32 = 200.;
/// Nor wider, unless it is given a width.
const MAX_WIDTH: f32 = 320.;
/// Between a popover attached to its trigger and the trigger: a surface of
/// its own beside it.
const GAP: f32 = 6.;

type DismissHandler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    open: bool,
    offset: Point<Pixels>,
    end: bool,
    attached: Option<Bounds<Pixels>>,
    above: bool,
    flush: bool,
    width: Option<Pixels>,
    title: Option<SharedString>,
    description: Option<SharedString>,
    children: Vec<AnyElement>,
    on_dismiss: Option<DismissHandler>,
    takes_keys: bool,
}

impl Popover {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            offset: point(px(0.), px(0.)),
            end: false,
            attached: None,
            above: false,
            flush: false,
            width: None,
            title: None,
            description: None,
            children: Vec::new(),
            on_dismiss: None,
            takes_keys: false,
        }
    }

    /// How far from the top left corner of its anchor the surface drops.
    pub fn offset(mut self, offset: Point<Pixels>) -> Self {
        self.offset = offset;
        self
    }

    /// Stands at the end of its anchor: the surface drops from the anchor's
    /// top right corner and its right side stays on the anchor's, for what
    /// is opened from the end of a wide anchor.
    pub fn end(mut self) -> Self {
        self.end = true;
        self
    }

    /// Stands by `trigger`, bounds in the window, rather than by the element
    /// it is put in: for a popover whose trigger is drawn elsewhere. It
    /// stands 6px from it, and [`Popover::offset`] further.
    pub fn attach(mut self, trigger: Bounds<Pixels>) -> Self {
        self.attached = Some(trigger);
        self
    }

    /// Rises above the trigger it is [attached](Popover::attach) to rather
    /// than dropping under it: for a trigger near the window's bottom edge.
    pub fn above(mut self) -> Self {
        self.above = true;
        self
    }

    /// Leaves the surface to what it holds, edge to edge: for a popover laid
    /// out as a card is, with a header, parts and a footer of its own.
    pub fn flush(mut self) -> Self {
        self.flush = true;
        self
    }

    /// A width of its own, in place of the width of what it holds.
    pub fn width(mut self, width: Pixels) -> Self {
        self.width = Some(width);
        self
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Called when the pointer is pressed outside the open popover, and
    /// when Escape is pressed in one that [takes the keys](Popover::takes_keys).
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// Has the keys go to the popover as it opens, and back to what had
    /// them as it closes: Tab and Shift+Tab then go through its controls,
    /// around its ends, and Escape dismisses it. The other keys go on to
    /// what is around it. For a popover whose keys its caller does not
    /// hold itself.
    pub fn takes_keys(mut self, takes: bool) -> Self {
        self.takes_keys = takes;
        self
    }
}

/// What a popover that takes the keys keeps from one frame to the next.
struct Held {
    focus: FocusHandle,
    was_open: bool,
    /// What had the keys when it opened.
    before: Option<FocusHandle>,
}

impl ParentElement for Popover {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        // From nothing: a popover that is drawn for the first time open comes
        // as one that was just opened.
        let shown = motion::follow_from(
            part("shown"),
            0.,
            if self.open { 1. } else { 0. },
            if self.open {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        let holder = div().absolute().top_0().map(|holder| match self.end {
            true => holder.right_0(),
            false => holder.left_0(),
        });
        // The keys come as it opens and go back as it closes, as a
        // dialog's do: what it does not hold as it closes, it leaves.
        let keys = self.takes_keys.then(|| {
            let held = window.use_keyed_state(part("keys"), cx, |_, cx| Held {
                focus: cx.focus_handle(),
                was_open: false,
                before: None,
            });
            let focus = held.read(cx).focus.clone();
            if held.read(cx).was_open != self.open {
                let focused = window.focused(cx);
                let holds = focused
                    .as_ref()
                    .is_some_and(|handle| focus.contains(handle, window));
                let give_to = held.update(cx, |held, _| {
                    held.was_open = self.open;
                    if self.open {
                        held.before = focused.filter(|handle| *handle != held.focus);
                        Some(held.focus.clone())
                    } else {
                        held.before.take().filter(|_| holds)
                    }
                });
                if let Some(handle) = give_to {
                    window.defer(cx, move |window, cx| window.focus(&handle, cx));
                }
            }
            focus
        });
        if shown <= 0. {
            return holder;
        }
        let on_keys = keys.clone().map(|focus| {
            let dismiss = self.on_dismiss.clone().filter(|_| self.open);
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if let Some(forward) = crate::focus::tabbed(event) {
                    crate::focus::cycle(&focus, forward, window, cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "escape"
                    && !event.keystroke.modifiers.modified()
                    && let Some(dismiss) = &dismiss
                {
                    cx.stop_propagation();
                    dismiss(window, cx);
                }
            }
        });
        let surface = div()
            .id(part("surface"))
            .when_some(keys.as_ref(), |surface, focus| surface.track_focus(focus))
            .when_some(on_keys, |surface, on_keys| surface.on_key_down(on_keys))
            .occlude()
            .flex()
            .flex_col()
            .map(|surface| match self.width {
                Some(width) => surface.w(width),
                None => surface.min_w(px(MIN_WIDTH)).max_w(px(MAX_WIDTH)),
            })
            .when(!self.flush, |surface| {
                surface.gap(px(tokens::SPACE_1)).p(px(tokens::SPACE_3))
            })
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .font_family(cx.theme().font_family())
            .opacity(shown)
            .when_some(self.on_dismiss.filter(|_| self.open), |surface, dismiss| {
                surface.on_mouse_down_out(move |_, window, cx| dismiss(window, cx))
            })
            .when_some(self.title, |surface, title| {
                surface.child(div().min_w_0().font_weight(FontWeight::MEDIUM).child(title))
            })
            .when_some(self.description, |surface, description| {
                surface.child(
                    div()
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(description),
                )
            })
            .children(self.children)
            // Over what it holds: a footer's fill stops at the ring.
            .elevated_around(px(tokens::RADIUS_CARD), elevation(shadows.raised));
        // Drawn after everything else, so over it, and kept inside the window.
        let shift = motion::popup_shift(shown, cx);
        let placed = match self.attached {
            None => anchored()
                .anchor(if self.end {
                    Anchor::TopRight
                } else {
                    Anchor::TopLeft
                })
                .offset(self.offset - point(px(0.), shift)),
            // Its corner on the trigger's, on the side asked, coming from
            // the trigger. Moved to the other side, the offset turns with
            // it, and so does the way it comes.
            Some(trigger) => {
                let (corner, anchor, away) = match (self.above, self.end) {
                    (false, false) => (Anchor::BottomLeft, Anchor::TopLeft, 1.),
                    (false, true) => (Anchor::BottomRight, Anchor::TopRight, 1.),
                    (true, false) => (Anchor::TopLeft, Anchor::BottomLeft, -1.),
                    (true, true) => (Anchor::TopRight, Anchor::BottomRight, -1.),
                };
                anchored()
                    .attach(trigger, corner)
                    .anchor(anchor)
                    .offset(point(
                        self.offset.x,
                        (px(GAP) + self.offset.y - shift) * away,
                    ))
            }
        };
        holder
            .child(layer(placed.snap_to_window_with_margin(px(8.)).child(surface)).with_priority(1))
    }
}
