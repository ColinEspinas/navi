//! The AppKit side of the engine: the view a page is drawn in, and what
//! Chromium needs of the application to run inside it.
//!
//! On macOS a page is not placed by the engine. Its browser is made inside
//! a view the engine owns, the page's *holder*, and the application is
//! handed that view ([`crate::Engine::page_view`]) to put in its window
//! through its UI toolkit: where the page shows, what is drawn in front of
//! it and when it has the keyboard are then the toolkit's to see to.
//!
//! Chromium is not linked into the program here either: it is a framework
//! in the application's bundle, loaded when the program starts, and its
//! helper processes are programs of their own in that bundle.
//!
//! Everything here runs on the main thread.

use crate::{HostWindow, PageId, layout::Placement};
use cef::{BrowserHost, ImplBrowserHost, RuntimeStyle, WindowInfo};
use objc2::{
    class,
    encode::{Encode, Encoding},
    ffi, msg_send,
    rc::Retained,
    runtime::{AnyClass, AnyObject, AnyProtocol, Bool, ClassBuilder, Imp, Sel},
    sel,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::{CString, c_void},
    os::unix::ffi::OsStrExt as _,
    path::PathBuf,
    ptr::NonNull,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

// The classes named here are AppKit's.
#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

/// What CEF hands over with a key: the system's own event for it.
pub type KeyEventHandle<'event> = *mut u8;

/// Where the framework is, from the folder of a program in the bundle.
const FRAMEWORK: &str = "Chromium Embedded Framework.framework/Chromium Embedded Framework";

/// Where the library that starts Chromium's sandbox is, from the same.
const SANDBOX: &str = "Chromium Embedded Framework.framework/Libraries/libcef_sandbox.dylib";

/// The bundle's `Contents/Frameworks`, from the program that runs. `helper`
/// says the program is one of the engine's helper processes, which sit
/// deeper in the bundle than the application itself.
fn frameworks(helper: bool) -> Result<PathBuf, String> {
    let program = std::env::current_exe()
        .and_then(|program| program.canonicalize())
        .map_err(|error| format!("the program does not know where it is: {error}"))?;
    let folder = program.parent().unwrap_or(&program);
    // The application is in `Contents/MacOS`, beside `Contents/Frameworks`.
    // A helper is in a bundle of its own inside `Contents/Frameworks`.
    Ok(if helper {
        folder.join("../../..")
    } else {
        folder.join("../Frameworks")
    })
}

unsafe extern "C" {
    fn dlopen(path: *const std::ffi::c_char, mode: std::ffi::c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const std::ffi::c_char) -> *mut c_void;
}

/// `dlopen`'s mode that resolves every symbol as the library loads.
const RTLD_NOW: std::ffi::c_int = 2;
/// `dlopen`'s modes that find a library loaded already, and load none.
const RTLD_LAZY: std::ffi::c_int = 1;
const RTLD_NOLOAD: std::ffi::c_int = 0x10;

/// A function of CEF's library, loaded already, by `name`: null when the
/// library has none of that name, as a CEF of an older Navi. In the
/// application as in its helpers.
pub(crate) fn cef_function(name: &std::ffi::CStr) -> *mut c_void {
    for helper in [false, true] {
        let Ok(framework) = frameworks(helper).map(|folder| folder.join(FRAMEWORK)) else {
            continue;
        };
        let Ok(path) = CString::new(framework.as_os_str().as_bytes()) else {
            continue;
        };
        // SAFETY: a path that ends with a zero; NOLOAD only finds the
        // library the process loaded at its start, and keeps it loaded.
        let handle = unsafe { dlopen(path.as_ptr(), RTLD_LAZY | RTLD_NOLOAD) };
        if !handle.is_null() {
            // SAFETY: a library loaded, and a name that ends with a zero.
            return unsafe { dlsym(handle, name.as_ptr()) };
        }
    }
    std::ptr::null_mut()
}

/// Puts this helper process in Chromium's sandbox, for what the process is
/// to do: a page's process, the graphics', the network's. To be called first
/// thing in a helper, before Chromium is loaded; the sandbox holds until
/// the process ends. A process that cannot be sandboxed must not go on.
pub fn start_sandbox() -> Result<(), String> {
    let library = frameworks(true)?.join(SANDBOX);
    let path = CString::new(library.as_os_str().as_bytes())
        .map_err(|_| format!("{} is no path to load from", library.display()))?;
    // SAFETY: the path is a string that ends with a zero; the library is
    // CEF's, and it is never unloaded.
    let handle = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
    if handle.is_null() {
        return Err(format!(
            "Chromium's sandbox could not be loaded from {}",
            library.display()
        ));
    }
    // SAFETY: a symbol of the library just loaded, named by a string that
    // ends with a zero.
    let initialize = unsafe { dlsym(handle, c"cef_sandbox_initialize".as_ptr()) };
    if initialize.is_null() {
        return Err(format!(
            "{} does not start the sandbox: no cef_sandbox_initialize",
            library.display()
        ));
    }
    // SAFETY: the function's type in CEF's `include/cef_sandbox_mac.h`.
    let initialize: unsafe extern "C" fn(
        std::ffi::c_int,
        *mut *mut std::ffi::c_char,
    ) -> *mut c_void = unsafe { std::mem::transmute(initialize) };
    // The sandbox reads the process's arguments, and is given them for the
    // life of the process.
    let args = Box::leak(Box::new(cef::args::Args::new()));
    let main = args.as_main_args();
    // SAFETY: the arguments of this process, as C has them, kept alive.
    let context = unsafe { initialize(main.argc, main.argv) };
    if context.is_null() {
        Err("Chromium's sandbox could not be started".to_owned())
    } else {
        // Its context is kept, never destroyed: the sandbox is for good.
        Ok(())
    }
}

/// Loads Chromium from the application's bundle. Nothing of CEF may be
/// called before. `helper` says the program is one of the engine's helper
/// processes, which sit deeper in the bundle than the application itself.
///
/// The framework stays loaded for the life of the process.
pub fn load_framework(helper: bool) -> Result<(), String> {
    let framework = frameworks(helper)?.join(FRAMEWORK);
    let path = CString::new(framework.as_os_str().as_bytes())
        .map_err(|_| format!("{} is no path to load from", framework.display()))?;
    // SAFETY: the pointer is to a string that ends with a zero and lives
    // until the call returns.
    let loaded = cef::load_library(Some(unsafe { &*path.as_ptr() })) == 1;
    if loaded {
        Ok(())
    } else {
        Err(format!(
            "Chromium could not be loaded from {}: the program must be started from its \
             application bundle",
            framework.display()
        ))
    }
}

/// Whether the application is in the middle of handling an event. Chromium
/// asks, to tell an event loop it runs inside another from the outermost.
static HANDLING_EVENT: AtomicBool = AtomicBool::new(false);

/// What the application's class did with an event before the engine put
/// itself in front of it.
static SEND_EVENT: OnceLock<Imp> = OnceLock::new();

/// Makes the application object one Chromium can run in.
///
/// Chromium requires of `NSApp` that it says whether it is handling an
/// event (`CefAppProtocol`). The application object is the UI toolkit's,
/// which knows nothing of that, so its class is taught it here: two methods
/// are added and `sendEvent:` is wrapped to keep the answer. Call once the
/// application object exists and the framework is loaded, before CEF starts.
pub fn prepare_application() {
    if SEND_EVENT.get().is_some() {
        return;
    }
    // SAFETY: the application object is live, its class is registered, the
    // functions given have the signatures their selectors and type strings
    // say, and the main thread is the only one that sends it events.
    unsafe {
        let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let Some(app) = app.as_ref() else { return };
        let class = std::ptr::from_ref(app.class()).cast_mut();

        let send_event = sel!(sendEvent:);
        let Some(method) = app.class().instance_method(send_event) else {
            return;
        };
        if SEND_EVENT.set(method.implementation()).is_err() {
            return;
        }
        let wrapped: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) = send_event_wrapped;
        // Replaces the class's own method, or overrides the one it inherits.
        ffi::class_replaceMethod(
            class,
            send_event,
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject), Imp>(
                wrapped,
            ),
            c"v@:@".as_ptr(),
        );

        let bool_encoding = match Bool::ENCODING {
            Encoding::Bool => "B",
            _ => "c",
        };
        let is_handling: extern "C-unwind" fn(&AnyObject, Sel) -> Bool = is_handling_send_event;
        let types = CString::new(format!("{bool_encoding}@:")).unwrap_or_default();
        ffi::class_addMethod(
            class,
            sel!(isHandlingSendEvent),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel) -> Bool, Imp>(is_handling),
            types.as_ptr(),
        );
        let set_handling: extern "C-unwind" fn(&AnyObject, Sel, Bool) = set_handling_send_event;
        let types = CString::new(format!("v@:{bool_encoding}")).unwrap_or_default();
        ffi::class_addMethod(
            class,
            sel!(setHandlingSendEvent:),
            std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, Bool), Imp>(set_handling),
            types.as_ptr(),
        );

        // The protocols exist once the framework is loaded.
        for name in [c"CrAppProtocol", c"CrAppControlProtocol", c"CefAppProtocol"] {
            if let Some(protocol) = AnyProtocol::get(name) {
                ffi::class_addProtocol(class, protocol);
            }
        }
    }
}

