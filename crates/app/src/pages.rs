//! The pages of the session's tabs, kept in the engine.
//!
//! The session says what tabs there are; this module makes the engine agree:
//! a page for each tab that is to have one, the active one visible, in the
//! part of the window the shell gives it, with those of the other tabs of
//! its split beside it, each at its place. The page of a peek is shown above
//! them, in a place of its own. The page of the web panel open beside them
//! is at a place of its own too, past theirs: it is no tab's, and the
//! session knows nothing of it.

use browser_core::{
    Session, TabId,
    pages::{self, LivePages, PageOp, PageStorage},
};
use engine::Corners;
use engine::{
    Credentials, DialogAnswer, DialogRequestId, Edit, Engine, HostWindow, MediaControl, Overlay,
    PageId, PageView, PermissionAnswer, PermissionRequestId, Rect, SignInRequestId, Storage, Zoom,
};
use gpui::{App, Bounds, Focusable as _, NativeView, Pixels, Point, Window};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

pub struct Pages {
    engine: Rc<Engine>,
    host: HostWindow,
    live: LivePages,
    /// The tabs whose page has been heard from: the engine has made it.
    started: HashSet<TabId>,
    /// How many downloads each page has under way. A download stops when
    /// its page closes: such a page is kept until they have ended.
    downloading: HashMap<TabId, usize>,
    /// The pages kept though their tab is gone, for their downloads.
    outliving: HashSet<TabId>,
    /// The colour each page paints behind its content, for those that name one.
    backgrounds: HashMap<TabId, [u8; 3]>,
    /// The tabs the user muted: their page is muted each time it opens.
    muted: HashSet<TabId>,
    /// The view of each page, where the system has the application put a
    /// page's view in its window (see [`Engine::page_view`]): the shell
    /// draws it in the page area like anything else of its own.
    views: HashMap<TabId, NativeView>,
    /// Where each place of the page area is, from the left, as the engine
    /// was told.
    areas: Vec<Option<Rect>>,
    /// Where the page at each place is in the window.
    placed: Vec<Bounds<Pixels>>,
    /// Where the page shown above the visible one goes, once the shell has
    /// said.
    above: Option<(Rect, Corners)>,
    /// Where that page is in the window.
    above_placed: Bounds<Pixels>,
    /// How far the corners of the visible pages are rounded, as the engine
    /// was told.
    corners: Corners,
    /// Where the shell has something over the page that wants the pointer,
    /// for each thing it may have there.
    overlays: [Option<Overlay>; Over::COUNT],
    inert: bool,
    /// Where the popup of an extension goes, as the engine was told.
    popup: Option<(Rect, Corners)>,
    /// The pages of the web panels, by the id drawn for each.
    panels: HashSet<TabId>,
    /// The one shown beside the page, at [`PANEL_PLACE`].
    panel: Option<TabId>,
}

/// The place of the page area the page of a web panel is shown at: past
/// all those a split can have.
pub const PANEL_PLACE: usize = 16;

/// What the shell may have over a page that wants the pointer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    FindBar,
    PermissionPrompt,
    SignInPrompt,
    PasswordPrompt,
    LoginList,
    AutofillPrompt,
    AutofillList,
    /// A notice with something to do about it, over the page's corner.
    Toast,
    /// The bar that shows an AI tool acts, and stops it.
    AgentBar,
    /// The sidebar, or the bar at the top, that hid until the pointer
    /// reached its edge.
    Revealed,
    /// The list of the tabs Ctrl+Tab goes through.
    TabSwitcher,
    /// The restyle panel, over the page's corner.
    Restyle,
    /// The card of a capture just taken, over the page's corner.
    Capture,
    /// The card of the page's QR code, over its corner.
    QrCode,
}

impl Over {
    const COUNT: usize = 14;
}

/// What a window knew of a page it let go of, for the window that takes
/// it in: see [`Pages::release`].
#[derive(Clone, Copy, Debug)]
pub struct Released {
    storage: PageStorage,
    started: bool,
    background: Option<[u8; 3]>,
    muted: bool,
    /// How many of its downloads are under way: it is kept for them in
    /// the window that takes it.
    downloads: usize,
}

