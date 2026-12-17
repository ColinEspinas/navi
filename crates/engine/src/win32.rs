//! The Win32 calls that put a page's window where it belongs.
//!
//! Every function takes windows that belong to the calling thread: the
//! engine's pages and the host window all live on the main thread.

use crate::{HostWindow, PageId, layout::Placement};
use cef::{BrowserHost, ImplBrowserHost, RuntimeStyle, WindowInfo, sys};
use std::ffi::c_void;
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

/// What CEF hands over with a key: the system's own event for it.
pub type KeyEventHandle<'event> = Option<&'event mut sys::MSG>;

fn host_handle(host: HostWindow) -> HWND {
    host.0 as HWND
}

/// A page has nothing here but its window, which CEF makes: nothing to
/// prepare.
pub fn page_opening(_page: PageId) {}

/// The engine places its pages in the host window by itself: there is no
/// view to hand to the application.
pub fn page_view(_page: PageId) -> Option<std::ptr::NonNull<c_void>> {
    None
}

/// A page has nothing here but its window, which is destroyed by then.
pub fn page_gone(_page: PageId) {}

/// What CEF is told to make a page's browser in: a child of the host
/// window.
pub fn page_window(host: HostWindow, _page: PageId) -> WindowInfo {
    let window = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    }
    .set_as_child(sys::HWND(host_handle(host).cast()), &cef::Rect::default());
    // Created hidden: the page is shown once it is laid out, so that a page
    // opened in the background never flashes over the visible one.
    WindowInfo {
        style: window.style & !WS_VISIBLE,
        ..window
    }
}

/// What CEF is told to show a page's developer tools in: a window of their
/// own.
pub fn tools_window() -> WindowInfo {
    WindowInfo::default().set_as_popup(sys::HWND(std::ptr::null_mut()), "Developer tools")
}

/// The window of a browser: null when it has none.
pub fn window_of(host: &BrowserHost) -> *mut c_void {
    host.window_handle().0.cast()
}

/// Moves, shows, cuts or hides a page's window.
pub fn place(window: *mut c_void, placement: &Placement) {
    let window: HWND = window.cast();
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
pub fn destroy(window: *mut c_void) {
    let window: HWND = window.cast();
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
