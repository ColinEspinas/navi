//! A normal window among the others: it claims the pages of the pinned
//! tabs and favorites it has awake, gives them up when another window
//! claims them, publishes what it changed of the shared part, and follows
//! what another window published. See `crate::browser::claim`.

use super::Shell;
use crate::{browser, pages::Released};
use browser_core::{Tab, TabId, session::Shared};
use gpui::{Context, Window};

/// The page of a pinned tab or a favorite a window gave up for another to
/// take in, and the tab as it had it: what its page is doing goes on.
pub struct GivenUp {
    pub released: Released,
    pub tab: Tab,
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
    pub(super) fn share(&mut self, cx: &mut Context<Self>) {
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
            self.pages.adopt(given.tab.id(), given.released);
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
        let released = (self.engine.pages_move() && self.pages.has_started(tab))
            .then(|| self.pages.release(tab))
            .flatten();
        self.settle(window, cx);
        released.map(|released| GivenUp {
            released,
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
}