/// The tab a page of the engine belongs to.
pub fn tab_of(page: PageId) -> TabId {
    TabId::from_u64(page.0)
}

pub fn page_of(tab: TabId) -> PageId {
    PageId(tab.as_u64())
}

impl Pages {
    pub fn new(engine: Rc<Engine>, host: HostWindow) -> Self {
        Self {
            engine,
            host,
            live: LivePages::default(),
            started: HashSet::new(),
            downloading: HashMap::new(),
            outliving: HashSet::new(),
            backgrounds: HashMap::new(),
            muted: HashSet::new(),
            views: HashMap::new(),
            areas: Vec::new(),
            placed: Vec::new(),
            above: None,
            above_placed: Bounds::default(),
            corners: Corners::default(),
            overlays: [None; Over::COUNT],
            inert: false,
            popup: None,
            panels: HashSet::new(),
            panel: None,
        }
    }

    /// Makes the engine's pages those of the session's tabs. Tells which
    /// pages were closed for it.
    pub fn sync(&mut self, session: &Session) -> Vec<PageId> {
        let mut closed = Vec::new();
        for op in pages::plan(session, &self.live) {
            match &op {
                PageOp::Open { tab, url, storage } => {
                    let storage = match storage {
                        PageStorage::Profile => Storage::Profile,
                        PageStorage::Private => Storage::Private,
                        PageStorage::Separate(id) => Storage::Separate(id.as_u64()),
                    };
                    // The page is another one, whatever its tab had before.
                    self.views.remove(tab);
                    self.engine
                        .open_page(page_of(*tab), self.host, url, storage);
                    if self.muted.contains(tab) {
                        self.engine.mute_page(page_of(*tab), true);
                    }
                }
                PageOp::Close { tab } => {
                    if self.downloading.contains_key(tab) {
                        // Out of sight, and closed when its downloads end.
                        self.outliving.insert(*tab);
                    } else {
                        self.engine.close_page(page_of(*tab));
                    }
                    closed.push(page_of(*tab));
                    self.views.remove(tab);
                    self.started.remove(tab);
                    self.backgrounds.remove(tab);
                }
                PageOp::Show { tabs } => self.engine.show_pages(
                    self.host,
                    self.with_panel(tabs.iter().map(|tab| tab.map(page_of)).collect()),
                ),
                // The panel beside the page stays.
                PageOp::HideAll if self.panel.is_some() => self
                    .engine
                    .show_pages(self.host, self.with_panel(Vec::new())),
                PageOp::HideAll => self.engine.hide_pages(self.host),
                PageOp::ShowAbove { tab } => {
                    // Not where the last one was: it is seen once the shell
                    // has drawn what it goes in, and said where.
                    self.place_above(None, 1.);
                    self.engine.show_page_above(page_of(*tab));
                }
                PageOp::HideAbove => self.engine.hide_page_above(self.host),
            }
            self.live.apply(&op);
        }
        closed
    }

    /// Lets go of the page of `tab` without closing it, for another
    /// window to take it in with [`Pages::adopt`]: this window shows it no
    /// more, and what it knew of it goes with it. `None` when it holds no
    /// page of `tab`.
    pub fn release(&mut self, tab: TabId) -> Option<Released> {
        if !self.live.open.contains(&tab) {
            return None;
        }
        let storage = self.live.storages.get(&tab).copied().unwrap_or_default();
        // As the engine would have it once it closed: no place shows it.
        self.live.apply(&PageOp::Close { tab });
        self.views.remove(&tab);
        Some(Released {
            storage,
            started: self.started.remove(&tab),
            background: self.backgrounds.remove(&tab),
            muted: self.muted.remove(&tab),
            downloads: self.downloading.remove(&tab).unwrap_or(0),
        })
    }

