//! The passkeys a page asks for while its login field is used: what the web
//! calls conditional mediation. The page has a request waiting, and the
//! passkeys that can answer it are to be offered in the list under the
//! field, with the logins. The one chosen goes on as any other: the system
//! asks for the finger or the code, and the page is given its answer.
//!
//! Chromium keeps them for the popup of its own password manager, and CEF
//! has no API for them: Navi's own CEF has a few functions of C for it
//! (`include/navi/cef_navi_passkeys.h`), found here by name in its library.
//! A CEF without them has none of this ([`available`] says so), and
//! Chromium's popup opens under the field, over the browser's list. A script
//! run as the document's context is made cannot keep it away: what the web
//! gives secure pages alone, `PublicKeyCredential` with it, is added to the
//! page after that.
//!
//! A frame is asked about once the user is in a login field of it, as
//! [`crate::Engine::read_passkeys`], and answers as [`PageEvent::Passkeys`]:
//! at once, and once more if they are still being looked for.

use crate::{LoginFrame, PageEvent, PageId, Passkey, backend, logins, platform};
use cef::{CefString, ImplBrowser, ImplFrame};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_int, c_void},
    sync::OnceLock,
};

/// `cef_navi_passkey_t`.
#[repr(C)]
struct RawPasskey {
    id: *mut c_char,
    user_name: *mut c_char,
    display_name: *mut c_char,
    kept_in: *mut c_char,
}

type Changed = extern "C" fn(*mut c_void, c_int, *const c_char);
type Observe = unsafe extern "C" fn(Option<Changed>, *mut c_void);
type Get = unsafe extern "C" fn(c_int, *const c_char, *mut *mut RawPasskey, *mut usize) -> c_int;
type Free = unsafe extern "C" fn(*mut RawPasskey, usize);
type Select = unsafe extern "C" fn(c_int, *const c_char, *const c_char) -> c_int;
type Elsewhere = unsafe extern "C" fn(c_int, *const c_char) -> c_int;

/// The functions, when the CEF loaded has them.
struct Functions {
    observe: Observe,
    get: Get,
    free: Free,
    select: Select,
    elsewhere: Elsewhere,
}

fn functions() -> Option<&'static Functions> {
    static FUNCTIONS: OnceLock<Option<Functions>> = OnceLock::new();
    FUNCTIONS
        .get_or_init(|| {
            let observe = platform::cef_function(c"cef_navi_passkeys_observe");
            let get = platform::cef_function(c"cef_navi_passkeys_get");
            let free = platform::cef_function(c"cef_navi_passkeys_free");
            let select = platform::cef_function(c"cef_navi_passkeys_select");
            let elsewhere = platform::cef_function(c"cef_navi_passkeys_use_another_device");
            if [observe, get, free, select, elsewhere]
                .iter()
                .any(|function| function.is_null())
            {
                log::info!("this CEF does not tell the passkeys a page asks for");
                return None;
            }
            // SAFETY: the functions' types in the header named above.
            Some(unsafe {
                Functions {
                    observe: std::mem::transmute::<*mut c_void, Observe>(observe),
                    get: std::mem::transmute::<*mut c_void, Get>(get),
                    free: std::mem::transmute::<*mut c_void, Free>(free),
                    select: std::mem::transmute::<*mut c_void, Select>(select),
                    elsewhere: std::mem::transmute::<*mut c_void, Elsewhere>(elsewhere),
                }
            })
        })
        .as_ref()
}

/// Whether the CEF loaded tells the passkeys a page asks for. In any
/// process, once CEF's library is loaded.
pub fn available() -> bool {
    functions().is_some()
}

/// A frame as CEF names it: its browser's identifier, and its own.
type Named = (c_int, CString);

thread_local! {
    /// The frames whose passkeys are still being looked for, as they were
    /// asked about. On CEF's thread.
    static AWAITED: RefCell<HashMap<Named, (PageId, LoginFrame)>> = RefCell::default();
}

extern "C" fn changed(_data: *mut c_void, browser: c_int, frame: *const c_char) {
    if frame.is_null() {
        return;
    }
    // SAFETY: CEF gives a string that ends with a zero, for the call.
    let frame = unsafe { CStr::from_ptr(frame) }.to_owned();
    let asked = AWAITED.with_borrow_mut(|awaited| awaited.remove(&(browser, frame)));
    if let Some((page, at)) = asked {
        read(page, at);
    }
}

