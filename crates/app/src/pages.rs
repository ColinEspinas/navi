//! The pages of the session's tabs, kept in the engine.
//!
//! The session says what tabs there are; this module makes the engine agree:
//! a page for each tab that is to have one, the active one visible, in the
//! part of the window the shell gives it.

use browser_core::{
    Session, TabId,
    pages::{self, LivePages, PageOp},
};
use engine::{Engine, HostWindow, PageId, PageLook, Rect, Zoom};
use gpui::{Bounds, Pixels};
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
    /// The colour each page paints behind its content, for those that name one.
    backgrounds: HashMap<TabId, [u8; 3]>,
    area: Option<Rect>,
    inert: bool,
}

/// The tab a page of the engine belongs to.
pub fn tab_of(page: PageId) -> TabId {
    TabId::from_u64(page.0)
}

fn page_of(tab: TabId) -> PageId {
    PageId(tab.as_u64())
}

impl Pages {
    pub fn new(engine: Rc<Engine>, host: HostWindow) -> Self {
        Self {
            engine,
            host,
            live: LivePages::default(),
            started: HashSet::new(),
            backgrounds: HashMap::new(),
            area: None,
            inert: false,
        }
    }

    /// Makes the engine's pages those of the session's tabs.
    pub fn sync(&mut self, session: &Session) {
        for op in pages::plan(session, &self.live) {
            match &op {
                PageOp::Open { tab, url } => self.engine.open_page(page_of(*tab), self.host, url),
                PageOp::Close { tab } => {
                    self.engine.close_page(page_of(*tab));
                    self.started.remove(tab);
                    self.backgrounds.remove(tab);
                }
                PageOp::Show { tab } => self.engine.show_page(page_of(*tab)),
                PageOp::HideAll => self.engine.hide_pages(),
            }
            self.live.apply(&op);
        }
    }

    /// Where the visible page goes: `bounds` in the window, at the window's scale.
    pub fn set_area(&mut self, bounds: Bounds<Pixels>, scale: f32) {
        let device = |length: Pixels| (f32::from(length) * scale).round() as i32;
        let area = Rect {
            x: device(bounds.origin.x),
            y: device(bounds.origin.y),
            width: device(bounds.size.width),
            height: device(bounds.size.height),
        };
        if self.area != Some(area) {
            self.area = Some(area);
            self.engine.set_page_area(area);
        }
    }

    /// While inert, pages leave the mouse to the shell: for when the shell
    /// shows something over them that a click outside dismisses.
    pub fn set_inert(&mut self, inert: bool) {
        if self.inert != inert {
            self.inert = inert;
            self.engine.set_pages_inert(inert);
        }
    }

    /// Notes that the page of a tab exists in the engine: it reported something.
    pub fn mark_started(&mut self, tab: TabId) {
        self.started.insert(tab);
    }

    /// Whether a tab's page exists yet. The engine makes a page a moment
    /// after it is asked to.
    pub fn has_started(&self, tab: TabId) -> bool {
        self.started.contains(&tab)
    }

    pub fn give_keyboard(&self, tab: TabId) {
        self.engine.focus_page(page_of(tab));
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

    /// Changes how pages look where they have not decided for themselves.
    pub fn set_look(&self, look: PageLook) {
        self.engine.set_page_look(look);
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

    pub fn reload(&self, tab: TabId, fresh: bool) {
        self.engine.reload(page_of(tab), fresh);
    }

    pub fn zoom(&self, tab: TabId, zoom: Zoom) {
        self.engine.zoom(page_of(tab), zoom);
    }

    pub fn open_dev_tools(&self, tab: TabId) {
        self.engine.open_dev_tools(page_of(tab));
    }
}
