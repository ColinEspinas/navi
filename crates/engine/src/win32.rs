//! The Win32 calls that put a page's window where it belongs.
//!
//! Every function takes windows that belong to the calling thread: the
//! engine's pages and the host window all live on the main thread.

use crate::{
    Corners, HostWindow, PageId, Rect,
    layout::{Level, Placement},
};
use cef::{BrowserHost, ImplBrowserHost, RuntimeStyle, WindowInfo, sys};
use std::ffi::c_void;
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    Graphics::Gdi::{
        ClientToScreen, CombineRgn, CreateEllipticRgn, CreateRectRgn, CreateRoundRectRgn,
        DeleteObject, HRGN, RGN_DIFF, RGN_OR, SetWindowRgn,
    },
    UI::{
        Input::KeyboardAndMouse::{EnableWindow, GetActiveWindow, SetFocus},
        WindowsAndMessaging::{
            DestroyWindow, GA_ROOT, GetAncestor, HWND_BOTTOM, HWND_TOP, IsWindow, SW_HIDE,
            SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetParent, SetWindowPos, ShowWindow,
            WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            WS_VISIBLE,
        },
    },
};

/// A function of CEF's library, loaded already, by `name`: null when the
/// library has none of that name, as a CEF of an older Navi.
pub(crate) fn cef_function(name: &std::ffi::CStr) -> *mut c_void {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let library: Vec<u16> = "libcef.dll\0".encode_utf16().collect();
    // SAFETY: a name that ends with a zero; the library is the process's,
    // loaded as it started, and the handle takes no reference to it.
    let module = unsafe { GetModuleHandleW(library.as_ptr()) };
    if module.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: a module loaded, and a name that ends with a zero.
    match unsafe { GetProcAddress(module, name.as_ptr().cast()) } {
        Some(function) => function as *mut c_void,
        None => std::ptr::null_mut(),
    }
}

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
pub fn page_view(_page: PageId) -> Option<crate::PageView> {
    None
}

/// A page has nothing here but its window, which is destroyed by then.
pub fn page_gone(_page: PageId) {}

/// What CEF is told to make a page's browser in: a child of the host
/// window, in Chrome's style. Only that style runs extensions; in a window
/// the application gives, CEF draws none of Chrome's own toolbar or tabs.
pub fn page_window(host: HostWindow, _page: PageId) -> WindowInfo {
    let window = WindowInfo {
        runtime_style: RuntimeStyle::CHROME,
        ..Default::default()
    }
    .set_as_child(sys::HWND(host_handle(host).cast()), &cef::Rect::default());
    // Asked to be hidden until the page is laid out. CEF shows a window in
    // Chrome's style all the same: the engine hides it again once it is
    // made. Not to be activated: CEF then shows it without giving it the
    // keyboard, and takes that off the window again, which a press in the
    // page activates as any other.
    WindowInfo {
        style: window.style & !WS_VISIBLE,
        ex_style: WS_EX_NOACTIVATE,
        ..window
    }
}

/// What CEF is told to make an extension's popup in: a window of its own,
/// without a frame, that the host window owns, hidden until it is placed,
/// in Alloy's style.
///
/// A child of the host window would be under all the shell draws, and the
/// shell draws where a popup goes: under the address field, often over the
/// sidebar. An owned window is over its owner, and goes with it when it is
/// minimised. In Chrome's style the popup would be a tab of a window of
/// its own, and the extension would take it for the tab it is to act on.
pub fn popup_window(host: HostWindow) -> Option<WindowInfo> {
    Some(WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        style: WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
        // No button of its own in the taskbar.
        ex_style: WS_EX_TOOLWINDOW,
        parent_window: sys::HWND(host_handle(host).cast()),
        ..Default::default()
    })
}

