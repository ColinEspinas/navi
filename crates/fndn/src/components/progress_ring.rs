//! progress ring — a small ring around something, which shows how far a
//! task has come.
//!
//! The recipe's ring: a track the colour of a line, an arc in the accent
//! that starts at the top and travels when the value changes (under reduced
//! motion it jumps), and the content in the middle.

use crate::{
    ActiveTheme as _,
    motion::{self, Timing},
};
use gpui::{
    AnyElement, App, Bounds, ElementId, Hsla, IntoElement, LineCap, ParentElement, PathBuilder,
    PathStyle, Pixels, RenderOnce, StrokeOptions, Styled as _, Window, canvas, div, point, px,
};
use std::f32::consts::TAU;

/// The recipe's small size: what fits in a button of a toolbar.
const SIZE: f32 = 24.;
const STROKE: f32 = 2.;

#[derive(IntoElement)]
pub struct ProgressRing {
    id: ElementId,
    value: f32,
    children: Vec<AnyElement>,
}

impl ProgressRing {
    /// `value` goes from 0 to 1.
    pub fn new(id: impl Into<ElementId>, value: f32) -> Self {
        Self {
            id: id.into(),
            value: value.clamp(0., 1.),
            children: Vec::new(),
        }
    }
}

impl ParentElement for ProgressRing {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

/// Paints the part of a circle inside `bounds` that goes from its top
/// clockwise through `share` of the way round.
fn paint_arc(bounds: Bounds<Pixels>, share: f32, color: Hsla, window: &mut Window) {
    if share <= 0. {
        return;
    }
    let center = bounds.center();
    let radius = (f32::from(bounds.size.width.min(bounds.size.height)) - STROKE) / 2.;
    let at = |share: f32| {
        let angle = share * TAU;
        point(
            center.x + px(radius * angle.sin()),
            center.y - px(radius * angle.cos()),
        )
    };
    let mut path = PathBuilder::stroke(px(STROKE)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: STROKE,
        line_cap: LineCap::Round,
        ..StrokeOptions::default()
    }));
    let radii = point(px(radius), px(radius));
    path.move_to(at(0.));
    if share >= 1. {
        // A whole circle is two halves: an arc cannot end where it starts.
        path.arc_to(radii, px(0.), false, true, at(0.5));
        path.arc_to(radii, px(0.), false, true, at(0.));
        path.close();
    } else {
        path.arc_to(radii, px(0.), share > 0.5, true, at(share));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

impl RenderOnce for ProgressRing {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let (track, bar) = (colors.line, colors.accent);
        let shown = motion::follow(self.id, self.value, Timing::MOVE, window, cx);
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(SIZE))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        paint_arc(bounds, 1., track.into(), window);
                        paint_arc(bounds, shown, bar.into(), window);
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(self.children)
    }
}