    /// Takes in the page of `tab` that another window let go of, with
    /// what that window knew of it, and has the engine move it here.
    pub fn adopt(&mut self, tab: TabId, released: Released) {
        self.live.open.insert(tab);
        self.live.storages.insert(tab, released.storage);
        if released.started {
            self.started.insert(tab);
        }
        if let Some(color) = released.background {
            self.backgrounds.insert(tab, color);
        }
        if released.muted {
            self.muted.insert(tab);
        }
        if released.downloads > 0 {
            self.downloading.insert(tab, released.downloads);
        }
        self.engine.move_page(page_of(tab), self.host);
    }

    /// The pages to show at the places of the page area, `shown` and the
    /// web panel's.
    fn with_panel(&self, mut shown: Vec<Option<PageId>>) -> Vec<Option<PageId>> {
        if let Some(panel) = self.panel {
            shown.resize(PANEL_PLACE, None);
            shown.push(Some(page_of(panel)));
        }
        shown
    }

    /// Makes a page for a web panel, under the id `page` drawn for it,
    /// and loads `url` in it. It keeps what sites store as tabs do, and is
    /// not seen until [`Pages::show_panel`].
    pub fn open_panel(&mut self, page: TabId, url: &str) {
        if self.panels.insert(page) {
            self.engine
                .open_page(page_of(page), self.host, url, Storage::Profile);
        }
    }

    /// Closes the page of a web panel.
    pub fn close_panel(&mut self, page: TabId) {
        if self.panel == Some(page) {
            self.show_panel(None);
        }
        if self.panels.remove(&page) {
            self.engine.close_page(page_of(page));
            self.views.remove(&page);
            self.backgrounds.remove(&page);
        }
    }

    /// Shows the page of a web panel beside the page, or none.
    pub fn show_panel(&mut self, page: Option<TabId>) {
        let page = page.filter(|page| self.panels.contains(page));
        if self.panel == page {
            return;
        }
        self.panel = page;
        if page.is_none() {
            self.set_area(PANEL_PLACE, None, 1.);
        }
        let shown = self.live.shown.iter().map(|tab| tab.map(page_of)).collect();
        match self.with_panel(shown) {
            shown if shown.is_empty() => self.engine.hide_pages(self.host),
            shown => self.engine.show_pages(self.host, shown),
        }
    }

    /// Puts in the window the views of the pages that have one and are
    /// not there yet. To be called after [`Pages::sync`].
    pub fn attach_views(&mut self, window: &mut Window, cx: &mut App) {
        for tab in self.live.open.iter().chain(&self.panels) {
            if self.views.contains_key(tab) {
                continue;
            }
            let view = match self.engine.page_view(page_of(*tab)) {
                Some(PageView::Free(view)) => view,
                // The window the page came from lets go of its view as it
                // draws again: it is put in here on a frame after that.
                Some(PageView::Held) => {
                    window.refresh();
                    continue;
                }
                None => continue,
            };
            // SAFETY: the engine hands over a live view of the kind the
            // window's system embeds, which is in no window yet, and leaves
            // its place and its order to whoever it hands it to.
            match unsafe { NativeView::new(view, window, cx) } {
                Ok(view) => {
                    self.views.insert(*tab, view);
                }
                Err(error) => log::error!("the page of {tab:?} cannot be shown: {error:#}"),
            }
        }
    }

    /// The view of a tab's page, to draw where the page goes. `None` where
    /// the engine places pages in the window by itself.
    pub fn view(&self, tab: TabId) -> Option<NativeView> {
        self.views.get(&tab).cloned()
    }

    /// The window the pages are in, as the engine knows it.
    pub fn host(&self) -> HostWindow {
        self.host
    }

    /// Opens the popup of an extension, `url`, over the pages, with the
    /// storage of the private pages or the profile's. It is seen once it is
    /// given a place: see [`Pages::place_popup`].
    pub fn open_popup(&mut self, url: &str, private: bool) {
        let storage = if private {
            Storage::Private
        } else {
            Storage::Profile
        };
        self.popup = None;
        self.engine.open_extension_popup(self.host, url, storage);
    }

    pub fn close_popup(&mut self) {
        self.popup = None;
        self.engine.close_extension_popup(self.host);
    }