/// Moves, shows, cuts or hides the window of an extension's popup, which
/// `host` owns: `area` is in the host window's client area.
pub fn place_popup(window: *mut c_void, host: HostWindow, area: Option<(Rect, Corners)>) {
    let window: HWND = window.cast();
    let Some((area, corners)) = area.filter(|(area, _)| area.width > 0 && area.height > 0) else {
        // SAFETY: `window` is a live window of this thread.
        unsafe { ShowWindow(window, SW_HIDE) };
        return;
    };
    let mut origin = POINT {
        x: area.x,
        y: area.y,
    };
    // SAFETY: both windows are live windows of this thread; the region is
    // created here and `SetWindowRgn` takes ownership of it.
    unsafe {
        ClientToScreen(host_handle(host), &mut origin);
        SetWindowRgn(window, rounded(&area, &corners), 1);
        SetWindowPos(
            window,
            HWND_TOP,
            origin.x,
            origin.y,
            area.width,
            area.height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// What CEF is told to make a hidden page of the engine's in, which no
/// one sees: a window of its own, never shown, out of the taskbar and the
/// switcher.
pub fn hidden_window() -> WindowInfo {
    let window = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    }
    .set_as_popup(sys::HWND(std::ptr::null_mut()), "");
    WindowInfo {
        style: window.style & !WS_VISIBLE,
        ex_style: WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        bounds: cef::Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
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
            corners,
            cutouts,
            inert,
            level,
        } => {
            // The pages are the host window's only children. Of the two in
            // view, one goes over all of them and the other under: whichever
            // is placed first or last, and whichever window was made first,
            // they are stacked the same.
            let after = match level {
                Level::Above => HWND_TOP,
                Level::Beneath => HWND_BOTTOM,
            };
            // SAFETY: `window` is a live window of this thread. The regions
            // are created here; `SetWindowRgn` takes ownership of `region`,
            // and each `cut` is deleted once it has been taken out of it.
            unsafe {
                if cutouts.is_empty() && *corners == Corners::default() {
                    SetWindowRgn(window, std::ptr::null_mut(), 1);
                } else {
                    // Outside its region the page has no window: the mouse
                    // there goes to what is under it, the host window or the
                    // page beneath, and so does what is drawn there.
                    let region = rounded(area, corners);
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
                    after,
                    area.x,
                    area.y,
                    area.width,
                    area.height,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }
}

/// The shape of a window as large as `area`, its corners rounded, as a
/// region the caller owns.
///
/// A region has whole pixels only: its edge is a staircase where the
/// rounded shape has a curve. Each corner is rounded a pixel less than
/// asked, so that the window covers every pixel of the shape: what the
/// application draws along the edge then lies on the window, not on a gap
/// beside it.
fn rounded(area: &Rect, corners: &Corners) -> HRGN {
    // SAFETY: the regions are created here, and belong to no window yet;
    // each `corner` and `round` is deleted once it has been combined into
    // `region`, which is the caller's.
    unsafe {
        let region = CreateRectRgn(0, 0, area.width, area.height);
        let most = area.width.min(area.height) / 2;
        // Each corner: its radius, and whether it is at the right and at
        // the bottom of the window.
        for (radius, right, bottom) in [
            (corners.top_left, false, false),
            (corners.top_right, true, false),
            (corners.bottom_right, true, true),
            (corners.bottom_left, false, true),
        ] {
            let radius = (radius - 1).min(most);
            if radius <= 0 {
                continue;
            }
            let x = if right { area.width - radius } else { 0 };
            let y = if bottom { area.height - radius } else { 0 };
            // The square of the corner is taken out, and the quarter of a
            // disc that rounds it put back: the rest of the disc is inside
            // the window already.
            let corner = CreateRectRgn(x, y, x + radius, y + radius);
            CombineRgn(region, region, corner, RGN_DIFF);
            DeleteObject(corner);
            let left = if right { area.width - 2 * radius } else { 0 };
            let top = if bottom { area.height - 2 * radius } else { 0 };
            // A region made from an ellipse stops a pixel short of the
            // right and the bottom of the box it is given.
            let round = CreateEllipticRgn(left, top, left + 2 * radius + 1, top + 2 * radius + 1);
            CombineRgn(region, region, round, RGN_OR);
            DeleteObject(round);
        }
        region
    }
}

/// Hides the top-level window that holds `window`, a browser's: one of
/// Chrome's own, never to be seen. It is also put out of every screen, for
/// Chrome may show it again before it is closed.
pub fn put_away(window: *mut c_void) {
    // SAFETY: the calls accept any handle value; `window` belongs to this
    // thread when it exists.
    unsafe {
        let top = GetAncestor(window.cast(), GA_ROOT);
        if !top.is_null() {
            ShowWindow(top, SW_HIDE);
            SetWindowPos(
                top,
                HWND_BOTTOM,
                -32000,
                -32000,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOSIZE,
            );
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

/// Whether a host window is the application's active one, the window the
/// keyboard goes to. Focusing anything in another brings it to the front.
pub fn in_front(host: HostWindow) -> bool {
    // SAFETY: no argument; the answer is of the calling thread.
    unsafe { GetActiveWindow() == host_handle(host) }
}

/// Whether a page's window can go from one host window to another.
pub const PAGES_MOVE: bool = true;

/// Makes a page's window a child of another host window, hidden until it
/// is placed there.
pub fn adopt(window: *mut c_void, host: HostWindow) {
    let window: HWND = window.cast();
    // SAFETY: `window` and `host` are live windows of this thread, or
    // `IsWindow` says the page's is gone.
    unsafe {
        if IsWindow(window) != 0 {
            ShowWindow(window, SW_HIDE);
            SetParent(window, host_handle(host));
        }
    }
}
