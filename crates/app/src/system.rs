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

/// The languages the user listed in their system, the preferred first, as
/// the system writes them.
pub fn language_tags() -> Vec<String> {
    sys_locale::get_locales().collect()
}

/// The languages the engine is given for what the user chose: those of
/// their system, or English alone.
pub fn languages(choice: browser_core::settings::Languages) -> engine::Languages {
    let languages = choice.of(&language_tags());
    engine::Languages {
        told: languages.told,
        spelled: languages.spelled,
    }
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

/// Whether the user asked their system to show fewer animations.
#[cfg(target_os = "macos")]
pub fn prefers_reduced_motion() -> bool {
    use objc2::{class, msg_send, runtime::AnyObject};

    // "Reduce motion" in the system's accessibility settings.
    // SAFETY: the workspace is an object of the system's that is always
    // there, and it answers this with a boolean.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        !workspace.is_null() && msg_send![workspace, accessibilityDisplayShouldReduceMotion]
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn prefers_reduced_motion() -> bool {
    false
}

/// Whether the user asked their system for less transparency.
#[cfg(windows)]
pub fn prefers_reduced_transparency() -> bool {
    use windows::UI::ViewManagement::UISettings;

    // "Transparency effects", in the system's colours and in its
    // accessibility settings. The system turns them off itself to save the
    // battery.
    UISettings::new()
        .and_then(|settings| settings.AdvancedEffectsEnabled())
        .is_ok_and(|enabled| !enabled)
}

/// Whether the user asked their system for less transparency.
#[cfg(target_os = "macos")]
pub fn prefers_reduced_transparency() -> bool {
    use objc2::{class, msg_send, runtime::AnyObject};

    // "Reduce transparency" in the system's accessibility settings.
    // SAFETY: as for reduced motion.
    unsafe {
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        !workspace.is_null() && msg_send![workspace, accessibilityDisplayShouldReduceTransparency]
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn prefers_reduced_transparency() -> bool {
    false
}

/// Whether two fingers scrolled sideways go from one page to another, as
/// the user set "Swipe between pages" in their trackpad's settings. A user
/// who swipes with three fingers, or not at all, keeps two-finger scrolls
/// for scrolling.
#[cfg(target_os = "macos")]
pub fn swipes_between_pages() -> bool {
    use objc2::{class, msg_send};

    // SAFETY: a class method of the system's that takes nothing and
    // answers with a boolean.
    unsafe { msg_send![class!(NSEvent), isSwipeTrackingFromScrollEventsEnabled] }
}

/// Whether two fingers scrolled sideways go from one page to another.
/// Elsewhere the system has no such setting: a touchpad's sideways scroll
/// is one.
#[cfg(not(target_os = "macos"))]
pub fn swipes_between_pages() -> bool {
    true
}

/// A stage of a gesture on a trackpad, as macOS names it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// Not a stage of this kind: a mouse's wheel, or fingers that are not
    /// what moves.
    #[default]
    None,
    /// Fingers touched, and may begin to move.
    MayBegin,
    Began,
    Changed,
    /// Fingers rest without moving.
    Stationary,
    Ended,
    /// The system took the gesture, or fingers that touched lifted
    /// without moving.
    Cancelled,
}

/// What macOS says of a scroll that GPUI does not pass on: whether the
/// fingers move it or it goes on after they lifted (momentum), a gesture
/// the system took back, and which way the user's scrolling goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollFacts {
    /// The scroll, in points, as GPUI has it too: what tells this scroll
    /// from another.
    pub delta: (f32, f32),
    /// The stage of the fingers on the trackpad.
    pub fingers: Stage,
    /// The stage of the motion that goes on after they lifted.
    pub momentum: Stage,
    /// The content follows the fingers ("natural scrolling"), rather than
    /// going against them.
    pub natural: bool,
}

/// What macOS says of the scroll the window is handling, read from the
/// event the application is dispatching: GPUI hands a scroll to the window
/// in the same call, so that event is the one being handled. `None` when
/// the event dispatched is not a scroll.
#[cfg(target_os = "macos")]
pub fn scroll_being_handled() -> Option<ScrollFacts> {
    use objc2::{class, msg_send, runtime::AnyObject};

    /// `NSEventTypeScrollWheel`.
    const SCROLL_WHEEL: usize = 22;
    // `NSEventPhase`: one bit a stage.
    let stage = |bits: usize| match bits {
        1 => Stage::Began,
        2 => Stage::Stationary,
        4 => Stage::Changed,
        8 => Stage::Ended,
        16 => Stage::Cancelled,
        32 => Stage::MayBegin,
        _ => Stage::None,
    };
    // SAFETY: the application object is always there; the event it is
    // dispatching, when there is one, is alive for the whole dispatch, and
    // a scroll event answers each of these: its phases with an
    // `NSUInteger`, its deltas with a `CGFloat`, its direction with a
    // boolean.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        if app.is_null() {
            return None;
        }
        let event: *mut AnyObject = msg_send![app, currentEvent];
        if event.is_null() {
            return None;
        }
        let kind: usize = msg_send![event, type];
        if kind != SCROLL_WHEEL {
            return None;
        }
        let x: f64 = msg_send![event, scrollingDeltaX];
        let y: f64 = msg_send![event, scrollingDeltaY];
        let fingers: usize = msg_send![event, phase];
        let momentum: usize = msg_send![event, momentumPhase];
        let natural: bool = msg_send![event, isDirectionInvertedFromDevice];
        Some(ScrollFacts {
            delta: (x as f32, y as f32),
            fingers: stage(fingers),
            momentum: stage(momentum),
            natural,
        })
    }
}

