//! A tab's menu: what can be done with a tab the user pointed at, in the
//! sidebar or in the tab strip.
//!
//! The actions are done to that tab, which may not be the one in view: none
//! of them shows the keys of a command, which are for the tab in view or
//! the one under the pointer (see [`crate::aimed_tab`]), not the menu's.
//!
//! A tab goes to another space of its window from here: the menu names each
//! of the others.
//!
//! On a tab picked with others, the menu is the one of all the tabs picked
//! ([`picked_groups`]): what it offers is done to each of them.

use crate::context_menu::{Action, Item};
use browser_core::{Session, Tab, TabId, space};

/// The actions for `tab`, one of the tabs of `session`, in the groups the
/// menu rules off.
pub fn groups(session: &Session, tab: &Tab) -> Vec<Vec<Item>> {
    if tab.is_favorite() {
        return favorite_groups(session, tab);
    }
    // A built-in page is shown once and has no address to give.
    let page = tab.built_in().is_none();
    // A private tab is not kept, so there is nothing to pin.
    let pin = if tab.is_pinned() {
        Item::new("Unpin", Action::UnpinTab)
    } else {
        Item::new("Pin", Action::PinTab).enabled(!tab.is_private())
    };
    // The pinned tabs stay when the others are closed: beside them alone, a
    // tab has no other to close.
    let others = session.others_to_close(tab.id()).next().is_some();
    // Only a page of a site has something to give back by sleeping. The
    // active tab sleeps once another of its space is gone to: there must be
    // one.
    let sleeps =
        tab.has_page() && (session.active_id() != Some(tab.id()) || session.tabs().len() > 1);
    // The tabs of a split are shown alone again, and one of three or more
    // leaves the others together. Another tab joins the active tab's
    // split, or makes one with it; the active tab is shown beside a new
    // one.
    let split = match (session.split_of(tab.id()), session.active_id()) {
        (Some(split), _) if split.tabs().count() > 2 => vec![
            Item::new("Remove from split view", Action::LeaveSplit),
            Item::new("Unsplit view", Action::Unsplit),
        ],
        (Some(_), _) => vec![Item::new("Unsplit view", Action::Unsplit)],
        (None, Some(active)) if active == tab.id() => {
            vec![Item::new("Split with new tab", Action::SplitWith)]
        }
        (None, active) => vec![
            Item::new("Open in split view", Action::SplitWith)
                .enabled(active.is_some_and(|active| session.can_join(active, tab.id()))),
        ],
    };
    let mut groups = vec![
        vec![
            // A tab that sleeps has nothing loaded to load again.
            Item::new("Reload", Action::ReloadTab).enabled(tab.has_page()),
            Item::new("Duplicate", Action::DuplicateTab).enabled(page),
            pin,
            grouping(session, tab),
            Item::new(
                "Copy address",
                Action::Copy {
                    text: tab.url().to_string(),
                    told: "Link copied",
                },
            )
            .enabled(page),
        ]
        .into_iter()
        .chain(split)
        // Nor to keep in every space.
        .chain([Item::new("Add to favorites", Action::AddToFavorites).enabled(!tab.is_private())])
        // A panel opens in every window, and keeps what its site stores.
        .chain([Item::new("Add as panel", Action::AddAsPanel).enabled(page && !tab.is_private())])
        // An app keeps the site in a window and a program of its own.
        .chain([Item::new("Install as app…", Action::InstallAsApp)
            .enabled(!tab.is_private() && browser_core::web_apps::can_be_app(tab.url()))])
        .chain(naming(tab))
        .collect(),
        vec![
            Item::new("Put to sleep", Action::SleepTab).enabled(sleeps),
            // A pinned tab's close button puts it back: this closes it.
            match tab.is_pinned() {
                true => Item::new("Unpin and close", Action::UnpinAndClose),
                false => Item::new("Close", Action::CloseTab),
            },
            Item::new("Close other tabs", Action::CloseOtherTabs).enabled(others),
        ],
    ];
    // The other spaces, in their order, between what is done to the tab and
    // closing it.
    let here = session.space_of(tab.id());
    let mut spaces: Vec<Item> = session
        .spaces()
        .iter()
        .filter(|space| Some(space.id()) != here)
        .map(|space| {
            Item::new(
                format!("Move to {}", space.name()),
                Action::MoveToSpace(space.id()),
            )
        })
        .collect();
    if !spaces.is_empty() {
        // Its site opens in the tab's own space: from among others alone
        // does that mean anything. Never for a private tab, which no link
        // is sent to.
        let site = Some(tab)
            .filter(|tab| !tab.is_private())
            .and_then(|tab| space::site_to_claim(tab.url()));
        if let Some(site) = site {
            let claimed = here
                .and_then(|here| session.space(here))
                .is_some_and(|here| here.claimed_sites().contains(&site));
            spaces.push(match claimed {
                true => Item::new(
                    format!("Stop opening {site} here"),
                    Action::ClaimSite(false),
                ),
                false => Item::new(format!("Always open {site} here"), Action::ClaimSite(true)),
            });
        }
        groups.insert(1, spaces);
    }
    // A pinned tab gone elsewhere goes back, or stays pinned where it is.
    if tab.is_away_from_pin() {
        groups.insert(
            1,
            vec![
                Item::new("Back to pinned address", Action::BackToPinned),
                Item::new("Pin this address", Action::PinHere),
            ],
        );
    }
    groups
}

