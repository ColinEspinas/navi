//! A context menu shown by the system, where the system has menus of its
//! own that people expect: on macOS.
//!
//! The shell decides what a menu holds, as everywhere, and hands it over
//! here in place of drawing it. The system then shows it, follows the
//! pointer and the keys in it, and what the user chose comes back. On other
//! systems there is nothing to hand it to, and the shell draws its own.

use futures::channel::oneshot;
use gpui::{Pixels, Point, Window};

/// One line of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub label: String,
    /// It can be chosen now.
    pub enabled: bool,
    /// It is the chosen one of a set: the system marks it.
    pub chosen: bool,
}

/// Whether the system shows context menus for the shell.
pub fn available() -> bool {
    cfg!(target_os = "macos")
}

/// Shows a menu of `groups` of entries at `at` in the window, a line
/// between two groups. What comes back, once the menu is gone, is the entry
/// the user chose, counted through the groups, or `None` when they chose
/// none.
///
/// `None` at once where the system shows no menus for the shell, and for a
/// window it cannot show one in.
pub fn pop_up(
    window: &Window,
    at: Point<Pixels>,
    groups: Vec<Vec<Entry>>,
) -> Option<oneshot::Receiver<Option<usize>>> {
    #[cfg(target_os = "macos")]
    {
        mac::pop_up(window, at, groups)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, at, groups);
        None
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Entry;
    use futures::channel::oneshot;
    use gpui::{Pixels, Point, Window};
    use objc2::{
        class, msg_send,
        rc::{Allocated, Retained},
        runtime::{AnyClass, AnyObject, ClassBuilder, Sel},
        sel,
    };
    use objc2_foundation::{NSPoint, NSRect, NSString};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::{
        cell::{Cell, RefCell},
        sync::OnceLock,
    };

    /// A menu waiting to be shown.
    struct Asked {
        /// The window's view.
        view: *mut AnyObject,
        at: (f64, f64),
        groups: Vec<Vec<Entry>>,
        chosen: oneshot::Sender<Option<usize>>,
    }

    thread_local! {
        /// The menu to show next: one at a time, as the user asks for them.
        static ASKED: RefCell<Option<Asked>> = const { RefCell::new(None) };
        /// What was chosen in the menu being shown.
        static CHOSEN: Cell<Option<usize>> = const { Cell::new(None) };
    }

    pub fn pop_up(
        window: &Window,
        at: Point<Pixels>,
        groups: Vec<Vec<Entry>>,
    ) -> Option<oneshot::Receiver<Option<usize>>> {
        // The handle of the system's, not the toolkit's own of that name.
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        let (chosen, answer) = oneshot::channel();
        ASKED.set(Some(Asked {
            view: handle.ns_view.as_ptr().cast(),
            at: (f64::from(f32::from(at.x)), f64::from(f32::from(at.y))),
            groups,
            chosen,
        }));
        // The menu runs a loop of its own until it is gone. It is started
        // by the system's loop, a moment from now, and not from here: this
        // is inside the toolkit's work, which must not be held up, and
        // whose own tasks could not run under the menu otherwise.
        // SAFETY: the target is a live object that answers `show:`.
        unsafe {
            let _: () = msg_send![
                target(),
                performSelector: sel!(show:),
                withObject: std::ptr::null::<AnyObject>(),
                afterDelay: 0.0f64,
            ];
        }
        Some(answer)
    }

    /// The object the system calls back: to show the menu, and with the
    /// line that was chosen in it. One for the life of the program.
    fn target() -> &'static AnyObject {
        struct Target(Retained<AnyObject>);
        // SAFETY: the object has no state and is only used on the main
        // thread, where the system calls it.
        unsafe impl Send for Target {}
        unsafe impl Sync for Target {}
        static TARGET: OnceLock<Target> = OnceLock::new();
        let target = TARGET.get_or_init(|| {
            // SAFETY: `new` on a class of objects gives an object.
            Target(unsafe { msg_send![target_class(), new] })
        });
        &target.0
    }

    fn target_class() -> &'static AnyClass {
        let name = c"NaviMenuTarget";
        let Some(mut class) = ClassBuilder::new(name, class!(NSObject)) else {
            return AnyClass::get(name).unwrap_or(class!(NSObject));
        };
        // SAFETY: the functions have the signatures of their selectors.
        unsafe {
            class.add_method(sel!(show:), show as extern "C" fn(_, _, _));
            class.add_method(sel!(chose:), chose as extern "C" fn(_, _, _));
        }
        class.register()
    }

    /// Shows the menu that waits, and says what was chosen once it is gone.
    extern "C" fn show(this: &AnyObject, _: Sel, _: *mut AnyObject) {
        let Some(asked) = ASKED.take() else {
            return;
        };
        CHOSEN.set(None);
        // SAFETY: the view is the window's, alive while its window shows;
        // every object is asked what its class answers; and the menu is
        // kept until the call that shows it returns.
        unsafe {
            let menu: Retained<AnyObject> = msg_send![class!(NSMenu), new];
            // The shell says what can be chosen, not the system.
            let _: () = msg_send![&*menu, setAutoenablesItems: false];
            let no_key = NSString::new();
            let mut line = 0isize;
            for (group, entries) in asked.groups.iter().enumerate() {
                if group > 0 {
                    let rule: Retained<AnyObject> = msg_send![class!(NSMenuItem), separatorItem];
                    let _: () = msg_send![&*menu, addItem: &*rule];
                }
                for entry in entries {
                    let title = NSString::from_str(&entry.label);
                    let item: Allocated<AnyObject> = msg_send![class!(NSMenuItem), alloc];
                    let item: Retained<AnyObject> = msg_send![
                        item,
                        initWithTitle: &*title,
                        action: sel!(chose:),
                        keyEquivalent: &*no_key,
                    ];
                    let _: () = msg_send![&*item, setTarget: this];
                    let _: () = msg_send![&*item, setTag: line];
                    let _: () = msg_send![&*item, setEnabled: entry.enabled];
                    // NSControlStateValueOn: the system's check mark.
                    if entry.chosen {
                        let _: () = msg_send![&*item, setState: 1_isize];
                    }
                    let _: () = msg_send![&*menu, addItem: &*item];
                    line += 1;
                }
            }
            // The shell counts from the top of the window; the view, as the
            // system has it, from the bottom.
            let Some(view) = asked.view.as_ref() else {
                let _ = asked.chosen.send(None);
                return;
            };
            let bounds: NSRect = msg_send![view, bounds];
            let at = NSPoint::new(asked.at.0, bounds.size.height - asked.at.1);
            let _: bool = msg_send![
                &*menu,
                popUpMenuPositioningItem: std::ptr::null::<AnyObject>(),
                atLocation: at,
                inView: view,
            ];
        }
        // Nobody waits any more when the window went meanwhile.
        let _ = asked.chosen.send(CHOSEN.take());
    }

    /// A line of the menu was chosen: the system says so before the call
    /// that shows the menu returns.
    extern "C" fn chose(_: &AnyObject, _: Sel, item: *mut AnyObject) {
        // SAFETY: the sender is the menu's item, alive during the call.
        let line: isize = unsafe {
            match item.as_ref() {
                Some(item) => msg_send![item, tag],
                None => return,
            }
        };
        CHOSEN.set(usize::try_from(line).ok());
    }
}