/// What the system says of the scroll the window is handling, past what
/// GPUI passes on: nothing, but on a Mac.
#[cfg(not(target_os = "macos"))]
pub fn scroll_being_handled() -> Option<ScrollFacts> {
    None
}

/// The modifiers held down that make a chord: Shift is not one of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub ctrl: bool,
    pub alt: bool,
    /// Command on a Mac, the Windows key elsewhere.
    pub platform: bool,
}

impl Held {
    pub fn any(self) -> bool {
        self.ctrl || self.alt || self.platform
    }

    /// Whether one of those held in `self` is still held in `now`.
    pub fn still(self, now: Held) -> bool {
        (self.ctrl && now.ctrl) || (self.alt && now.alt) || (self.platform && now.platform)
    }
}

/// The modifiers held down at this moment, whoever has the keys: the
/// window, a page in it, or neither. `None` where the system cannot be
/// asked: the window's own last word on them stands then.
#[cfg(windows)]
pub fn modifiers_held() -> Option<Held> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN,
    };
    // The state of the keys as this thread's messages have them: the
    // pages' windows are this thread's too, so a key let go over a page
    // is counted.
    // SAFETY: the call takes any key code and reads nothing else.
    let down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
    Some(Held {
        ctrl: down(VK_CONTROL),
        alt: down(VK_MENU),
        platform: down(VK_LWIN) || down(VK_RWIN),
    })
}

