//! Quitting asked by the system: on macOS, "Quit" in the menu of the icon in
//! the Dock, another program that asks it, logging out, restarting and
//! shutting down.
//!
//! None of these goes through the menu bar: the system sends the application
//! object `terminate:`, which ends the process there and then. The pages
//! would not be asked, nothing would be cleared that the settings have
//! cleared at quit, and the engine would not be shut down. As Chrome does,
//! `terminate:` is taken here instead, and asks for what "Quit" in the menu
//! bar does; the process ends by itself once the last window has closed. A
//! user who would rather stay on a page stays, and the system, which waits on
//! the process to end, gives up logging out.
//!
//! Other systems have nothing of the kind to take.

use futures::channel::mpsc::{UnboundedReceiver, unbounded};

/// Has the system ask through what is given back, from now on, in place of
/// ending the process. To be called once the browser runs, which has to
/// listen: before, `terminate:` ends a browser that could not start.
pub fn take() -> UnboundedReceiver<()> {
    let (ask, asked) = unbounded();
    #[cfg(target_os = "macos")]
    mac::take(ask);
    #[cfg(not(target_os = "macos"))]
    drop(ask);
    asked
}

#[cfg(target_os = "macos")]
mod mac {
    use futures::channel::mpsc::UnboundedSender;
    use objc2::{
        class, ffi, msg_send,
        runtime::{AnyObject, Imp, Sel},
        sel,
    };
    use std::sync::OnceLock;

    /// Who is told that the system asks to quit.
    static ASK: OnceLock<UnboundedSender<()>> = OnceLock::new();

    /// What the application's class did with `terminate:`.
    static TERMINATE: OnceLock<Imp> = OnceLock::new();

    pub fn take(ask: UnboundedSender<()>) {
        if ASK.set(ask).is_err() {
            return;
        }
        // SAFETY: the application object is live and its class registered;
        // the function has the signature its selector and its types say, and
        // the main thread, this one, is the only one that sends it messages.
        unsafe {
            let app: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
            let Some(app) = app.as_ref() else { return };
            let terminate = sel!(terminate:);
            let Some(method) = app.class().instance_method(terminate) else {
                return;
            };
            if TERMINATE.set(method.implementation()).is_err() {
                return;
            }
            let taken: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) = terminate_taken;
            // Overrides the method the toolkit's class inherits.
            ffi::class_replaceMethod(
                std::ptr::from_ref(app.class()).cast_mut(),
                terminate,
                std::mem::transmute::<extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject), Imp>(
                    taken,
                ),
                c"v@:@".as_ptr(),
            );
        }
    }

    extern "C-unwind" fn terminate_taken(this: &AnyObject, selector: Sel, sender: *mut AnyObject) {
        // The browser hears of it from its own loop, once the system is
        // done asking.
        if ASK.get().is_some_and(|ask| ask.unbounded_send(()).is_ok()) {
            log::info!("the system asks the browser to quit");
            return;
        }
        // Nobody listens any longer: the process ends as it would have.
        let Some(original) = TERMINATE.get() else {
            return;
        };
        // SAFETY: what the class answered `terminate:` with has this
        // signature, and it is called as the class would have been.
        unsafe {
            let original: extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) =
                std::mem::transmute::<Imp, _>(*original);
            original(this, selector, sender);
        }
    }
}