extern "C-unwind" fn send_event_wrapped(this: &AnyObject, selector: Sel, event: *mut AnyObject) {
    let Some(original) = SEND_EVENT.get() else {
        return;
    };
    let before = HANDLING_EVENT.swap(true, Ordering::Relaxed);
    // SAFETY: `original` is what the class answered `sendEvent:` with, which
    // has this signature, and it is called as the class would have been.
    unsafe {
        let original: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) =
            std::mem::transmute::<Imp, _>(*original);
        original(this, selector, event);
    }
    HANDLING_EVENT.store(before, Ordering::Relaxed);
}

extern "C-unwind" fn is_handling_send_event(_: &AnyObject, _: Sel) -> Bool {
    Bool::new(HANDLING_EVENT.load(Ordering::Relaxed))
}

extern "C-unwind" fn set_handling_send_event(_: &AnyObject, _: Sel, handling: Bool) {
    HANDLING_EVENT.store(handling.as_bool(), Ordering::Relaxed);
}

thread_local! {
    /// The holder of each page that is open or opening.
    static HOLDERS: RefCell<HashMap<PageId, Retained<AnyObject>>> = RefCell::default();
    /// The holders of pages whose place another page of the same name
    /// took while their browser was still closing. Each is kept until the
    /// browser's view is out of it: freed with it, the view would be freed
    /// before CEF is done with it.
    static RETIRED: RefCell<Vec<Retained<AnyObject>>> = RefCell::default();
}