    /// Where the popup of an extension goes: `bounds` in the window, at
    /// the window's scale, its corners rounded by `radius`. With `None` it
    /// is not seen.
    pub fn place_popup(&mut self, place: Option<(Bounds<Pixels>, Pixels)>, scale: f32) {
        let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let popup = place.map(|(bounds, radius)| {
            let area = Rect {
                x: device(bounds.origin.x),
                y: device(bounds.origin.y),
                width: device(bounds.size.width),
                height: device(bounds.size.height),
            };
            let radius = device(radius);
            let corners = Corners {
                top_left: radius,
                top_right: radius,
                bottom_right: radius,
                bottom_left: radius,
            };
            (area, corners)
        });
        if self.popup != popup {
            self.popup = popup;
            self.engine.set_extension_popup_area(self.host, popup);
        }
    }

    /// Whether pages leave the mouse to the shell: see [`Pages::set_inert`].
    pub fn is_inert(&self) -> bool {
        self.inert
    }

    /// Says what colour shows where the view of a tab's page has not caught
    /// up with its place yet.
    pub fn set_view_backdrop(&self, tab: TabId, color: [u8; 3], cx: &mut App) {
        if let Some(view) = self.views.get(&tab) {
            let [red, green, blue] = color.map(u32::from);
            view.set_background(gpui::rgb(red << 16 | green << 8 | blue), cx);
        }
    }

    /// A download began in the page of `tab`: the page is kept, whatever
    /// becomes of the tab, until [`Pages::download_ended`] is told as often.
    pub fn download_began(&mut self, tab: TabId) {
        *self.downloading.entry(tab).or_default() += 1;
    }

    /// A download of the page of `tab` is over. A page that was only kept
    /// for its downloads is closed with the last of them.
    pub fn download_ended(&mut self, tab: TabId) {
        let Some(under_way) = self.downloading.get_mut(&tab) else {
            return;
        };
        *under_way -= 1;
        if *under_way == 0 {
            self.downloading.remove(&tab);
            if self.outliving.remove(&tab) {
                self.engine.close_page(page_of(tab));
            }
        }
    }

    /// Whether the page of `tab` has downloads under way, which it is kept
    /// for.
    pub fn is_downloading(&self, tab: TabId) -> bool {
        self.downloading.contains_key(&tab)
    }

    /// Has the engine close the page of a tab unless the user would be
    /// asked whether to leave it: see [`Engine::close_page_quietly`]. `false`
    /// when the engine was not asked, the tab having no page, or one that
    /// is kept for what it downloads, which closing would stop.
    pub fn close_quietly(&self, tab: TabId) -> bool {
        let asks = self.live.open.contains(&tab) && !self.downloading.contains_key(&tab);
        if asks {
            self.engine.close_page_quietly(page_of(tab));
        }
        asks
    }

    /// Has the engine find out whether the page of a tab plays sound: see
    /// [`Engine::listen`]. `false` when the tab has no page to ask.
    pub fn listen(&self, tab: TabId) -> bool {
        let asks = self.live.open.contains(&tab);
        if asks {
            self.engine.listen(page_of(tab));
        }
        asks
    }

    /// Mutes the page of `tab`, now and each time it opens again, or lets
    /// it be heard.
    pub fn mute(&mut self, tab: TabId, muted: bool) {
        let changed = match muted {
            true => self.muted.insert(tab),
            false => self.muted.remove(&tab),
        };
        if changed && self.live.open.contains(&tab) {
            self.engine.mute_page(page_of(tab), muted);
        }
    }

    /// Has the media of the page of `tab` play or pause.
    pub fn control_media(&self, tab: TabId, control: MediaControl) {
        if self.live.open.contains(&tab) {
            self.engine.control_media(page_of(tab), control);
        }
    }

    /// Shows the video of the page of `tab` in picture in picture, or
    /// brings it back: see [`Engine::picture_in_picture`]. With `enter`
    /// false, it only comes back.
    pub fn picture_in_picture(&self, tab: TabId, enter: bool) {
        if !self.live.open.contains(&tab) {
            return;
        }
        match enter {
            true => self.engine.picture_in_picture(page_of(tab)),
            false => self.engine.leave_picture_in_picture(page_of(tab)),
        }
    }

