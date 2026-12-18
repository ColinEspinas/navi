//! Where a normal window is on the screen, saved with its session, and
//! where it opens again at the next start: on the display it was on, as
//! large as it was, maximized if it was, and always where it can be seen. A
//! display unplugged since has it open in the middle of the main one.
//!
//! The frame is kept as the system gives it: in the coordinates of the
//! whole desktop on Windows, of the window's display on macOS. Each display
//! says its own area in the same ones.

use browser_core::session::WindowPlacement;
use gpui::{
    App, Bounds, DisplayId, Pixels, PlatformDisplay, Point, Size, Window, WindowBounds, point, px,
    size,
};

/// Where `window` is now.
pub fn of(window: &Window, cx: &App) -> WindowPlacement {
    let (frame, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(frame) | WindowBounds::Fullscreen(frame) => (frame, false),
        WindowBounds::Maximized(frame) => (frame, true),
    };
    WindowPlacement {
        display: window.display(cx).as_deref().and_then(display_name),
        x: frame.origin.x.into(),
        y: frame.origin.y.into(),
        width: frame.size.width.into(),
        height: frame.size.height.into(),
        maximized,
    }
}

/// Where a normal window opens, from where it was, `placement`: on the
/// display it was on, kept in sight there, or else in the middle of the
/// main display; `usual` large in the middle of it when it is not known. It
/// is never smaller than `least`, unless the display is.
pub fn opening(
    placement: Option<WindowPlacement>,
    usual: Size<Pixels>,
    least: Size<Pixels>,
    cx: &App,
) -> (WindowBounds, Option<DisplayId>) {
    let Some(placement) = placement.filter(is_sane) else {
        return (
            WindowBounds::Windowed(Bounds::centered(None, usual, cx)),
            None,
        );
    };
    let frame = Bounds::new(
        point(px(placement.x), px(placement.y)),
        size(px(placement.width), px(placement.height)),
    );
    let display = placement.display.as_deref().and_then(|name| {
        cx.displays()
            .into_iter()
            .find(|display| display_name(display.as_ref()).as_deref() == Some(name))
    });
    let (frame, display) = match display {
        Some(display) => (
            within(frame, display.visible_bounds(), least),
            Some(display.id()),
        ),
        None => {
            let room = cx
                .primary_display()
                .map_or(frame.size, |display| display.visible_bounds().size);
            let wanted = size(
                fitted(frame.size.width, room.width, least.width),
                fitted(frame.size.height, room.height, least.height),
            );
            (Bounds::centered(None, wanted, cx), None)
        }
    };
    let bounds = match placement.maximized {
        true => WindowBounds::Maximized(frame),
        false => WindowBounds::Windowed(frame),
    };
    (bounds, display)
}

/// How far down and to the right of the window in front a new one opens.
const STEP: f32 = 32.;

/// Where a new window opens beside `window`, the one it was asked from:
/// see [`beside`].
pub fn new_beside(window: &Window, cx: &App) -> WindowPlacement {
    let area = window.display(cx).map(|display| display.visible_bounds());
    beside(&of(window, cx), area)
}

/// Where a new window opens beside `front`, the window in front, on a
/// display whose area is `area`: a step down and to the right of it, as
/// large, and maximized if it is. One that would leave the area there
/// opens at its top left corner instead, the next ones stepping down from
/// there.
fn beside(front: &WindowPlacement, area: Option<Bounds<Pixels>>) -> WindowPlacement {
    let mut placement = WindowPlacement {
        x: front.x + STEP,
        y: front.y + STEP,
        ..front.clone()
    };
    if let Some(area) = area {
        let right = f32::from(area.origin.x + area.size.width);
        let bottom = f32::from(area.origin.y + area.size.height);
        if placement.x + placement.width > right || placement.y + placement.height > bottom {
            placement.x = area.origin.x.into();
            placement.y = area.origin.y.into();
        }
    }
    placement
}

/// Where a window made for a tab let go outside every window opens, `from`
/// being the window it was taken in: as large as it, and placed so that the
/// tab is under the pointer as it was in its own list. `taken_at` is where
/// the pointer took the tab in `from`, and `let_go_at` where it was let go,
/// both from `from`'s corner. The display it opens on, `display`, keeps it
/// in sight as it opens (see [`opening`]).
pub fn dropped(
    from: &WindowPlacement,
    taken_at: Point<Pixels>,
    let_go_at: Point<Pixels>,
    display: Option<String>,
) -> WindowPlacement {
    WindowPlacement {
        display,
        x: from.x + f32::from(let_go_at.x - taken_at.x),
        y: from.y + f32::from(let_go_at.y - taken_at.y),
        width: from.width,
        height: from.height,
        maximized: false,
    }
}

/// The display a point of the screen, in the coordinates of
/// [`WindowPlacement`], is on, as the system names it.
pub fn display_at(at: Point<Pixels>, cx: &App) -> Option<String> {
    cx.displays()
        .into_iter()
        .find(|display| display.bounds().contains(&at))
        .and_then(|display| display_name(display.as_ref()))
}

/// Gives `window`, just opened `as_asked`, the size it was asked for when
/// it has another. Windows makes a window on the main display, then moves
/// it to the one it is to be on: on a display of another scale it is made
/// smaller or larger by as much, and would be so a little more at each
/// start.
pub fn keep_size(window: &mut Window, as_asked: WindowBounds) {
    let WindowBounds::Windowed(asked) = as_asked else {
        return;
    };
    let given = window.window_bounds().get_bounds().size;
    let off = |given: Pixels, asked: Pixels| (f32::from(given) - f32::from(asked)).abs() > 1.;
    if off(given.width, asked.size.width) || off(given.height, asked.size.height) {
        window.resize(asked.size);
    }
}

