//! What the browser asks of the operating system: its user's settings, and
//! what its window shows behind the pages.

/// The time it is, in seconds since the Unix epoch.
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Today, as the number of days since the Unix epoch where the user is.
pub fn today() -> i64 {
    browser_core::calendar::Clock {
        now: now(),
        utc_offset: utc_offset(),
    }
    .today()
}

/// Whether the user asked their system to show fewer animations.
#[cfg(windows)]
pub fn prefers_reduced_motion() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };

    // "Animation effects" in the system's accessibility settings.
    let mut animations: i32 = 1;
    // SAFETY: for this setting the call writes one BOOL through the pointer,
    // which points to an `i32` that lives until the call returns.
    let answered = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            std::ptr::from_mut(&mut animations).cast(),
            0,
        )
    };
    answered != 0 && animations == 0
}

#[cfg(not(windows))]
pub fn prefers_reduced_motion() -> bool {
    false
}

/// Keeps the browser's window out of the system's menu mode.
///
/// A press of Alt alone, or of F10, puts a window in that mode: the keys
/// that follow go to a menu, of which this window shows none, until Escape
/// or a press of the pointer ends it. To the user the keyboard has stopped
/// working. It takes no stray key to get there: the toolkit presses Alt
/// itself to bring the window forward, as when another program gives the
/// browser a link to open. Alt with Space still opens the window's own
/// menu, and the pointer does too.
#[cfg(windows)]
pub fn keep_out_of_menu_mode(window: &impl raw_window_handle::HasWindowHandle) {
    use raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, SetWindowSubclass},
            WindowsAndMessaging::{SC_KEYMENU, WM_SYSCOMMAND},
        },
    };

    /// Tells this way of hearing the window's messages from any other.
    const ID: usize = 1;

    unsafe extern "system" fn hear(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _id: usize,
        _data: usize,
    ) -> LRESULT {
        // The low four bits of the command are the system's own. The key
        // pressed with Alt comes along: none, for Alt alone and for F10.
        if message == WM_SYSCOMMAND && (wparam & 0xFFF0) == SC_KEYMENU as usize && lparam == 0 {
            return 0;
        }
        // SAFETY: the message is passed on as it came, for the window it
        // came for.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    // SAFETY: the window is alive and belongs to this thread, which is the
    // one that hears its messages; `hear` lives as long as the program and
    // is given no data to outlive.
    let heard = unsafe { SetWindowSubclass(handle.hwnd.get() as HWND, Some(hear), ID, 0) };
    if heard == 0 {
        log::warn!("the window's messages are not heard: a press of Alt alone will hold the keys");
    }
}

#[cfg(not(windows))]
pub fn keep_out_of_menu_mode<Window>(_window: &Window) {}

/// Sets the colour the window shows behind its pages, as red, green and blue:
/// what is seen where a page has not drawn yet, such as the edge it has just
/// grown by.
#[cfg(windows)]
pub fn set_page_backdrop(color: [u8; 3]) {
    gpui_renderer_d3d11::set_backdrop_color(color);
}

#[cfg(not(windows))]
pub fn set_page_backdrop(_color: [u8; 3]) {}

/// How many seconds the user's clock is ahead of UTC, now. The answer is
/// also used for times past: one from before the last change of the clocks
/// is told an hour off.
#[cfg(windows)]
pub fn utc_offset() -> i32 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};

    /// What the call answers while daylight saving time is in effect.
    const DAYLIGHT: u32 = 2;
    // SAFETY: the structure is plain numbers and UTF-16 text, for which all
    // zeroes is a value; the call fills it through a pointer that lives
    // until it returns.
    let (zone, time_of_year) = unsafe {
        let mut zone: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let time_of_year = GetTimeZoneInformation(&raw mut zone);
        (zone, time_of_year)
    };
    // Windows counts the other way: the minutes to add to local time to get UTC.
    let behind = zone.Bias
        + if time_of_year == DAYLIGHT {
            zone.DaylightBias
        } else {
            zone.StandardBias
        };
    -behind * 60
}

#[cfg(not(windows))]
pub fn utc_offset() -> i32 {
    0
}
