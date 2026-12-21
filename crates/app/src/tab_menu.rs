//! A tab's menu: what can be done with a tab the user pointed at, in the
//! sidebar or in the tab strip.
//!
//! The actions are done to that tab, which may not be the one in view: none
//! of them shows the keys of a command, which are for the tab in view or
//! the one under the pointer (see [`crate::aimed_tab`]), not the menu's.
//!
//! The menu holds what is done to a tab often, and no more. What is done
//! now and then (reloading it, keeping its page as a picture or a QR code,
//! making it a panel or an app, keeping its site awake) is in the command
//! bar. Where the tab goes is in a sub-menu, "Move to": the other spaces of
//! its window, a new window and the other windows of its kind
//! ([`OtherWindow`]), a new folder or group, and its site claimed for its
//! space.
//! An action that cannot be taken now is not shown, as in the context menus
//! of macOS.
//!
//! On a tab picked with others, the menu is the one of all the tabs picked
//! ([`picked_groups`]): what it offers is done to each of them.

use crate::context_menu::{Action, Group, Item};
use browser_core::{Session, SpaceId, Tab, TabId, space, windows::WindowKey};

/// How long the title of a window's active tab is, at most, in the name
/// the menu gives the window.
const WINDOW_TITLE_LENGTH: usize = 32;

/// Another window a tab may move to: a normal window for a normal tab, a
/// private one for a private tab.
#[derive(Clone, Debug, PartialEq)]
pub struct OtherWindow {
    pub key: WindowKey,
    /// The space it shows.
    pub space: String,
    /// The title of its active tab, when it has one.
    pub title: Option<String>,
    pub private: bool,
}

impl OtherWindow {
    /// What the menu calls it: the space it shows and its active tab, as
    /// "Work: GitHub", the title cut short.
    pub fn name(&self) -> String {
        let Some(title) = self.title.as_deref().filter(|title| !title.is_empty()) else {
            return self.space.clone();
        };
        let title = match title.chars().count() > WINDOW_TITLE_LENGTH {
            true => {
                let cut: String = title.chars().take(WINDOW_TITLE_LENGTH - 1).collect();
                format!("{}…", cut.trim_end())
            }
            false => title.to_string(),
        };
        format!("{}: {title}", self.space)
    }
}

/// The moves to other windows for tabs of the kind `private` says: to a new
/// window, then to each of `windows` of that kind, the one last in front
/// first.
fn window_moves(private: bool, windows: &[OtherWindow]) -> Vec<Item> {
    std::iter::once(Item::new("New window", Action::MoveToNewWindow))
        .chain(
            windows
                .iter()
                .filter(|window| window.private == private)
                .map(|window| Item::new(window.name(), Action::MoveToWindow(window.key))),
        )
        .collect()
}

