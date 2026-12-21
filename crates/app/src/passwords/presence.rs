//! Whether the user confirmed lately that it is them at the computer: once
//! they did, passwords are shown and copied without asking again for
//! [`GRACE`], as in Chrome.
//!
//! It ends sooner when the screen locks, and when the window of the page
//! goes. The time is counted by two clocks, for one that stops while the
//! computer sleeps and one that the user can set back.

use std::time::{Duration, Instant, SystemTime};

/// How long a confirmation holds.
const GRACE: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Presence {
    confirmed: Option<(Instant, SystemTime)>,
}

impl Presence {
    /// The system confirmed the user now.
    pub fn confirm(&mut self) {
        self.confirmed = Some((Instant::now(), SystemTime::now()));
    }

    pub fn forget(&mut self) {
        self.confirmed = None;
    }

    /// Whether the user is still taken to be there.
    pub fn holds(&self) -> bool {
        self.confirmed.is_some_and(|(ran, told)| {
            within_grace(ran.elapsed(), told.elapsed().ok()) && !screen_is_locked()
        })
    }
}

/// Whether both clocks say the confirmation still holds: `told` is `None`
/// for one set back before it.
fn within_grace(ran: Duration, told: Option<Duration>) -> bool {
    ran < GRACE && told.is_some_and(|told| told < GRACE)
}

/// Whether the screen of the user's session is locked.
#[cfg(target_os = "macos")]
fn screen_is_locked() -> bool {
    use objc2::{rc::Retained, runtime::AnyObject};
    use objc2_foundation::{NSDictionary, NSNumber, NSString};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        /// What the window server knows of the session, or null outside
        /// one: the caller lets it go.
        fn CGSessionCopyCurrentDictionary() -> *mut NSDictionary<NSString, AnyObject>;
    }
    // SAFETY: a CFDictionary is an NSDictionary, its keys here are strings,
    // and it is ours to let go.
    let session = unsafe { Retained::from_raw(CGSessionCopyCurrentDictionary()) };
    let Some(session) = session else {
        return true;
    };
    session
        .objectForKey(&NSString::from_str("CGSSessionScreenIsLocked"))
        .and_then(|locked| locked.downcast::<NSNumber>().ok())
        .is_some_and(|locked| locked.as_bool())
}

/// Whether the screen of the user's session is locked: the desktop that has
/// the keys is then the system's own, which no program of the user can open.
#[cfg(windows)]
fn screen_is_locked() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_READOBJECTS, OpenInputDesktop,
    };
    // SAFETY: plain calls; the desktop opened is closed.
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return true;
        }
        CloseDesktop(desktop);
    }
    false
}

#[cfg(not(any(windows, target_os = "macos")))]
fn screen_is_locked() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_confirmation_holds_for_a_while_by_both_clocks() {
        let short = Duration::from_secs(10);
        assert!(within_grace(short, Some(short)));
        assert!(!within_grace(GRACE, Some(short)));
        // The computer slept, or its clock was set back.
        assert!(!within_grace(short, Some(GRACE)));
        assert!(!within_grace(short, None));
    }

    #[test]
    fn nothing_is_confirmed_until_the_user_is() {
        let mut presence = Presence::default();
        assert!(!presence.holds());
        presence.confirm();
        presence.forget();
        assert!(!presence.holds());
    }
}
