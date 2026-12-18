//! What the session lends to the lists of things put aside: the tabs it
//! closed, as the user picks one to reopen, and tabs brought back from a
//! saved session, asleep after those of a space.

use super::{Session, SpaceId, TabId, tab_name};

/// A tab the session keeps to reopen, as a list of them shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClosedTabView {
    /// How far back it was closed: 0 for the last one.
    pub back: usize,
    pub url: String,
    pub title: String,
    /// The name the user gave it, if they gave it one.
    pub name: Option<String>,
}

impl ClosedTabView {
    /// What to call it: the name the user gave it, its title, or its
    /// address when it had neither.
    pub fn label(&self) -> &str {
        if let Some(name) = self.name.as_deref() {
            return name;
        }
        match self.title.trim() {
            "" => crate::address::display(&self.url),
            title => title,
        }
    }
}

/// A tab to bring back from what was saved of it: its address, what its
/// page was called, and the name the user gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Brought<'a> {
    pub url: &'a str,
    pub title: &'a str,
    pub name: Option<&'a str>,
}

impl Session {
    /// The tabs that can be reopened, the last closed first, at most
    /// `most` of them. A private session keeps none.
    pub fn recently_closed(&self, most: usize) -> Vec<ClosedTabView> {
        self.closed
            .iter()
            .rev()
            .take(most)
            .enumerate()
            .map(|(back, closed)| ClosedTabView {
                back,
                url: closed.url.clone(),
                title: closed.title.clone(),
                name: closed.name.clone(),
            })
            .collect()
    }

    /// Reopens the tab closed `back` tabs before the last one, as
    /// [`Session::reopen_closed`] reopens the last: where it was, and goes
    /// to it. `None` when there is no such tab.
    pub fn reopen_closed_at(&mut self, back: usize) -> Option<TabId> {
        let at = self.closed.len().checked_sub(back + 1)?;
        let closed = self.closed.remove(at);
        self.closed.push(closed);
        self.reopen_closed()
    }

    /// Adds `tabs` after the others of the space `space`, asleep, in their
    /// order, and tells their ids. A space that had no active tab has the
    /// first of them. In a private session they are private, as every tab
    /// of it is.
    pub fn bring_back_tabs<'a>(
        &mut self,
        space: SpaceId,
        tabs: impl IntoIterator<Item = Brought<'a>>,
    ) -> Vec<TabId> {
        let Some(at) = self.space_index(space) else {
            return Vec::new();
        };
        let mut brought = Vec::new();
        for tab in tabs {
            let position = self.spaces[at].tabs.len();
            let id = self.insert(at, position, tab.url.to_string(), None, false);
            if let Some(added) = self.tab_mut(id) {
                added.title = tab.title.to_string();
                added.name = tab.name.and_then(tab_name);
            }
            brought.push(id);
        }
        if self.spaces[at].active.is_none() {
            self.spaces[at].active = brought.first().copied();
        }
        brought
    }
}

#[cfg(test)]
mod tests {
    use crate::{Placement, Session};

    fn opened(urls: &[&str]) -> Session {
        let mut session = Session::new();
        for url in urls {
            session.open(*url, Placement::End, true);
        }
        session
    }

    #[test]
    fn the_closed_tabs_are_listed_the_last_first() {
        let mut session = opened(&["https://a.example/", "https://b.example/"]);
        let ids: Vec<_> = session.tabs().iter().map(|tab| tab.id()).collect();
        for id in ids {
            session.close(id);
        }
        let listed = session.recently_closed(10);
        let urls: Vec<&str> = listed.iter().map(|tab| tab.url.as_str()).collect();
        assert_eq!(urls, ["https://b.example/", "https://a.example/"]);
        assert_eq!(listed[1].back, 1);
        assert_eq!(session.recently_closed(1).len(), 1);
    }

    #[test]
    fn a_tab_picked_from_the_list_is_the_one_reopened() {
        let mut session = opened(&[
            "https://a.example/",
            "https://b.example/",
            "https://c.example/",
        ]);
        let ids: Vec<_> = session.tabs().iter().map(|tab| tab.id()).collect();
        for id in ids {
            session.close(id);
        }
        let reopened = session.reopen_closed_at(1).expect("a tab to reopen");
        assert_eq!(
            session.tab(reopened).map(|tab| tab.url()),
            Some("https://b.example/")
        );
        // The others are still there, in their order.
        let left: Vec<String> = session
            .recently_closed(10)
            .into_iter()
            .map(|tab| tab.url)
            .collect();
        assert_eq!(left, ["https://c.example/", "https://a.example/"]);
        assert_eq!(session.reopen_closed_at(5), None);
    }

    #[test]
    fn tabs_brought_back_come_asleep_after_the_others() {
        let mut session = opened(&["https://kept.example/"]);
        let space = session.shown_space_id();
        let brought = session.bring_back_tabs(
            space,
            [
                super::Brought {
                    url: "https://one.example/",
                    title: "One",
                    name: None,
                },
                super::Brought {
                    url: "https://two.example/",
                    title: "Two",
                    name: Some("  my   two "),
                },
            ],
        );
        assert_eq!(brought.len(), 2);
        let tabs = session.tabs();
        assert_eq!(tabs.len(), 3);
        assert_eq!(tabs[1].url(), "https://one.example/");
        assert!(!tabs[1].is_awake());
        assert_eq!(tabs[2].label(), "my two");
        // The space had an active tab: it keeps it.
        assert_eq!(
            session.active().map(|tab| tab.url()),
            Some("https://kept.example/")
        );
    }

    #[test]
    fn a_space_with_no_active_tab_has_the_first_brought_back() {
        let mut session = Session::new();
        let space = session
            .add_space("Read later", crate::SpaceIcon::Article, None)
            .expect("a space");
        let brought = session.bring_back_tabs(
            space,
            [super::Brought {
                url: "https://one.example/",
                title: "",
                name: None,
            }],
        );
        assert_eq!(
            session.space(space).and_then(|space| space.active_id()),
            brought.first().copied()
        );
    }
}
