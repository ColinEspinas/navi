//! Links and images dragged onto a window from elsewhere: from a page, or
//! from another program. Links dropped on the tabs each open in a new tab
//! where they were let go. An image dropped on a field the user searches in
//! is searched with: see [`ImageZone`].
//!
//! The system tells the window of what is dragged over it, and the window
//! takes it in place of the UI toolkit, which only knows of files and would
//! follow every move of a drag it can do nothing with. The window then
//! takes links, files, which open as pages, and images; nothing else. What it
//! hears is passed on as [`LinkDrag`]s, which the shell follows: it has the
//! tabs show where the links would land.
//!
//! Whether they land, and where, is found as the system asks, from where
//! the lists of tabs were last drawn ([`keep_list`]): the system answers the
//! pointer at once, and on Windows the window is not drawn while a drag
//! from one of its own pages lasts. Each window has its own lists, and its
//! own drags: they are kept by the window the system names.

use crate::{pictures::Given, tab_drag::Slots};
use futures::channel::mpsc::{self, UnboundedReceiver, UnboundedSender};
use gpui::{Bounds, IntoElement, Pixels, Point, Styled as _, Window, canvas, point, px};
use raw_window_handle::HasWindowHandle;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

/// A window, as the system names it.
type WindowKey = usize;

/// A field an image is searched with when it is let go on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageZone {
    /// The field of the command bar, over all else while it is open.
    Bar,
    /// The field of the new tab page.
    NewTab,
    /// The address field.
    Address,
}

/// What happens to links and images dragged over the window. Points are in the
/// window, as its elements are placed.
#[derive(Clone, PartialEq)]
pub enum LinkDrag {
    /// Links, an image, or an image that is a link too are over the window,
    /// at this point.
    Over {
        pointer: Point<Pixels>,
        links: bool,
        /// The field the image would be searched with in, let go here.
        image: Option<ImageZone>,
    },
    /// They left it, or the drag ended elsewhere.
    Left,
    /// They were let go on the tabs: the addresses of the links, or the
    /// paths of the files, and the position among the tabs the first is to
    /// open at.
    Dropped { links: Vec<String>, position: usize },
    /// An image was let go on a field, or a file that says it is one;
    /// `ours` when it was dragged out of a page of the browser.
    ImageDropped { image: Given, ours: bool },
}

/// Links dragged over the window, as a list of tabs is told of them.
#[derive(Clone, Debug)]
pub struct LinksOver {
    /// Where the pointer is.
    pub pointer: Point<Pixels>,
    /// Tells one drag from the next.
    pub drag: u64,
}

/// The fields that take an image, and where they are.
type Zones = Vec<(ImageZone, Bounds<Pixels>)>;

thread_local! {
    /// Where what the system tells of each window is passed on to.
    static SENDERS: RefCell<HashMap<WindowKey, UnboundedSender<LinkDrag>>> =
        RefCell::new(HashMap::new());
    /// The lists of tabs drawn in the last frame of each window.
    static LISTS: RefCell<HashMap<WindowKey, Vec<Slots>>> = RefCell::new(HashMap::new());
    /// The fields that take an image drawn in the last frame of each window.
    static ZONES: RefCell<HashMap<WindowKey, Zones>> =
        RefCell::new(HashMap::new());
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
        ZONES.with_borrow_mut(|zones| zones.entry(key).or_default().clear());
    }
}

/// Has the window take what is dragged over its pages too, or leave it to
/// them, as they do otherwise. To be asked for while the command bar is open:
/// it lies over a page, which would open the image dropped on the bar.
pub fn cover_pages(window: &Window, covered: bool) {
    if let Ok(handle) = HasWindowHandle::window_handle(window) {
        platform::cover_pages(handle.as_raw(), covered);
    }
}

/// Forgets all that is kept of the window: it closed.
pub fn forget_window(window: &Window) {
    cover_pages(window, false);
    let key = HasWindowHandle::window_handle(window)
        .ok()
        .and_then(|handle| platform::key_of(handle.as_raw()));
    if let Some(key) = key {
        LISTS.with_borrow_mut(|lists| lists.remove(&key));
        ZONES.with_borrow_mut(|zones| zones.remove(&key));
        SENDERS.with_borrow_mut(|senders| senders.remove(&key));
    }
}

