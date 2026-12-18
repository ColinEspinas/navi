//! Safe mode: the browser with none of the user's mods and none of their
//! changes to the keys, so that a mod that goes wrong can never lock them
//! out of it.
//!
//! The browser starts in safe mode when it is started with `--safe-mode`,
//! or while Shift is held, and when the user asks to restart in it from
//! the command bar. Nothing is changed for it: the mods stay in their
//! folder and the keys in the settings, and both are back at the next
//! normal start. While it lasts, a button beside the downloads says so,
//! and restarts the browser normally.

use std::{ffi::OsString, io, process::Command};

/// The switch the browser is started with to be in safe mode.
pub const SWITCH: &str = "--safe-mode";

/// Whether this start of the browser is to be in safe mode: it was asked
/// for with [`SWITCH`], or Shift is held as it starts.
pub fn asked() -> bool {
    asked_in(std::env::args_os().skip(1)) || shift_held()
}

/// Whether `arguments` ask for safe mode.
fn asked_in(arguments: impl IntoIterator<Item = OsString>) -> bool {
    arguments.into_iter().any(|argument| argument == SWITCH)
}

/// Starts the browser again, in safe mode or out of it, once this one is
/// gone: it waits for this one to let go of the profile.
pub fn restart(safe: bool) -> io::Result<()> {
    let program = std::env::current_exe()?;
    let mut command = Command::new(program);
    command
        .args(arguments_for(std::env::args_os().skip(1), safe))
        .env(updater::AFTER_QUIT, "1");
    command.spawn().map(|_| ())
}

/// What the browser started with `arguments` is started again with: its
/// switches, with [`SWITCH`] or without. The addresses it was given are
/// left out: their tabs are in the session by now.
fn arguments_for(arguments: impl IntoIterator<Item = OsString>, safe: bool) -> Vec<OsString> {
    let mut again: Vec<OsString> = arguments
        .into_iter()
        .filter(|argument| argument.to_string_lossy().starts_with("--") && argument != SWITCH)
        .collect();
    if safe {
        again.push(SWITCH.into());
    }
    again
}

/// Whether Shift is held now.
#[cfg(windows)]
fn shift_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
    // SAFETY: a plain query of the keyboard's state.
    let state = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) };
    // The highest bit says the key is down.
    state < 0
}

/// Whether Shift is held now.
#[cfg(target_os = "macos")]
fn shift_held() -> bool {
    use objc2::{class, msg_send};
    /// `NSEventModifierFlagShift`.
    const SHIFT: usize = 1 << 17;
    // SAFETY: a documented class method of AppKit's, which reads the
    // keyboard's state and needs no application to be running.
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    flags & SHIFT != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
fn shift_held() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(text: &[&str]) -> Vec<OsString> {
        text.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_switch_asks_for_safe_mode() {
        assert!(asked_in(arguments(&["--safe-mode"])));
        assert!(asked_in(arguments(&["https://a.example/", "--safe-mode"])));
        assert!(!asked_in(arguments(&["https://a.example/"])));
        assert!(!asked_in(arguments(&["--safe-mode=no", "safe-mode"])));
    }

    #[test]
    fn a_restart_keeps_the_switches_and_not_the_addresses() {
        let started = arguments(&["--enable-logging", "https://a.example/", "--safe-mode"]);
        assert_eq!(
            arguments_for(started.clone(), false),
            arguments(&["--enable-logging"])
        );
        assert_eq!(
            arguments_for(started, true),
            arguments(&["--enable-logging", "--safe-mode"])
        );
        assert_eq!(arguments_for(vec![], true), arguments(&["--safe-mode"]));
    }
}
