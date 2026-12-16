//! Shadow stacks drawn as fndn specifies them.
//!
//! An elevation is a stack of shadows whose first layer is a ring: a shadow
//! with no blur and no offset, spread by a pixel, that edges a surface in
//! place of a border. GPUI rounds the shape of a shadow outward to whole
//! device pixels and the surface itself to the nearest one, so on a display
//! scaled by 125% a ring of one pixel comes out two device pixels wide, and
//! its corners are not concentric with the surface's.
//!
//! [`Elevated::elevated`] draws the rings itself, as outlines that sit on
//! the device pixels around the element: as wide as specified to the nearest
//! whole device pixel, never less than one, with corners that follow the
//! element's. The shadows that are not rings are left to GPUI.

use gpui::{
    BorderStyle, Bounds, BoxShadow, IntoElement, ParentElement, Pixels, Styled, canvas, point, px,
    quad, transparent_black,
};

/// How far, in device pixels, an outline is moved toward the origin before
/// it is rounded. An edge that falls halfway between two device pixels is
/// rounded toward the origin by GPUI; without this the outline around it,
/// which is as far off the pixel grid, could round the other way and come
/// out a pixel thicker on one side or missing on the other.
const TIE_BREAK: f32 = 0.01;

pub trait Elevated: Styled + ParentElement + Sized {
    /// Draws `shadows` around the element, whose corners are rounded by
    /// `radius`. The rings among them are drawn outside the element's box:
    /// an ancestor that clips its content at that box cuts them off, as it
    /// would a shadow.
    fn elevated(self, radius: Pixels, shadows: Vec<BoxShadow>) -> Self {
        let (rings, others): (Vec<_>, Vec<_>) = shadows.into_iter().partition(is_ring);
        // The first shadow of a stack is the one on top: it is drawn last.
        rings
            .into_iter()
            .rev()
            .fold(self.shadow(others), |element, ring| {
                element.child(outline(radius, ring))
            })
    }
}

impl<E: Styled + ParentElement> Elevated for E {}

fn is_ring(shadow: &BoxShadow) -> bool {
    !shadow.inset
        && shadow.blur_radius == px(0.)
        && shadow.offset == point(px(0.), px(0.))
        && shadow.spread_radius > px(0.)
}

/// The ring, as an outline around the box of the element it is a child of.
fn outline(radius: Pixels, ring: BoxShadow) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let scale = window.scale_factor();
            let width = px(device_width(ring.spread_radius.into(), scale) / scale);
            let nudge = px(TIE_BREAK / scale);
            let around = Bounds::from_corners(
                point(bounds.left() - width - nudge, bounds.top() - width - nudge),
                point(
                    bounds.right() + width - nudge,
                    bounds.bottom() + width - nudge,
                ),
            );
            window.paint_quad(quad(
                around,
                radius + width,
                transparent_black(),
                width,
                ring.color,
                BorderStyle::Solid,
            ));
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// How many device pixels wide a ring of `width` is drawn at `scale`: the
/// nearest whole number, and one at least.
fn device_width(width: f32, scale: f32) -> f32 {
    (width * scale).round().max(1.)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_ring_is_a_whole_number_of_device_pixels() {
        assert_eq!(device_width(1., 1.), 1.);
        assert_eq!(device_width(1., 1.25), 1.);
        assert_eq!(device_width(1., 1.5), 2.);
        assert_eq!(device_width(1., 2.), 2.);
        assert_eq!(device_width(4., 1.25), 5.);
        assert_eq!(device_width(0.5, 1.), 1., "a ring never disappears");
    }

    #[test]
    fn only_a_spread_without_blur_or_offset_is_a_ring() {
        let ring = BoxShadow {
            color: gpui::black(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(1.),
            inset: false,
        };
        assert!(is_ring(&ring));
        assert!(!is_ring(&BoxShadow {
            blur_radius: px(2.),
            ..ring.clone()
        }));
        assert!(!is_ring(&BoxShadow {
            offset: point(px(0.), px(1.)),
            ..ring.clone()
        }));
        assert!(!is_ring(&BoxShadow {
            spread_radius: px(0.),
            ..ring.clone()
        }));
        assert!(!is_ring(&BoxShadow {
            inset: true,
            ..ring
        }));
    }
}
