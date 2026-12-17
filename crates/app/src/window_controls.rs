//! The window's own buttons: minimize, maximize, close.
//!
//! The shell draws its title bar, so it draws these too. Each marks its
//! bounds as the matching control of the system, which then does the rest:
//! the click, and the snap layouts shown over the maximize button.

use fndn::{
    ActiveTheme as _,
    motion::{self, faded, mix},
};
use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, Rgba,
    StatefulInteractiveElement as _, Styled as _, Window, WindowControlArea, div, px, rgb,
};

/// The font Windows draws its caption buttons with.
const GLYPH_FONT: &str = "Segoe Fluent Icons";
const MINIMIZE: &str = "\u{e921}";
const MAXIMIZE: &str = "\u{e922}";
const RESTORE: &str = "\u{e923}";
const CLOSE: &str = "\u{e8bb}";
/// The red Windows gives the close button under the pointer.
const CLOSE_HOVER: u32 = 0xc42b1c;

/// The room the three buttons take along the top of the window.
pub const WIDTH: f32 = 3. * CONTROL_WIDTH;
const CONTROL_WIDTH: f32 = 46.;

pub fn window_controls(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let colors = cx.theme().colors();
    let maximize = if window.is_maximized() {
        RESTORE
    } else {
        MAXIMIZE
    };
    let quiet = Control {
        hover: colors.hover,
        hover_glyph: colors.ink,
    };
    let close = Control {
        hover: rgb(CLOSE_HOVER),
        hover_glyph: gpui::white().into(),
    };
    div()
        .flex()
        .flex_none()
        .h_full()
        .font_family(GLYPH_FONT)
        .text_size(px(10.))
        .child(quiet.draw("minimize", MINIMIZE, WindowControlArea::Min, window, cx))
        .child(quiet.draw("maximize", maximize, WindowControlArea::Max, window, cx))
        .child(close.draw("close", CLOSE, WindowControlArea::Close, window, cx))
}

/// The background and the glyph colour a control takes under the pointer.
#[derive(Clone, Copy)]
struct Control {
    hover: Rgba,
    hover_glyph: Rgba,
}

impl Control {
    fn draw(
        self,
        id: &'static str,
        glyph: &'static str,
        area: WindowControlArea,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement + use<> {
        let resting_glyph = cx.theme().colors().ink_2;
        let (hovered, on_hover) = motion::hover((id, 0usize), window, cx);
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .w(px(CONTROL_WIDTH))
            .h_full()
            .window_control_area(area)
            .bg(faded(self.hover, hovered))
            .text_color(mix(resting_glyph, self.hover_glyph, hovered))
            .on_hover(on_hover)
            .child(glyph)
    }
}
