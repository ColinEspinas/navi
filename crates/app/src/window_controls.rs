//! The window's own buttons: minimize, maximize, close; and the room of a
//! bar that moves the window.
//!
//! The shell draws its title bar, so it draws these too. Each marks its
//! bounds as the matching control of the system, which then does the rest:
//! the click, and the snap layouts shown over the maximize button.
//!
//! A Mac draws its own, at the left of the window's top edge: there the
//! shell draws none and keeps their room free, see [`leading_room`].

use fndn::{
    ActiveTheme as _,
    motion::{self, faded, mix},
};
use gpui::{
    App, Div, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent,
    ParentElement as _, Pixels, Point, Rgba, StatefulInteractiveElement as _, Styled as _, Window,
    WindowControlArea, div, point, px, rgb,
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
const WIDTH: f32 = 3. * CONTROL_WIDTH;
const CONTROL_WIDTH: f32 = 46.;

/// Where a Mac's own buttons are, from the window's top left corner.
const LIGHTS_AT: (f32, f32) = (14., 10.);
/// What they take of the window's top edge from its left end, with the
/// space that sets them apart from what follows.
const LIGHTS_ROOM: f32 = 80.;
/// How tall the room is that a sidebar keeps for them above what it holds.
pub const LIGHTS_STRIP: f32 = 30.;

/// Whether the system draws the window's buttons itself, over what the
/// shell draws.
fn system_draws_them() -> bool {
    cfg!(target_os = "macos")
}

/// Where the system is asked to put its own buttons, where it draws them.
pub fn lights_position() -> Option<Point<Pixels>> {
    system_draws_them().then(|| point(px(LIGHTS_AT.0), px(LIGHTS_AT.1)))
}

/// The room the system's own buttons take at the left end of the window's
/// top edge: what is there starts after it. None where the shell draws the
/// buttons, and none in a window that has the whole screen, where the
/// system puts its own away.
pub fn leading_room(window: &Window) -> f32 {
    if system_draws_them() && !window.is_fullscreen() {
        LIGHTS_ROOM
    } else {
        0.
    }
}

/// The room the buttons the shell draws take at the right end of the
/// window's top edge.
pub fn trailing_room() -> f32 {
    if system_draws_them() { 0. } else { WIDTH }
}

/// Empty room of a bar: it moves the window, as a title bar does, and a
/// double press of it does what the system does for a title bar's.
pub fn handle() -> Div {
    let handle = div().window_control_area(WindowControlArea::Drag);
    if cfg!(windows) {
        // The system does it all from the mark above.
        return handle;
    }
    handle.on_mouse_down(
        MouseButton::Left,
        |event: &MouseDownEvent, window: &mut Window, _: &mut App| {
            if event.click_count >= 2 {
                window.titlebar_double_click();
            } else {
                window.start_window_move();
            }
        },
    )
}

/// The buttons, where the shell draws them: nothing where the system does.
pub fn window_controls(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    if system_draws_them() {
        return div().flex_none();
    }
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
