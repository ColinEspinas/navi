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
//!   (`PREFERENCES`, given to every profile with the privacy ones).

use crate::{backend, platform, privacy::Setting};
use cef::*;
use std::{cell::RefCell, os::raw::c_int};

/// The preferences of the profile that keep Chrome's bubbles from showing
/// by themselves. The names are those of Chromium 158.
pub(crate) const PREFERENCES: &[(&str, Setting<'static>)] = &[
    // The bubble that shows each download as it starts and ends
    // (chrome/common/pref_names.h, `kDownloadBubblePartialViewEnabled`): the
    // application shows its own.
    ("download_bubble.partial_view_enabled", Setting::Flag(false)),
    // The offer to translate a page in another language, which would also
    // send the page's text to Google once accepted
    // (components/translate/core/browser/translate_pref_names.h).
    ("translate.enabled", Setting::Flag(false)),
    // Chrome's own password manager is kept off with the privacy
    // preferences, which every profile is given.
];

/// The switch that has printing ask the system's own dialog, as for a page
/// in Alloy's style, and not Chrome's preview over the page
/// (chrome/common/chrome_switches.h, `kDisablePrintPreview`).
///
/// Chromium has a preference for it too, `printing.print_preview_disabled`,
/// which the switch sets in every profile. The preference alone is not
/// enough: CEF tells a page's renderer whether there is a preview before it
/// looks at the profile. A page that printed by itself, as many do when
/// given the key that prints, then had the preview opened over it, which the
/// preference kept from loading: an error page that took the keyboard.
///
/// On Windows the system's dialog runs a message loop of its own on the
/// thread that asks for it: on this one, inside `do_message_loop_work`, no
/// page is heard until it closes. The patch `win_system_print_dialog_oop` of
/// our CEF has another process ask for it. On macOS Chromium opens it from
/// the main run loop, outside that call.
pub(crate) const NO_PRINT_PREVIEW: &str = "disable-print-preview";

/// Chrome's commands that zoom a page in, back to its size and out:
/// `IDC_ZOOM_PLUS`, `IDC_ZOOM_NORMAL` and `IDC_ZOOM_MINUS` in the
/// `cef_command_ids.h` of CEF 158.
const ZOOM_COMMANDS: [c_int; 3] = [38001, 38002, 38003];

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
/// the folder of the engine's storages before CEF starts and after it
/// stops: the profile's storage, and every separate space's.
pub fn forget_sessions(storages: &std::path::Path) {
    let separate = std::fs::read_dir(storages)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("space-"))
        .map(|entry| entry.path());
    let every = std::iter::once(storages.join(backend::STORAGE)).chain(separate);
    for sessions in every.flat_map(|storage| SESSIONS.map(|folder| storage.join(folder))) {
        match std::fs::remove_dir_all(&sessions) {
            Ok(()) => log::debug!("Chrome's sessions are forgotten: {}", sessions.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => log::warn!("{} could not be removed: {error}", sessions.display()),
        }
    }
}

// What Chrome's own windows are given: a window Chrome makes by itself
// never shows. What it was made to show is told to the application, to
// open in a tab, and the window is closed.
//
// Chrome makes such a window when it is to show a tab and finds no window
// of tabs: each page is a window of its own in Chrome's eyes, with one tab
// and no strip of them. So it does for a tab an extension opens, its
// settings, and the confirmation that an extension was added, which it
// anchors to a new tab page. Chrome shows the window once it has made it
// and is not done with it: it is closed after, from the loop.
wrap_client! {
    pub(crate) struct ChromeWindows;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(ChromeWindowLife::new())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(ChromeWindowRequests::new())
        }
    }
}

thread_local! {
    /// Chrome's own windows still open.
    static WINDOWS: RefCell<Vec<Browser>> = const { RefCell::new(Vec::new()) };
}

/// Closes Chrome's own windows, as the engine stops.
pub(crate) fn close_windows() {
    for browser in WINDOWS.with_borrow(Clone::clone) {
        if let Some(host) = browser.host() {
            host.close_browser(1);
        }
    }
}

/// The new tab page Chrome opens a window on, to anchor what it has to say
/// to it: nothing the user asked to see.
fn is_new_tab(url: &str) -> bool {
    url.is_empty()
        || url == "about:blank"
        || ["chrome://newtab", "chrome://new-tab-page"]
            .iter()
            .any(|page| url.starts_with(page))
}

wrap_life_span_handler! {
    struct ChromeWindowLife;

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            backend::browser_born();
            let Some(browser) = browser else { return };
            if let Some(host) = browser.host() {
                platform::put_away(platform::window_of(&host));
            }
            WINDOWS.with_borrow_mut(|windows| windows.push(browser.clone()));
            let mut task = CloseChromeWindow::new(browser.clone());
            post_task(ThreadId::UI, Some(&mut task));
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                WINDOWS.with_borrow_mut(|windows| {
                    windows.retain(|open| open.is_same(Some(&mut browser.clone())) == 0)
                });
            }
            backend::browser_gone();
        }
    }
}

// Closes one of Chrome's own windows, once Chrome is done making it.
wrap_task! {
    struct CloseChromeWindow {
        browser: Browser,
    }

    impl Task {
        fn execute(&self) {
            if let Some(host) = self.browser.host() {
                host.close_browser(1);
            }
        }
    }
}

wrap_request_handler! {
    struct ChromeWindowRequests;

    impl RequestHandler {
        /// The address the window was made for: opened in a tab instead.
        fn on_before_browse(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: c_int,
            _is_redirect: c_int,
        ) -> c_int {
            if !frame.is_some_and(|frame| frame.is_main() != 0) {
                return 0;
            }
            let url = request
                .map(|request| CefString::from(&request.url()).to_string())
                .unwrap_or_default();
            if is_new_tab(&url) {
                return 0;
            }
            // The private windows' storage is kept nowhere on disk.
            let private = browser
                .and_then(|browser| browser.host())
                .and_then(|host| host.request_context())
                .is_some_and(|context| CefString::from(&context.cache_path()).to_string().is_empty());
            log::debug!("a window of Chrome's own was made for {url}: it is opened in a tab");
            backend::open_in_tab(url, private);
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_new_tab;

    #[test]
    fn chrome_s_new_tab_page_is_not_opened_in_a_tab() {
        assert!(is_new_tab("chrome://new-tab-page/"));
        assert!(is_new_tab("chrome://newtab/"));
        assert!(is_new_tab(""));
        assert!(!is_new_tab("chrome-extension://abc/dashboard.html"));
    }
}
