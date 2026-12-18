//! Pages that hand some of the links the user follows to the application:
//! those of an installed app, whose links to other sites open in the
//! browser and not in the app's window.
//!
//! A link the user follows in the main frame of such a page, to an address
//! the application said leads out, is not followed: the page stays where it
//! is, and the application is told as it is of a link meant for a new tab
//! ([`PageEvent::OpenRequested`]). Where a server or a script sends the page,
//! and what a form sends, is followed as everywhere: a site that signs its
//! user in elsewhere comes back to the app.
//!
//! What leads out is the application's to say, per page, before or while
//! the page loads. The pages are named on the main thread, which is CEF's,
//! where they are asked about as well.
//!
//! [`PageEvent::OpenRequested`]: crate::PageEvent::OpenRequested

use crate::PageId;
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// Says whether a link to an address leads out of a page's part of the web.
pub type LeadsOut = Rc<dyn Fn(&str) -> bool>;

thread_local! {
    static HANDED: RefCell<HashMap<PageId, LeadsOut>> = RefCell::new(HashMap::new());
}

/// Has `page` hand the links that `leads_out` says lead out to the
/// application, or follow all of them again.
pub(crate) fn hand_out(page: PageId, leads_out: Option<LeadsOut>) {
    HANDED.with_borrow_mut(|handed| match leads_out {
        Some(leads_out) => {
            handed.insert(page, leads_out);
        }
        None => {
            handed.remove(&page);
        }
    });
}

/// Whether a link to `url` the user followed in `page` is the
/// application's to open.
pub(crate) fn leads_out(page: PageId, url: &str) -> bool {
    let leads_out = HANDED.with_borrow(|handed| handed.get(&page).cloned());
    leads_out.is_some_and(|leads_out| leads_out(url))
}

/// Whether a navigation is the user following a link: of the kind links
/// are, by a press of theirs, asking for an address without sending
/// anything, and not where a server sent the page.
pub(crate) fn is_followed_link(
    transition: u32,
    method: &str,
    by_user: bool,
    redirect: bool,
) -> bool {
    /// The part of a transition that says where it comes from: a link is
    /// 0, Chromium's `PAGE_TRANSITION_LINK`.
    const SOURCE: u32 = 0xff;
    by_user && !redirect && transition & SOURCE == 0 && method.eq_ignore_ascii_case("GET")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_link_the_user_followed_is_handed_out() {
        // A link pressed, with Chromium's qualifiers of a link.
        assert!(is_followed_link(0x3000_0000, "GET", true, false));
        // A form sent, a page that sent itself on, a server's redirect.
        assert!(!is_followed_link(7, "GET", true, false));
        assert!(!is_followed_link(0, "POST", true, false));
        assert!(!is_followed_link(0, "GET", false, false));
        assert!(!is_followed_link(0, "GET", true, true));
        // An address typed or given by the application.
        assert!(!is_followed_link(1, "GET", true, false));
    }

    #[test]
    fn a_page_hands_out_what_it_was_told_until_told_otherwise() {
        let page = PageId(7);
        assert!(!leads_out(page, "https://elsewhere.example/"));
        hand_out(page, Some(Rc::new(|url: &str| url.contains("elsewhere"))));
        assert!(leads_out(page, "https://elsewhere.example/"));
        assert!(!leads_out(page, "https://home.example/"));
        hand_out(page, None);
        assert!(!leads_out(page, "https://elsewhere.example/"));
    }
}