/// The modifiers held down at this moment, whoever has the keys: the
/// window, a page in it, or neither.
#[cfg(target_os = "macos")]
pub fn modifiers_held() -> Option<Held> {
    use objc2::{class, msg_send};

    // From NSEvent.h.
    const CONTROL: usize = 1 << 18;
    const OPTION: usize = 1 << 19;
    const COMMAND: usize = 1 << 20;
    // SAFETY: a class method of the system's that takes nothing and
    // answers with the flags of the modifiers held.
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    Some(Held {
        ctrl: flags & CONTROL != 0,
        alt: flags & OPTION != 0,
        platform: flags & COMMAND != 0,
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn modifiers_held() -> Option<Held> {
    None
}

/// Whether Shift is held down at this moment, whoever has the keys: the
/// window, a page in it, or neither.
#[cfg(windows)]
pub fn shift_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
    // As `modifiers_held` asks: the pages' windows are this thread's.
    // SAFETY: the call takes any key code and reads nothing else.
    unsafe { GetKeyState(i32::from(VK_SHIFT)) < 0 }
}

/// Whether Shift is held down at this moment, whoever has the keys.
#[cfg(target_os = "macos")]
pub fn shift_held() -> bool {
    use objc2::{class, msg_send};

    /// `NSEventModifierFlagShift`, from NSEvent.h.
    const SHIFT: usize = 1 << 17;
    // SAFETY: a class method of the system's that takes nothing and
    // answers with the flags of the modifiers held.
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    flags & SHIFT != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn shift_held() -> bool {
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

/// The program the system opens the links of a scheme with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// Known by the name the system shows for it.
    Named(String),
    /// There is one the system does not name, or the system was not asked:
    /// it finds the program itself when the link is handed to it.
    Unnamed,
    /// No program of this computer opens such links.
    Missing,
}

/// The program that opens the app links of `scheme`, as `mailto`.
#[cfg(windows)]
pub fn program_for(scheme: &str) -> Program {
    use windows_sys::Win32::UI::Shell::{
        ASSOCF_IS_PROTOCOL, ASSOCSTR, ASSOCSTR_COMMAND, ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW,
    };

    let scheme: Vec<u16> = scheme.encode_utf16().chain([0]).collect();
    let asked = |what: ASSOCSTR| {
        let mut answer = [0u16; 512];
        let mut length = answer.len() as u32;
        // SAFETY: the scheme ends with a zero, and the system is told how
        // much room the answer has.
        let found = unsafe {
            AssocQueryStringW(
                ASSOCF_IS_PROTOCOL,
                what,
                scheme.as_ptr(),
                std::ptr::null(),
                answer.as_mut_ptr(),
                &mut length,
            )
        };
        // The length counts the zero that ends the answer.
        let written = (length as usize).min(answer.len()).saturating_sub(1);
        (found == 0).then(|| String::from_utf16_lossy(&answer[..written]))
    };
    match asked(ASSOCSTR_FRIENDLYAPPNAME).map(|name| name.trim().to_string()) {
        Some(name) if !name.is_empty() => Program::Named(name),
        _ if asked(ASSOCSTR_COMMAND).is_some() => Program::Unnamed,
        _ => Program::Missing,
    }
}

/// The program that opens the app links of `scheme`, as `mailto`.
#[cfg(target_os = "macos")]
pub fn program_for(scheme: &str) -> Program {
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
    use objc2_foundation::NSString;

    let address = NSString::from_str(&format!("{scheme}:"));
    // SAFETY: each object is asked what its class answers, with arguments
    // of the classes it takes, and a missing one is told by a null answer.
    unsafe {
        let link: *mut AnyObject = msg_send![class!(NSURL), URLWithString: &*address];
        let workspace: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
        if link.is_null() || workspace.is_null() {
            return Program::Unnamed;
        }
        let program: *mut AnyObject = msg_send![workspace, URLForApplicationToOpenURL: link];
        if program.is_null() {
            return Program::Missing;
        }
        let path: Option<Retained<NSString>> = msg_send![program, path];
        let files: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
        let name: Option<Retained<NSString>> = match path {
            Some(path) if !files.is_null() => msg_send![files, displayNameAtPath: &*path],
            _ => None,
        };
        // The Finder may show the name with what says it is an application.
        match name.map(|name| name.to_string().trim().trim_end_matches(".app").to_string()) {
            Some(name) if !name.is_empty() => Program::Named(name),
            _ => Program::Unnamed,
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn program_for(_scheme: &str) -> Program {
    Program::Unnamed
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

/// Has the window show what is behind it where its pages have not drawn
/// yet, in place of a colour: its backdrop material, when it has one.
#[cfg(windows)]
pub fn clear_page_backdrop() {
    gpui_renderer_d3d11::clear_backdrop();
}

#[cfg(not(windows))]
pub fn clear_page_backdrop() {}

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

#[cfg(target_os = "macos")]
pub fn utc_offset() -> i32 {
    use objc2::{class, msg_send, runtime::AnyObject};

    // SAFETY: the user's time zone is an object of the system's, and it
    // answers this with a whole number.
    unsafe {
        let zone: *mut AnyObject = msg_send![class!(NSTimeZone), localTimeZone];
        if zone.is_null() {
            return 0;
        }
        let ahead: isize = msg_send![zone, secondsFromGMT];
        i32::try_from(ahead).unwrap_or(0)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn utc_offset() -> i32 {
    0
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_scheme_nothing_was_made_for_has_no_program() {
        assert_eq!(program_for("navi-no-such-scheme-9f3a"), Program::Missing);
    }
}