/// The class of a page's holder: a view that keeps what is put in it as
/// large as itself. The toolkit sizes the holder; the browser's own view,
/// which Chromium adds to it, follows.
fn holder_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let name = c"NaviPageHolder";
        let Some(mut class) = ClassBuilder::new(name, class!(NSView)) else {
            // Registered already, by another copy of the engine in the process.
            return AnyClass::get(name).unwrap_or(class!(NSView));
        };
        // SAFETY: the functions have the signatures of their selectors.
        unsafe {
            class.add_method(
                sel!(resizeSubviewsWithOldSize:),
                holder_resized as extern "C" fn(_, _, _),
            );
            class.add_method(
                sel!(didAddSubview:),
                holder_filled as extern "C" fn(_, _, _),
            );
        }
        class.register()
    })
}

extern "C" fn holder_resized(this: &AnyObject, _: Sel, _before: NSSize) {
    fill(this);
}

extern "C" fn holder_filled(this: &AnyObject, _: Sel, _subview: *mut AnyObject) {
    fill(this);
}

/// Gives every view inside `holder` the whole of it.
fn fill(holder: &AnyObject) {
    // SAFETY: `holder` is a live view, and its subviews are views.
    unsafe {
        let bounds: NSRect = msg_send![holder, bounds];
        let inside: *mut AnyObject = msg_send![holder, subviews];
        let Some(inside) = inside.as_ref() else {
            return;
        };
        let count: usize = msg_send![inside, count];
        for index in 0..count {
            let view: *mut AnyObject = msg_send![inside, objectAtIndex: index];
            let _: () = msg_send![view, setFrame: bounds];
        }
    }
}

