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
