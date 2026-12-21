//! What is drawn over the rest of the window, and what is drawn past the
//! edges that clip it.
//!
//! A popover, a menu, a dialog is a **layer**: drawn after everything under
//! it, whatever clips the element it is placed in. [`layer`] makes one, at
//! a priority: a layer of a higher one is drawn over a lower one. Use it in
//! place of GPUI's `deferred`, so that what is drawn [`unclipped`] in the
//! layer knows which one it belongs to.
//!
//! A focus ring is drawn [`unclipped`]: an area that scrolls, a row that
//! cuts what does not fit, a card with rounded corners clips what it holds
//! at its edges, the ring of a control there with the rest. The ring is
//! drawn after the layer it is in, as far past those edges as a ring
//! reaches ([`RING_REACH`]) and no further: a ring is never cut, and a
//! control scrolled out of an area does not show its ring outside it.

use crate::focus::RING_REACH;
use gpui::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Window, px,
};
use std::cell::Cell;

thread_local! {
    /// The priority of the layer being laid out, while its elements are.
    static LAYER: Cell<usize> = const { Cell::new(0) };
}

/// `child`, drawn over the rest of the window, whatever clips the element
/// it is placed in: GPUI's `deferred(child)`, with what is drawn
/// [`unclipped`] in it kept in it. Over the layers of a lower priority:
/// see [`Layer::with_priority`].
pub fn layer(child: impl IntoElement) -> Layer {
    Layer {
        child: Some(child.into_any_element()),
        laid_out: None,
        priority: 0,
    }
}

/// `child` drawn past the edges of what clips it, by as far as a focus ring
/// reaches, over what is drawn with it in its layer: see the module's notes.
pub fn unclipped(child: impl IntoElement) -> Unclipped {
    Unclipped {
        child: Some(child.into_any_element()),
    }
}

/// See [`layer`].
pub struct Layer {
    child: Option<AnyElement>,
    /// The child as laid out, with the layer's priority.
    laid_out: Option<AnyElement>,
    priority: usize,
}

impl Layer {
    /// Drawn over the layers of a lower `priority`, under those of a higher
    /// one: 0 by default.
    pub fn with_priority(mut self, priority: usize) -> Self {
        self.priority = priority;
        self
    }
}

/// See [`unclipped`].
pub struct Unclipped {
    child: Option<AnyElement>,
}

/// What a layer holds, laid out with the layer's priority known.
struct Within {
    child: AnyElement,
    priority: usize,
}

/// Where what is drawn unclipped may draw, given the region what clips it
/// leaves: that region, as far out again as a ring reaches.
fn widened(clip: Bounds<Pixels>) -> ContentMask<Pixels> {
    ContentMask {
        bounds: clip.dilate(px(RING_REACH)),
    }
}

impl Element for Layer {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.take().expect("a layer is laid out once");
        let mut laid_out = Within {
            child,
            priority: self.priority,
        }
        .into_any_element();
        let layout = laid_out.request_layout(window, cx);
        self.laid_out = Some(laid_out);
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) {
        let child = self.laid_out.take().expect("a layer is placed once");
        let offset = window.element_offset();
        window.defer_draw(child, offset, self.priority, None);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

impl Element for Within {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let under = LAYER.replace(self.priority);
        self.child.prepaint(window, cx);
        LAYER.set(under);
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
    }
}

impl Element for Unclipped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let child = self.child.as_mut().expect("drawn unclipped once");
        (child.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) {
        let child = self.child.take().expect("drawn unclipped once");
        let offset = window.element_offset();
        // Drawn after its layer, at the layer's priority: over what the
        // layer holds, under the layers over it.
        let mask = widened(window.content_mask().bounds);
        window.defer_draw(child, offset, LAYER.get(), Some(mask));
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        _prepaint: &mut (),
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn what_is_drawn_unclipped_reaches_as_far_as_a_ring_past_the_clip() {
        let clip = Bounds::new(point(px(10.), px(20.)), size(px(100.), px(50.)));
        let mask = widened(clip);
        assert_eq!(
            mask.bounds.origin,
            point(px(10. - RING_REACH), px(20. - RING_REACH))
        );
        assert_eq!(
            mask.bounds.size,
            size(px(100. + 2. * RING_REACH), px(50. + 2. * RING_REACH))
        );
    }
}