    /// Whether the engine holds a page of `tab` for this window: open for a
    /// tab, or kept for its downloads.
    pub fn holds(&self, tab: TabId) -> bool {
        self.live.open.contains(&tab) || self.outliving.contains(&tab) || self.panels.contains(&tab)
    }

    /// Closes every page this window holds, as it closes: those kept for
    /// their downloads stop them.
    pub fn close_all(&mut self) {
        for tab in self
            .live
            .open
            .iter()
            .chain(&self.outliving)
            .chain(&self.panels)
        {
            self.engine.close_page(page_of(*tab));
        }
        self.panels.clear();
        self.panel = None;
        self.outliving.clear();
        self.downloading.clear();
        self.live = LivePages::default();
    }

    /// Where the visible page at `place` of the page area goes, counted
    /// from the left: `bounds` in the window, at the window's scale. With
    /// `None` it is not seen: the shell is not ready for it.
    pub fn set_area(&mut self, place: usize, bounds: Option<Bounds<Pixels>>, scale: f32) {
        let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let area = bounds.map(|bounds| Rect {
            x: device(bounds.origin.x),
            y: device(bounds.origin.y),
            width: device(bounds.size.width),
            height: device(bounds.size.height),
        });
        if self.areas.len() <= place {
            self.areas.resize(place + 1, None);
            self.placed.resize(place + 1, Bounds::default());
        }
        if let Some(bounds) = bounds {
            self.placed[place] = bounds;
        }
        if self.areas[place] != area {
            self.areas[place] = area;
            self.engine.set_page_area(self.host, place, area);
        }
    }

    /// The page area has `count` places from now on: those past them have
    /// no area, so that a page put there later is not seen where one was.
    pub fn keep_places(&mut self, count: usize) {
        // The web panel's is not one of them.
        for place in (count..self.areas.len()).filter(|place| *place != PANEL_PLACE) {
            self.set_area(place, None, 1.);
        }
    }

    /// Rounds the corners of the visible pages by `radius`, at the window's
    /// scale: the engine then draws nothing outside them, and the window's
    /// background shows there. With none they are square, and the shell
    /// draws its corners over them.
    pub fn round_corners(&mut self, radius: Pixels, scale: f32) {
        let radius = (f32::from(radius) * scale).round() as i32;
        let corners = Corners {
            top_left: radius,
            top_right: radius,
            bottom_right: radius,
            bottom_left: radius,
        };
        if self.corners != corners {
            self.corners = corners;
            self.engine.set_page_corners(self.host, corners);
        }
    }

    /// Where the page shown above the visible one goes: `bounds` in the
    /// window, at the window's scale, its two bottom corners rounded by
    /// `radius`. With `None` it is not seen: the shell is not ready for it.
    pub fn place_above(&mut self, place: Option<(Bounds<Pixels>, Pixels)>, scale: f32) {
        let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let above = place.map(|(bounds, radius)| {
            let area = Rect {
                x: device(bounds.origin.x),
                y: device(bounds.origin.y),
                width: device(bounds.size.width),
                height: device(bounds.size.height),
            };
            let corners = Corners {
                bottom_left: device(radius),
                bottom_right: device(radius),
                ..Corners::default()
            };
            (area, corners)
        });
        if let Some((bounds, _)) = place {
            self.above_placed = bounds;
        }
        if self.above != above {
            self.above = above;
            self.engine.set_area_above(self.host, above);
        }
    }

    /// Where a place of the page of `tab` is in the window: `at` is counted
    /// from the page's top left corner, as the engine tells places.
    pub fn in_window(&self, tab: TabId, at: (i32, i32)) -> Point<Pixels> {
        let origin = self.placed_at(tab).unwrap_or_default().origin;
        origin + gpui::point(gpui::px(at.0 as f32), gpui::px(at.1 as f32))
    }