/// The frame `at` names, if its document is still of `at`'s origin.
fn named(page: PageId, at: &LoginFrame) -> Option<Named> {
    let browser = backend::browser_of(page)?;
    let frame = browser.frame_by_identifier(Some(&CefString::from(at.frame.0.as_str())))?;
    let url = CefString::from(&frame.url()).to_string();
    if frame.is_valid() == 0 || logins::origin_of(&url).as_ref() != Some(&at.origin) {
        log::info!("no passkey is told: the frame went to another origin");
        return None;
    }
    Some((
        browser.identifier(),
        CString::new(at.frame.0.as_str()).ok()?,
    ))
}

/// Tells the passkeys the frame `at` of `page` asks for, as
/// [`PageEvent::Passkeys`]. On CEF's thread.
pub fn read(page: PageId, at: LoginFrame) {
    let found = find(page, &at);
    backend::send_page(
        page,
        PageEvent::Passkeys {
            at,
            passkeys: found,
        },
    );
}

fn find(page: PageId, at: &LoginFrame) -> Option<Vec<Passkey>> {
    static FOLLOWING: OnceLock<()> = OnceLock::new();
    let functions = functions()?;
    let name = named(page, at)?;
    FOLLOWING.get_or_init(|| {
        // SAFETY: on CEF's thread, with a function that lives as long as
        // the program.
        unsafe { (functions.observe)(Some(changed), std::ptr::null_mut()) };
    });
    let mut list = std::ptr::null_mut();
    let mut count = 0;
    // SAFETY: on CEF's thread; the list is freed below by its library.
    let waits = unsafe { (functions.get)(name.0, name.1.as_ptr(), &mut list, &mut count) } == 1;
    if !waits {
        AWAITED.with_borrow_mut(|awaited| awaited.insert(name, (page, at.clone())));
        return None;
    }
    let passkeys = if list.is_null() {
        Vec::new()
    } else {
        // SAFETY: as many as CEF says, until freed.
        unsafe { std::slice::from_raw_parts(list, count) }
            .iter()
            .map(told)
            .collect()
    };
    // SAFETY: what `get` gave, freed once.
    unsafe { (functions.free)(list, count) };
    Some(passkeys)
}

fn told(raw: &RawPasskey) -> Passkey {
    let text = |text: *mut c_char| {
        if text.is_null() {
            String::new()
        } else {
            // SAFETY: a string that ends with a zero, until freed.
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        }
    };
    Passkey {
        id: text(raw.id),
        user_name: text(raw.user_name),
        display_name: text(raw.display_name),
        kept_in: text(raw.kept_in),
    }
}

/// Answers the request that waits in the frame `at` with the passkey `id`,
/// or with one kept elsewhere, on a phone or a security key, with none. On
/// CEF's thread.
pub fn choose(page: PageId, at: &LoginFrame, id: Option<&str>) {
    let (Some(functions), Some((browser, frame))) = (functions(), named(page, at)) else {
        return;
    };
    let taken = match id.map(CString::new) {
        // SAFETY: on CEF's thread, with strings that last the call.
        Some(Ok(id)) => unsafe { (functions.select)(browser, frame.as_ptr(), id.as_ptr()) },
        // An identifier with a zero in it is none CEF gave.
        Some(Err(_)) => 0,
        // SAFETY: as above.
        None => unsafe { (functions.elsewhere)(browser, frame.as_ptr()) },
    };
    if taken == 0 {
        log::info!("a passkey was not used: the page no longer waits for it");
    }
}

/// A page took another document, or closed: nothing is awaited in it.
pub fn forget(page: PageId) {
    AWAITED.with_borrow_mut(|awaited| awaited.retain(|_, (asked, _)| *asked != page));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_passkey_is_read_with_the_texts_it_has() {
        let id = CString::new("AQID").expect("text");
        let name = CString::new("ada@example.com").expect("text");
        let kept = CString::new("Passkey • Apple Passwords").expect("text");
        let passkey = told(&RawPasskey {
            id: id.as_ptr().cast_mut(),
            user_name: name.as_ptr().cast_mut(),
            display_name: std::ptr::null_mut(),
            kept_in: kept.as_ptr().cast_mut(),
        });
        assert_eq!(
            passkey,
            Passkey {
                id: "AQID".into(),
                user_name: "ada@example.com".into(),
                display_name: String::new(),
                kept_in: "Passkey • Apple Passwords".into(),
            }
        );
    }
}
