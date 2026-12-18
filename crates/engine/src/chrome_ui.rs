//! What the engine keeps of Chrome's own interface out of the pages.
//!
//! A page made in Chrome's style, as on Windows (see `platform::page_window`),
//! is a tab of Chrome under the hood, in a window the application gives. CEF draws no
//! toolbar nor tab strip there, but Chrome still has its commands, its
//! bubbles and its icons: a key Chrome knows would open a window of Chrome's
//! own, and zooming or downloading would show Chrome's bubble beside the
//! application's. This module takes them away:
//!
//! * the commands Chrome runs from its keys are taken here and not run
//!   ([`ChromeCommands`]): the application has its own keys, which reach it
//!   before Chrome sees them;
//! * no icon of Chrome's location bar and no button of its toolbar is made,
//!   so nothing is anchored to them;
//! * the preferences behind the bubbles that show by themselves are set off
//!   ([`set_preferences`]).

use crate::privacy::{Setting, set_preference};
use cef::*;
use std::os::raw::c_int;

/// The preferences of the profile that keep Chrome's bubbles from showing
/// by themselves. The names are those of Chromium 158.
const PREFERENCES: &[(&str, Setting<'static>)] = &[
    // The bubble that shows each download as it starts and ends
    // (chrome/common/pref_names.h, `kDownloadBubblePartialViewEnabled`): the
    // application shows its own.
    ("download_bubble.partial_view_enabled", Setting::Flag(false)),
    // The offer to translate a page in another language, which would also
    // send the page's text to Google once accepted
    // (components/translate/core/browser/translate_pref_names.h).
    ("translate.enabled", Setting::Flag(false)),
    // Chrome's offer to save a password typed in a form, and to sign in
    // with one by itself: the browser has its own logins
    // (components/password_manager/core/common/password_manager_pref_names.h).
    ("credentials_enable_service", Setting::Flag(false)),
    ("credentials_enable_autosignin", Setting::Flag(false)),
    // Printing asks the system's own dialog, as for a page in Alloy's
    // style, and not Chrome's preview over the page
    // (chrome/common/pref_names.h, `kPrintPreviewDisabled`).
    ("printing.print_preview_disabled", Setting::Flag(true)),
];

/// Chrome's commands that zoom a page in, back to its size and out:
/// `IDC_ZOOM_PLUS`, `IDC_ZOOM_NORMAL` and `IDC_ZOOM_MINUS` in the
/// `cef_command_ids.h` of CEF 158.
const ZOOM_COMMANDS: [c_int; 3] = [38001, 38002, 38003];

/// Sets the preferences that keep Chrome's bubbles away. On the main thread,
/// once CEF's context is there.
pub fn set_preferences() {
    for (name, setting) in PREFERENCES {
        set_preference(name, *setting);
    }
}

// Takes the commands Chrome would run for a page, and the icons and buttons
// it would make for it.
wrap_command_handler! {
    pub(crate) struct ChromeCommands;

    impl CommandHandler {
        /// A key, or a menu, asks Chrome for one of its commands. Only the
        /// zoom is run, which the wheel asks for with Ctrl held: any other
        /// would act on Chrome's own window, tabs or interface, which the
        /// application does not show. Its key does not reach the page
        /// either, as with Chrome.
        fn on_chrome_command(
            &self,
            _browser: Option<&mut Browser>,
            command_id: c_int,
            _disposition: WindowOpenDisposition,
        ) -> c_int {
            if ZOOM_COMMANDS.contains(&command_id) {
                return 0;
            }
            log::debug!("Chrome's command {command_id} is not run");
            1
        }

        fn is_chrome_page_action_icon_visible(&self, _icon_type: ChromePageActionIconType) -> c_int {
            0
        }

        fn is_chrome_toolbar_button_visible(&self, _button_type: ChromeToolbarButtonType) -> c_int {
            0
        }
    }
}

/// The folders, in the profile's storage, where Chrome keeps the tabs of the
/// windows it knows, to open them again, in the clear and encrypted: each
/// page in Chrome's style is one of them.
const SESSIONS: [&str; 2] = ["Sessions", "Sessions_Encrypted"];

/// Takes away what Chrome kept of the pages' tabs. Left there, after a
/// crash Chrome opens them again by itself, in a window of its own with its
/// own interface; and the addresses would stay on disk after the user
/// cleared the history. The browser restores its tabs itself. Called with
/// the profile's storage before CEF starts and after it stops.
pub fn forget_sessions(storage: &std::path::Path) {
    for sessions in SESSIONS.map(|folder| storage.join(folder)) {
        match std::fs::remove_dir_all(&sessions) {
            Ok(()) => log::debug!("Chrome's sessions are forgotten: {}", sessions.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("{} could not be removed: {error}", sessions.display()),
        }
    }
}