    /// Where the page of `tab` is in the window, once the shell has said
    /// where it goes: what the shell draws over the whole of it lies there.
    pub fn placed_at(&self, tab: TabId) -> Option<Bounds<Pixels>> {
        if self.live.above == Some(tab) {
            return Some(self.above_placed);
        }
        if self.panel == Some(tab) {
            return self.placed.get(PANEL_PLACE).copied();
        }
        let place = self
            .live
            .shown
            .iter()
            .position(|shown| *shown == Some(tab))?;
        self.placed.get(place).copied()
    }

    /// While inert, pages leave the mouse to the shell: for when the shell
    /// shows something over them that a click outside dismisses.
    pub fn set_inert(&mut self, inert: bool) {
        if self.inert != inert {
            self.inert = inert;
            self.engine.set_pages_inert(self.host, inert);
        }
    }

    /// Notes that the page of a tab has something of its own to show.
    pub fn mark_started(&mut self, tab: TabId) {
        self.started.insert(tab);
    }

    /// Notes that the page of a tab has nothing of its own to show any
    /// more, and is to be covered until a document arrives in it again.
    pub fn mark_blank(&mut self, tab: TabId) {
        self.started.remove(&tab);
    }

    /// Whether a tab's page has something to show yet. The engine makes a
    /// page a moment after it is asked to, and the page is blank until its
    /// first document arrives.
    pub fn has_started(&self, tab: TabId) -> bool {
        self.started.contains(&tab)
    }

    /// Gives the keyboard to a tab's page. Where the page has a view of the
    /// shell's toolkit, the toolkit is told too: it is what lets the view
    /// take the keys.
    pub fn give_keyboard(&self, tab: TabId, window: &mut Window, cx: &mut App) {
        if let Some(view) = self.views.get(&tab) {
            window.focus(&view.focus_handle(cx), cx);
        }
        self.engine.focus_page(page_of(tab));
    }

    /// Whether a tab's page has the keyboard, as far as the shell's toolkit
    /// knows: only where the page has a view of it.
    pub fn has_keyboard(&self, tab: TabId, window: &Window, cx: &App) -> bool {
        self.views
            .get(&tab)
            .is_some_and(|view| view.focus_handle(cx).is_focused(window))
    }

    /// Keeps the colour a tab's page paints behind its content, as the engine
    /// reported it.
    pub fn remember_background(&mut self, tab: TabId, background: Option<[u8; 3]>) {
        match background {
            Some(color) => self.backgrounds.insert(tab, color),
            None => self.backgrounds.remove(&tab),
        };
    }

    /// The colour a tab's page paints behind its content, if it names one.
    pub fn background(&self, tab: TabId) -> Option<[u8; 3]> {
        self.backgrounds.get(&tab).copied()
    }

    /// Takes the keyboard back from the pages, for the shell.
    pub fn take_keyboard(&self) {
        self.engine.focus_host(self.host);
    }

    /// Whether the engine holds a page for a tab.
    pub fn has_page(&self, tab: TabId) -> bool {
        self.live.open.contains(&tab)
    }

    /// Sends the page of a tab to another address. A tab without a page gets
    /// one at the next [`Pages::sync`], which loads its address.
    pub fn navigate(&self, tab: TabId, url: &str) {
        if self.has_page(tab) {
            self.engine.navigate(page_of(tab), url);
        }
    }

    pub fn go_back(&self, tab: TabId) {
        self.engine.go_back(page_of(tab));
    }

    pub fn go_forward(&self, tab: TabId) {
        self.engine.go_forward(page_of(tab));
    }

    pub fn stop(&self, tab: TabId) {
        self.engine.stop(page_of(tab));
    }

    /// Has the engine close the page of a tab unless the user would
    /// rather stay on it: see [`Engine::close_page_if_agreed`]. `false`
    /// when the engine was not asked, because the tab has no page to ask,
    /// or one that is kept for what it downloads: such a tab is closed as
    /// it is.
    pub fn close_if_agreed(&self, tab: TabId) -> bool {
        let asks = self.live.open.contains(&tab) && !self.downloading.contains_key(&tab);
        if asks {
            self.engine.close_page_if_agreed(page_of(tab));
        }
        asks
    }

