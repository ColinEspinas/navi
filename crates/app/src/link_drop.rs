//! Links dragged onto a window from elsewhere: from a page, or from
//! another program. Dropped on the tabs, each opens in a new tab where it
//! was let go.
//!
//! The system tells the window of what is dragged over it, and the window
//! takes it in place of the UI toolkit, which only knows of files and would
//! follow every move of a drag it can do nothing with. The window then
//! takes links, and files, which open as pages; nothing else. What it
//! hears is passed on as [`LinkDrag`]s, which the shell follows: it has the
//! tabs show where the links would land.
//!
//! Whether they land, and where, is found as the system asks, from where
//! the lists of tabs were last drawn ([`keep_list`]): the system answers the
//! pointer at once, and on Windows the window is not drawn while a drag
//! from one of its own pages lasts. Each window has its own lists, and its
//! own drags: they are kept by the window the system names.

use crate::tab_drag::Slots;
use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use gpui::{Pixels, Point, Window, point, px};
use raw_window_handle::HasWindowHandle;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

/// A window, as the system names it.
type WindowKey = usize;

/// What happens to links dragged over the window. Points are in the
/// window, as its elements are placed.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkDrag {
    /// Links are over the window, at this point.
    Over(Point<Pixels>),
    /// They left it, or the drag ended elsewhere.
    Left,
    /// They were let go on the tabs: the addresses of the links, or the
    /// paths of the files, and the position among the tabs the first is to
    /// open at.
    Dropped { links: Vec<String>, position: usize },
}

/// Links dragged over the window, as a list of tabs is told of them.
#[derive(Clone, Debug)]
pub struct LinksOver {
    /// Where the pointer is.
    pub pointer: Point<Pixels>,
    /// Tells one drag from the next.
    pub drag: u64,
}

thread_local! {
    /// Where what the system tells of each window is passed on to.
    static SENDERS: RefCell<HashMap<WindowKey, UnboundedSender<LinkDrag>>> =
        RefCell::new(HashMap::new());
    /// The lists of tabs drawn in the last frame of each window.
    static LISTS: RefCell<HashMap<WindowKey, Vec<Slots>>> = RefCell::new(HashMap::new());
    /// The window being drawn: the lists drawn are its.
    static DRAWING: Cell<Option<WindowKey>> = const { Cell::new(None) };
}

/// Has the window take the links dragged over it, and tells what happens
/// to them. `None` where the system cannot be asked, or the window is not
/// one of its own.
pub fn listen(window: &Window) -> Option<UnboundedReceiver<LinkDrag>> {
    let handle = HasWindowHandle::window_handle(window).ok()?;
    let (sender, receiver) = mpsc::unbounded();
    let key = platform::listen(handle.as_raw())?;
    SENDERS.with_borrow_mut(|senders| senders.insert(key, sender));
    Some(receiver)
}

/// Forgets the lists of tabs the window drew before: to be called as the
/// window starts to draw, before its lists say where they are.
pub fn forget_lists(window: &Window) {
    let key = HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|handle| platform::key_of(handle.as_raw()));
    DRAWING.set(key);
    if let Some(key) = key {
        LISTS.with_borrow_mut(|lists| lists.entry(key).or_default().clear());
    }
}

/// Forgets all that is kept of the window: it closed.
pub fn forget_window(window: &Window) {
    let key = HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|handle| platform::key_of(handle.as_raw()));
    if let Some(key) = key {
        LISTS.with_borrow_mut(|lists| lists.remove(&key));
        SENDERS.with_borrow_mut(|senders| senders.remove(&key));
    }
}

/// Says where a list of tabs is, as the window drawing it draws it.
pub fn keep_list(slots: &Slots) {
    if let Some(key) = DRAWING.get() {
        LISTS.with_borrow_mut(|lists| lists.entry(key).or_default().push(slots.clone()));
    }
}

