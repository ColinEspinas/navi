//! The Win32 calls that put a page's window where it belongs.
//!
//! Every function takes windows that belong to the calling thread: the
//! engine's pages and the host window all live on the main thread.

use crate::{HostWindow, layout::Placement};
use windows_sys::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{
        CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_DIFF, SetWindowRgn,
    },
    UI::{
        Input::KeyboardAndMouse::{EnableWindow, SetFocus},
        WindowsAndMessaging::{
            DestroyWindow, IsWindow, SW_HIDE, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
            SetWindowPos, ShowWindow, WS_VISIBLE,
        },
    },
};

/// The style bit that makes a window visible as soon as it is created.
pub const VISIBLE_STYLE: u32 = WS_VISIBLE;

pub fn host_handle(host: HostWindow) -> HWND {
    host.0 as HWND
}

/// Moves, shows, cuts or hides a page's window.
pub fn place(window: HWND, placement: &Placement) {
    match placement {
        // SAFETY: `window` is a live window of this thread.
        Placement::Hidden => unsafe {
            ShowWindow(window, SW_HIDE);
        },
        Placement::Shown {
            area,
            cutouts,
            inert,
        } => {
            // SAFETY: `window` is a live window of this thread. The regions
            // are created here; `SetWindowRgn` takes ownership of `region`,
            // and each `cut` is deleted once it has been taken out of it.
            unsafe {
                if cutouts.is_empty() {
                    SetWindowRgn(window, std::ptr::null_mut(), 1);
                } else {
                    // Inside a cutout the page has no window: the mouse there
                    // goes to the host window, whose content is drawn above.
                    let region = CreateRectRgn(0, 0, area.width, area.height);
                    for cutout in cutouts {
                        let rect = cutout.rect;
                        let cut = CreateRoundRectRgn(
                            rect.x,
                            rect.y,
                            rect.x + rect.width + 1,
                            rect.y + rect.height + 1,
                            cutout.radius * 2,
                            cutout.radius * 2,
                        );
                        CombineRgn(region, region, cut, RGN_DIFF);
                        DeleteObject(cut);
                    }
                    SetWindowRgn(window, region, 1);
                }
                // A disabled child window passes the mouse to its parent.
                EnableWindow(window, i32::from(!*inert));
                SetWindowPos(
                    window,
                    std::ptr::null_mut(),
                    area.x,
                    area.y,
                    area.width,
                    area.height,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
}

/// Destroys a page's window. A window that is already gone is left alone.
pub fn destroy(window: HWND) {
    // SAFETY: both calls accept any handle value, and `window` belongs to
    // this thread when it still exists.
    unsafe {
        if IsWindow(window) != 0 {
            DestroyWindow(window);
        }
    }
}

pub fn focus(host: HostWindow) {
    // SAFETY: `host` is the application's live window, on this thread.
    unsafe {
        SetFocus(host_handle(host));
    }
}