/// Makes the holder of a page that is about to open, in place of the one a
/// page of the same name had before.
pub fn page_opening(page: PageId) {
    // SAFETY: `new` on a view class gives a view, or nothing.
    let holder: Option<Retained<AnyObject>> = unsafe { msg_send![holder_class(), new] };
    let before = HOLDERS.with_borrow_mut(|holders| match holder {
        Some(holder) => holders.insert(page, holder),
        None => holders.remove(&page),
    });
    if let Some(before) = before {
        RETIRED.with_borrow_mut(|retired| retired.push(before));
        release_emptied();
    }
}

/// Lets go of the retired holders whose browser's view is out of them.
fn release_emptied() {
    let emptied: Vec<_> = RETIRED.with_borrow_mut(|retired| {
        let (emptied, kept) = std::mem::take(retired)
            .into_iter()
            .partition(|holder| is_empty(holder));
        *retired = kept;
        emptied
    });
    // Dropped out of the borrow: a view's going can call back in.
    drop(emptied);
}

/// Whether a view has no view inside it.
fn is_empty(view: &AnyObject) -> bool {
    // SAFETY: `view` is a live view; its subviews are an array.
    unsafe {
        let inside: *mut AnyObject = msg_send![view, subviews];
        match inside.as_ref() {
            Some(inside) => {
                let count: usize = msg_send![inside, count];
                count == 0
            }
            None => true,
        }
    }
}

/// The holder of a page, wherever it is.
fn holder_of(page: PageId) -> Option<NonNull<c_void>> {
    HOLDERS.with_borrow(|holders| {
        let holder = holders.get(&page)?;
        NonNull::new(Retained::as_ptr(holder).cast_mut().cast())
    })
}

/// The holder of a page, for the application to put in its window. `None`
/// for a page that is not open. A holder that is in a view still is in the
/// window that showed its page before the page moved: put in another
/// window then, it would be taken out of it as the first one lets go.
pub fn page_view(page: PageId) -> Option<crate::PageView> {
    HOLDERS.with_borrow(|holders| {
        let holder = holders.get(&page)?;
        // SAFETY: the holder is a live view.
        let superview: *mut AnyObject = unsafe { msg_send![&**holder, superview] };
        if !superview.is_null() {
            return Some(crate::PageView::Held);
        }
        NonNull::new(Retained::as_ptr(holder).cast_mut().cast()).map(crate::PageView::Free)
    })
}

/// Lets go of the holder of a page that is gone.
pub fn page_gone(page: PageId) {
    let gone = HOLDERS.with_borrow_mut(|holders| holders.remove(&page));
    drop(gone);
    release_emptied();
}

/// What CEF is told to make a page's browser in: its holder, all of it.
///
/// In Chrome's style, as on Windows, which is what runs extensions. The
/// CEF the engine is built with has to be the one patched for it (see ADR
/// 0006): CEF as it is published makes a page in a view the application
/// gives in Alloy's style whatever it is asked (CEF issue 3294).
pub fn page_window(_host: HostWindow, page: PageId) -> WindowInfo {
    let window = WindowInfo {
        runtime_style: RuntimeStyle::CHROME,
        ..Default::default()
    };
    let Some(holder) = holder_of(page) else {
        return window;
    };
    // SAFETY: the holder is a live view.
    let bounds: NSRect = unsafe { msg_send![holder.as_ptr().cast::<AnyObject>(), bounds] };
    window.set_as_child(
        holder.as_ptr(),
        &cef::Rect {
            x: 0,
            y: 0,
            width: bounds.size.width as i32,
            height: bounds.size.height as i32,
        },
    )
}