/// The position among the tabs of `window` that links let go at `pointer`
/// open at. None where they would not land.
fn landing(window: WindowKey, pointer: Point<Pixels>) -> Option<usize> {
    LISTS.with_borrow(|lists| {
        lists
            .get(&window)?
            .iter()
            .find_map(|slots| slots.link_landing(pointer))
            .map(|landing| landing.position)
    })
}

/// The position among the tabs of `window` that what is let go at
/// `pointer` opens at, as links would: a tab carried in from another
/// window. None where it would not land among them.
pub fn landing_here(window: &Window, pointer: Point<Pixels>) -> Option<usize> {
    let key = HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|handle| platform::key_of(handle.as_raw()))?;
    landing(key, pointer)
}

fn tell(window: WindowKey, drag: LinkDrag) {
    SENDERS.with_borrow(|senders| {
        if let Some(sender) = senders.get(&window) {
            let _ = sender.unbounded_send(drag);
        }
    });
}

fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

#[cfg(windows)]
mod platform {
    use super::{LinkDrag, WindowKey, at, landing, tell};
    use raw_window_handle::RawWindowHandle;
    use std::{cell::Cell, ffi::c_void};
    use windows::{
        Win32::{
            Foundation::{HWND, POINT, POINTL},
            Graphics::Gdi::ScreenToClient,
            System::{
                Com::{
                    CLSCTX_INPROC_SERVER, CoCreateInstance, DVASPECT_CONTENT, FORMATETC,
                    IDataObject, TYMED_HGLOBAL,
                },
                DataExchange::RegisterClipboardFormatW,
                Memory::{GlobalLock, GlobalSize, GlobalUnlock},
                Ole::{
                    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_NONE, IDropTarget,
                    IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
                },
                SystemServices::MODIFIERKEYS_FLAGS,
            },
            UI::{
                HiDpi::GetDpiForWindow,
                Shell::{CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper},
            },
        },
        core::{Ref, Result, implement, w},
    };

    /// The window `handle` names, as this module keeps it.
    pub fn key_of(handle: RawWindowHandle) -> Option<WindowKey> {
        let RawWindowHandle::Win32(handle) = handle else {
            return None;
        };
        Some(handle.hwnd.get() as WindowKey)
    }

    pub fn listen(handle: RawWindowHandle) -> Option<WindowKey> {
        let key = key_of(handle)?;
        let window = HWND(key as *mut c_void);
        // SAFETY: OLE was started by the toolkit on this thread, which owns
        // the window; the helper is optional.
        unsafe {
            let helper: Option<IDropTargetHelper> =
                CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
            let target: IDropTarget = LinkTarget {
                window,
                helper,
                links: Cell::new(false),
            }
            .into();
            // The toolkit's target goes: this one takes its place.
            let _ = RevokeDragDrop(window);
            match RegisterDragDrop(window, &target) {
                Ok(()) => {
                    log::debug!("the window takes links dragged onto it");
                    Some(key)
                }
                Err(error) => {
                    log::warn!("links dragged onto the window cannot be taken: {error}");
                    None
                }
            }
        }
    }

    #[implement(IDropTarget)]
    struct LinkTarget {
        window: HWND,
        /// Draws what the program the drag comes from gave to show of it.
        helper: Option<IDropTargetHelper>,
        /// Whether what is dragged has links.
        links: Cell<bool>,
    }

    impl LinkTarget {
        /// The window, as this module keeps it.
        fn key(&self) -> WindowKey {
            self.window.0 as WindowKey
        }

        /// Where the pointer is in the window, as its elements are placed.
        fn in_window(&self, on_screen: &POINTL) -> gpui::Point<gpui::Pixels> {
            let mut point = POINT {
                x: on_screen.x,
                y: on_screen.y,
            };
            // SAFETY: the window is this target's, and lives while it does.
            let scale = unsafe {
                let _ = ScreenToClient(self.window, &mut point);
                GetDpiForWindow(self.window) as f32 / 96.
            };
            let scale = if scale > 0. { scale } else { 1. };
            at(point.x as f32 / scale, point.y as f32 / scale)
        }

