//! A window among the others: a normal window claims the pages of the
//! pinned tabs and favorites it has awake, gives them up when another
//! window claims them, publishes what it changed of the shared part, and
//! follows what another window published. See `crate::browser::claim`.
//!
//! Tabs move from one window to another of their kind
//! (`crate::browser::move_tabs`): one of the window's own is taken out with
//! its page and what the window knew of it ([`Carried`]), and taken in
//! there; a pinned tab or a favorite shows there, and the window there
//! claims its page.

use super::{
    Asking, Shell, Waited, WaitedAsk, reader::ReadingCarried, translation::TranslationCarried,
};
use crate::{
    browser::{self, Arrival, MoveTo},
    pages::Released,
    tab_menu::OtherWindow,
};
use browser_core::{
    SpaceId, Tab, TabId,
    session::{Shared, WindowPlacement},
    windows::WindowKey,
};
use engine::DownloadId;
use gpui::{App, Context, Pixels, Point, Window};

/// The page of a pinned tab or a favorite a window gave up for another to
/// take in, and the tab as it had it: what its page is doing goes on.
pub struct GivenUp {
    pub carried: Carried,
    pub tab: Tab,
}

/// What goes with a tab's page from the window it leaves to the one it
/// goes to: the page itself, and what the window knew of it. What the page
/// waits on the user for is asked again there, what was typed in its prompt
/// lost; a translation under way is made again there.
pub struct Carried {
    released: Released,
    downloads: Vec<DownloadId>,
    asking: Vec<Asking>,
    waiting: Vec<(Waited, WaitedAsk)>,
    translation: TranslationCarried,
    reading: ReadingCarried,
    capturing: bool,
    patience: Option<bool>,
    went_alone: bool,
}

/// A tab on its way to another window.
pub enum Moving {
    /// One of the window's own tabs, taken out of its session, with its
    /// page when the page moves.
    Own {
        tab: Box<Tab>,
        carried: Option<Box<Carried>>,
    },
    /// A pinned tab or a favorite, which every window has: it shows in the
    /// window it goes to, which claims its page.
    Shared(TabId),
}

impl Shell {
    /// Whether the window shares the spaces, the pinned tabs and the
    /// favorites with the others: a normal window. A private window, a
    /// mini window and an app's window keep to themselves.
    pub(super) fn shares(&self) -> bool {
        !self.session.is_private() && !self.mini.is_on()
    }

    /// Claims the pages of the pinned tabs and favorites the session has
    /// awake from the windows that hold them, then publishes the shared
    /// part when it changed here. Not while another window publishes or
    /// claims: this one follows, or gives up a page, and has the browser's
    /// copy already.
    pub(super) fn share(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shares() || self.browser.read(cx).is_sharing_busy() {
            return;
        }
        let wanted: Vec<TabId> = self
            .session
            .all_tabs()
            .filter(|tab| tab.pinned_address().is_some() && tab.is_awake())
            .map(|tab| tab.id())
            .collect();
        let browser = self.browser.clone();
        for given in browser::claim(&browser, self.handle, &wanted, cx) {
            self.carry_in(given.tab.id(), given.carried, window, cx);
            self.session.carry_on(&given.tab);
        }
        let Some(shared) = self.session.shared() else {
            return;
        };
        if self.browser.read(cx).shared() != Some(&shared) {
            browser::publish(&browser, self.handle, shared, cx);
        }
    }

