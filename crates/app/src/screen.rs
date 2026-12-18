//! Where the windows of the browser are on the screen: a point of a window
//! there and back, and which window is under a point of it. A tab carried
//! out of its window is followed with these (see `crate::shell`'s carry).
//!
//! On Windows a point of the screen is in the system's pixels, over the
//! whole desktop, whatever the scale of each display, and the window under
//! it is the one the system finds there: a window of another program in
//! front hides those behind. Elsewhere it is in points, as GPUI places the
//! windows, and only the browser's own windows are looked at, the one last
//! in front first.

use browser_core::windows::{Frame, WindowKey};
use gpui::{Pixels, Point, Window, point, px};

/// A point of the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnScreen {
    pub x: f32,
    pub y: f32,
}

/// Where a window is on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The window as the system knows it: its handle on Windows.
    #[cfg_attr(not(windows), allow(dead_code))]
    native: isize,
    /// Where what the window draws starts on the screen.
    origin: OnScreen,
    /// How many of the screen's units a pixel of the window is.
    scale: f32,
    /// What the window covers of the screen.
    frame: Frame,
}

impl Spot {
    /// Where `window` is now.
    pub fn of(window: &Window) -> Self {
        platform::spot(window)
    }

    /// The point of the screen `at`, a point of the window, is.
    pub fn screen_point(self, at: Point<Pixels>) -> OnScreen {
        OnScreen {
            x: self.origin.x + f32::from(at.x) * self.scale,
            y: self.origin.y + f32::from(at.y) * self.scale,
        }
    }

    /// The point of the window `at`, a point of the screen, is.
    pub fn window_point(self, at: OnScreen) -> Point<Pixels> {
        let scale = if self.scale > 0. { self.scale } else { 1. };
        point(
            px((at.x - self.origin.x) / scale),
            px((at.y - self.origin.y) / scale),
        )
    }
}

/// The window among `ours`, the one last in front first, under the point
/// `at` of the screen. None over no window of the browser, or where a window
/// of another program hides them.
pub fn window_under(at: OnScreen, ours: &[(WindowKey, Spot)]) -> Option<WindowKey> {
    platform::window_under(at, ours)
}

#[cfg(windows)]
mod platform {
    use super::{OnScreen, Spot};
    use browser_core::windows::{Frame, WindowKey};
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, WindowFromPoint},
    };

    fn native(window: &Window) -> isize {
        match HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()) {
            Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
            _ => 0,
        }
    }

    pub fn spot(window: &Window) -> Spot {
        let native = native(window);
        let mut origin = POINT { x: 0, y: 0 };
        // SAFETY: a handle of a window of this thread, and a point to
        // write to; a handle gone leaves the point as it was.
        unsafe { ClientToScreen(native as HWND, &mut origin) };
        let scale = window.scale_factor();
        let size = window.viewport_size();
        Spot {
            native,
            origin: OnScreen {
                x: origin.x as f32,
                y: origin.y as f32,
            },
            scale,
            frame: Frame {
                x: origin.x as f32,
                y: origin.y as f32,
                width: f32::from(size.width) * scale,
                height: f32::from(size.height) * scale,
            },
        }
    }

    pub fn window_under(at: OnScreen, ours: &[(WindowKey, Spot)]) -> Option<WindowKey> {
        let point = POINT {
            x: at.x.round() as i32,
            y: at.y.round() as i32,
        };
        // SAFETY: plain calls on a point and the handle they give, which
        // may be none.
        let root = unsafe {
            let under = WindowFromPoint(point);
            if under.is_null() {
                return None;
            }
            GetAncestor(under, GA_ROOT)
        };
        ours.iter()
            .find(|(_, spot)| spot.native != 0 && spot.native == root as isize)
            .map(|(key, _)| *key)
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{OnScreen, Spot};
    use browser_core::windows::{Frame, WindowKey, under};
    use gpui::Window;

    pub fn spot(window: &Window) -> Spot {
        let bounds = window.bounds();
        let origin = OnScreen {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
        };
        Spot {
            native: 0,
            origin,
            scale: 1.,
            frame: Frame {
                x: origin.x,
                y: origin.y,
                width: bounds.size.width.into(),
                height: bounds.size.height.into(),
            },
        }
    }

    pub fn window_under(at: OnScreen, ours: &[(WindowKey, Spot)]) -> Option<WindowKey> {
        let frames: Vec<(Option<WindowKey>, Frame)> = ours
            .iter()
            .map(|(key, spot)| (Some(*key), spot.frame))
            .collect();
        under(at.x, at.y, &frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_of_a_window_goes_to_the_screen_and_back() {
        // A window whose content starts at (1200, 214) on a display at 125%.
        let spot = Spot {
            native: 0,
            origin: OnScreen { x: 1200., y: 214. },
            scale: 1.25,
            frame: Frame {
                x: 1200.,
                y: 214.,
                width: 1250.,
                height: 1000.,
            },
        };
        let at = point(px(100.), px(-40.));
        let on_screen = spot.screen_point(at);
        assert_eq!(on_screen, OnScreen { x: 1325., y: 164. });
        assert_eq!(spot.window_point(on_screen), at);
    }
}