        /// What the system shows of links over `point`: a copy where they
        /// would land, nothing elsewhere.
        fn effect(&self, point: &POINTL) -> DROPEFFECT {
            if self.links.get() && landing(self.key(), self.in_window(point)).is_some() {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_NONE
            }
        }
    }

    #[allow(non_snake_case)]
    impl IDropTarget_Impl for LinkTarget_Impl {
        fn DragEnter(
            &self,
            data: Ref<IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            point: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            let data = data.ok()?;
            let links = links_in(data);
            log::debug!("{} links dragged onto the window", links.len());
            self.links.set(!links.is_empty());
            // SAFETY: the system gives a place for the answer.
            unsafe { *effect = self.effect(point) };
            if let Some(helper) = &self.helper {
                let on_screen = POINT {
                    x: point.x,
                    y: point.y,
                };
                // SAFETY: as the system asks of a target that has a helper.
                unsafe {
                    let _ = helper.DragEnter(self.window, data, &on_screen, *effect);
                }
            }
            if self.links.get() {
                tell(self.key(), LinkDrag::Over(self.in_window(point)));
            }
            Ok(())
        }

        fn DragOver(
            &self,
            _keys: MODIFIERKEYS_FLAGS,
            point: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            if self.links.get() {
                tell(self.key(), LinkDrag::Over(self.in_window(point)));
            }
            // SAFETY: as above.
            unsafe { *effect = self.effect(point) };
            if let Some(helper) = &self.helper {
                let on_screen = POINT {
                    x: point.x,
                    y: point.y,
                };
                // SAFETY: as above.
                unsafe {
                    let _ = helper.DragOver(&on_screen, *effect);
                }
            }
            Ok(())
        }

        fn DragLeave(&self) -> Result<()> {
            if let Some(helper) = &self.helper {
                // SAFETY: as above.
                unsafe {
                    let _ = helper.DragLeave();
                }
            }
            if self.links.replace(false) {
                tell(self.key(), LinkDrag::Left);
            }
            Ok(())
        }

        fn Drop(
            &self,
            data: Ref<IDataObject>,
            _keys: MODIFIERKEYS_FLAGS,
            point: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            let data = data.ok()?;
            let position = landing(self.key(), self.in_window(point)).filter(|_| self.links.get());
            // SAFETY: as above.
            unsafe { *effect = self.effect(point) };
            if let Some(helper) = &self.helper {
                let on_screen = POINT {
                    x: point.x,
                    y: point.y,
                };
                // SAFETY: as above.
                unsafe {
                    let _ = helper.Drop(data, &on_screen, *effect);
                }
            }
            if self.links.replace(false) {
                let links = links_in(data);
                match position {
                    Some(position) if !links.is_empty() => {
                        tell(self.key(), LinkDrag::Dropped { links, position })
                    }
                    _ => tell(self.key(), LinkDrag::Left),
                }
            }
            Ok(())
        }
    }

    /// The links `data` carries: the address of a link, or the paths of
    /// files.
    fn links_in(data: &IDataObject) -> Vec<String> {
        // SAFETY: the name is a nul-ended text.
        let url = unsafe { RegisterClipboardFormatW(w!("UniformResourceLocatorW")) };
        if let Some(link) = u16::try_from(url).ok().and_then(|url| text_of(data, url)) {
            let link = link.trim().to_string();
            if !link.is_empty() {
                return vec![link];
            }
        }
        files_of(data)
    }

    fn format(format: u16) -> FORMATETC {
        FORMATETC {
            cfFormat: format,
            ptd: std::ptr::null_mut(),
            dwAspect: DVASPECT_CONTENT.0,
            lindex: -1,
            tymed: TYMED_HGLOBAL.0 as u32,
        }
    }

