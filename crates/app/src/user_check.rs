//! Asking the system that the person at the computer is its user, before
//! a secret the browser keeps is shown: a card's number, a password. Touch
//! ID, an Apple Watch or the password of the account on macOS
//! (LocalAuthentication), Windows Hello on Windows.
//!
//! Where the system cannot ask (no Windows Hello is set up, an account of
//! the Mac has no password), the browser asks in a dialog of its own
//! instead. That stops a secret from being shown by a slip, but not from
//! being seen by someone at a computer left unlocked.
//!
//! A run on a profile for trying (`BROWSER_PROFILE`) can have the browser's
//! own dialog in place of the system's, with `BROWSER_USER_CHECK=dialog`:
//! what tries the pages by itself cannot answer the system's.

use futures::channel::oneshot;
use gpui::Window;

/// What the system answered.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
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
    if for_trying_without_the_system() {
        let _ = send.send(Checked::CannotAsk("this run asks in its own dialog".into()));
        return answer;
    }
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

/// See the module. The user's own profile always asks the system.
fn for_trying_without_the_system() -> bool {
    std::env::var_os("BROWSER_PROFILE").is_some()
        && std::env::var_os("BROWSER_USER_CHECK").is_some_and(|with| with == "dialog")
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

#[cfg(target_os = "macos")]
mod platform {
    use super::Checked;
    use block2::RcBlock;
    use gpui::Window;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAError, LAPolicy};
    use std::sync::mpsc;

    // The system's dialog is its own window, over whatever is in front.
    pub fn target(_window: &Window) -> Option<isize> {
        None
    }

    /// Asks for Touch ID, Apple Watch or the password of the user's account,
    /// whichever the Mac has.
    pub fn check(_window: Option<isize>, reason: &str) -> Checked {
        // SAFETY: made and used on this thread alone, but for the answer,
        // which goes through a channel. The context lives until it answered:
        // letting it go takes the dialog away.
        let context = unsafe { LAContext::new() };
        let policy = LAPolicy::DeviceOwnerAuthentication;
        // SAFETY: as above.
        if let Err(error) = unsafe { context.canEvaluatePolicy_error(policy) } {
            return Checked::CannotAsk(format!(
                "this Mac has no password to ask for ({})",
                error.code()
            ));
        }
        let (send, answer) = mpsc::channel();
        let block = RcBlock::new(move |confirmed: Bool, error: *mut NSError| {
            // SAFETY: the system gives an error that lives through the call,
            // or none.
            let code = unsafe { error.as_ref() }.map(NSError::code);
            let _ = send.send((confirmed.as_bool(), code));
        });
        // SAFETY: the reason is not empty, which the system refuses, and
        // the block may be called from any thread: a channel's end is.
        unsafe {
            context.evaluatePolicy_localizedReason_reply(
                policy,
                &NSString::from_str(&in_the_system_s_words(reason)),
                &block,
            );
        }
        match answer.recv() {
            Ok((true, _)) => Checked::Confirmed,
            Ok((false, Some(code))) if code == LAError::PasscodeNotSet.0 => {
                Checked::CannotAsk("this Mac has no password to ask for".into())
            }
            _ => Checked::Refused,
        }
    }

    /// macOS writes "Navi is trying to" before the reason, and a full stop
    /// after it.
    fn in_the_system_s_words(reason: &str) -> String {
        reason
            .strip_prefix("Confirm it's you to ")
            .unwrap_or(reason)
            .trim_end_matches('.')
            .to_string()
    }

    #[cfg(test)]
    mod tests {
        use super::in_the_system_s_words;

        #[test]
        fn a_reason_goes_on_from_the_system_s_own_words() {
            assert_eq!(
                in_the_system_s_words("Confirm it's you to show a card number."),
                "show a card number"
            );
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::Checked;
    use gpui::Window;

    pub fn target(_window: &Window) -> Option<isize> {
        None
    }

    pub fn check(_window: Option<isize>, _reason: &str) -> Checked {
        Checked::CannotAsk("this system has nothing to ask with".into())
    }
}
