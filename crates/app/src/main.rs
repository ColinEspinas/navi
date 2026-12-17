//! The browser's program where Chromium's sandbox launcher is not the one
//! that runs it: on macOS and Linux, and for development on Windows, where
//! its helper processes are not sandboxed.

// No terminal window alongside the browser's own, outside development.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    ExitCode::from(u8::try_from(browser::run()).unwrap_or(1))
}
