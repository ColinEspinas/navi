//! Part of the window drawn in a palette of its own.
//!
//! A component reads its colors from the theme, wherever it is. What lies
//! on another ground than the rest of the window, such as a frame that lets
//! what is behind the window through, needs other colors to read as well:
//! [`toned`] gives them to all it holds, to the last icon of a button, and
//! to nothing else.
//!
//! Components are given their colors as they are laid out: what a view reads
//! before that, as it is drawn, is the theme's. What opens over the rest from
//! inside it (a tooltip) is made on its own, and has the theme's colors.

use crate::{ActiveTheme as _, tokens::Palette};
use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Window,
};

/// `child`, with all it holds drawn in the colors of `palette`, or in the
/// theme's with none.
pub fn toned(palette: Option<&'static Palette>, child: impl IntoElement) -> Toned {
    Toned {
        palette,
        child: child.into_any_element(),
    }
}

/// See [`toned`].
pub struct Toned {
    palette: Option<&'static Palette>,
    child: AnyElement,
}

impl Toned {
    /// Runs `draw` on the child with its colors in place of the theme's,
    /// and puts back those there were.
    fn within<R>(&mut self, cx: &mut App, draw: impl FnOnce(&mut AnyElement, &mut App) -> R) -> R {
        let before = cx.theme().tone(self.palette);
        let drawn = draw(&mut self.child, cx);
        cx.theme().tone(before);
        drawn
    }
}

impl Element for Toned {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    /// It has no place of its own: its child's is its.
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let layout = self.within(cx, |child, cx| child.request_layout(window, cx));
        (layout, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(cx, |child, cx| {
            child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.within(cx, |child, cx| child.paint(window, cx));
    }
}
