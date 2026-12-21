//! What each extension's button shows, as Chrome's toolbar would: the icon
//! the extension sets for a tab or for every tab, its badge, its title, and
//! whether it is on. Extensions change them as they go: one that looks at
//! the page shows what it found, one that counts shows how many.
//!
//! Chrome keeps it, and CEF has no API for it: Navi's own CEF has a few
//! functions of C for it (`include/navi/cef_navi_extension_actions.h`),
//! found here by name in its library. A CEF without them has none of this,
//! and the buttons show the icon of the manifest, as before.
//!
//! The engine is told when what an extension shows may have changed, for a
//! tab or for all, as [`Event::ExtensionActionChanged`], and reads what it
//! shows for a page when asked, as [`Event::ExtensionActions`].

use crate::{Event, ExtensionAction, backend, platform};
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    sync::{Arc, OnceLock},
};

/// `cef_navi_extension_action_t`.
#[repr(C)]
struct RawAction {
    size: usize,
    title: *mut c_char,
    badge_text: *mut c_char,
    badge_background_color: u32,
    badge_text_color: u32,
    enabled: c_int,
    icon_png: *mut u8,
    icon_png_size: usize,
}

type Changed = extern "C" fn(*mut c_void, *const c_char);
type Observe = unsafe extern "C" fn(Option<Changed>, *mut c_void);
type Get = unsafe extern "C" fn(c_int, *const c_char, f32, *mut RawAction) -> c_int;
type Clear = unsafe extern "C" fn(*mut RawAction);

/// The functions, when the CEF loaded has them.
struct Functions {
    observe: Observe,
    get: Get,
    clear: Clear,
}

fn functions() -> Option<&'static Functions> {
    static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
    FUNCTIONS
        .get_or_init(|| {
            let observe = platform::cef_function(c"cef_navi_extension_actions_observe");
            let get = platform::cef_function(c"cef_navi_extension_action_get");
            let clear = platform::cef_function(c"cef_navi_extension_action_clear");
            if observe.is_null() || get.is_null() || clear.is_null() {
                log::info!("this CEF does not tell what extensions' buttons show");
                return None;
            }
            // SAFETY: the functions' types in the header named above.
            Some(unsafe {
                Functions {
                    observe: std::mem::transmute::<*mut c_void, Observe>(observe),
                    get: std::mem::transmute::<*mut c_void, Get>(get),
                    clear: std::mem::transmute::<*mut c_void, Clear>(clear),
                }
            })
        })
        .as_ref()
}

extern "C" fn changed(_data: *mut c_void, extension_id: *const c_char) {
    if extension_id.is_null() {
        return;
    }
    // SAFETY: CEF gives a string that ends with a zero, for the call.
    let id = unsafe { CStr::from_ptr(extension_id) };
    backend::send_extension_action_changed(id.to_string_lossy().into_owned());
}

/// Has the engine told what extensions' buttons show from now on. On CEF's
/// thread, once it is initialized; again is nothing more.
pub fn follow() {
    static FOLLOWING: OnceLock<()> = OnceLock::new();
    let Some(functions) = functions() else {
        return;
    };
    FOLLOWING.get_or_init(|| {
        // SAFETY: on CEF's thread, with a function that lives as long as
        // the program.
        unsafe { (functions.observe)(Some(changed), std::ptr::null_mut()) };
    });
}

/// What the button of the extension `id` shows in the browser `browser`
/// (its CEF identifier), or for every tab with none, its icon at `scale`.
/// Nothing when the extension is off there, has no button, or this CEF
/// cannot tell. On CEF's thread.
pub fn read(browser: Option<c_int>, id: &str, scale: f32) -> Option<ExtensionAction> {
    let functions = functions()?;
    let id = CString::new(id).ok()?;
    let mut raw = RawAction {
        size: std::mem::size_of::<RawAction>(),
        title: std::ptr::null_mut(),
        badge_text: std::ptr::null_mut(),
        badge_background_color: 0,
        badge_text_color: 0,
        enabled: 0,
        icon_png: std::ptr::null_mut(),
        icon_png_size: 0,
    };
    // SAFETY: on CEF's thread; `raw` says its size, and is cleared below
    // with the function that frees what it was given.
    let found = unsafe { (functions.get)(browser.unwrap_or(0), id.as_ptr(), scale, &mut raw) };
    let text = |text: *mut c_char| {
        if text.is_null() {
            String::new()
        } else {
            // SAFETY: a string that ends with a zero, until cleared.
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        }
    };
    let action = (found == 1).then(|| ExtensionAction {
        title: text(raw.title),
        badge: text(raw.badge_text),
        badge_color: (raw.badge_background_color != 0).then_some(raw.badge_background_color),
        badge_text_color: (raw.badge_text_color != 0).then_some(raw.badge_text_color),
        enabled: raw.enabled != 0,
        icon: (!raw.icon_png.is_null() && raw.icon_png_size > 0).then(|| {
            // SAFETY: as many bytes as CEF says, until cleared.
            let png = unsafe { std::slice::from_raw_parts(raw.icon_png, raw.icon_png_size) };
            Arc::new(png.to_vec())
        }),
    });
    // SAFETY: what `get` filled, freed by its library.
    unsafe { (functions.clear)(&mut raw) };
    action
}

/// Reads what the buttons of the extensions `ids` show on `page`, or for
/// every tab, and tells it for `host` as [`Event::ExtensionActions`].
pub(crate) fn tell(
    host: crate::HostWindow,
    browser: Option<c_int>,
    ids: Vec<String>,
    scale: f32,
) -> Event {
    let actions = ids
        .into_iter()
        .filter_map(|id| Some((id.clone(), read(browser, &id, scale)?)))
        .collect();
    Event::ExtensionActions { host, actions }
}
