//! fndn's collapsible: a row that is a trigger, with a caret, and a region
//! that reveals under it.
//!
//! This is the recipe's `row`: the whole row is pressed, its label is the
//! name of what is folded, a few quiet words may stand before the caret,
//! and the caret, at the end, points the reading direction while the region
//! is closed and down while it is open.
//!
//! The region opens its room over the reveal time while it fades in, so
//! that what is under it moves with it, and gives the room back the same
//! way, from the keyboard too. It keeps whether it is open
//! itself, under its id: what holds it only says how it starts.

use crate::{
    ActiveTheme as _, IconName, focus,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement as _, IntoElement, MouseButton,
    ParentElement, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Transformation, Window, canvas, div, percentage, prelude::FluentBuilder as _, px, svg,
};
use std::sync::Arc;

/// The least height of the row.
const ROW: f32 = 44.;
/// The line the label's first line, the words and the caret share.
const LINE: f32 = 24.;
const CARET: f32 = 15.;

#[derive(IntoElement)]
pub struct Collapsible {
    id: ElementId,
    label: SharedString,
    meta: Option<SharedString>,
    starts_open: bool,
    inset: f32,
    children: Vec<AnyElement>,
}

impl Collapsible {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            meta: None,
            starts_open: false,
            inset: 10.,
            children: Vec::new(),
        }
    }

    /// A few quiet words before the caret: how much is folded.
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    /// Open the first time it is drawn.
    pub fn starts_open(mut self, open: bool) -> Self {
        self.starts_open = open;
        self
    }

    /// How far in from its sides the row's text and the region stand, where
    /// what is around it has another inset than the row's own 10px: in a
    /// card, the card's.
    pub fn inset(mut self, inset: f32) -> Self {
        self.inset = inset;
        self
    }
}

impl ParentElement for Collapsible {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Collapsible {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let starts_open = self.starts_open;
        let open = window.use_keyed_state(part("open"), cx, move |_, _| starts_open);
        // The height of what is folded, as it was last drawn.
        let height = window.use_keyed_state(part("height"), cx, |_, _| 0_f32);
        let is_open = *open.read(cx);
        let target = if is_open { 1. } else { 0. };
        // Three values, each with its own timing: the room, the fade, the
        // caret's turn. None plays the first time: a region open from the
        // start is simply there.
        let room = motion::follow(part("room"), target, Timing::REVEAL, window, cx);
        let fade = motion::follow(part("fade"), target, Timing::BASE, window, cx);
        let turn = motion::follow(part("turn"), target, Timing::MOVE, window, cx);
        let (hovered, on_hover) = motion::hover(part("hover"), window, cx);
        let measured = *height.read(cx);
        // With the keys, Enter or Space opens or closes it; its row wears
        // the ring inside its edge.
        let keys = focus::handle(&self.id, true, window, cx);
        let ringed = focus::shows(&keys, window);

        let trigger = div()
            .id(part("trigger"))
            .track_focus(&keys)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .relative()
            .when(ringed, |trigger| {
                trigger.child(focus::inset_ring(tokens::RADIUS_CHIP, colors.accent))
            })
            .flex()
            .items_start()
            .gap(px(10.))
            .min_h(px(ROW))
            .py(px(10.))
            .px(px(self.inset))
            .cursor_pointer()
            .text_size(px(tokens::TEXT_SM))
            .bg(motion::faded(colors.hover, hovered))
            .active(|trigger| trigger.bg(colors.hover_2))
            .on_hover(on_hover)
            .on_click(move |_, _, cx| {
                open.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                })
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h(px(LINE))
                    .line_height(px(LINE))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(self.label),
            )
            .when_some(self.meta, |trigger, meta| {
                trigger.child(
                    div()
                        .flex_none()
                        .line_height(px(LINE))
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(meta),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .h(px(LINE))
                    .child(
                        svg()
                            .path(IconName::CaretRight.path())
                            .flex_none()
                            .size(px(CARET))
                            .text_color(colors.ink_3)
                            .with_transformation(Transformation::rotate(percentage(turn * 0.25))),
                    ),
            );

        let folded = room <= 0. && !is_open;
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .child(trigger)
            .when(!folded, |collapsible| {
                collapsible.child(
                    // The room the region has so far, and what is folded
                    // laid out at its own height inside it, cut at the room
                    // while it opens or closes only: open, the ring of a
                    // control at its edge reaches past it.
                    div()
                        .relative()
                        .when(room < 1., |region| region.overflow_hidden())
                        .h(px(measured * room))
                        .opacity(fade)
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .px(px(self.inset))
                                .pb(px(self.inset))
                                .child(
                                    canvas(
                                        |_, _, _| (),
                                        move |bounds, (), _, cx| {
                                            let now = f32::from(bounds.size.height);
                                            height.update(cx, |height, cx| {
                                                if (*height - now).abs() > 0.5 {
                                                    *height = now;
                                                    cx.notify();
                                                }
                                            });
                                        },
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                                .children(self.children),
                        ),
                )
            })
    }
}
