//! A tab's menu: what can be done with a tab the user pointed at, in the
//! sidebar or in the tab strip.
//!
//! The actions are done to that tab, which may not be the one in view: none
//! of them shows the keys of a command, which are for the tab in view.

use crate::context_menu::{Action, Item};
use browser_core::Tab;

/// The actions for `tab`, in the groups the menu rules off. `alone` says it
/// is the only tab.
pub fn groups(tab: &Tab, alone: bool) -> Vec<Vec<Item>> {
    // A built-in page is shown once and has no address to give.
    let page = tab.built_in().is_none();
    vec![
        vec![
            // A tab that sleeps has nothing loaded to load again.
            Item::new("Reload", Action::ReloadTab).enabled(tab.has_page()),
            Item::new("Duplicate", Action::DuplicateTab).enabled(page),
            Item::new(
                "Copy address",
                Action::Copy {
                    text: tab.url().to_string(),
                    told: "Link copied",
                },
            )
            .enabled(page),
        ],
        vec![
            Item::new("Close", Action::CloseTab),
            Item::new("Close other tabs", Action::CloseOtherTabs).enabled(!alone),
        ],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{BuiltIn, Placement, Session};

    fn shown(groups: &[Vec<Item>]) -> Vec<Vec<(String, bool)>> {
        groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|item| (item.label.to_string(), item.enabled))
                    .collect()
            })
            .collect()
    }

    fn row(label: &str, enabled: bool) -> (String, bool) {
        (label.to_string(), enabled)
    }

    #[test]
    fn a_tab_with_a_page_offers_all_of_it() {
        let mut session = Session::new();
        let tab = session.open("https://example.org/", Placement::End, true);
        session.open("https://example.com/", Placement::End, false);
        let groups = groups(session.tab(tab).expect("the tab just opened"), false);
        assert_eq!(
            shown(&groups),
            [
                vec![
                    row("Reload", true),
                    row("Duplicate", true),
                    row("Copy address", true)
                ],
                vec![row("Close", true), row("Close other tabs", true)],
            ]
        );
        assert_eq!(
            groups[0][2].action,
            Action::Copy {
                text: "https://example.org/".into(),
                told: "Link copied"
            }
        );
    }

    #[test]
    fn a_tab_that_sleeps_has_nothing_to_reload() {
        let mut session = Session::new();
        session.open("https://example.org/", Placement::End, false);
        session.open("https://example.com/", Placement::End, true);
        // Restored, only the tab in view is awake.
        let session = Session::restore(session.snapshot());
        let groups = groups(&session.tabs()[0], false);
        assert_eq!(
            shown(&groups)[0],
            [
                row("Reload", false),
                row("Duplicate", true),
                row("Copy address", true)
            ]
        );
    }

    #[test]
    fn the_only_tab_has_no_others_to_close() {
        let mut session = Session::new();
        let tab = session.open("https://example.org/", Placement::End, true);
        let groups = groups(session.tab(tab).expect("the tab just opened"), true);
        assert_eq!(
            shown(&groups)[1],
            [row("Close", true), row("Close other tabs", false)]
        );
    }

    #[test]
    fn a_built_in_page_is_only_closed() {
        let mut session = Session::new();
        let tab = session.open(BuiltIn::Settings.url(), Placement::End, true);
        session.open("https://example.org/", Placement::End, false);
        let groups = groups(session.tab(tab).expect("the tab just opened"), false);
        assert_eq!(
            shown(&groups)[0],
            [
                row("Reload", false),
                row("Duplicate", false),
                row("Copy address", false)
            ]
        );
    }
}
