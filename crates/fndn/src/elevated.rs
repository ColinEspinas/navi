//! Shadow stacks drawn as fndn specifies them.
//!
//! An elevation is a stack of shadows whose first layer is a ring: a shadow
//! with no blur and no offset, spread by a pixel, that edges a surface in
//! place of a border. GPUI rounds the shape of a shadow outward to whole
//! device pixels and the surface itself to the nearest one, so on a display
//! scaled by 125% a ring of one pixel comes out two device pixels wide, and
//! its corners are not concentric with the surface's.
//!
//! [`Elevated::elevated`] draws the rings itself, as outlines on the
//! device pixels at the element's own edge: as wide as specified to the
//! nearest whole device pixel, never less than one, with corners that follow
//! the element's. The shadows that are not rings are left to GPUI.
//!
//! A ring lies over its element and not beside it: over the element's own
//! fill, a ring that lets what is under it show comes out solid. Beside it,
//! the ring would let through what lies around the element, which on
//! Windows is a page drawn by another window under this one: the system
//! blends the two, and on a display in HDR it brightens what the ring lets
//! through into a glaring line.
//!
//! So the first ring of a stack, the element's edge, is drawn inside it, and
//! a wider ring under it reaches out past that edge by as much as it is
//! wider: the halo of a focused field (a line of the accent and a tint of it
//! 4px wide) shows around the field, as CSS shows it, one pixel in.
//!
//! The rings are drawn over the element's children, as its edge: call
//! [`Elevated::elevated`] after the children are added, or a child with a
//! fill of its own at the edge (a card's footer) covers the ring there.
//!
//! GPUI draws a shadow under the whole of its element, which the element
//! then covers. One that shows what lies under it, as a frame around
//! something drawn by another, would be darkened by its own shadow:
//! [`Elevated::elevated_around`] draws the shadows outside its shape only.

use crate::layer::unclipped;
use gpui::{
    BorderStyle, Bounds, BoxShadow, ContentMask, Corners, IntoElement, ParentElement, Pixels,
    Styled, canvas, div, point, px, quad, transparent_black,
};

/// How far, in device pixels, an outline is moved toward the origin before
/// it is rounded. An edge that falls halfway between two device pixels is
/// rounded toward the origin by GPUI; without this the outline around it,
/// which is as far off the pixel grid, could round the other way and come
/// out a pixel thicker on one side or missing on the other.
const TIE_BREAK: f32 = 0.01;

/// How far inside its own device pixels, in device pixels, the edge of a
/// region that is to hold those pixels and no other is told to GPUI.
const INSIDE: f32 = 0.01;

pub trait Elevated: Styled + ParentElement + Sized {
    /// Draws `shadows` around the element, whose corners are rounded by
    /// `radius`. The rings among them are drawn on the element's own edge,
    /// over what it holds so far: call it after its children.
    fn elevated(self, radius: Pixels, shadows: Vec<BoxShadow>) -> Self {
        let (rings, others): (Vec<_>, Vec<_>) = shadows.into_iter().partition(is_ring);
        with_rings(self.shadow(others), radius, rings)
    }

    /// As [`Elevated::elevated`], for an element that shows what lies under
    /// it: the shadows are drawn around its shape and not under it, where
    /// they would darken what shows through.
    fn elevated_around(self, radius: Pixels, shadows: Vec<BoxShadow>) -> Self {
        let (rings, others): (Vec<_>, Vec<_>) = shadows.into_iter().partition(is_ring);
        with_rings(self.child(around(radius, others)), radius, rings)
    }
}

/// `element` with `rings` drawn on its edge. The first ring of a stack is
/// the one on top: it is drawn last. It is the element's edge, which the
/// others reach past by as much as they are wider.
fn with_rings<E: ParentElement>(element: E, radius: Pixels, rings: Vec<BoxShadow>) -> E {
    let Some(edge) = rings.first().map(|ring| f32::from(ring.spread_radius)) else {
        return element;
    };
    // A stack whose rings reach past the element's edge, the halo of a
    // focused field, is drawn past what clips the element, whole and in
    // its order: see `layer`.
    let reaches_out = rings
        .iter()
        .any(|ring| f32::from(ring.spread_radius) > edge);
    let outlines = rings
        .into_iter()
        .rev()
        .map(|ring| outline(radius, ring, edge).into_any_element());
    if reaches_out {
        element.child(unclipped(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .children(outlines),
        ))
    } else {
        element.children(outlines)
    }
}

impl<E: Styled + ParentElement> Elevated for E {}

fn is_ring(shadow: &BoxShadow) -> bool {
    !shadow.inset
        && shadow.blur_radius == px(0.)
        && shadow.offset == point(px(0.), px(0.))
        && shadow.spread_radius > px(0.)
}