    /// Gives up the page of the pinned tab or favorite `tab`, which another
    /// window claims: it sleeps here, and the space it was the active tab
    /// of goes to the tab the user was on before. Hands the page back to
    /// be moved where pages move and it has started; otherwise it closes
    /// here, to be made again there.
    pub fn give_up_page(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<GivenUp> {
        let before = self.tabs_by_use();
        let doing = self.session.tab(tab)?.clone();
        if self.session.give_up(&[tab], &before).is_empty() {
            return None;
        }
        let carried = self.carry_out(tab);
        self.settle(window, cx);
        carried.map(|carried| GivenUp {
            carried,
            tab: doing,
        })
    }

    /// Follows the shared part `shared` another window published.
    pub fn follow(&mut self, shared: &Shared, window: &mut Window, cx: &mut Context<Self>) {
        self.session.follow(shared);
        if cfg!(debug_assertions) && self.session.shared().as_ref() != Some(shared) {
            log::warn!("a window's copy of the shared part is not the browser's after following");
        }
        self.settle(window, cx);
    }

    /// Lets go of the page of `tab` for another window to take in with
    /// [`Shell::carry_in`], with what this window knew of it: `None`, and
    /// the page closes here as the window settles, where pages do not move
    /// or it has not started.
    pub(super) fn carry_out(&mut self, tab: TabId) -> Option<Carried> {
        if !self.engine.pages_move() || !self.pages.has_started(tab) {
            return None;
        }
        let released = self.pages.release(tab)?;
        // Its downloads are no longer this window's to stop as it closes.
        let downloads: Vec<DownloadId> = self
            .downloading
            .iter()
            .filter(|(_, of)| **of == tab)
            .map(|(download, _)| *download)
            .collect();
        for download in &downloads {
            self.downloading.remove(download);
        }
        let (asking, staying): (Vec<Asking>, Vec<Asking>) = std::mem::take(&mut self.asking)
            .into_iter()
            .partition(|asking| asking.tab == tab);
        self.asking = staying;
        if self.answering.as_ref().is_some_and(|(request, _)| {
            asking.iter().any(|asking| asking.asked.request == *request)
        }) {
            self.answering = None;
        }
        if self.asked_last.as_ref().is_some_and(|(of, _)| *of == tab) {
            self.asked_last = None;
        }
        let (waiting, staying): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| waiting.tab == tab);
        self.waiting = staying;
        let went = |request: Option<Waited>| {
            request.is_some_and(|request| waiting.iter().any(|waiting| waiting.request == request))
        };
        if went(self.typing) {
            self.typing = None;
        }
        if went(self.waiting_seen) {
            self.waiting_seen = None;
        }
        if self.waiting_last.as_ref().is_some_and(|(of, _)| *of == tab) {
            self.waiting_last = None;
        }
        Some(Carried {
            released,
            downloads,
            asking,
            waiting: waiting
                .into_iter()
                .map(|waiting| (waiting.request, waiting.asked))
                .collect(),
            translation: self.translation_let_go(tab),
            reading: self.reading.let_go(tab),
            capturing: self.sleep_let_go(tab),
            patience: self.patience.let_go(tab),
            went_alone: self.app_links.let_go(tab),
        })
    }

    /// Takes in the page of `tab` another window let go of, with what that
    /// window knew of it: what the page waits on the user for is asked
    /// here.
    pub(super) fn carry_in(
        &mut self,
        tab: TabId,
        carried: Carried,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pages.adopt(tab, carried.released);
        for download in carried.downloads {
            self.downloading.insert(download, tab);
        }
        self.asking.extend(carried.asking);
        for (request, asked) in carried.waiting {
            match (request, asked) {
                (Waited::SignIn(request), WaitedAsk::SignIn(asked)) => {
                    self.sign_in_asked(tab, request, asked, window, cx)
                }
                (Waited::Dialog(request), WaitedAsk::Dialog(asked)) => {
                    self.dialog_asked(tab, request, asked, window, cx)
                }
                (Waited::AppLink(_), WaitedAsk::AppLink(asked)) => {
                    self.app_link_followed(tab, asked, window, cx)
                }
                _ => log::warn!("a page's prompt was not asked again in the window it went to"),
            }
        }
        self.translation_take_up(tab, carried.translation, cx);
        self.reading.take_up(tab, carried.reading);
        if carried.capturing {
            self.capturing(tab, true);
        }
        self.patience.take_up(tab, carried.patience);
        self.app_links.take_up(tab, carried.went_alone);
    }

