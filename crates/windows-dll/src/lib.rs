//! The browser as Navi ships it on Windows: a library, `navi.dll`, run by
//! Chromium's sandbox launcher, CEF's `bootstrap.exe` shipped as
//! `navi.exe`. The launcher loads the library named after itself and runs
//! it in every process of the browser, the browser itself and each of its
//! helper processes, with what Chromium's sandbox needs: only a helper
//! process the launcher started is sandboxed, which a program of our own
//! cannot do without being built as part of Chromium.
//!
//! Nothing here elsewhere than on Windows, where there is no such launcher.

#![cfg(windows)]

use std::ffi::c_void;

/// Called by the launcher in each process of the browser, with the
/// sandbox's information. Its name and its signature are the ones the
/// launcher looks for: `RunWinMain` in CEF's `include/cef_sandbox_win.h`.
///
/// # Safety
///
/// Called only by the launcher, once, with the arguments it gives.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn RunWinMain(
    _instance: *mut c_void,
    _command_line: *const u16,
    _show: i32,
    sandbox_info: *mut c_void,
    _version_info: *mut c_void,
) -> i32 {
    engine::use_sandbox(sandbox_info);
    browser::run()
}
