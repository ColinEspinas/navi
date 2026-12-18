//! The page an extension shows when its button is pressed: its popup.
//!
//! Chrome shows it from its toolbar, which the browser does not have. Here
//! it is a browser of its own, in a window the application's window owns,
//! over it and all it draws, at the place the application gives, as large
//! as its document asks. It is made in Alloy's style: a popup is no tab, and what the
//! extension asks of the window it was opened in is answered with the page
//! the user was last on.
//!
//! One window has one popup at most. It goes when the application closes
//! it, when its document closes itself, or when Escape is pressed in it.

use crate::{
    Corners, HostWindow, PopupEvent, Rect, Storage,
    backend::{self, opaque},
    platform,
};
use cef::*;
use std::{cell::RefCell, collections::HashMap, os::raw::c_int};

/// The sizes a popup's document may take, as Chrome's own popups do
/// (`ExtensionPopup::kMinSize`, `kMaxSize`).
const SMALLEST: cef::Size = cef::Size {
    width: 25,
    height: 25,
};
const LARGEST: cef::Size = cef::Size {
    width: 800,
    height: 600,
};
/// A popup that reports itself narrower than this does not say how wide
/// it is: no popup is made to be read at such a width. Bitwarden's, with
/// no width, reports the width of its spinner or of its longest word.
const NARROWEST_SET: c_int = 120;
/// The width of a popup whose page does not say how wide it is. Such a
/// page fits any width, and would be drawn at the narrowest. Some size
/// themselves only once Chrome counts them among its popups, which a page
/// here is not, as Bitwarden's does through `chrome.extension.getViews`:
/// this is the width its narrowest look takes, the least the page is
/// given.
const FLUID_WIDTH: c_int = 380;

/// The key that closes a popup.
const ESCAPE: c_int = 0x1B;

/// What a popup is behind its window.
const BACKGROUND: [u8; 3] = [255, 255, 255];

#[derive(Default)]
struct Popup {
    browser: Option<Browser>,
    area: Option<(Rect, Corners)>,
    /// It was asked to close before CEF had made its browser.
    closing: bool,
    /// Its page does not say how wide it is: it is drawn
    /// [`FLUID_WIDTH`] wide.
    fluid: bool,
}

/// Whether the page of a popup says how wide it is.
enum Fluid {
    No,
    /// It was just found not to.
    Now,
    Already,
}

/// Whether the page of the popup of `host` says how wide it is, now that
/// it reports a `narrow` width or not. Once it does not, that holds for as
/// long as the popup is open.
fn fluid(host: HostWindow, narrow: bool) -> Fluid {
    popups(|popups| {
        let Some(popup) = popups.get_mut(&host) else {
            return Fluid::No;
        };
        match (popup.fluid, narrow) {
            (true, _) => Fluid::Already,
            (false, true) => {
                popup.fluid = true;
                Fluid::Now
            }
            (false, false) => Fluid::No,
        }
    })
}

thread_local! {
    static POPUPS: RefCell<HashMap<HostWindow, Popup>> = RefCell::new(HashMap::new());
}

fn popups<R>(f: impl FnOnce(&mut HashMap<HostWindow, Popup>) -> R) -> R {
    POPUPS.with_borrow_mut(f)
}

/// Opens `url`, an extension's popup, over the pages of `host`, with the
/// storage of those pages. It is seen once it is given a place. The popup
/// open there before is closed.
pub fn open(host: HostWindow, url: &str, storage: Storage) {
    close(host);
    let Some(window) = platform::popup_window(host) else {
        log::debug!("no popup of an extension is shown here");
        return backend::send_popup(host, PopupEvent::Closed);
    };
    let Some(mut context) = backend::context_of(storage) else {
        log::error!("the popup {url} is not opened: there is no storage to open it with");
        return backend::send_popup(host, PopupEvent::Closed);
    };
    popups(|popups| popups.insert(host, Popup::default()));
    let settings = BrowserSettings {
        background_color: opaque(BACKGROUND),
        ..Default::default()
    };
    browser_host_create_browser(
        Some(&window),
        Some(&mut PopupClient::new(host)),
        Some(&CefString::from(url)),
        Some(&settings),
        None,
        Some(&mut context),
    );
}

/// Puts the popup of `host` in `area`, at once; with `None` it is not seen.
pub fn set_area(host: HostWindow, area: Option<(Rect, Corners)>) {
    let changed = popups(|popups| {
        let popup = popups.get_mut(&host)?;
        (popup.area != area).then(|| popup.area = area)
    });
    if changed.is_some() {
        place(host);
    }
}

/// Closes the popup of `host`, if it has one.
pub fn close(host: HostWindow) {
    let browser = popups(|popups| {
        let popup = popups.get_mut(&host)?;
        popup.closing = true;
        popup.browser.clone()
    });
    if let Some(host) = browser.and_then(|browser| browser.host()) {
        host.close_browser(1);
    }
}