/// Says where a list of tabs is, as the window drawing it draws it.
pub fn keep_list(slots: &Slots) {
    if let Some(key) = DRAWING.get() {
        LISTS.with_borrow_mut(|lists| lists.entry(key).or_default().push(slots.clone()));
    }
}

/// Says that what this is laid over takes an image, as `zone`: a child of
/// it, that draws nothing.
pub fn image_zone(zone: ImageZone) -> impl IntoElement {
    canvas(
        move |bounds, _, _| {
            if let Some(key) = DRAWING.get() {
                ZONES.with_borrow_mut(|zones| zones.entry(key).or_default().push((zone, bounds)));
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// The field of `window` an image let go at `pointer` lands on. The command
/// bar is over the others.
fn image_landing(window: WindowKey, pointer: Point<Pixels>) -> Option<ImageZone> {
    ZONES.with_borrow(|zones| {
        let under = zones
            .get(&window)?
            .iter()
            .filter(|(_, bounds)| bounds.contains(&pointer))
            .map(|(zone, _)| *zone);
        under.min_by_key(|zone| *zone != ImageZone::Bar)
    })
}

/// What a drag carries that the window can take.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Carried {
    links: bool,
    image: bool,
}

impl Carried {
    fn anything(self) -> bool {
        self.links || self.image
    }

    /// Whether what is carried lands somewhere at `pointer`.
    fn lands(self, window: WindowKey, pointer: Point<Pixels>) -> bool {
        (self.image && image_landing(window, pointer).is_some())
            || (self.links && landing(window, pointer).is_some())
    }

    fn over(self, window: WindowKey, pointer: Point<Pixels>) -> LinkDrag {
        LinkDrag::Over {
            pointer,
            links: self.links,
            image: image_landing(window, pointer).filter(|_| self.image),
        }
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
    use super::{Carried, LinkDrag, WindowKey, at, image_landing, landing, tell};
    use crate::pictures::{self, Given};
    use raw_window_handle::RawWindowHandle;
    use std::{cell::Cell, ffi::c_void, path::PathBuf};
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

    /// Nothing to do: the pages are windows of their own, with the place of
    /// the bar cut out of them, and a drag over it is told to this window.
    pub fn cover_pages(_: RawWindowHandle, _: bool) {}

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
                carried: Cell::default(),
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
        /// What is dragged has of what the window takes.
        carried: Cell<Carried>,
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

        /// What the system shows of a drag over `point`: a copy where it
        /// would land, nothing elsewhere.
        fn effect(&self, point: &POINTL) -> DROPEFFECT {
            if self.carried.get().lands(self.key(), self.in_window(point)) {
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
            self.carried.set(Carried {
                links: !links.is_empty(),
                image: image_in(data).is_some(),
            });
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
            let carried = self.carried.get();
            if carried.anything() {
                tell(self.key(), carried.over(self.key(), self.in_window(point)));
            }
            Ok(())
        }

        fn DragOver(
            &self,
            _keys: MODIFIERKEYS_FLAGS,
            point: &POINTL,
            effect: *mut DROPEFFECT,
        ) -> Result<()> {
            let carried = self.carried.get();
            if carried.anything() {
                tell(self.key(), carried.over(self.key(), self.in_window(point)));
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
            if self.carried.take().anything() {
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
            let pointer = self.in_window(point);
            let carried = self.carried.get();
            let position = landing(self.key(), pointer).filter(|_| carried.links);
            let on_field = carried.image && image_landing(self.key(), pointer).is_some();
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
            if self.carried.take().anything() {
                if let Some(image) = on_field.then(|| image_in(data)).flatten() {
                    // The system does not say whose drag it is: the image is
                    // taken as from another program.
                    tell(self.key(), LinkDrag::ImageDropped { image, ours: false });
                    return Ok(());
                }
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

    /// The image `data` carries: a file that is one, the picture itself, or
    /// the image of a page by its address.
    fn image_in(data: &IDataObject) -> Option<Given> {
        let files = files_of(data).into_iter().map(PathBuf::from);
        if let Some(file) = files.into_iter().find(|file| pictures::is_image(file)) {
            return Some(Given::File(file));
        }
        // SAFETY: the names are nul-ended texts.
        let (html, png) = unsafe {
            (
                RegisterClipboardFormatW(w!("HTML Format")),
                RegisterClipboardFormatW(w!("PNG")),
            )
        };
        let bytes = |format: u32| bytes_of(data, u16::try_from(format).ok()?);
        let address =
            bytes(html).and_then(|html| pictures::in_html(&String::from_utf8_lossy(&html)));
        match (bytes(png).filter(|png| !png.is_empty()), address) {
            (Some(bytes), address) => Some(Given::Content {
                bytes,
                name: None,
                address,
            }),
            (None, Some(address)) => Some(Given::Address(address)),
            (None, None) => None,
        }
    }

    /// What `data` carries of the kind `kind`, if any.
    fn bytes_of(data: &IDataObject, kind: u16) -> Option<Vec<u8>> {
        // SAFETY: the memory is locked while it is read, and within its size;
        // the medium is released once read.
        unsafe {
            let mut medium = data.GetData(&format(kind)).ok()?;
            let memory = medium.u.hGlobal;
            let start = GlobalLock(memory) as *const u8;
            let bytes = (!start.is_null())
                .then(|| std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec());
            let _ = GlobalUnlock(memory);
            ReleaseStgMedium(&mut medium);
            bytes
        }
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
    use super::{Carried, LinkDrag, WindowKey, at, image_landing, landing, tell};
    use crate::pictures::{self, Given};
    use objc2::{
        class, ffi, msg_send,
        rc::Retained,
        runtime::{AnyObject, Bool, Imp, Sel},
        sel,
    };
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSString};
    use raw_window_handle::RawWindowHandle;
    use std::{
        cell::{Cell, RefCell},
        collections::HashSet,
    };

    thread_local! {
        /// What is dragged over the window has of what it takes: read once,
        /// as it comes in.
        static CARRIED: Cell<Carried> = const {
            Cell::new(Carried {
                links: false,
                image: false,
            })
        };
    }

    /// The kinds of picture a program gives with what is dragged out of it,
    /// the ones that lose nothing first.
    const PICTURES: [&str; 5] = [
        "public.png",
        "public.jpeg",
        "com.compuserve.gif",
        "org.webmproject.webp",
        "public.tiff",
    ];
    /// The kinds of the piece of page an image is dragged with. Chromium has
    /// one of its own for an image alone, so that nobody takes it for text.
    const HTML: [&str; 2] = ["public.html", "org.chromium.image-html"];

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

    /// The window a drag is told to: `this`, or the one it is the view of.
    /// See [`cover_pages`].
    fn window_of(this: &AnyObject) -> &AnyObject {
        // SAFETY: `this` is a live window, or a live view, which is told of
        // drags only while it is in one.
        unsafe {
            let is_view: bool = msg_send![this, isKindOfClass: class!(NSView)];
            if !is_view {
                return this;
            }
            let window: *mut AnyObject = msg_send![this, window];
            window.as_ref().unwrap_or(this)
        }
    }

    /// The window a drag is told to, as this module keeps it.
    fn key(window: &AnyObject) -> WindowKey {
        std::ptr::from_ref(window) as WindowKey
    }

    /// The kinds of content the window is told of drags of.
    fn types_taken() -> Retained<NSArray<NSString>> {
        let types: Vec<_> = ["public.url", "public.file-url"]
            .iter()
            .chain(&HTML)
            .chain(&PICTURES)
            .map(|kind| NSString::from_str(kind))
            .collect();
        NSArray::from_retained_slice(&types)
    }

    /// The system tells a drag to the frontmost view under the pointer that
    /// asked for its kind. The toolkit's view is over the pages and asks for
    /// nothing, so a page gets what is dragged over what is drawn on it. Here
    /// the toolkit's view asks for the kinds the window takes, for as long as
    /// the pages are covered.
    pub fn cover_pages(handle: RawWindowHandle, covered: bool) {
        thread_local! {
            /// The views that ask: asked again only as that changes, not at
            /// each frame.
            static ASKING: RefCell<HashSet<usize>> = RefCell::default();
        }
        let RawWindowHandle::AppKit(handle) = handle else {
            return;
        };
        let view = handle.ns_view.as_ptr() as usize;
        let changed = ASKING.with_borrow_mut(|asking| match covered {
            true => asking.insert(view),
            false => asking.remove(&view),
        });
        if !changed {
            return;
        }
        // SAFETY: the view is the window's, live on this thread.
        unsafe {
            let view = handle.ns_view.as_ptr().cast::<AnyObject>();
            if covered {
                let _: () = msg_send![view, registerForDraggedTypes: &*types_taken()];
            } else {
                let _: () = msg_send![view, unregisterDraggedTypes];
            }
        }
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
            type Answer = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> usize;
            type Told = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject);
            type Done = extern "C-unwind" fn(&AnyObject, Sel, *mut AnyObject) -> Bool;
            let answer = |method: Answer| std::mem::transmute::<Answer, Imp>(method);
            let told = |method: Told| std::mem::transmute::<Told, Imp>(method);
            let done = |method: Done| std::mem::transmute::<Done, Imp>(method);
            // The window, and its view for when it covers the pages.
            for class in [window.class(), (*view).class()] {
                let class = std::ptr::from_ref(class).cast_mut();
                let replace = |selector: Sel, method: Imp, types: &std::ffi::CStr| {
                    ffi::class_replaceMethod(class, selector, method, types.as_ptr());
                };
                replace(sel!(draggingEntered:), answer(dragging_entered), c"Q@:@");
                replace(sel!(draggingUpdated:), answer(dragging_updated), c"Q@:@");
                replace(sel!(draggingExited:), told(dragging_exited), c"v@:@");
                replace(sel!(performDragOperation:), done(perform_drag), c"B@:@");
                replace(sel!(concludeDragOperation:), told(dragging_exited), c"v@:@");
            }
            let _: () = msg_send![window, registerForDraggedTypes: &*types_taken()];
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

    /// The address of a link, or of a file by its path. Finder gives its files
    /// by a number the disk knows them by, `file:///.file/id=…`, which says
    /// neither their name nor what they are.
    pub(super) fn address_of(url: &AnyObject) -> Option<String> {
        // SAFETY: `url` is an NSURL; one that is no file has no path to give.
        unsafe {
            let is_file: bool = msg_send![url, isFileURL];
            let by_path: Option<Retained<AnyObject>> = match is_file {
                true => msg_send![url, filePathURL],
                false => None,
            };
            let url = by_path.as_deref().unwrap_or(url);
            let text: Option<Retained<NSString>> = msg_send![url, absoluteString];
            text.map(|text| text.to_string())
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
            urls.iter().filter_map(|url| address_of(&url)).collect()
        }
    }

    /// The image a drag carries: a file that is one, the picture itself, or
    /// the image of a page by its address. The picture is read only for the
    /// `whole` of it: that there is one says enough while it is carried.
    fn image_in(info: *mut AnyObject, links: &[String], whole: bool) -> Option<Given> {
        let file = links
            .iter()
            .filter_map(|link| url::Url::parse(link).ok())
            .filter(|url| url.scheme() == "file")
            .filter_map(|url| url.to_file_path().ok())
            .find(|path| pictures::is_image(path));
        if let Some(file) = file {
            return Some(Given::File(file));
        }
        // SAFETY: the pasteboard is the drag's; what it gives for a kind of
        // content is data, read while it is held.
        unsafe {
            let pasteboard: *mut AnyObject = msg_send![info, draggingPasteboard];
            let pasteboard = pasteboard.as_ref()?;
            let bytes = |kind: &str| -> Option<Vec<u8>> {
                let kind = NSString::from_str(kind);
                let data: Option<Retained<AnyObject>> = msg_send![pasteboard, dataForType: &*kind];
                let data = data?;
                let length: usize = msg_send![&*data, length];
                let start: *const std::ffi::c_void = msg_send![&*data, bytes];
                (!start.is_null() && length > 0)
                    .then(|| std::slice::from_raw_parts(start.cast::<u8>(), length).to_vec())
            };
            let address = HTML
                .iter()
                .find_map(|kind| pictures::in_html(&String::from_utf8_lossy(&bytes(kind)?)));
            let kinds = NSArray::from_retained_slice(&PICTURES.map(NSString::from_str));
            let kind: Option<Retained<NSString>> =
                msg_send![pasteboard, availableTypeFromArray: &*kinds];
            match (kind, address) {
                (Some(kind), address) => Some(Given::Content {
                    bytes: match whole {
                        true => bytes(&kind.to_string())?,
                        false => Vec::new(),
                    },
                    name: None,
                    address,
                }),
                (None, Some(address)) => Some(Given::Address(address)),
                (None, None) => None,
            }
        }
    }

    /// Whether a drag started in a window of this program.
    fn is_ours(info: *mut AnyObject) -> bool {
        // SAFETY: `info` is the system's account of the drag.
        let source: *mut AnyObject = unsafe { msg_send![info, draggingSource] };
        !source.is_null()
    }

    extern "C-unwind" fn dragging_entered(
        this: &AnyObject,
        selector: Sel,
        info: *mut AnyObject,
    ) -> usize {
        let links = links_in(info);
        CARRIED.set(Carried {
            image: image_in(info, &links, false).is_some(),
            links: !links.is_empty(),
        });
        dragging_updated(this, selector, info)
    }

    extern "C-unwind" fn dragging_updated(this: &AnyObject, _: Sel, info: *mut AnyObject) -> usize {
        let this = window_of(this);
        let carried = CARRIED.get();
        if !carried.anything() {
            return NONE;
        }
        let pointer = position(this, info);
        tell(key(this), carried.over(key(this), pointer));
        if carried.lands(key(this), pointer) {
            COPY
        } else {
            NONE
        }
    }

    extern "C-unwind" fn dragging_exited(this: &AnyObject, _: Sel, _: *mut AnyObject) {
        let this = window_of(this);
        if CARRIED.take().anything() {
            tell(key(this), LinkDrag::Left);
        }
    }

    extern "C-unwind" fn perform_drag(this: &AnyObject, _: Sel, info: *mut AnyObject) -> Bool {
        let this = window_of(this);
        let carried = CARRIED.take();
        let links = match carried.anything() {
            true => links_in(info),
            false => Vec::new(),
        };
        let pointer = position(this, info);
        if carried.image
            && image_landing(key(this), pointer).is_some()
            && let Some(image) = image_in(info, &links, true)
        {
            let ours = is_ours(info);
            tell(key(this), LinkDrag::ImageDropped { image, ours });
            return Bool::YES;
        }
        match landing(key(this), pointer) {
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

    pub fn cover_pages(_: raw_window_handle::RawWindowHandle, _: bool) {}

    pub fn key_of(_: raw_window_handle::RawWindowHandle) -> Option<WindowKey> {
        None
    }

    pub fn listen(_: raw_window_handle::RawWindowHandle) -> Option<WindowKey> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{bounds, size};

    /// As Finder gives the files dragged out of it.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_known_by_its_number_is_told_by_its_path() {
        use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
        use objc2_foundation::NSString;
        let path = std::env::temp_dir().join(format!("dropped {}.png", std::process::id()));
        std::fs::write(&path, b"a picture").expect("a file");
        // SAFETY: NSURL's own methods, with the arguments they take.
        let (by_number, link) = unsafe {
            let text = NSString::from_str(&path.to_string_lossy());
            let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*text];
            let by_number: Retained<AnyObject> = msg_send![&*url, fileReferenceURL];
            let text = NSString::from_str("https://a.com/b.png");
            let link: Retained<AnyObject> = msg_send![class!(NSURL), URLWithString: &*text];
            (by_number, link)
        };
        let told = platform::address_of(&by_number).expect("an address");
        std::fs::remove_file(&path).expect("the file gone");
        let told = url::Url::parse(&told).expect("a url");
        let told = told.to_file_path().expect("a path");
        assert_eq!(told.file_name(), path.file_name());
        assert!(crate::pictures::is_image(&told));
        assert_eq!(
            platform::address_of(&link).as_deref(),
            Some("https://a.com/b.png")
        );
    }

    #[test]
    fn an_image_lands_on_the_bar_before_the_fields_under_it() {
        let window: WindowKey = 7;
        let field = |y: f32| bounds(at(100., y), size(px(300.), px(40.)));
        ZONES.with_borrow_mut(|zones| {
            zones.insert(
                window,
                vec![
                    (ImageZone::Address, field(0.)),
                    (ImageZone::NewTab, field(200.)),
                    (ImageZone::Bar, field(200.)),
                ],
            )
        });
        assert_eq!(image_landing(window, at(150., 210.)), Some(ImageZone::Bar));
        assert_eq!(
            image_landing(window, at(150., 10.)),
            Some(ImageZone::Address)
        );
        assert_eq!(image_landing(window, at(150., 100.)), None);
        assert_eq!(image_landing(8, at(150., 210.)), None);
        let image = Carried {
            links: false,
            image: true,
        };
        let link = Carried {
            links: true,
            image: false,
        };
        assert!(image.lands(window, at(150., 210.)));
        // A link let go on a field goes nowhere.
        assert!(!link.lands(window, at(150., 210.)));
    }
}