/// Hides the window that holds `window`, the view of a browser: one of
/// Chrome's own, never to be seen. It is also put out of every screen, for
/// Chrome may show it again before it is closed.
pub fn put_away(window: *mut c_void) {
    // SAFETY: `window` is null or the live view of a browser, and its
    // window is asked what a window answers.
    unsafe {
        let Some(view) = window.cast::<AnyObject>().as_ref() else {
            return;
        };
        let its_window: *mut AnyObject = msg_send![view, window];
        if let Some(its_window) = its_window.as_ref() {
            let _: () = msg_send![its_window, orderOut: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![its_window, setFrameOrigin: NSPoint::new(-32000., -32000.)];
        }
    }
}

thread_local! {
    /// The window of the popup of extensions of each host window: made the
    /// first time one opens there, and kept for the next.
    static POPUP_WINDOWS: RefCell<HashMap<HostWindow, Retained<AnyObject>>> =
        RefCell::new(HashMap::new());
}

/// A window without a frame that takes the keyboard, which one without a
/// title bar does not by itself: a popup has fields to type in.
fn popup_class() -> &'static AnyClass {
    static CLASS: OnceLock<&'static AnyClass> = OnceLock::new();
    CLASS.get_or_init(|| {
        let name = c"NaviPopupWindow";
        let Some(mut class) = ClassBuilder::new(name, class!(NSPanel)) else {
            // Registered already, by another copy of the engine in the process.
            return AnyClass::get(name).unwrap_or(class!(NSPanel));
        };
        // SAFETY: the function has the signature of its selector.
        unsafe {
            class.add_method(
                sel!(canBecomeKeyWindow),
                popup_takes_keys as extern "C" fn(_, _) -> _,
            );
        }
        class.register()
    })
}

extern "C" fn popup_takes_keys(_this: &AnyObject, _: Sel) -> Bool {
    Bool::YES
}

/// The window of the popup of `host`, made if it is not yet.
fn popup_of(host: HostWindow) -> Option<Retained<AnyObject>> {
    POPUP_WINDOWS.with_borrow_mut(|windows| {
        if let Some(window) = windows.get(&host) {
            return Some(window.clone());
        }
        let nowhere = NSRect::new(NSPoint::new(0., 0.), NSSize::new(1., 1.));
        // No frame (0), drawn in a buffer (2), made when it is first shown.
        // SAFETY: a window class is asked for a window, as AppKit has it.
        let window: Option<Retained<AnyObject>> = unsafe {
            let allocated: objc2::rc::Allocated<AnyObject> = msg_send![popup_class(), alloc];
            msg_send![
                allocated,
                initWithContentRect: nowhere,
                styleMask: 0usize,
                backing: 2usize,
                defer: true
            ]
        };
        let window = window?;
        // SAFETY: `window` is a live window; its content view is a view.
        unsafe {
            // Kept here: closing it is not letting go of it.
            let _: () = msg_send![&*window, setReleasedWhenClosed: false];
            // The popover the shell draws round it has the edge and the
            // shadow: AppKit's would be a dark edge over that light one.
            let _: () = msg_send![&*window, setHasShadow: false];
            // Clear where its rounded corners leave nothing.
            let _: () = msg_send![&*window, setOpaque: false];
            let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
            let _: () = msg_send![&*window, setBackgroundColor: clear];
            let content: *mut AnyObject = msg_send![&*window, contentView];
            if let Some(content) = content.as_ref() {
                let _: () = msg_send![content, setWantsLayer: true];
            }
        }
        windows.insert(host, window.clone());
        Some(window)
    })
}

/// What CEF is told to make the popup of an extension in: the view of a
/// window of its own, without a frame, that the host window owns, hidden
/// until it is placed, in Alloy's style.
///
/// A view of the host window would be under all the shell draws, and the
/// shell draws where a popup goes: under the address field, often over the
/// sidebar. A window the host owns is over it and goes where it goes. In
/// Chrome's style the popup would be a tab of a window of its own, and the
/// extension would take it for the tab it is to act on.
pub fn popup_window(host: HostWindow) -> Option<WindowInfo> {
    let window = popup_of(host)?;
    // SAFETY: `window` is a live window; its content view is a view.
    let content: *mut AnyObject = unsafe { msg_send![&*window, contentView] };
    let content = NonNull::new(content.cast::<c_void>())?;
    let info = WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        ..Default::default()
    };
    Some(info.set_as_child(
        content.as_ptr(),
        &cef::Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
    ))
}

