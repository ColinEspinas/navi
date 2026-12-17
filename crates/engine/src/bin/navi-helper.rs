//! The program the engine's helper processes run as, where they cannot run
//! as the application itself.
//!
//! Chromium does its work in several processes: one for each site's pages,
//! one for the graphics, others for the network and for utilities. On
//! Windows they are the application's own executable, started again. On
//! macOS each must be an application bundle of its own inside the
//! application's bundle, and this is the program they hold.

// No terminal window alongside, outside development.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> std::process::ExitCode {
    engine::run_helper()
}