/// Closes every popup, as the engine stops.
pub fn close_all() {
    let hosts: Vec<HostWindow> = popups(|popups| popups.keys().copied().collect());
    for host in hosts {
        close(host);
    }
}

fn place(host: HostWindow) {
    let Some((browser, area)) = popups(|popups| {
        popups
            .get(&host)
            .and_then(|popup| Some((popup.browser.clone()?, popup.area)))
    }) else {
        return;
    };
    let Some(browser_host) = browser.host() else {
        return;
    };
    let window = platform::window_of(&browser_host);
    if window.is_null() {
        return;
    }
    let seen = area.is_some_and(|(area, _)| area.width > 0 && area.height > 0);
    platform::place_popup(window, host, area);
    // Made hidden, it draws nothing until it is told it is seen.
    browser_host.was_hidden(c_int::from(!seen));
}

wrap_client! {
    struct PopupClient {
        host: HostWindow,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PopupLifeSpan::new(self.host))
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PopupDisplay::new(self.host))
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(PopupKeys::new(self.host))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(PopupMenu::new())
        }
    }
}

wrap_life_span_handler! {
    struct PopupLifeSpan {
        host: HostWindow,
    }

    impl LifeSpanHandler {
        /// A link the popup opens in a window of its own is opened in a tab.
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            if let Some(url) = target_url.map(CefString::to_string).filter(|url| !url.is_empty()) {
                backend::send_popup(self.host, PopupEvent::Opened(url));
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser.cloned() else { return };
            backend::browser_born();
            let closing = popups(|popups| {
                let popup = popups.entry(self.host).or_default();
                popup.browser = Some(browser.clone());
                popup.closing
            });
            let Some(browser_host) = browser.host() else { return };
            if closing {
                browser_host.close_browser(1);
                return;
            }
            browser_host.set_auto_resize_enabled(1, Some(&SMALLEST), Some(&LARGEST));
            place(self.host);
            browser_host.set_focus(1);
        }

        /// The popup's window is destroyed with the pump, as a page's is:
        /// left to CEF, the application's window would be closed with it.
        fn do_close(&self, browser: Option<&mut Browser>) -> c_int {
            let window = browser
                .and_then(|browser| browser.host())
                .map(|host| platform::window_of(&host) as isize);
            if let Some(window) = window.filter(|window| *window != 0) {
                backend::doom_window(window);
            }
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            backend::browser_gone();
            let gone = popups(|popups| {
                let same = popups
                    .get(&self.host)
                    .and_then(|popup| popup.browser.as_ref())
                    .zip(browser)
                    .is_some_and(|(known, closing)| known.identifier() == closing.identifier());
                if same {
                    popups.remove(&self.host);
                }
                same
            });
            if gone {
                backend::send_popup(self.host, PopupEvent::Closed);
            }
        }
    }
}

wrap_display_handler! {
    struct PopupDisplay {
        host: HostWindow,
    }

    impl DisplayHandler {
        /// The document's size, which the popup takes.
        fn on_auto_resize(&self, browser: Option<&mut Browser>, new_size: Option<&cef::Size>) -> c_int {
            let Some(size) = new_size else { return 1 };
            let (width, height) = match fluid(self.host, size.width < NARROWEST_SET) {
                Fluid::Already => (size.width.max(FLUID_WIDTH), size.height),
                Fluid::Now => {
                    // A page that shrinks to next to nothing fits any
                    // width: it is given one it can be read at, as low as
                    // it goes, and lays out again at it.
                    if let Some(frame) = browser.and_then(|browser| browser.main_frame()) {
                        let script = format!(
                            "document.documentElement.style.minWidth = '{FLUID_WIDTH}px'"
                        );
                        frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
                    }
                    (FLUID_WIDTH, size.height)
                }
                Fluid::No => (size.width, size.height),
            };
            backend::send_popup(
                self.host,
                PopupEvent::Sized {
                    width: width.max(0) as u32,
                    height: height.max(0) as u32,
                },
            );
            1
        }
    }
}

wrap_keyboard_handler! {
    struct PopupKeys {
        host: HostWindow,
    }

    impl KeyboardHandler {
        /// Escape closes the popup, wherever the keyboard is in it.
        fn on_pre_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: platform::KeyEventHandle<'_>,
            _is_keyboard_shortcut: Option<&mut c_int>,
        ) -> c_int {
            let escape = event.is_some_and(|event| {
                event.type_ == KeyEventType::RAWKEYDOWN && event.windows_key_code == ESCAPE
            });
            if escape {
                close(self.host);
            }
            c_int::from(escape)
        }
    }
}

wrap_context_menu_handler! {
    struct PopupMenu;

    impl ContextMenuHandler {
        /// Chromium's menu for a page goes back, forward or prints, none
        /// of which a popup does: none is shown.
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            if let Some(model) = model {
                model.clear();
            }
        }
    }
}
