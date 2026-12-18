//! The Chrome Web Store where extensions do not run.
//!
//! Where pages run no extension (`engine::EXTENSIONS` is false, on macOS
//! for now), the store still offers to add them, and Chrome's dialog still
//! asks whether to: nothing then runs, and the store may say nothing. The
//! user is told over the page as a tab comes to the store, before they try,
//! and again when they agree to add one, which the engine does not fetch
//! (`PageEvent::ExtensionRefused`). Where extensions run, none of this is
//! heard.

use super::Shell;
use browser_core::TabId;
use engine::PageEvent;
use gpui::Context;
use std::{collections::HashSet, time::Duration};

/// What the user is told as a tab comes to the store.
const NOT_HERE: &str = "Extensions don't run on macOS yet";
/// What the user is told when they agreed to add one.
const NOT_ADDED: &str = "Extensions don't run on macOS yet. Nothing was added.";
/// How long either stays: a sentence to read, not a word.
const TOLD_FOR: Duration = Duration::from_millis(3000);

/// The tabs on a page of the store, which were told so as they came.
#[derive(Default)]
pub(super) struct WebStoreVisits {
    on_store: HashSet<TabId>,
}

impl WebStoreVisits {
    /// Takes in that `tab` is now at `url`: whether it just came to the
    /// store from elsewhere. Going from one of the store's pages to another
    /// is staying.
    fn came(&mut self, tab: TabId, url: &str) -> bool {
        if engine::is_web_store(url) {
            self.on_store.insert(tab)
        } else {
            self.on_store.remove(&tab);
            false
        }
    }
}

impl Shell {
    /// Hears what a tab's page says, for what is told of the store.
    pub(super) fn web_store_page_event(
        &mut self,
        tab: TabId,
        event: &PageEvent,
        cx: &mut Context<Self>,
    ) {
        if engine::EXTENSIONS {
            return;
        }
        let told = match event {
            PageEvent::Url(url) if self.web_store_visits.came(tab, url) => NOT_HERE,
            PageEvent::ExtensionRefused => NOT_ADDED,
            _ => return,
        };
        self.tell_for(Some(tab), told, None, None, TOLD_FOR, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_is_told_once_as_it_comes_to_the_store() {
        let mut visits = WebStoreVisits::default();
        let (tab, other) = (TabId::from_u64(1), TabId::from_u64(2));
        let store = "https://chromewebstore.google.com/category/extensions";
        let detail =
            "https://chromewebstore.google.com/detail/bitwarden/nngceckbapebfimnlniiiahkandclblb";
        assert!(!visits.came(tab, "https://example.com/"));
        assert!(visits.came(tab, store));
        assert!(!visits.came(tab, detail));
        assert!(visits.came(other, detail));
        assert!(!visits.came(tab, "https://example.com/"));
        assert!(visits.came(tab, detail));
    }
}