/// The actions for `tabs`, two tabs or more picked together (see
/// [`browser_core::TabSelection`]), in the order the list shows them: each
/// is done to all of them. `muted` is whether every one whose page runs is
/// muted, `None` when none has a page running.
pub fn picked_groups(session: &Session, tabs: &[TabId], muted: Option<bool>) -> Vec<Vec<Item>> {
    let picked: Vec<&Tab> = tabs.iter().filter_map(|tab| session.tab(*tab)).collect();
    let pages: Vec<&Tab> = picked
        .iter()
        .copied()
        .filter(|tab| tab.built_in().is_none())
        .collect();
    let pin = if picked.iter().all(|tab| tab.is_pinned()) {
        Item::new("Unpin", Action::UnpinTab)
    } else {
        Item::new("Pin", Action::PinTab).enabled(
            picked
                .iter()
                .any(|tab| !tab.is_pinned() && !tab.is_private()),
        )
    };
    // A split is of tabs of one kind; more than it holds are refused with
    // a word.
    let one_kind = picked
        .windows(2)
        .all(|pair| pair[0].is_pinned() == pair[1].is_pinned());
    let addresses: Vec<&str> = pages.iter().map(|tab| tab.url()).collect();
    // Pinned tabs make a folder, the others a group: not both at once.
    let together = match picked.iter().all(|tab| tab.is_pinned()) {
        true => Item::new(
            format!("New folder with {} tabs", picked.len()),
            Action::GroupTab,
        ),
        false => {
            Item::new(format!("Group {} tabs", picked.len()), Action::GroupTab).enabled(one_kind)
        }
    };
    let mut groups = vec![
        vec![
            Item::new("Reload", Action::ReloadTab).enabled(picked.iter().any(|tab| tab.has_page())),
            Item::new("Duplicate", Action::DuplicateTab).enabled(!pages.is_empty()),
            pin,
            together,
            Item::new(
                "Copy addresses",
                Action::Copy {
                    text: addresses.join("\n"),
                    told: "Links copied",
                },
            )
            .enabled(!addresses.is_empty()),
            Item::new("Open in split view", Action::SplitWith).enabled(one_kind),
            Item::new("Add to favorites", Action::AddToFavorites)
                .enabled(picked.iter().any(|tab| !tab.is_private())),
        ],
        vec![
            Item::new("Put to sleep", Action::SleepTab)
                .enabled(pages.iter().any(|tab| tab.has_page())),
            Item::new(format!("Close {} tabs", picked.len()), Action::CloseTab),
        ],
    ];
    if let (Some(muted), Some(last)) = (muted, groups.last_mut()) {
        last.insert(0, sound(muted));
    }
    // The other spaces, in their order, as for one tab.
    let here = tabs.first().and_then(|tab| session.space_of(*tab));
    let spaces: Vec<Item> = session
        .spaces()
        .iter()
        .filter(|space| Some(space.id()) != here)
        .map(|space| {
            Item::new(
                format!("Move to {}", space.name()),
                Action::MoveToSpace(space.id()),
            )
        })
        .collect();
    if !spaces.is_empty() {
        groups.insert(1, spaces);
    }
    groups
}