/// The ring, as an outline along the inside of the box of the element it is
/// a child of, moved out past that box by as much as it is wider than the
/// stack's `edge`.
fn outline(radius: Pixels, ring: BoxShadow, edge: f32) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let scale = window.scale_factor();
            let (outset, width) = ring_on_device(ring.spread_radius.into(), edge, scale);
            let (outset, width) = (px(outset / scale), px(width / scale));
            let nudge = px(TIE_BREAK / scale);
            let edge = Bounds::from_corners(
                point(
                    bounds.left() - outset - nudge,
                    bounds.top() - outset - nudge,
                ),
                point(
                    bounds.right() + outset - nudge,
                    bounds.bottom() + outset - nudge,
                ),
            );
            // As CSS spreads a shadow: square corners stay square. As CSS
            // draws a pill, no corner is rounder than half the box: a
            // larger radius draws no ring at all.
            let radius = if radius > px(0.) {
                (radius + outset)
                    .min(edge.size.height / 2.)
                    .min(edge.size.width / 2.)
            } else {
                radius
            };
            window.paint_quad(quad(
                edge,
                radius,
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

/// The shadows of the element this is a child of, drawn where they fall
/// outside its shape.
fn around(radius: Pixels, shadows: Vec<BoxShadow>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let scale = window.scale_factor();
            let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
            // As far as the furthest shadow is seen.
            let reach = shadows
                .iter()
                .map(|shadow| {
                    let offset = shadow.offset.x.abs().max(shadow.offset.y.abs());
                    device(offset + shadow.spread_radius + shadow.blur_radius * 3.)
                })
                .max()
                .unwrap_or(0);
            let shape = Shape {
                left: device(bounds.left()),
                top: device(bounds.top()),
                right: device(bounds.right()),
                bottom: device(bounds.bottom()),
                radius: device(radius),
            };
            for piece in shape.outside(reach) {
                // GPUI widens a mask to the device pixels it touches: each
                // piece is told a little inside its own, so that none
                // takes a pixel of its neighbour's and draws there twice.
                let at = |pixel: i32, inward: f32| px((pixel as f32 + inward * INSIDE) / scale);
                let mask = ContentMask {
                    bounds: Bounds::from_corners(
                        point(at(piece.left, 1.), at(piece.top, 1.)),
                        point(at(piece.right, -1.), at(piece.bottom, -1.)),
                    ),
                };
                window.with_content_mask(Some(mask), |window| {
                    window.paint_drop_shadows(bounds, Corners::all(radius), &shadows);
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A rectangle with rounded corners, on the device's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shape {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    radius: i32,
}

/// A rectangle of device pixels, up to `right` and `bottom` and without
/// them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

impl Shape {
    /// How many pixels of the row `row` of a corner lie outside the curve,
    /// counted from the corner's own side: the row 0 is the one at the
    /// shape's edge. A pixel is outside when its middle is.
    fn outside_in_row(&self, row: i32) -> i32 {
        let radius = self.radius as f32;
        let from_middle = radius - (row as f32 + 0.5);
        let inside = (radius * radius - from_middle * from_middle).max(0.).sqrt();
        ((radius - 0.5 - inside).ceil() as i32).clamp(0, self.radius)
    }

    /// The pixels around the shape, as far as `reach` from it, in pieces
    /// that do not overlap: a band on each side, and at each corner what
    /// the curve leaves out, a row at a time.
    fn outside(&self, reach: i32) -> Vec<Piece> {
        let (left, top, right, bottom) = (self.left, self.top, self.right, self.bottom);
        // No more than the shape has room for.
        let radius = self
            .radius
            .min((right - left) / 2)
            .min((bottom - top) / 2)
            .max(0);
        let shape = Shape { radius, ..*self };
        let mut pieces = vec![
            Piece {
                left: left - reach,
                top: top - reach,
                right: right + reach,
                bottom: top,
            },
            Piece {
                left: left - reach,
                top: bottom,
                right: right + reach,
                bottom: bottom + reach,
            },
            Piece {
                left: left - reach,
                top,
                right: left,
                bottom,
            },
            Piece {
                left: right,
                top,
                right: right + reach,
                bottom,
            },
        ];
        for row in 0..radius {
            let width = shape.outside_in_row(row);
            if width == 0 {
                continue;
            }
            for (at_top, at_left) in [(true, true), (true, false), (false, true), (false, false)] {
                let y = if at_top { top + row } else { bottom - row - 1 };
                let x = if at_left { left } else { right - width };
                pieces.push(Piece {
                    left: x,
                    top: y,
                    right: x + width,
                    bottom: y + 1,
                });
            }
        }
        pieces.retain(|piece| piece.right > piece.left && piece.bottom > piece.top);
        pieces
    }
}

/// How many device pixels wide a ring of `width` is drawn at `scale`: the
/// nearest whole number, and one at least.
fn device_width(width: f32, scale: f32) -> f32 {
    (width * scale).round().max(1.)
}

/// Where a ring `spread` wide is drawn, in device pixels at `scale`, in a
/// stack whose edge is `edge` wide: how far out of the element's box its
/// outer side lies, and how wide it is. The edge lies inside the box; a
/// wider ring reaches out of it by the difference, a narrower one, hidden
/// under the edge in CSS, stays inside.
fn ring_on_device(spread: f32, edge: f32, scale: f32) -> (f32, f32) {
    let width = device_width(spread, scale);
    let outset = (width - device_width(edge, scale)).max(0.);
    (outset, width)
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
    fn the_edge_of_a_stack_lies_inside_its_element() {
        assert_eq!(ring_on_device(1., 1., 1.), (0., 1.));
        assert_eq!(ring_on_device(1., 1., 1.25), (0., 1.));
        assert_eq!(ring_on_device(1., 1., 1.5), (0., 2.));
    }

    #[test]
    fn a_wider_ring_reaches_past_the_edge_by_the_difference() {
        // A focus halo: the accent line, and a tint of it 4px wide.
        assert_eq!(ring_on_device(4., 1., 1.), (3., 4.));
        assert_eq!(ring_on_device(4., 1., 1.25), (4., 5.));
        assert_eq!(ring_on_device(4., 1., 2.), (6., 8.));
        // A narrower ring under a wider edge stays inside.
        assert_eq!(ring_on_device(1., 4., 1.), (0., 1.));
    }

    const SHAPE: Shape = Shape {
        left: 100,
        top: 50,
        right: 400,
        bottom: 250,
        radius: 14,
    };

    fn holds(piece: &Piece, x: i32, y: i32) -> bool {
        (piece.left..piece.right).contains(&x) && (piece.top..piece.bottom).contains(&y)
    }

    /// How many of the pieces around `SHAPE` hold a pixel.
    fn pieces_at(x: i32, y: i32) -> usize {
        SHAPE
            .outside(40)
            .iter()
            .filter(|piece| holds(piece, x, y))
            .count()
    }

    #[test]
    fn what_is_drawn_around_a_shape_leaves_its_inside_alone() {
        // The middle, the middle of each side, and well inside each curve.
        for (x, y) in [
            (250, 150),
            (100, 150),
            (399, 150),
            (250, 50),
            (250, 249),
            (105, 55),
            (394, 55),
            (105, 244),
            (394, 244),
        ] {
            assert_eq!(pieces_at(x, y), 0, "({x}, {y}) is inside");
        }
    }

    #[test]
    fn what_is_drawn_around_a_shape_reaches_into_its_corners() {
        // The pixel at each corner of the box is outside the curve.
        for (x, y) in [(100, 50), (399, 50), (100, 249), (399, 249)] {
            assert_eq!(pieces_at(x, y), 1, "({x}, {y}) is outside the curve");
        }
        // And so is what lies beside the box, as far as asked and no further.
        for (x, y) in [
            (99, 150),
            (400, 150),
            (250, 49),
            (250, 250),
            (60, 10),
            (439, 289),
        ] {
            assert_eq!(pieces_at(x, y), 1, "({x}, {y}) is around the shape");
        }
        for (x, y) in [(59, 150), (440, 150), (250, 9), (250, 290)] {
            assert_eq!(pieces_at(x, y), 0, "({x}, {y}) is out of reach");
        }
    }

    #[test]
    fn no_pixel_around_a_shape_is_drawn_twice() {
        for y in 0..300 {
            for x in 50..450 {
                assert!(pieces_at(x, y) <= 1, "({x}, {y}) is in two pieces");
            }
        }
    }

    #[test]
    fn a_corner_is_left_out_along_its_curve() {
        // Less of each row as it goes down the curve, and all four corners
        // alike.
        let widths: Vec<i32> = (0..SHAPE.radius)
            .map(|row| SHAPE.outside_in_row(row))
            .collect();
        assert!(widths.windows(2).all(|pair| pair[0] >= pair[1]));
        assert!(widths[0] > SHAPE.radius / 2 && widths[0] < SHAPE.radius);
        assert_eq!(widths.last(), Some(&0));
        let across: i32 = widths.iter().sum();
        let count = |x: std::ops::Range<i32>, y: std::ops::Range<i32>| -> i32 {
            y.flat_map(|y| x.clone().map(move |x| (x, y)))
                .map(|(x, y)| pieces_at(x, y) as i32)
                .sum()
        };
        assert_eq!(count(100..114, 50..64), across);
        assert_eq!(count(386..400, 50..64), across);
        assert_eq!(count(100..114, 236..250), across);
        assert_eq!(count(386..400, 236..250), across);
    }

    #[test]
    fn a_square_shape_has_nothing_left_out_at_its_corners() {
        let square = Shape { radius: 0, ..SHAPE };
        assert_eq!(square.outside(10).len(), 4);
        // A radius the shape has no room for is the most it has room for.
        let small = Shape {
            left: 0,
            top: 0,
            right: 10,
            bottom: 6,
            radius: 14,
        };
        assert!(small.outside(4).iter().all(|piece| !holds(piece, 5, 3)));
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