    /// The text of the kind `kind` that `data` carries, if any.
    fn text_of(data: &IDataObject, kind: u16) -> Option<String> {
        // SAFETY: the memory is locked while it is read, and within its size;
        // the medium is released once read.
        unsafe {
            let mut medium = data.GetData(&format(kind)).ok()?;
            let memory = medium.u.hGlobal;
            let start = GlobalLock(memory) as *const u16;
            let text = (!start.is_null()).then(|| {
                let units = GlobalSize(memory) / 2;
                let all = std::slice::from_raw_parts(start, units);
                let length = all.iter().position(|&unit| unit == 0).unwrap_or(units);
                String::from_utf16_lossy(&all[..length])
            });
            let _ = GlobalUnlock(memory);
            ReleaseStgMedium(&mut medium);
            text
        }
    }

    /// The paths of the files `data` carries.
    fn files_of(data: &IDataObject) -> Vec<String> {
        // SAFETY: the drop's files are read while the medium is held, each
        // into a buffer as long as the system says; the medium is released.
        unsafe {
            let Ok(mut medium) = data.GetData(&format(CF_HDROP.0)) else {
                return Vec::new();
            };
            let drop = HDROP(medium.u.hGlobal.0);
            let count = DragQueryFileW(drop, u32::MAX, None);
            let mut files = Vec::new();
            for index in 0..count {
                let length = DragQueryFileW(drop, index, None) as usize;
                let mut name = vec![0u16; length + 1];
                let written = DragQueryFileW(drop, index, Some(&mut name)) as usize;
                files.push(String::from_utf16_lossy(&name[..written]));
            }
            ReleaseStgMedium(&mut medium);
            files
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{LinkDrag, WindowKey, at, landing, tell};
    use objc2::{
        class, ffi, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSString};
    use raw_window_handle::RawWindowHandle;
    use std::cell::Cell;

    thread_local! {
        /// Whether what is dragged over the window has links: read once, as
        /// it comes in.
        static LINKS: Cell<bool> = const { Cell::new(false) };
    }

    /// What the system is told of a drag: nothing to be done, or a copy.
    const NONE: usize = 0;
    const COPY: usize = 1;

    /// The window `handle` names, as this module keeps it: its NSWindow.
    pub fn key_of(handle: RawWindowHandle) -> Option<WindowKey> {
        let RawWindowHandle::AppKit(handle) = handle else {
            return None;
        };
        // SAFETY: the view is the window's, live on this thread.
        let window: *mut AnyObject = unsafe {
            let view = handle.ns_view.as_ptr().cast::<AnyObject>();
            msg_send![view, window]
        };
        (!window.is_null()).then_some(window as WindowKey)
    }

    /// The window a drag is told to, as this module keeps it.
    fn key(window: &AnyObject) -> WindowKey {
        std::ptr::from_ref(window) as WindowKey
    }

    pub fn listen(handle: RawWindowHandle) -> Option<WindowKey> {
        let key = key_of(handle)?;
        let RawWindowHandle::AppKit(handle) = handle else {
            return None;
        };
        // SAFETY: the view is the window's, live on this thread; the
        // methods given have the signatures their selectors say, and take
        // the place of the toolkit's for its windows.
        unsafe {
            let view = handle.ns_view.as_ptr().cast::<AnyObject>();
            let window: *mut AnyObject = msg_send![view, window];
            let window = window.as_ref()?;
            let class = std::ptr::from_ref(window.class()).cast_mut();
            let replace = |selector: Sel, method: Imp, types: &std::ffi::CStr| {
                ffi::class_replaceMethod(class, selector, method, types.as_ptr());
            };
            type Answer = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize;
            type Told = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject);
            type Done = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Bool;
            let answer = |method: Answer| std::mem::transmute::<Answer, Imp>(method);
            let told = |method: Told| std::mem::transmute::<Told, Imp>(method);
            let done = |method: Done| std::mem::transmute::<Done, Imp>(method);
            replace(sel!(draggingEntered:), answer(dragging_entered), c"Q@:@");
            replace(sel!(draggingUpdated:), answer(dragging_updated), c"Q@:@");
            replace(sel!(draggingExited:), told(dragging_exited), c"v@:@");
            replace(sel!(performDragOperation:), done(perform_drag), c"B@:@");
            replace(sel!(concludeDragOperation:), told(dragging_exited), c"v@:@");
            let types = NSArray::from_retained_slice(&[
                NSString::from_str("public.url"),
                NSString::from_str("public.file-url"),
            ]);
            let _: () = msg_send![window, registerForDraggedTypes: &*types];
        }
        Some(key)
    }

    /// Where a drag is in its window, as the window's elements are placed:
    /// from its top left.
    fn position(window: &AnyObject, info: *mut AnyObject) -> gpui::Point<gpui::Pixels> {
        // SAFETY: `info` is the system's account of the drag, and the window
        // has a content view.
        unsafe {
            let location: NSPoint = msg_send![info, draggingLocation];
            let content: *mut AnyObject = msg_send![window, contentView];
            let height = match content.as_ref() {
                Some(content) => {
                    let frame: NSRect = msg_send![content, frame];
                    frame.size.height
                }
                None => 0.,
            };
            at(location.x as f32, (height - location.y) as f32)
        }
    }

    /// The addresses of the links, or files, that a drag carries.
    fn links_in(info: *mut AnyObject) -> Vec<String> {
        // SAFETY: the pasteboard is the drag's; what it reads are URLs.
        unsafe {
            let pasteboard: *mut AnyObject = msg_send![info, draggingPasteboard];
            let Some(pasteboard) = pasteboard.as_ref() else {
                return Vec::new();
            };
            let classes = NSArray::from_slice(&[class!(NSURL)]);
            let urls: Option<Retained<NSArray<AnyObject>>> = msg_send![pasteboard, readObjectsForClasses: &*classes, options: std::ptr::null::<AnyObject>()];
            let Some(urls) = urls else {
                return Vec::new();
            };
            urls.iter()
                .filter_map(|url| {
                    let text: Option<Retained<NSString>> = msg_send![&*url, absoluteString];
                    text.map(|text| text.to_string())
                })
                .collect()
        }
    }

    extern "C-unwind" fn dragging_entered(
        this: &AnyObject,
        selector: Sel,
        info: *mut AnyObject,
    ) -> usize {
        LINKS.set(!links_in(info).is_empty());
        dragging_updated(this, selector, info)
    }

    extern "C-unwind" fn dragging_updated(this: &AnyObject, _: Sel, info: *mut AnyObject) -> usize {
        if !LINKS.get() {
            return NONE;
        }
        let pointer = position(this, info);
        tell(key(this), LinkDrag::Over(pointer));
        if landing(key(this), pointer).is_some() {
            COPY
        } else {
            NONE
        }
    }

    extern "C-unwind" fn dragging_exited(this: &AnyObject, _: Sel, _: *mut AnyObject) {
        if LINKS.replace(false) {
            tell(key(this), LinkDrag::Left);
        }
    }

    extern "C-unwind" fn perform_drag(this: &AnyObject, _: Sel, info: *mut AnyObject) -> Bool {
        let links = if LINKS.replace(false) {
            links_in(info)
        } else {
            Vec::new()
        };
        match landing(key(this), position(this, info)) {
            Some(position) if !links.is_empty() => {
                tell(key(this), LinkDrag::Dropped { links, position });
                Bool::YES
            }
            _ => {
                tell(key(this), LinkDrag::Left);
                Bool::NO
            }
        }
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::WindowKey;

    pub fn key_of(_: raw_window_handle::RawWindowHandle) -> Option<WindowKey> {
        None
    }

    pub fn listen(_: raw_window_handle::RawWindowHandle) -> Option<WindowKey> {
        None
    }
}