/// Moves, shows, rounds or hides the window of an extension's popup, which
/// holds `window`, the view of its browser: `area` is in the view of
/// `host`, from its top left, in the pixels of the screen.
pub fn place_popup(
    window: *mut c_void,
    host: HostWindow,
    area: Option<(crate::Rect, crate::Corners)>,
) {
    // SAFETY: `window` is null or the live view of the popup's browser,
    // `host` is the live view of a window of the application, and each
    // object is asked what its class answers.
    unsafe {
        let Some(view) = window.cast::<AnyObject>().as_ref() else {
            return;
        };
        let popup: *mut AnyObject = msg_send![view, window];
        let Some(popup) = popup.as_ref() else {
            return;
        };
        let owner: *mut AnyObject = msg_send![popup, parentWindow];
        let Some((area, corners)) = area.filter(|(area, _)| area.width > 0 && area.height > 0)
        else {
            if let Some(owner) = owner.as_ref() {
                let _: () = msg_send![owner, removeChildWindow: popup];
            }
            let _: () = msg_send![popup, orderOut: std::ptr::null::<AnyObject>()];
            return;
        };
        let Some(host_view) = (host.0 as *mut AnyObject).as_ref() else {
            return;
        };
        let host_window: *mut AnyObject = msg_send![host_view, window];
        let Some(host_window) = host_window.as_ref() else {
            return;
        };
        // The area is in the pixels of the screen; AppKit counts in points,
        // and from the bottom of a view that is not flipped.
        let scale: f64 = msg_send![host_window, backingScaleFactor];
        let scale = scale.max(1.);
        let size = NSSize::new(
            f64::from(area.width) / scale,
            f64::from(area.height) / scale,
        );
        let bounds: NSRect = msg_send![host_view, bounds];
        let flipped: bool = msg_send![host_view, isFlipped];
        let top = f64::from(area.y) / scale;
        let in_view = NSRect::new(
            NSPoint::new(
                f64::from(area.x) / scale,
                if flipped {
                    top
                } else {
                    bounds.size.height - top - size.height
                },
            ),
            size,
        );
        let in_window: NSRect =
            msg_send![host_view, convertRect: in_view, toView: std::ptr::null::<AnyObject>()];
        let on_screen: NSRect = msg_send![host_window, convertRectToScreen: in_window];
        let _: () = msg_send![popup, setFrame: on_screen, display: true];
        let radius = [
            corners.top_left,
            corners.top_right,
            corners.bottom_right,
            corners.bottom_left,
        ]
        .into_iter()
        .max()
        .unwrap_or(0);
        let content: *mut AnyObject = msg_send![popup, contentView];
        if let Some(content) = content.as_ref() {
            // The page fills the window, whatever size the window had when
            // CEF put the page's view in it: the window is kept from one
            // popup to the next, and the view, made 1 by 1 and resized
            // with its margins kept, would keep those of the last popup's
            // size and stand short of the top and the right edges.
            let filled: NSRect = msg_send![content, bounds];
            let _: () = msg_send![view, setFrame: filled];
            let layer: *mut AnyObject = msg_send![content, layer];
            if let Some(layer) = layer.as_ref() {
                let _: () = msg_send![layer, setCornerRadius: f64::from(radius) / scale];
                let _: () = msg_send![layer, setMasksToBounds: radius > 0];
            }
        }
        // A window the host owns is over it and moves with it. Adding it
        // shows it, above the host (1).
        if !std::ptr::eq(owner, host_window) {
            if let Some(owner) = owner.as_ref() {
                let _: () = msg_send![owner, removeChildWindow: popup];
            }
            let _: () = msg_send![host_window, addChildWindow: popup, ordered: 1isize];
        }
    }
}

/// What CEF is told to make a hidden page of the engine's in, which no
/// one sees: a window of its own, which CEF makes and never shows.
pub fn hidden_window() -> WindowInfo {
    WindowInfo {
        runtime_style: RuntimeStyle::ALLOY,
        hidden: 1,
        bounds: cef::Rect {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
        },
        ..Default::default()
    }
}