/// The action that puts a tab with others: a pinned tab in a new folder,
/// another in a new group, or out of the group it is in.
fn grouping(session: &Session, tab: &Tab) -> Item {
    match (tab.is_pinned(), session.group_of(tab.id())) {
        (true, _) => Item::new("New folder with tab", Action::GroupTab),
        (false, Some(_)) => Item::new("Remove from group", Action::RemoveFromGroup),
        (false, None) => Item::new("New group with tab", Action::GroupTab),
    }
}

/// The actions that name a tab: renaming it, and taking its name back
/// once it has one.
fn naming(tab: &Tab) -> Vec<Item> {
    let mut items = vec![Item::new("Rename", Action::RenameTab)];
    if tab.name().is_some() {
        items.push(Item::new("Reset name", Action::ResetTabName));
    }
    items
}

/// What keeps a tab's page or gives its address: a picture of the page,
/// the QR code of the address. Placed by the shell, before closing the tab.
/// Only a page of the web, loaded, has something to capture, and only an
/// address of the web is opened on a phone.
pub fn sharing(tab: &Tab) -> Vec<Item> {
    let page = tab.built_in().is_none();
    let web = page && (tab.url().starts_with("https://") || tab.url().starts_with("http://"));
    vec![
        Item::new("Capture", Action::CaptureTab).enabled(page && tab.has_page()),
        Item::new("Share as QR code", Action::ShareTabAsQrCode).enabled(web),
    ]
}

/// The action that mutes a tab, or lets it be heard: placed by the shell,
/// which knows whether the tab is muted, before putting it to sleep.
pub fn sound(muted: bool) -> Item {
    Item::new(if muted { "Unmute" } else { "Mute" }, Action::ToggleMuted)
}

/// The action that keeps the tab's site awake, or lets it sleep again:
/// placed by the shell, which knows the site settings, after putting the
/// tab to sleep. Only a site of the web has tabs to keep awake; a private
/// tab leaves nothing of its site in the profile.
pub fn wakefulness(tab: &Tab, kept_awake: bool) -> Option<Item> {
    let url = tab.url();
    let web = url.starts_with("https://") || url.starts_with("http://");
    (web && tab.built_in().is_none() && !tab.is_private()).then(|| match kept_awake {
        true => Item::new("Stop keeping awake", Action::KeepAwake(false)),
        false => Item::new("Keep awake", Action::KeepAwake(true)),
    })
}