    /// Takes `tabs` out of the window, in the order given, for another
    /// window to take in with [`Shell::take_moved`]: the window's own tabs
    /// with their pages, where pages move; the pinned tabs and favorites
    /// by their id, staying here. A pinned tab of a window that keeps to
    /// itself goes nowhere. The window settles: a page that does not move
    /// closes here.
    pub(super) fn move_out(
        &mut self,
        tabs: &[TabId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Moving> {
        let mut moving = Vec::new();
        for &id in tabs {
            let Some(tab) = self.session.tab(id) else {
                continue;
            };
            if tab.pinned_address().is_some() {
                if self.shares() {
                    moving.push(Moving::Shared(id));
                }
                continue;
            }
            let Some(tab) = self.session.take_out(id) else {
                continue;
            };
            let carried = self.carry_out(id);
            moving.push(Moving::Own {
                tab: Box::new(tab),
                carried: carried.map(Box::new),
            });
        }
        if !moving.is_empty() {
            self.settle(window, cx);
        }
        moving
    }

    /// Takes in the tabs another window let go of, with their pages and
    /// what that window knew of them, and comes forward on the first: among
    /// the tabs where `pointer` let them go, as links let go there would
    /// open, or else after the tabs of the space shown. A pinned tab or a
    /// favorite shows here, and its page is claimed from the window that
    /// holds it.
    pub fn take_moved(
        &mut self,
        moving: Vec<Moving>,
        pointer: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let landing = pointer.and_then(|pointer| crate::link_drop::landing_here(window, pointer));
        let mut first = None;
        let mut own = 0;
        for moved in moving {
            let id = match moved {
                Moving::Own { tab, carried } => {
                    let id = tab.id();
                    if let Some(carried) = carried {
                        self.carry_in(id, *carried, window, cx);
                    }
                    let id = self.session.take_in(*tab);
                    if let Some(position) = landing {
                        self.session.move_to(id, position + own);
                    }
                    own += 1;
                    id
                }
                Moving::Shared(id) => id,
            };
            first.get_or_insert(id);
        }
        if let Some(first) = first {
            self.session.activate(first);
        }
        self.bar = None;
        window.activate_window();
        self.settle(window, cx);
    }

    /// Moves `tabs` to `to`, another window of the window's kind or a new
    /// one beside it: see [`Shell::move_out`] and [`Shell::take_moved`].
    /// A new window shows the space the first of them was in.
    pub(super) fn move_tabs(
        &mut self,
        tabs: &[TabId],
        to: MoveTo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let placement = crate::window_placement::new_beside(window, cx);
        self.move_tabs_to(tabs, to, Some(placement), None, window, cx);
    }

    /// Moves `tabs` to `to`, as [`Shell::move_tabs`] does: a new window
    /// opens at `placement`, and in another window they land where
    /// `pointer`, a point of that window, let them go.
    pub(super) fn move_tabs_to(
        &mut self,
        tabs: &[TabId],
        to: MoveTo,
        placement: Option<WindowPlacement>,
        pointer: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.mini.is_on() {
            return;
        }
        let space: SpaceId = tabs
            .first()
            .and_then(|tab| self.session.space_of(*tab))
            .unwrap_or_else(|| self.session.shown_space_id());
        let at = Arrival {
            space: Some(space),
            placement,
            private: self.session.is_private(),
            pointer,
        };
        let moving = self.move_out(tabs, window, cx);
        if moving.is_empty() {
            return;
        }
        let (browser, from) = (self.browser.clone(), self.handle);
        cx.defer(move |cx| browser::move_tabs(&browser, from, moving, to, at, cx));
    }

    /// The windows the tabs of this one may move to, the one last in front
    /// first, as the tab menu names them.
    pub(super) fn other_windows(&self, cx: &App) -> Vec<OtherWindow> {
        if self.mini.is_on() {
            return Vec::new();
        }
        let browser = self.browser.read(cx);
        browser
            .windows_to_move_to(self.handle)
            .into_iter()
            .filter_map(|(key, handle)| {
                let shell = handle.read(cx).ok()?;
                Some(shell.as_other_window(key))
            })
            .collect()
    }

    /// The window as another names it in its tab menu.
    fn as_other_window(&self, key: WindowKey) -> OtherWindow {
        OtherWindow {
            key,
            space: self.session.shown_space().name().to_string(),
            title: self.session.active().map(|tab| tab.label().to_string()),
            private: self.session.is_private(),
        }
    }
}