/// What CEF is told to show a page's developer tools in: a window of their
/// own, which CEF makes.
pub fn tools_window() -> WindowInfo {
    WindowInfo {
        window_name: cef::CefString::from("Developer tools"),
        bounds: cef::Rect {
            x: 0,
            y: 0,
            width: 1100,
            height: 760,
        },
        ..Default::default()
    }
}

/// The view of a browser: null when it has none.
pub fn window_of(host: &BrowserHost) -> *mut c_void {
    host.window_handle()
}

/// The corners of a view's layer, as Core Animation names them. A view's
/// layer has its origin at the bottom left.
const BOTTOM_LEFT: usize = 1 << 0;
const BOTTOM_RIGHT: usize = 1 << 1;
const TOP_LEFT: usize = 1 << 2;
const TOP_RIGHT: usize = 1 << 3;

/// The toolkit places a page's holder, and the browser's view fills it:
/// what is left to do here is to round the holder's corners, which the
/// toolkit knows nothing of. A layer has one radius for the corners it
/// rounds: the largest asked for is the one, which is every one of them in
/// what the application asks.
pub fn place(window: *mut c_void, placement: &Placement) {
    let Placement::Shown { corners, .. } = placement else {
        return;
    };
    let rounded = [
        (corners.bottom_left, BOTTOM_LEFT),
        (corners.bottom_right, BOTTOM_RIGHT),
        (corners.top_left, TOP_LEFT),
        (corners.top_right, TOP_RIGHT),
    ];
    let radius = rounded.iter().map(|(radius, _)| *radius).max().unwrap_or(0);
    let which = rounded
        .iter()
        .filter(|(radius, _)| *radius > 0)
        .fold(0, |which, (_, corner)| which | corner);
    // SAFETY: `window` is the live view CEF made for a browser, its
    // superview is the page's holder, and each object is asked what its
    // class answers.
    unsafe {
        let Some(view) = window.cast::<AnyObject>().as_ref() else {
            return;
        };
        let holder: *mut AnyObject = msg_send![view, superview];
        let Some(holder) = holder.as_ref() else {
            return;
        };
        // The radius is in the pixels of the screen; a layer counts in points.
        let in_window: *mut AnyObject = msg_send![holder, window];
        let scale: f64 = match in_window.as_ref() {
            Some(in_window) => msg_send![in_window, backingScaleFactor],
            None => 1.,
        };
        let _: () = msg_send![holder, setWantsLayer: true];
        let layer: *mut AnyObject = msg_send![holder, layer];
        let Some(layer) = layer.as_ref() else {
            return;
        };
        let _: () = msg_send![layer, setCornerRadius: f64::from(radius) / scale.max(1.)];
        let _: () = msg_send![layer, setMaskedCorners: which];
        let _: () = msg_send![layer, setMasksToBounds: radius > 0];
    }
}

/// Takes a browser's view out of its holder, which is what lets CEF destroy
/// the browser: the view tells it so as it goes.
pub fn destroy(window: *mut c_void) {
    // SAFETY: `window` is the view CEF made for a browser that is closing,
    // which stays alive until it is taken out of its holder here.
    unsafe {
        if let Some(view) = window.cast::<AnyObject>().as_ref() {
            let _: () = msg_send![view, removeFromSuperview];
        }
    }
    release_emptied();
}

/// The application takes the keyboard back by focusing something of its own
/// in its toolkit, which then moves it from the page's view: nothing is
/// left to do here.
pub fn focus(_host: HostWindow) {}

/// Whether a host window is the one the keyboard goes to. Giving the
/// keyboard to a page here does not bring its window forward, so any is.
pub fn in_front(_host: HostWindow) -> bool {
    true
}

/// Whether a page's view can go from one host window to another. Here the
/// application puts each page's holder in its window itself: the window
/// it leaves lets go of it, and the one it goes to puts it in.
pub const PAGES_MOVE: bool = true;

/// The application moves the holder of a page from window to window: see
/// [`page_view`].
pub fn adopt(_window: *mut c_void, _host: HostWindow) {}