/// The actions for a favorite: of every space, it moves to none and is
/// split with none.
fn favorite_groups(session: &Session, tab: &Tab) -> Vec<Vec<Item>> {
    let page = tab.built_in().is_none();
    // The tab in view sleeps once another is gone to: a favorite is of no
    // space whose next tab would be.
    let sleeps = tab.has_page() && session.active_id() != Some(tab.id());
    let mut groups = vec![
        vec![
            Item::new("Reload", Action::ReloadTab).enabled(tab.has_page()),
            Item::new("Duplicate", Action::DuplicateTab).enabled(page),
            Item::new("Remove from favorites", Action::RemoveFromFavorites),
            Item::new(
                "Copy address",
                Action::Copy {
                    text: tab.url().to_string(),
                    told: "Link copied",
                },
            )
            .enabled(page),
        ]
        .into_iter()
        .chain(naming(tab))
        .collect(),
        vec![
            Item::new("Put to sleep", Action::SleepTab).enabled(sleeps),
            Item::new("Close", Action::CloseTab),
        ],
    ];
    if tab.is_away_from_pin() {
        groups.insert(
            1,
            vec![
                Item::new("Back to pinned address", Action::BackToPinned),
                Item::new("Pin this address", Action::PinHere),
            ],
        );
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{BuiltIn, Placement, SpaceIcon, TabId};

    /// The menu of a tab of `session`, as it is shown: the name of each
    /// action, and whether it can be taken.
    fn shown(session: &Session, tab: TabId) -> Vec<Vec<(String, bool)>> {
        let tab = session.tab(tab).expect("a tab of the session");
        groups(session, tab)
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

    /// A session with a tab on each of `urls`, the last one in view.
    fn session_of(urls: &[&str]) -> (Session, Vec<TabId>) {
        let mut session = Session::new();
        let tabs = urls
            .iter()
            .map(|url| session.open(*url, Placement::End, true))
            .collect();
        (session, tabs)
    }

    #[test]
    fn a_tab_with_a_page_offers_all_of_it() {
        let (session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        assert_eq!(
            shown(&session, tabs[0]),
            [
                vec![
                    row("Reload", true),
                    row("Duplicate", true),
                    row("Pin", true),
                    row("New group with tab", true),
                    row("Copy address", true),
                    row("Open in split view", true),
                    row("Add to favorites", true),
                    row("Add as panel", true),
                    row("Install as app…", true),
                    row("Rename", true)
                ],
                vec![
                    row("Put to sleep", true),
                    row("Close", true),
                    row("Close other tabs", true)
                ],
            ]
        );
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        let groups = groups(&session, tab);
        assert_eq!(groups[0][2].action, Action::PinTab);
        assert_eq!(groups[0][3].action, Action::GroupTab);
        assert_eq!(
            groups[0][4].action,
            Action::Copy {
                text: "https://example.org/".into(),
                told: "Link copied"
            }
        );
    }

    fn shown_picked(
        session: &Session,
        tabs: &[TabId],
        muted: Option<bool>,
    ) -> Vec<Vec<(String, bool)>> {
        picked_groups(session, tabs, muted)
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|item| (item.label.to_string(), item.enabled))
                    .collect()
            })
            .collect()
    }

    #[test]
    fn tabs_picked_together_have_one_menu_for_all_of_them() {
        let (session, tabs) = session_of(&[
            "https://example.org/",
            BuiltIn::Settings.url(),
            "https://example.com/",
        ]);
        assert_eq!(
            shown_picked(&session, &tabs, Some(false)),
            [
                vec![
                    row("Reload", true),
                    row("Duplicate", true),
                    row("Pin", true),
                    row("Group 3 tabs", true),
                    row("Copy addresses", true),
                    row("Open in split view", true),
                    row("Add to favorites", true),
                ],
                vec![
                    row("Mute", true),
                    row("Put to sleep", true),
                    row("Close 3 tabs", true),
                ],
            ]
        );
        // The addresses of the pages, one a line; a built-in page has none.
        let groups = picked_groups(&session, &tabs, None);
        assert_eq!(groups[0][3].action, Action::GroupTab);
        assert_eq!(
            groups[0][4].action,
            Action::Copy {
                text: "https://example.org/\nhttps://example.com/".into(),
                told: "Links copied"
            }
        );
        // With no page running, nothing to mute.
        assert_eq!(groups[1].len(), 2);
    }

    #[test]
    fn tabs_picked_together_are_unpinned_together_and_split_of_one_kind() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.pin(tabs[0]);
        let picked = shown_picked(&session, &tabs, None);
        assert_eq!(picked[0][2], row("Pin", true));
        // Pinned tabs and others make neither a folder nor a group.
        assert_eq!(picked[0][3], row("Group 3 tabs", false));
        assert_eq!(picked[0][5], row("Open in split view", false));
        session.pin(tabs[1]);
        session.pin(tabs[2]);
        let picked = shown_picked(&session, &tabs, None);
        assert_eq!(picked[0][2], row("Unpin", true));
        assert_eq!(picked[0][3], row("New folder with 3 tabs", true));
        assert_eq!(picked[0][5], row("Open in split view", true));
        // Muted all, they are let be heard together.
        assert_eq!(
            shown_picked(&session, &tabs, Some(true))[1][0],
            row("Unmute", true)
        );
    }

    #[test]
    fn tabs_picked_together_move_to_another_space_together() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        let groups = picked_groups(&session, &tabs, None);
        assert_eq!(
            groups[1],
            [Item::new("Move to Work", Action::MoveToSpace(work))]
        );
    }

    #[test]
    fn a_site_of_the_web_is_kept_awake_or_let_sleep_from_its_tab() {
        let (mut session, tabs) = session_of(&["https://example.org/", BuiltIn::Settings.url()]);
        let private = session.open_private("https://secret.example/", Placement::End, true);
        let item = |tab: TabId, kept: bool| {
            let tab = session.tab(tab).expect("a tab of the session");
            wakefulness(tab, kept).map(|item| (item.label.to_string(), item.action))
        };
        assert_eq!(
            item(tabs[0], false),
            Some(("Keep awake".to_string(), Action::KeepAwake(true)))
        );
        assert_eq!(
            item(tabs[0], true),
            Some(("Stop keeping awake".to_string(), Action::KeepAwake(false)))
        );
        // A built-in page has no site; a private tab keeps none.
        assert_eq!(item(tabs[1], false), None);
        assert_eq!(item(private, false), None);
    }

    #[test]
    fn a_page_of_the_web_is_captured_and_shared_from_its_tab() {
        let (session, tabs) = session_of(&["https://example.org/", BuiltIn::Settings.url()]);
        let sharing = |tab: TabId| -> Vec<(String, bool)> {
            let tab = session.tab(tab).expect("a tab of the session");
            sharing(tab)
                .iter()
                .map(|item| (item.label.to_string(), item.enabled))
                .collect()
        };
        assert_eq!(
            sharing(tabs[0]),
            [row("Capture", true), row("Share as QR code", true)]
        );
        // A built-in page is the browser's: nothing of it to give.
        assert_eq!(
            sharing(tabs[1]),
            [row("Capture", false), row("Share as QR code", false)]
        );
        // A tab asleep has no page to capture, and an address to give.
        let session = Session::restore(session.snapshot());
        let asleep = session.tabs()[0].id();
        let tab = session.tab(asleep).expect("a tab of the session");
        let items: Vec<bool> = sharing_of(tab);
        assert_eq!(items, [false, true]);
    }

    fn sharing_of(tab: &Tab) -> Vec<bool> {
        sharing(tab).iter().map(|item| item.enabled).collect()
    }

    #[test]
    fn a_tab_that_sleeps_has_nothing_to_reload() {
        let (session, _) = session_of(&["https://example.org/", "https://example.com/"]);
        // Restored, only the tab in view is awake.
        let session = Session::restore(session.snapshot());
        assert_eq!(
            shown(&session, session.tabs()[0].id())[0],
            [
                row("Reload", false),
                row("Duplicate", true),
                row("Pin", true),
                row("New group with tab", true),
                row("Copy address", true),
                row("Open in split view", true),
                row("Add to favorites", true),
                row("Add as panel", true),
                row("Install as app…", true),
                row("Rename", true)
            ]
        );
        // Nor anything to put to sleep.
        assert_eq!(
            shown(&session, session.tabs()[0].id())[1][0],
            row("Put to sleep", false)
        );
    }

    #[test]
    fn the_only_tab_has_no_others_to_close_nor_to_go_to_as_it_sleeps() {
        let (session, tabs) = session_of(&["https://example.org/"]);
        assert_eq!(
            shown(&session, tabs[0])[1],
            [
                row("Put to sleep", false),
                row("Close", true),
                row("Close other tabs", false)
            ]
        );
    }

    #[test]
    fn the_active_tab_is_put_to_sleep_when_there_is_another_to_go_to() {
        let (session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert_eq!(shown(&session, tabs[1])[1][0], row("Put to sleep", true));
        assert_eq!(
            groups(&session, session.tab(tabs[1]).expect("a tab"))[1][0].action,
            Action::SleepTab
        );
    }

    #[test]
    fn a_built_in_page_is_pinned_and_closed_and_no_more() {
        let (session, tabs) = session_of(&[BuiltIn::Settings.url(), "https://example.org/"]);
        assert_eq!(
            shown(&session, tabs[0])[0],
            [
                row("Reload", false),
                row("Duplicate", false),
                row("Pin", true),
                row("New group with tab", true),
                row("Copy address", false),
                row("Open in split view", true),
                row("Add to favorites", true),
                // Nor can it be a panel: the browser draws it.
                row("Add as panel", false),
                row("Install as app…", false),
                row("Rename", true)
            ]
        );
        // It has nothing to give back by sleeping.
        assert_eq!(shown(&session, tabs[0])[1][0], row("Put to sleep", false));
    }

    #[test]
    fn a_private_tab_is_not_offered_to_be_pinned() {
        let (mut session, _) = session_of(&["https://example.org/"]);
        let private = session.open_private("https://example.com/", Placement::End, true);
        assert_eq!(shown(&session, private)[0][2], row("Pin", false));
    }

    #[test]
    fn a_pinned_tab_is_unpinned_from_its_menu() {
        let (mut session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        session.pin(tabs[1]);
        let tab = session.tab(tabs[1]).expect("a tab of the session");
        let groups = groups(&session, tab);
        assert_eq!(groups[0][2].label.as_ref(), "Unpin");
        assert_eq!(groups[0][2].action, Action::UnpinTab);
        // It makes a folder, as the others make a group.
        assert_eq!(groups[0][3].label.as_ref(), "New folder with tab");
        assert_eq!(groups[0][3].action, Action::GroupTab);
        // Its close button puts it back: its menu closes it for good.
        assert_eq!(shown(&session, tabs[1])[1][1], row("Unpin and close", true));
        assert_eq!(
            shown(&session, tabs[0])[1][1],
            row("Close", true),
            "a tab that is not pinned is closed"
        );
    }

    #[test]
    fn closing_the_other_tabs_is_offered_when_one_of_them_is_not_pinned() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        let close_others = |session: &Session, tab: TabId| shown(session, tab)[1][2].clone();
        session.pin(tabs[0]);
        // Beside a pinned tab and one that is not, the latter would close.
        assert_eq!(
            close_others(&session, tabs[1]),
            row("Close other tabs", true)
        );
        assert_eq!(
            close_others(&session, tabs[0]),
            row("Close other tabs", true)
        );
        // Beside pinned tabs alone, nothing would.
        session.pin(tabs[1]);
        assert_eq!(
            close_others(&session, tabs[2]),
            row("Close other tabs", false)
        );
        session.pin(tabs[2]);
        assert_eq!(
            close_others(&session, tabs[0]),
            row("Close other tabs", false)
        );
    }

    #[test]
    fn a_tab_is_moved_to_any_other_space_of_its_window() {
        let (mut session, tabs) = session_of(&["a"]);
        // With one space there is nowhere else to go.
        assert_eq!(shown(&session, tabs[0]).len(), 2);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        let play = session
            .add_space("Play", SpaceIcon::Star, None)
            .expect("a session that is kept has spaces");
        assert_eq!(
            shown(&session, tabs[0])[1],
            [row("Move to Work", true), row("Move to Play", true)]
        );
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        assert_eq!(
            groups(&session, tab)[1][1].action,
            Action::MoveToSpace(play)
        );
        // From another space, the first is offered and not its own.
        session.move_to_space(tabs[0], work);
        assert_eq!(
            shown(&session, tabs[0])[1],
            [row("Move to Home", true), row("Move to Play", true)]
        );
    }

    #[test]
    fn the_site_of_a_tab_is_claimed_for_its_space_among_others() {
        let (mut session, tabs) = session_of(&["https://www.github.com/colin"]);
        // With one space, its links open there anyway.
        assert_eq!(shown(&session, tabs[0]).len(), 2);
        session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        assert_eq!(
            shown(&session, tabs[0])[1],
            [
                row("Move to Work", true),
                row("Always open github.com here", true)
            ]
        );
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        assert_eq!(groups(&session, tab)[1][1].action, Action::ClaimSite(true));
        let home = session.shown_space_id();
        session.claim_site_of(home, "https://github.com/");
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        assert_eq!(
            groups(&session, tab)[1][1],
            Item::new("Stop opening github.com here", Action::ClaimSite(false))
        );
        // A private tab's site is not claimed, nor a built-in page's.
        let private = session.open_private("https://example.org/", Placement::End, true);
        assert_eq!(shown(&session, private)[1], [row("Move to Work", true)]);
        let settings = session.open(BuiltIn::Settings.url(), Placement::End, true);
        assert_eq!(shown(&session, settings)[1], [row("Move to Work", true)]);
    }

    #[test]
    fn a_tab_is_split_with_the_active_one_and_the_active_one_with_a_new_tab() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        let split_item = |session: &Session, tab: TabId| shown(session, tab)[0][5].clone();
        assert_eq!(
            split_item(&session, tabs[2]),
            row("Split with new tab", true)
        );
        assert_eq!(
            split_item(&session, tabs[0]),
            row("Open in split view", true)
        );
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        assert_eq!(groups(&session, tab)[0][5].action, Action::SplitWith);
        // A pinned tab is split with pinned tabs alone.
        session.pin(tabs[0]);
        assert_eq!(
            split_item(&session, tabs[0]),
            row("Open in split view", false)
        );
    }

    #[test]
    fn a_tab_of_a_split_leaves_it_and_the_others_wait_for_it_to_end() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[2], tabs[1]);
        for tab in [tabs[1], tabs[2]] {
            assert_eq!(shown(&session, tab)[0][5], row("Unsplit view", true));
        }
        let tab = session.tab(tabs[1]).expect("a tab of the session");
        assert_eq!(groups(&session, tab)[0][5].action, Action::Unsplit);
        // The active tab's split takes it.
        assert_eq!(
            shown(&session, tabs[0])[0][5],
            row("Open in split view", true)
        );
    }

    #[test]
    fn a_tab_of_a_split_of_three_or_more_leaves_it_alone() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], browser_core::Edge::Right);
        assert_eq!(
            shown(&session, tabs[1])[0][5..7],
            [
                row("Remove from split view", true),
                row("Unsplit view", true)
            ]
        );
        let tab = session.tab(tabs[1]).expect("a tab of the session");
        assert_eq!(groups(&session, tab)[0][5].action, Action::LeaveSplit);
        // Four are as many as a split has.
        session.join_split(tabs[0], tabs[3], browser_core::Edge::Right);
        session.activate(tabs[0]);
        assert_eq!(
            shown(&session, tabs[4])[0][5],
            row("Open in split view", false)
        );
    }

    #[test]
    fn a_favorite_is_taken_out_of_the_favorites_and_moves_to_no_space() {
        let (mut session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        session.add_favorite(tabs[0], None);
        assert_eq!(
            shown(&session, tabs[0]),
            [
                vec![
                    row("Reload", true),
                    row("Duplicate", true),
                    row("Remove from favorites", true),
                    row("Copy address", true),
                    row("Rename", true)
                ],
                vec![row("Put to sleep", true), row("Close", true)],
            ]
        );
        let tab = session.tab(tabs[0]).expect("a favorite");
        assert_eq!(
            groups(&session, tab)[0][2].action,
            Action::RemoveFromFavorites
        );
        // In view, it has no tab of its own space to give its place to.
        session.activate(tabs[0]);
        assert_eq!(shown(&session, tabs[0])[1][0], row("Put to sleep", false));
        // Gone elsewhere, it goes back to the address it keeps.
        session.navigate(tabs[0], "https://example.org/elsewhere");
        assert_eq!(
            shown(&session, tabs[0])[1],
            [
                row("Back to pinned address", true),
                row("Pin this address", true)
            ]
        );
    }

    #[test]
    fn a_private_tab_is_not_offered_to_be_a_favorite() {
        let (mut session, _) = session_of(&["https://example.org/"]);
        let private = session.open_private("https://example.com/", Placement::End, true);
        assert_eq!(
            shown(&session, private)[0][6],
            row("Add to favorites", false)
        );
        let tab = session.tab(private).expect("a tab");
        assert_eq!(groups(&session, tab)[0][6].action, Action::AddToFavorites);
    }

    #[test]
    fn a_tab_in_a_group_is_taken_out_of_it_from_its_menu() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        session.group_tabs(&[tabs[0]]).expect("a group");
        assert_eq!(
            shown(&session, tabs[0])[0][3],
            row("Remove from group", true)
        );
        let tab = session.tab(tabs[0]).expect("a tab");
        assert_eq!(groups(&session, tab)[0][3].action, Action::RemoveFromGroup);
        assert_eq!(
            shown(&session, tabs[1])[0][3],
            row("New group with tab", true)
        );
    }

    #[test]
    fn a_tab_is_renamed_from_its_menu_and_its_name_taken_back_once_it_has_one() {
        let (mut session, tabs) = session_of(&["https://example.org/"]);
        let naming = |session: &Session| shown(session, tabs[0])[0][9..].to_vec();
        assert_eq!(naming(&session), [row("Rename", true)]);
        session.rename_tab(tabs[0], "Docs");
        assert_eq!(
            naming(&session),
            [row("Rename", true), row("Reset name", true)]
        );
        let tab = session.tab(tabs[0]).expect("a tab");
        assert_eq!(groups(&session, tab)[0][10].action, Action::ResetTabName);
    }
}
