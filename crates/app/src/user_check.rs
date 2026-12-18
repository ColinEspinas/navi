//! Asking the system that the person at the computer is its user, before
//! a secret the browser keeps is shown: a card's number. Windows Hello on
//! Windows.
//!
//! Where the system cannot ask (no Windows Hello is set up, or on macOS,
//! where asking through LocalAuthentication is not built yet), the browser
//! asks in a dialog of its own instead. That stops a secret from being
//! shown by a slip, but not from being seen by someone at a computer left
//! unlocked: the page says so.
//!
//! The passwords page has the same in `passwords::user_check`, which goes
//! with the browser's own store of passwords: this one stays for the rest.

use futures::channel::oneshot;
use gpui::Window;

/// What the system answered.
#[derive(Clone, Debug, PartialEq, Eq)]
// Only Windows can answer the first two yet: see `platform`.
#[cfg_attr(not(windows), allow(dead_code))]
pub enum Checked {
    /// The user is who they say.
    Confirmed,
    /// The user cancelled, or was not recognised.
    Refused,
    /// The system cannot ask, for the reason given: the browser asks in its
    /// own dialog.
    CannotAsk(String),
}

/// Asks the system to check the user, for `reason`, over `window`. Answers
/// away from the window: the system's dialog may stay a while.
pub fn check(window: &Window, reason: &str) -> oneshot::Receiver<Checked> {
    let (send, answer) = oneshot::channel();
    let handle = platform::target(window);
    let reason = reason.to_string();
    let asking = std::thread::Builder::new()
        .name("user check".into())
        .spawn(move || {
            let _ = send.send(platform::check(handle, &reason));
        });
    if let Err(error) = asking {
        log::error!("the system cannot be asked to check the user: {error}");
    }
    answer
}

#[cfg(windows)]
mod platform {
    use super::Checked;
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::{
        Security::Credentials::UI::{
            UserConsentVerificationResult, UserConsentVerifier, UserConsentVerifierAvailability,
        },
        Win32::{Foundation::HWND, System::WinRT::IUserConsentVerifierInterop},
        core::HSTRING,
    };
    use windows_future::IAsyncOperation;

    /// The window the system's dialog goes over, as a number that can
    /// go to another thread.
    pub fn target(window: &Window) -> Option<isize> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    pub fn check(window: Option<isize>, reason: &str) -> Checked {
        let available =
            UserConsentVerifier::CheckAvailabilityAsync().and_then(|asked| asked.join());
        match available {
            Ok(UserConsentVerifierAvailability::Available) => {}
            Ok(other) => {
                return Checked::CannotAsk(format!(
                    "Windows Hello is not available here ({})",
                    other.0
                ));
            }
            Err(error) => {
                return Checked::CannotAsk(format!("Windows Hello cannot be asked: {error}"));
            }
        }
        let Some(window) = window else {
            return Checked::CannotAsk("the window cannot be named to Windows Hello".into());
        };
        let asked = windows::core::factory::<UserConsentVerifier, IUserConsentVerifierInterop>()
            .and_then(|interop| {
                // SAFETY: the window is the browser's, alive while its
                // shell waits for the answer; Windows Hello only shows its
                // dialog over it.
                unsafe {
                    interop.RequestVerificationForWindowAsync::<
                        IAsyncOperation<UserConsentVerificationResult>,
                    >(HWND(window as _), &HSTRING::from(reason))
                }
            })
            .and_then(|asked| asked.join());
        match asked {
            Ok(UserConsentVerificationResult::Verified) => Checked::Confirmed,
            Ok(
                UserConsentVerificationResult::Canceled
                | UserConsentVerificationResult::RetriesExhausted,
            ) => Checked::Refused,
            Ok(other) => Checked::CannotAsk(format!("Windows Hello answered {}", other.0)),
            Err(error) => Checked::CannotAsk(format!("Windows Hello cannot be asked: {error}")),
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Checked;
    use gpui::Window;

    pub fn target(_window: &Window) -> Option<isize> {
        None
    }

    // macOS has LocalAuthentication for this. It is not built yet: the
    // browser asks in its own dialog there.
    pub fn check(_window: Option<isize>, _reason: &str) -> Checked {
        Checked::CannotAsk(
            "checking the user through the system is not built for this system yet".into(),
        )
    }
}