    pub fn reload(&self, tab: TabId, fresh: bool) {
        self.engine.reload(page_of(tab), fresh);
    }

    /// Has the page of `tab` load `url` again, going on though its
    /// site's certificate is not trusted.
    pub fn trust_anyway(&self, tab: TabId, url: &str) {
        self.engine.trust_anyway(page_of(tab), url);
    }

    /// Has the page of `tab` load `url` again, going on though its site
    /// cannot be reached over a secure connection.
    pub fn go_without_https(&self, tab: TabId, url: &str) {
        self.engine.go_without_https(page_of(tab), url);
    }

    pub fn zoom(&self, tab: TabId, zoom: Zoom) {
        self.engine.zoom(page_of(tab), zoom);
    }

    /// Looks for `text` in the page of a tab; for the same text again, goes
    /// on to the next place it is, or back to the one before when not
    /// `forward`. The engine reports what it finds.
    pub fn find(&self, tab: TabId, text: &str, forward: bool) {
        self.engine.find(page_of(tab), text, forward);
    }

    /// Ends the search of a tab's page.
    pub fn stop_finding(&self, tab: TabId) {
        if self.has_page(tab) {
            self.engine.stop_finding(page_of(tab));
        }
    }

    /// Answers a page that asked for permission.
    pub fn answer_permission(&self, request: PermissionRequestId, answer: PermissionAnswer) {
        self.engine.answer_permission(request, answer);
    }

    /// Answers who asked a page to sign in: with who the user is, or with
    /// nothing.
    pub fn answer_sign_in(&self, request: SignInRequestId, credentials: Option<Credentials>) {
        self.engine.answer_sign_in(request, credentials);
    }

    /// Answers the dialog a page put to the user.
    pub fn answer_dialog(&self, request: DialogRequestId, answer: DialogAnswer) {
        self.engine.answer_dialog(request, answer);
    }

    /// Where the shell has `over` the page, which wants the pointer there,
    /// with the radius of its corners. `None` when it is not there.
    pub fn set_overlay(
        &mut self,
        over: Over,
        overlay: Option<(Bounds<Pixels>, Pixels)>,
        scale: f32,
    ) {
        let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let overlay = overlay.map(|(bounds, radius)| Overlay {
            rect: Rect {
                x: device(bounds.origin.x),
                y: device(bounds.origin.y),
                width: device(bounds.size.width),
                height: device(bounds.size.height),
            },
            radius: device(radius),
        });
        let place = &mut self.overlays[over as usize];
        if *place != overlay {
            *place = overlay;
            self.engine
                .set_overlays(self.host, self.overlays.iter().flatten().copied().collect());
        }
    }

    /// Has the page of `tab` give the screen back, if it took it.
    pub fn leave_full_screen(&self, tab: TabId) {
        self.engine.leave_full_screen(page_of(tab));
    }

    pub fn print(&self, tab: TabId) {
        self.engine.print(page_of(tab));
    }

    pub fn open_dev_tools(&self, tab: TabId) {
        self.engine.open_dev_tools(page_of(tab));
    }

    /// Opens the developer tools of a tab's page on what is at `at` in it.
    pub fn inspect(&self, tab: TabId, at: (i32, i32)) {
        self.engine.inspect(page_of(tab), at);
    }

    /// Edits the text the user is in, in a tab's page.
    pub fn edit(&self, tab: TabId, edit: Edit) {
        self.engine.edit(page_of(tab), edit);
    }

    /// Writes a word in place of the misspelled one the page's menu was
    /// asked on.
    pub fn correct_spelling(&self, tab: TabId, word: &str) {
        self.engine.correct_spelling(page_of(tab), word);
    }

    /// Has the spelling checker know a word from now on.
    pub fn learn_word(&self, tab: TabId, word: &str) {
        self.engine.learn_word(page_of(tab), word);
    }

    /// Has a tab's page fetch an address as a file to keep.
    pub fn download(&self, tab: TabId, url: &str) {
        self.engine.download(page_of(tab), url);
    }
}
