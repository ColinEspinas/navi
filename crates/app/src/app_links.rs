//! App links: which of those a page follows are put to the user.
//!
//! An app link opens another program, so none is handed to the system
//! before the user agreed to it. What the user followed is always asked. A
//! page that goes to one by itself is asked about once: a page that keeps
//! trying is not let to wear the user down.

use browser_core::TabId;
use std::collections::HashSet;

/// The tabs whose page went to an app link by itself since it was loaded.
#[derive(Default)]
pub struct AppLinks {
    went_alone: HashSet<TabId>,
}

impl AppLinks {
    /// Whether the user is asked about an app link the page of `tab`
    /// followed: `by_user` says the user followed it, with a press or a
    /// key.
    pub fn may_ask(&mut self, tab: TabId, by_user: bool) -> bool {
        by_user || self.went_alone.insert(tab)
    }

    /// The tab's page is loaded anew, or gone.
    pub fn forget(&mut self, tab: TabId) {
        self.went_alone.remove(&tab);
    }

    /// The page of `tab` goes to another window: whether it went to an app
    /// link by itself goes with it, for [`AppLinks::take_up`] there.
    pub fn let_go(&mut self, tab: TabId) -> bool {
        self.went_alone.remove(&tab)
    }

    /// The page of `tab` comes from another window, where it had gone to an
    /// app link by itself or not.
    pub fn take_up(&mut self, tab: TabId, went_alone: bool) {
        if went_alone {
            self.went_alone.insert(tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_user_followed_is_always_asked() {
        let mut links = AppLinks::default();
        let tab = TabId::from_u64(1);
        assert!(links.may_ask(tab, true));
        assert!(links.may_ask(tab, true));
    }

    #[test]
    fn a_page_that_goes_alone_is_asked_about_once_until_it_loads_anew() {
        let mut links = AppLinks::default();
        let (tab, other) = (TabId::from_u64(1), TabId::from_u64(2));
        assert!(links.may_ask(tab, false));
        assert!(!links.may_ask(tab, false));
        // What the user follows there is still asked.
        assert!(links.may_ask(tab, true));
        // Another tab has its own turn.
        assert!(links.may_ask(other, false));
        links.forget(tab);
        assert!(links.may_ask(tab, false));
        assert!(!links.may_ask(other, false));
    }
}
