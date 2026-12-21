//! The handle of fndn's splitter (`components/splitter`), to put in a band
//! that resizes what is on each side of it: a 1px rule along the band, with
//! the grip, a small chip with six dots, in its middle.
//!
//! As in fndn, the rule darkens to ink-3 under the pointer, over
//! duration.fast, and takes the accent at once while dragged; the grip is a
//! chip on the surface, its corners the chip's, edged as a button is. Two
//! things differ, for panes that are cards with a gap between them rather
//! than panels side by side. At rest nothing shows: the gap already says
//! where the edge is, and a rule in every gap would draw a line between all
//! the cards. And the rule stops where the cards' corners start to round,
//! so it runs along their straight edges and never past their curves.
//!
//! It is drawn over everything else, so that what the band is in does not
//! clip the grip, which is wider than a gap and reaches over the cards on
//! each side by as much.

use crate::layer;
use crate::{
    ActiveTheme as _, Elevated as _, IconName, components::button::edge_of, elevation, tokens,
};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, Styled as _, Transformation, Window, div,
    prelude::FluentBuilder as _, px, radians, svg,
};

/// The grip's size across the rule and along it: fndn's 12 by 24.
const GRIP_ACROSS: f32 = 12.;
const GRIP_ALONG: f32 = 24.;
/// The dots' glyph: fndn's 10px.
const DOTS: f32 = 10.;

#[derive(IntoElement)]
pub struct SplitterHandle {
    /// The band runs up and down, between panes side by side.
    upright: bool,
    hovered: f32,
    dragging: bool,
    /// How much of the band, at its start and its end, lies beside no
    /// card: the rule and the grip keep to the rest.
    start: f32,
    end: f32,
}

impl SplitterHandle {
    /// How long the pointer rests on the edge before the handle shows, as a
    /// tooltip waits: crossing the edge on the way elsewhere shows nothing.
    /// Give it to [`crate::motion::hover_after`] for the edge's hover. A
    /// drag shows the handle at once.
    pub const REST: std::time::Duration = std::time::Duration::from_millis(300);

    /// The handle of a band between panes side by side: `hovered` is how
    /// far the pointer's hover has faded in, from 0 to 1.
    pub fn upright(hovered: f32, dragging: bool) -> Self {
        Self {
            upright: true,
            hovered,
            dragging,
            start: 0.,
            end: 0.,
        }
    }

    /// The handle of a band between panes stacked.
    pub fn across(hovered: f32, dragging: bool) -> Self {
        Self {
            upright: false,
            ..Self::upright(hovered, dragging)
        }
    }

    /// Only from `start` past the band's start to `end` short of its end
    /// is the band beside the cards it resizes.
    pub fn span(mut self, start: f32, end: f32) -> Self {
        self.start = start;
        self.end = end;
        self
    }
}

impl RenderOnce for SplitterHandle {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let shown = if self.dragging { 1. } else { self.hovered };
        let layer = div().absolute().top_0().bottom_0().left_0().right_0();
        if shown <= 0. {
            return layer;
        }
        let colors = cx.theme().colors();
        let rule_color = if self.dragging {
            colors.accent
        } else {
            colors.ink_3
        };
        let upright = self.upright;
        // The part of the band beside the cards, and inside it the rule,
        // kept off the cards' rounded corners.
        let along = |element: gpui::Div, start: f32, end: f32| {
            if upright {
                element.top(px(start)).bottom(px(end)).left_0().right_0()
            } else {
                element.left(px(start)).right(px(end)).top_0().bottom_0()
            }
        };
        let corner = tokens::RADIUS_CARD;
        let rule = along(
            div().absolute().flex().items_center().justify_center(),
            self.start + corner,
            self.end + corner,
        )
        .child(div().flex_none().bg(rule_color).map(|line| {
            if upright {
                line.w(px(1.)).h_full()
            } else {
                line.h(px(1.)).w_full()
            }
        }));
        let dots = svg()
            .path(IconName::DotsSixVertical.path())
            .flex_none()
            .size(px(DOTS))
            .text_color(colors.ink_3)
            .when(!upright, |dots| {
                dots.with_transformation(Transformation::rotate(radians(
                    std::f32::consts::FRAC_PI_2,
                )))
            });
        let grip = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .map(|grip| {
                if upright {
                    grip.w(px(GRIP_ACROSS)).h(px(GRIP_ALONG))
                } else {
                    grip.w(px(GRIP_ALONG)).h(px(GRIP_ACROSS))
                }
            })
            .rounded(px(tokens::RADIUS_CHIP))
            .bg(colors.surface)
            .child(dots)
            .elevated(
                px(tokens::RADIUS_CHIP),
                edge_of(elevation(cx.theme().shadows().btn)),
            );
        let grip = along(
            div().absolute().flex().items_center().justify_center(),
            self.start,
            self.end,
        )
        .child(grip);
        layer.child(layer::layer(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left_0()
                .right_0()
                .opacity(shown)
                .child(rule)
                .child(grip),
        ))
    }
}