/// The actions for `tab`, one of the tabs of `session`, in the groups the
/// menu rules off. `muted` is whether its page is muted, `None` when it
/// has no page running. `windows` are the other windows open, the one last
/// in front first.
pub fn groups(
    session: &Session,
    tab: &Tab,
    muted: Option<bool>,
    windows: &[OtherWindow],
) -> Vec<Vec<Item>> {
    if tab.is_favorite() {
        return shown_only(favorite_groups(session, tab, muted));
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
    // Out of its group, a tab stays where it is: no move.
    let leaves_group = (!tab.is_pinned() && session.group_of(tab.id()).is_some())
        .then(|| Item::new("Remove from group", Action::RemoveFromGroup));
    let mut groups = vec![
        [
            copy_address(tab),
            Item::new("Duplicate", Action::DuplicateTab).enabled(page),
        ]
        .into_iter()
        .chain(naming(tab))
        .collect(),
        // Nor is a private tab kept in every space.
        [
            pin,
            Item::new("Add to favorites", Action::AddToFavorites).enabled(!tab.is_private()),
        ]
        .into_iter()
        .chain(split)
        .chain(leaves_group)
        .chain(move_to(session, tab, windows))
        .collect(),
        sound_and_sleep(muted, sleeps),
        vec![
            // A pinned tab's close button puts it back: this closes it.
            match tab.is_pinned() {
                true => Item::new("Unpin and close", Action::UnpinAndClose),
                false => Item::new("Close", Action::CloseTab),
            },
            Item::new("Close other tabs", Action::CloseOtherTabs).enabled(others),
        ],
    ];
    // A pinned tab gone elsewhere goes back, or stays pinned where it is.
    if tab.is_away_from_pin() {
        groups.insert(1, away_from_pin());
    }
    shown_only(groups)
}

/// The actions for `tabs`, two tabs or more picked together (see
/// [`browser_core::TabSelection`]), in the order the list shows them: each
/// is done to all of them. `muted` is whether every one whose page runs is
/// muted, `None` when none has a page running. `windows` are the other
/// windows open, the one last in front first.
pub fn picked_groups(
    session: &Session,
    tabs: &[TabId],
    muted: Option<bool>,
    windows: &[OtherWindow],
) -> Vec<Vec<Item>> {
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
    // The other spaces, in their order, then the windows, as for one tab.
    // The tabs of a window are all private or none.
    let here = tabs.first().and_then(|tab| session.space_of(*tab));
    let private = picked.iter().any(|tab| tab.is_private());
    let spaces = other_spaces(session, here);
    let move_to = Some(Item::sub_menu(
        "Move to",
        [
            Group::headed("Spaces", spaces),
            Group::headed("Windows", window_moves(private, windows)),
        ],
    ));
    let sleeps = pages.iter().any(|tab| tab.has_page());
    shown_only(vec![
        vec![
            Item::new(
                "Copy addresses",
                Action::Copy {
                    text: addresses.join("\n"),
                    told: "Links copied",
                },
            )
            .enabled(!addresses.is_empty()),
            Item::new("Duplicate", Action::DuplicateTab).enabled(!pages.is_empty()),
        ],
        [
            pin,
            Item::new("Add to favorites", Action::AddToFavorites)
                .enabled(picked.iter().any(|tab| !tab.is_private())),
            Item::new("Open in split view", Action::SplitWith).enabled(one_kind),
            together,
        ]
        .into_iter()
        .chain(move_to)
        .collect(),
        sound_and_sleep(muted, sleeps),
        vec![Item::new(
            format!("Close {} tabs", picked.len()),
            Action::CloseTab,
        )],
    ])
}

/// The actions for a favorite: of every space and every window, it moves
/// to none and is split with none.
fn favorite_groups(session: &Session, tab: &Tab, muted: Option<bool>) -> Vec<Vec<Item>> {
    let page = tab.built_in().is_none();
    // The tab in view sleeps once another is gone to: a favorite is of no
    // space whose next tab would be.
    let sleeps = tab.has_page() && session.active_id() != Some(tab.id());
    let mut groups = vec![
        [
            copy_address(tab),
            Item::new("Duplicate", Action::DuplicateTab).enabled(page),
        ]
        .into_iter()
        .chain(naming(tab))
        .collect(),
        vec![Item::new(
            "Remove from favorites",
            Action::RemoveFromFavorites,
        )],
        sound_and_sleep(muted, sleeps),
        vec![Item::new("Close", Action::CloseTab)],
    ];
    if tab.is_away_from_pin() {
        groups.insert(1, away_from_pin());
    }
    groups
}

/// Where a tab goes, in a sub-menu: the other spaces of its window; a new
/// window and the other windows of its kind, for a tab that is not pinned
/// (a pinned tab is in every window already); a new folder for a pinned
/// tab, a new group for another that is in none; and, from among other
/// spaces, its site claimed for its own.
fn move_to(session: &Session, tab: &Tab, windows: &[OtherWindow]) -> Option<Item> {
    let here = session.space_of(tab.id());
    let spaces = other_spaces(session, here);
    let new_set = match (tab.is_pinned(), session.group_of(tab.id())) {
        (true, _) => Some(Item::new("New folder", Action::GroupTab)),
        (false, None) => Some(Item::new("New group", Action::GroupTab)),
        (false, Some(_)) => None,
    };
    // Its site opens in the tab's own space: from among others alone does
    // that mean anything. Never for a private tab, which no link is sent
    // to.
    let site = Some(tab)
        .filter(|tab| !tab.is_private() && !spaces.is_empty())
        .and_then(|tab| space::site_to_claim(tab.url()));
    let claim = site.map(|site| {
        let claimed = here
            .and_then(|here| session.space(here))
            .is_some_and(|here| here.claimed_sites().contains(&site));
        match claimed {
            true => Item::new(
                format!("Stop opening {site} here"),
                Action::ClaimSite(false),
            ),
            false => Item::new(format!("Always open {site} here"), Action::ClaimSite(true)),
        }
    });
    // Each kind of place under its heading: the site claimed is no place
    // to go, and says so itself.
    let groups: Vec<Group> = [
        Group::headed("Spaces", spaces),
        Group::headed(
            "Windows",
            match tab.is_pinned() {
                true => Vec::new(),
                false => window_moves(tab.is_private(), windows),
            },
        ),
        Group::headed(
            if tab.is_pinned() { "Folder" } else { "Group" },
            new_set.into_iter().collect(),
        ),
        Group::from(claim.into_iter().collect::<Vec<Item>>()),
    ]
    .into_iter()
    .filter(|group| !group.items.is_empty())
    .collect();
    (!groups.is_empty()).then(|| Item::sub_menu("Move to", groups))
}

/// The spaces of the session but `here`, in their order, each by its name.
fn other_spaces(session: &Session, here: Option<SpaceId>) -> Vec<Item> {
    session
        .spaces()
        .iter()
        .filter(|space| Some(space.id()) != here)
        .map(|space| Item::new(space.name(), Action::MoveToSpace(space.id())))
        .collect()
}

/// The action that copies a tab's address: a built-in page has none to
/// give.
fn copy_address(tab: &Tab) -> Item {
    Item::new(
        "Copy address",
        Action::Copy {
            text: tab.url().to_string(),
            told: "Link copied",
        },
    )
    .enabled(tab.built_in().is_none())
}

/// What a pinned tab gone elsewhere offers: going back, or staying pinned
/// where it is.
fn away_from_pin() -> Vec<Item> {
    vec![
        Item::new("Back to pinned address", Action::BackToPinned),
        Item::new("Pin this address", Action::PinHere),
    ]
}

/// What is done to a tab's page as it runs on: muting it, when it runs,
/// and putting it to sleep.
fn sound_and_sleep(muted: Option<bool>, sleeps: bool) -> Vec<Item> {
    muted
        .map(sound)
        .into_iter()
        .chain([Item::new("Put to sleep", Action::SleepTab).enabled(sleeps)])
        .collect()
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

/// The action that mutes a tab, or lets it be heard.
fn sound(muted: bool) -> Item {
    Item::new(if muted { "Unmute" } else { "Mute" }, Action::ToggleMuted)
}

/// `groups` with what can be taken now alone, their sub-menus too: a group
/// left with nothing goes.
fn shown_only(groups: Vec<Vec<Item>>) -> Vec<Vec<Item>> {
    groups
        .into_iter()
        .map(|group| {
            group
                .into_iter()
                .filter(|item| item.enabled)
                .map(|mut item| {
                    item.sub_menu = item.sub_menu.take().map(|groups| {
                        groups
                            .into_iter()
                            .map(|group| Group {
                                items: group
                                    .items
                                    .into_iter()
                                    .filter(|item| item.enabled)
                                    .collect(),
                                ..group
                            })
                            .filter(|group| !group.items.is_empty())
                            .collect()
                    });
                    item
                })
                .collect::<Vec<Item>>()
        })
        .filter(|group| !group.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{BuiltIn, Placement, SpaceIcon, TabId};

    /// The menu of a tab of `session`, as it is shown: the name of each
    /// action, a sub-menu's after its own name.
    fn shown(session: &Session, tab: TabId) -> Vec<Vec<String>> {
        let tab = session.tab(tab).expect("a tab of the session");
        labels(&groups(session, tab, None, &[]))
    }

    fn labels(groups: &[Vec<Item>]) -> Vec<Vec<String>> {
        groups
            .iter()
            .map(|group| {
                group
                    .iter()
                    .map(|item| match &item.sub_menu {
                        Some(_) => format!("{} ▸", item.label),
                        None => item.label.to_string(),
                    })
                    .collect()
            })
            .collect()
    }

    /// The sub-menu "Move to" of a tab, as it is shown.
    fn moves(session: &Session, tab: TabId) -> Vec<Vec<String>> {
        sub_menu(session, tab).map_or_else(Vec::new, |groups| sub_labels(&groups))
    }

    /// The actions of a sub-menu's groups, as they are shown.
    fn sub_labels(groups: &[Group]) -> Vec<Vec<String>> {
        let groups: Vec<Vec<Item>> = groups.iter().map(|group| group.items.clone()).collect();
        labels(&groups)
    }

    /// The headings of a sub-menu's groups.
    fn headings(groups: &[Group]) -> Vec<Option<String>> {
        groups
            .iter()
            .map(|group| group.heading.as_ref().map(ToString::to_string))
            .collect()
    }

    fn sub_menu(session: &Session, tab: TabId) -> Option<Vec<Group>> {
        let tab = session.tab(tab).expect("a tab of the session");
        groups(session, tab, None, &[])
            .into_iter()
            .flatten()
            .find_map(|item| item.sub_menu)
    }

    /// The action of a tab's menu, or of its sub-menu, named `label`.
    fn action(session: &Session, tab: TabId, label: &str) -> Action {
        let tab = session.tab(tab).expect("a tab of the session");
        let groups = groups(session, tab, None, &[]);
        let sub = groups
            .iter()
            .flatten()
            .filter_map(|item| item.sub_menu.clone())
            .flatten()
            .flat_map(|group| group.items);
        groups
            .iter()
            .flatten()
            .cloned()
            .chain(sub)
            .find(|item| item.label.as_ref() == label)
            .map(|item| item.action)
            .unwrap_or_else(|| panic!("no {label} in the menu"))
    }

    fn strings<const N: usize>(labels: [&str; N]) -> Vec<String> {
        labels.iter().map(ToString::to_string).collect()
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
    fn a_tab_offers_what_is_done_to_it_often_and_where_it_goes() {
        let (session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        assert_eq!(
            shown(&session, tabs[0]),
            [
                strings(["Copy address", "Duplicate", "Rename"]),
                strings(["Pin", "Add to favorites", "Open in split view", "Move to ▸"]),
                strings(["Put to sleep"]),
                strings(["Close", "Close other tabs"]),
            ]
        );
        // With one space it goes to a new window or a new group.
        assert_eq!(
            moves(&session, tabs[0]),
            [strings(["New window"]), strings(["New group"])]
        );
        assert_eq!(
            action(&session, tabs[0], "New window"),
            Action::MoveToNewWindow
        );
        assert_eq!(action(&session, tabs[0], "New group"), Action::GroupTab);
        assert_eq!(
            action(&session, tabs[0], "Copy address"),
            Action::Copy {
                text: "https://example.org/".into(),
                told: "Link copied"
            }
        );
    }

    #[test]
    fn what_is_done_now_and_then_is_left_to_the_command_bar() {
        let (session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        let shown: Vec<String> = shown(&session, tabs[0]).into_iter().flatten().collect();
        for left in [
            "Reload",
            "Capture",
            "Share as QR code",
            "Add as panel",
            "Install as app…",
            "Keep awake",
        ] {
            assert!(!shown.iter().any(|label| label == left), "{left} is shown");
        }
    }

    #[test]
    fn a_page_running_is_muted_from_its_tab() {
        let (session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        assert_eq!(
            labels(&groups(&session, tab, Some(false), &[]))[2],
            strings(["Mute", "Put to sleep"])
        );
        assert_eq!(
            labels(&groups(&session, tab, Some(true), &[]))[2],
            strings(["Unmute", "Put to sleep"])
        );
    }

    fn shown_picked(session: &Session, tabs: &[TabId], muted: Option<bool>) -> Vec<Vec<String>> {
        labels(&picked_groups(session, tabs, muted, &[]))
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
                strings(["Copy addresses", "Duplicate"]),
                strings([
                    "Pin",
                    "Add to favorites",
                    "Open in split view",
                    "Group 3 tabs",
                    "Move to ▸"
                ]),
                strings(["Mute", "Put to sleep"]),
                strings(["Close 3 tabs"]),
            ]
        );
        // The addresses of the pages, one a line; a built-in page has none.
        let groups = picked_groups(&session, &tabs, None, &[]);
        assert_eq!(
            groups[0][0].action,
            Action::Copy {
                text: "https://example.org/\nhttps://example.com/".into(),
                told: "Links copied"
            }
        );
        // With no page running, nothing to mute.
        assert_eq!(groups[2].len(), 1);
    }

    #[test]
    fn tabs_picked_together_are_unpinned_together_and_split_of_one_kind() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.pin(tabs[0]);
        // Pinned tabs and others make neither a folder nor a group, nor a
        // split.
        assert_eq!(
            shown_picked(&session, &tabs, None)[1],
            strings(["Pin", "Add to favorites", "Move to ▸"])
        );
        session.pin(tabs[1]);
        session.pin(tabs[2]);
        assert_eq!(
            shown_picked(&session, &tabs, None)[1],
            strings([
                "Unpin",
                "Add to favorites",
                "Open in split view",
                "New folder with 3 tabs",
                "Move to ▸"
            ])
        );
    }

    #[test]
    fn tabs_picked_together_move_to_another_space_together() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        let groups = picked_groups(&session, &tabs, None, &[]);
        let move_to = groups[1].last().expect("an action");
        assert_eq!(move_to.label.as_ref(), "Move to");
        assert_eq!(
            move_to.sub_menu,
            Some(vec![
                Group::headed("Spaces", vec![Item::new("Work", Action::MoveToSpace(work))]),
                Group::headed(
                    "Windows",
                    vec![Item::new("New window", Action::MoveToNewWindow)]
                ),
            ])
        );
    }

    #[test]
    fn a_tab_that_sleeps_has_nothing_to_put_to_sleep() {
        let (session, _) = session_of(&["https://example.org/", "https://example.com/"]);
        // Restored, only the tab in view is awake.
        let session = Session::restore(session.snapshot());
        let shown = shown(&session, session.tabs()[0].id());
        assert_eq!(shown[2], strings(["Close", "Close other tabs"]));
    }

    #[test]
    fn the_only_tab_has_no_others_to_close_nor_to_go_to_as_it_sleeps() {
        let (session, tabs) = session_of(&["https://example.org/"]);
        assert_eq!(shown(&session, tabs[0]).last(), Some(&strings(["Close"])));
        assert!(
            !shown(&session, tabs[0])
                .iter()
                .flatten()
                .any(|label| label == "Put to sleep")
        );
    }

    #[test]
    fn the_active_tab_is_put_to_sleep_when_there_is_another_to_go_to() {
        let (session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        assert_eq!(session.active_id(), Some(tabs[1]));
        assert_eq!(action(&session, tabs[1], "Put to sleep"), Action::SleepTab);
    }

    #[test]
    fn a_built_in_page_has_no_address_to_give() {
        let (session, tabs) = session_of(&[BuiltIn::Settings.url(), "https://example.org/"]);
        assert_eq!(shown(&session, tabs[0])[0], strings(["Rename"]));
    }

    #[test]
    fn a_private_tab_is_neither_pinned_nor_a_favorite() {
        let (mut session, _) = session_of(&["https://example.org/"]);
        let private = session.open_private("https://example.com/", Placement::End, true);
        let shown: Vec<String> = shown(&session, private).into_iter().flatten().collect();
        assert!(!shown.iter().any(|label| label == "Pin"));
        assert!(!shown.iter().any(|label| label == "Add to favorites"));
    }

    #[test]
    fn a_pinned_tab_is_unpinned_put_in_a_folder_and_closed_for_good() {
        let (mut session, tabs) = session_of(&["https://example.org/", "https://example.com/"]);
        session.pin(tabs[1]);
        assert_eq!(action(&session, tabs[1], "Unpin"), Action::UnpinTab);
        assert_eq!(
            moves(&session, tabs[1]),
            // In every window already, it goes to none.
            [strings(["New folder"])]
        );
        // Its close button puts it back: its menu closes it for good.
        assert_eq!(
            shown(&session, tabs[1]).last(),
            Some(&strings(["Unpin and close", "Close other tabs"]))
        );
        assert_eq!(
            action(&session, tabs[1], "Unpin and close"),
            Action::UnpinAndClose
        );
    }

    #[test]
    fn closing_the_other_tabs_is_offered_when_one_of_them_is_not_pinned() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        let closes_others = |session: &Session, tab: TabId| {
            shown(session, tab)
                .iter()
                .flatten()
                .any(|label| label == "Close other tabs")
        };
        session.pin(tabs[0]);
        // Beside a pinned tab and one that is not, the latter would close.
        assert!(closes_others(&session, tabs[1]));
        assert!(closes_others(&session, tabs[0]));
        // Beside pinned tabs alone, nothing would.
        session.pin(tabs[1]);
        assert!(!closes_others(&session, tabs[2]));
        session.pin(tabs[2]);
        assert!(!closes_others(&session, tabs[0]));
    }

    #[test]
    fn a_tab_is_moved_to_any_other_space_of_its_window() {
        let (mut session, tabs) = session_of(&["a"]);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        let play = session
            .add_space("Play", SpaceIcon::Star, None)
            .expect("a session that is kept has spaces");
        assert_eq!(
            moves(&session, tabs[0]),
            [
                strings(["Work", "Play"]),
                strings(["New window"]),
                strings(["New group"])
            ]
        );
        assert_eq!(action(&session, tabs[0], "Play"), Action::MoveToSpace(play));
        // From another space, the first is offered and not its own.
        session.move_to_space(tabs[0], work);
        assert_eq!(moves(&session, tabs[0])[0], strings(["Space 1", "Play"]));
    }

    #[test]
    fn the_site_of_a_tab_is_claimed_for_its_space_among_others() {
        let (mut session, tabs) = session_of(&["https://www.github.com/colin"]);
        // With one space, its links open there anyway.
        assert_eq!(
            moves(&session, tabs[0]),
            [strings(["New window"]), strings(["New group"])]
        );
        session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        assert_eq!(
            moves(&session, tabs[0]),
            [
                strings(["Work"]),
                strings(["New window"]),
                strings(["New group"]),
                strings(["Always open github.com here"])
            ]
        );
        assert_eq!(
            action(&session, tabs[0], "Always open github.com here"),
            Action::ClaimSite(true)
        );
        let home = session.shown_space_id();
        session.claim_site_of(home, "https://github.com/");
        assert_eq!(
            action(&session, tabs[0], "Stop opening github.com here"),
            Action::ClaimSite(false)
        );
        // A private tab's site is not claimed, nor a built-in page's.
        let private = session.open_private("https://example.org/", Placement::End, true);
        assert_eq!(
            moves(&session, private),
            [
                strings(["Work"]),
                strings(["New window"]),
                strings(["New group"])
            ]
        );
        let settings = session.open(BuiltIn::Settings.url(), Placement::End, true);
        assert_eq!(
            moves(&session, settings),
            [
                strings(["Work"]),
                strings(["New window"]),
                strings(["New group"])
            ]
        );
    }

    /// The actions of a tab's menu about splits.
    fn splitting(session: &Session, tab: TabId) -> Vec<String> {
        shown(session, tab)
            .into_iter()
            .flatten()
            .filter(|label| label.contains("plit"))
            .collect()
    }

    #[test]
    fn a_tab_is_split_with_the_active_one_and_the_active_one_with_a_new_tab() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        assert_eq!(splitting(&session, tabs[2]), ["Split with new tab"]);
        assert_eq!(splitting(&session, tabs[0]), ["Open in split view"]);
        assert_eq!(
            action(&session, tabs[0], "Open in split view"),
            Action::SplitWith
        );
        // A pinned tab is split with pinned tabs alone.
        session.pin(tabs[0]);
        assert!(splitting(&session, tabs[0]).is_empty());
    }

    #[test]
    fn a_tab_of_a_split_leaves_it_and_the_others_wait_for_it_to_end() {
        let (mut session, tabs) = session_of(&["a", "b", "c"]);
        session.split(tabs[2], tabs[1]);
        for tab in [tabs[1], tabs[2]] {
            assert_eq!(splitting(&session, tab), ["Unsplit view"]);
        }
        assert_eq!(action(&session, tabs[1], "Unsplit view"), Action::Unsplit);
        // The active tab's split takes it.
        assert_eq!(splitting(&session, tabs[0]), ["Open in split view"]);
    }

    #[test]
    fn a_tab_of_a_split_of_three_or_more_leaves_it_alone() {
        let (mut session, tabs) = session_of(&["a", "b", "c", "d", "e"]);
        session.split(tabs[0], tabs[1]);
        session.join_split(tabs[0], tabs[2], browser_core::Edge::Right);
        assert_eq!(
            splitting(&session, tabs[1]),
            ["Remove from split view", "Unsplit view"]
        );
        assert_eq!(
            action(&session, tabs[1], "Remove from split view"),
            Action::LeaveSplit
        );
        // Four are as many as a split has.
        session.join_split(tabs[0], tabs[3], browser_core::Edge::Right);
        session.activate(tabs[0]);
        assert!(splitting(&session, tabs[4]).is_empty());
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
                strings(["Copy address", "Duplicate", "Rename"]),
                strings(["Remove from favorites"]),
                strings(["Put to sleep"]),
                strings(["Close"]),
            ]
        );
        assert_eq!(
            action(&session, tabs[0], "Remove from favorites"),
            Action::RemoveFromFavorites
        );
        // In view, it has no tab of its own space to give its place to.
        session.activate(tabs[0]);
        assert!(
            !shown(&session, tabs[0])
                .iter()
                .flatten()
                .any(|label| label == "Put to sleep")
        );
        // Gone elsewhere, it goes back to the address it keeps.
        session.navigate(tabs[0], "https://example.org/elsewhere");
        assert_eq!(
            shown(&session, tabs[0])[1],
            strings(["Back to pinned address", "Pin this address"])
        );
    }

    #[test]
    fn a_tab_in_a_group_is_taken_out_of_it_from_its_menu() {
        let (mut session, tabs) = session_of(&["a", "b"]);
        session.group_tabs(&[tabs[0]]).expect("a group");
        assert_eq!(
            action(&session, tabs[0], "Remove from group"),
            Action::RemoveFromGroup
        );
        // In a group, it has no new one to go to.
        assert_eq!(moves(&session, tabs[0]), [strings(["New window"])]);
        assert_eq!(
            moves(&session, tabs[1]),
            [strings(["New window"]), strings(["New group"])]
        );
    }

    /// Two other windows: a normal one, and a private one.
    fn other_windows() -> Vec<OtherWindow> {
        vec![
            OtherWindow {
                key: WindowKey(7),
                space: "Work".into(),
                title: Some("GitHub".into()),
                private: false,
            },
            OtherWindow {
                key: WindowKey(8),
                space: "Home".into(),
                title: Some("Secret".into()),
                private: true,
            },
        ]
    }

    /// The sub-menu "Move to" of a tab, as it is shown with `windows` open.
    fn moves_with(session: &Session, tab: TabId, windows: &[OtherWindow]) -> Vec<Vec<String>> {
        let tab = session.tab(tab).expect("a tab of the session");
        groups(session, tab, None, windows)
            .into_iter()
            .flatten()
            .find_map(|item| item.sub_menu)
            .map_or_else(Vec::new, |groups| sub_labels(&groups))
    }

    #[test]
    fn the_other_windows_are_offered_by_name() {
        let (session, tabs) = session_of(&["https://example.org/"]);
        let windows = other_windows();
        assert_eq!(
            moves_with(&session, tabs[0], &windows)[0],
            strings(["New window", "Work: GitHub"])
        );
        let tab = session.tab(tabs[0]).expect("a tab of the session");
        let to_window = groups(&session, tab, None, &windows)
            .into_iter()
            .flatten()
            .filter_map(|item| item.sub_menu)
            .flatten()
            .flat_map(|group| group.items)
            .find(|item| item.label.as_ref() == "Work: GitHub")
            .map(|item| item.action);
        assert_eq!(to_window, Some(Action::MoveToWindow(WindowKey(7))));
        // A long title is cut short; a window with no tab is its space.
        let mut long = windows[0].clone();
        long.title = Some("A title much longer than a menu row has room for".into());
        assert_eq!(long.name(), "Work: A title much longer than a menu…");
        long.title = None;
        assert_eq!(long.name(), "Work");
    }

    #[test]
    fn each_kind_of_place_is_under_its_heading() {
        let (mut session, tabs) = session_of(&["https://www.github.com/colin"]);
        session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a session that is kept has spaces");
        let headings_of = |session: &Session, tab: TabId| {
            sub_menu(session, tab).map_or_else(Vec::new, |groups| headings(&groups))
        };
        assert_eq!(
            headings_of(&session, tabs[0]),
            [
                Some("Spaces".to_string()),
                Some("Windows".to_string()),
                Some("Group".to_string()),
                None
            ]
        );
        // A pinned tab goes to no window, and to a folder.
        session.pin(tabs[0]);
        assert_eq!(
            headings_of(&session, tabs[0]),
            [Some("Spaces".to_string()), Some("Folder".to_string()), None]
        );
    }

    #[test]
    fn a_private_tab_is_offered_only_private_windows() {
        let (mut session, _) = session_of(&["https://example.org/"]);
        let private = session.open_private("https://example.com/", Placement::End, true);
        assert_eq!(
            moves_with(&session, private, &other_windows())[0],
            strings(["New window", "Home: Secret"])
        );
    }

    #[test]
    fn a_tab_is_renamed_from_its_menu_and_its_name_taken_back_once_it_has_one() {
        let (mut session, tabs) = session_of(&["https://example.org/"]);
        assert_eq!(
            shown(&session, tabs[0])[0],
            strings(["Copy address", "Duplicate", "Rename"])
        );
        session.rename_tab(tabs[0], "Docs");
        assert_eq!(
            shown(&session, tabs[0])[0],
            strings(["Copy address", "Duplicate", "Rename", "Reset name"])
        );
        assert_eq!(
            action(&session, tabs[0], "Reset name"),
            Action::ResetTabName
        );
    }
}