/// What a display is known by from one run to the next.
fn display_name(display: &dyn PlatformDisplay) -> Option<String> {
    display.uuid().ok().map(|uuid| uuid.to_string())
}

/// A placement that can be a window's: what a damaged file says is not.
fn is_sane(placement: &WindowPlacement) -> bool {
    let WindowPlacement {
        x,
        y,
        width,
        height,
        ..
    } = *placement;
    [x, y, width, height].iter().all(|value| value.is_finite()) && width > 0. && height > 0.
}

/// A length of `wanted` that fits in `room`, and is no less than `least`
/// unless the room is.
fn fitted(wanted: Pixels, room: Pixels, least: Pixels) -> Pixels {
    wanted.max(least).min(room)
}

/// `frame` moved, and made smaller if need be, to lie within `area`.
fn within(frame: Bounds<Pixels>, area: Bounds<Pixels>, least: Size<Pixels>) -> Bounds<Pixels> {
    let width = fitted(frame.size.width, area.size.width, least.width);
    let height = fitted(frame.size.height, area.size.height, least.height);
    let x = frame
        .origin
        .x
        .min(area.origin.x + area.size.width - width)
        .max(area.origin.x);
    let y = frame
        .origin
        .y
        .min(area.origin.y + area.size.height - height)
        .max(area.origin.y);
    Bounds::new(point(x, y), size(width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
    }

    const LEAST: Size<Pixels> = Size {
        width: px(480.),
        height: px(360.),
    };

    #[test]
    fn a_window_in_sight_stays_where_it_was() {
        let area = frame(0., 0., 1920., 1040.);
        let window = frame(100., 80., 1280., 820.);
        assert_eq!(within(window, area, LEAST), window);
        // On a display left of the main one.
        let area = frame(-1600., 0., 1600., 860.);
        let window = frame(-1500., 20., 1000., 700.);
        assert_eq!(within(window, area, LEAST), window);
    }

    #[test]
    fn a_window_out_of_sight_is_brought_back_and_made_to_fit() {
        let area = frame(0., 0., 1920., 1040.);
        // Off the right, and below.
        assert_eq!(
            within(frame(1800., 900., 1280., 820.), area, LEAST),
            frame(640., 220., 1280., 820.)
        );
        // Off the left and above.
        assert_eq!(
            within(frame(-3000., -50., 800., 600.), area, LEAST),
            frame(0., 0., 800., 600.)
        );
        // Larger than the display: as large as it.
        assert_eq!(
            within(frame(10., 10., 2560., 1400.), area, LEAST),
            frame(0., 0., 1920., 1040.)
        );
        // Smaller than a window can be: as small as it can.
        assert_eq!(
            within(frame(10., 10., 100., 100.), area, LEAST),
            frame(10., 10., 480., 360.)
        );
    }

    fn placed(x: f32, y: f32, width: f32, height: f32) -> WindowPlacement {
        WindowPlacement {
            display: Some("display".into()),
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn a_new_window_opens_down_and_right_of_the_one_in_front() {
        let area = frame(0., 0., 1920., 1040.);
        let front = placed(100., 80., 1280., 820.);
        assert_eq!(
            beside(&front, Some(area)),
            placed(100. + STEP, 80. + STEP, 1280., 820.)
        );
        // On the same display, as large, maximized if it is.
        let maximized = WindowPlacement {
            maximized: true,
            ..front
        };
        assert!(beside(&maximized, Some(area)).maximized);
    }

    #[test]
    fn a_new_window_stays_on_the_screen() {
        let area = frame(0., 0., 1920., 1040.);
        // A step further would leave the display at the bottom.
        let front = placed(300., 200., 1280., 820.);
        assert_eq!(beside(&front, Some(area)), placed(0., 0., 1280., 820.));
        // On a display left of the main one, at its own corner.
        let area = frame(-1600., 0., 1600., 860.);
        let front = placed(-400., 20., 1000., 700.);
        assert_eq!(beside(&front, Some(area)), placed(-1600., 0., 1000., 700.));
    }

    #[test]
    fn a_window_made_by_a_drop_has_the_tab_under_the_pointer() {
        // Maximized on the main display, the tab taken at (90, 120) in it.
        let from = WindowPlacement {
            maximized: true,
            ..placed(0., 0., 1280., 820.)
        };
        let made = dropped(
            &from,
            point(px(90.), px(120.)),
            point(px(1500.), px(400.)),
            Some("right".into()),
        );
        assert_eq!(
            made,
            WindowPlacement {
                display: Some("right".into()),
                ..placed(1410., 280., 1280., 820.)
            }
        );
        // Let go above and left of the window it left.
        let made = dropped(
            &placed(400., 300., 1000., 700.),
            point(px(100.), px(50.)),
            point(px(-300.), px(-200.)),
            None,
        );
        assert_eq!((made.x, made.y), (0., 50.));
        assert!(!made.maximized);
    }

    #[test]
    fn a_placement_from_a_damaged_file_is_not_taken() {
        let placement = |width: f32| WindowPlacement {
            display: None,
            x: 0.,
            y: 0.,
            width,
            height: 600.,
            maximized: false,
        };
        assert!(is_sane(&placement(800.)));
        assert!(!is_sane(&placement(0.)));
        assert!(!is_sane(&placement(f32::NAN)));
    }
}
