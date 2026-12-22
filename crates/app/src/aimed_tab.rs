//! The tab a command about one tab acts on when its key is pressed.
//!
//! Chosen in the command bar or a menu, such a command (pin, close, mute…)
//! acts on the tab in view. Asked for with its key, it acts on the tab the
//! user points at, as in Arc:
//!
//! - the row the sidebar's keys are on, while its ring shows: the keys
//!   moved last;
//! - otherwise the tab under the pointer: its row in the sidebar, its tile
//!   among the favorites, or its tab in the strip;
//! - otherwise the tab in view, as from the command bar.
//!
//! Pinning acts on the row of a folder or a group pointed at so, too: the
//! group is pinned, a folder, and the folder unpinned, a group.
//!
//! When that tab is one of the tabs picked together (see
//! [`browser_core::TabSelection`]), most of these commands act on all of
//! them: see [`spread`].
//!
//! Under the pointer means under it in the window as last drawn, where the
//! pointer is now: a row that moved away from a pointer that stayed still
//! is no longer under it, and the one that took its place is. On Windows a
//! page is a window of its own, and the shell's window is told nothing of a
//! pointer that goes onto it: the pointer counts only while the shell's
//! window has it.

use browser_core::{Command, FolderId, TabId};
use gpui::{Hitbox, HitboxBehavior, IntoElement, Styled as _, Window, WindowId, canvas};
use std::{cell::RefCell, collections::HashMap};

/// Where the sidebar's keys are, as the window last drew them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys<T> {
    /// On no row, or on one whose ring does not show: the pointer moved
    /// since, or the keys are elsewhere.
    Away,
    /// On the row of this tab, ringed.
    OnTab(T),
    /// On a row that is no tab, ringed: a folder, a live folder or a post
    /// in one, the row that opens a tab.
    OnOther,
}

/// Whether `command`, asked for with its key, acts on the tab pointed at
/// rather than the tab in view. Those that go somewhere, open something or
/// are about the page in view (back, zoom, find, a peek) do not; nor do
/// those that move the active tab one place, which would leave the pointer
/// on the tab that took its place.
pub fn follows(command: Command) -> bool {
    matches!(
        command,
        Command::CloseTab
            | Command::DuplicateTab
            | Command::RenameTab
            | Command::TogglePinned
            | Command::GroupTab
            | Command::ToggleFavorite
            | Command::PutTabToSleep
            | Command::ToggleMuted
            | Command::UnsplitView
            | Command::Reload
            | Command::ReloadFresh
            | Command::CopyAddress
    )
}

/// Whether `command`, asked for with its key on a tab picked with others
/// (see [`browser_core::TabSelection`]), acts on all the tabs picked. Naming
/// a tab and ending its split are about that tab alone. Split view, which
/// is about the tab in view, puts the tabs picked with it in a split of
/// their own, as their menu's "Open in split view" does.
pub fn spreads(command: Command) -> bool {
    (follows(command) && !matches!(command, Command::RenameTab | Command::UnsplitView))
        || command == Command::SplitView
}

/// The tabs `command`, asked for with its key, acts on when it would act on
/// `target`, with `picked` the tabs picked together in their order: all of
/// them when `target` is one and the command [spreads](spreads); `None`
/// when it acts on `target` alone.
pub fn spread<T: Copy + PartialEq>(
    command: Command,
    target: Option<T>,
    picked: &[T],
) -> Option<Vec<T>> {
    let target = target?;
    (spreads(command) && picked.len() >= 2 && picked.contains(&target)).then(|| picked.to_vec())
}

/// The tab a command about one tab acts on in place of the active tab
/// `active`, with the sidebar's keys at `keys` and the pointer on the tab
/// `pointed`: `None` when it acts on the active tab, as from the command
/// bar.
pub fn aimed<T: Copy + PartialEq>(
    keys: Keys<T>,
    pointed: Option<T>,
    active: Option<T>,
) -> Option<T> {
    let aimed = match keys {
        Keys::OnTab(tab) => Some(tab),
        // The ring says where the keys are: not on a tab.
        Keys::OnOther => None,
        Keys::Away => pointed,
    };
    aimed.filter(|tab| Some(*tab) != active)
}

/// What is noted of where it is drawn, for a key to find it.
#[derive(Clone, Copy)]
enum Drawn {
    Tab(TabId),
    /// A folder or a group, by its row.
    Folder(FolderId),
}

thread_local! {
    /// The tabs and the folders drawn in the last frame of each window, each
    /// with the place it takes the pointer in.
    static DRAWN: RefCell<HashMap<WindowId, Vec<(Drawn, Hitbox)>>> =
        RefCell::new(HashMap::new());
}

/// Forgets the tabs the window drew: it is drawn again.
pub fn forget_drawn(window: &Window) {
    let id = window.window_handle().window_id();
    DRAWN.with_borrow_mut(|drawn| drawn.entry(id).or_default().clear());
}

/// Forgets all that is kept of the window: it closed.
pub fn forget_window(window: &Window) {
    let id = window.window_handle().window_id();
    DRAWN.with_borrow_mut(|drawn| drawn.remove(&id));
}

/// Notes where the tab `tab` is drawn, for a key to find it under the
/// pointer: put it in the tab's row, tile or tab of the strip. It takes the
/// pointer from nothing: what is drawn over it hides it, as it hides the
/// row.
pub fn mark(tab: TabId) -> impl IntoElement {
    noted(Drawn::Tab(tab))
}

/// Notes where the row of `folder`, a folder or a group, is drawn, as
/// [`mark`] does a tab.
pub fn mark_folder(folder: FolderId) -> impl IntoElement {
    noted(Drawn::Folder(folder))
}

fn noted(what: Drawn) -> impl IntoElement {
    canvas(
        move |bounds, window, _| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let id = window.window_handle().window_id();
            DRAWN.with_borrow_mut(|drawn| drawn.entry(id).or_default().push((what, hitbox)));
        },
        |_, (), _, _| {},
    )
    .absolute()
    .inset_0()
}

/// The tab under the pointer, as the window was last drawn: `None` when the
/// pointer is on no tab, or out of the window.
pub fn pointed(window: &Window) -> Option<TabId> {
    match under_pointer(window)? {
        Drawn::Tab(tab) => Some(tab),
        Drawn::Folder(_) => None,
    }
}

/// The folder or the group whose row is under the pointer, as [`pointed`]
/// tells a tab.
pub fn pointed_folder(window: &Window) -> Option<FolderId> {
    match under_pointer(window)? {
        Drawn::Folder(folder) => Some(folder),
        Drawn::Tab(_) => None,
    }
}

fn under_pointer(window: &Window) -> Option<Drawn> {
    // On Windows a pointer gone onto a page, a window of its own, stays
    // where it left the shell's window: only that window knows it went.
    let has_pointer = !cfg!(windows) || window.is_window_hovered();
    if !has_pointer {
        return None;
    }
    let at = window.mouse_position();
    let id = window.window_handle().window_id();
    DRAWN.with_borrow(|drawn| {
        drawn
            .get(&id)?
            .iter()
            .rev()
            .find(|(_, hitbox)| hitbox.bounds.contains(&at) && hitbox.is_hovered_at(at, window))
            .map(|(what, _)| *what)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_aims_at_its_tab_and_the_active_tab_stays_as_from_the_bar() {
        assert_eq!(
            aimed(Keys::Away, Some("pointed"), Some("active")),
            Some("pointed")
        );
        // On the active tab, or on none: the command acts as from the bar.
        assert_eq!(aimed(Keys::Away, Some("active"), Some("active")), None);
        assert_eq!(aimed(Keys::Away, None, Some("active")), None);
        assert_eq!(aimed(Keys::Away, Some("pointed"), None), Some("pointed"));
    }

    #[test]
    fn the_ringed_row_of_the_sidebar_comes_before_the_pointer() {
        assert_eq!(
            aimed(Keys::OnTab("keyed"), Some("pointed"), Some("active")),
            Some("keyed")
        );
        assert_eq!(
            aimed(Keys::OnTab("keyed"), None, Some("active")),
            Some("keyed")
        );
        // The keys on the active tab's row: the pointer is not looked at.
        assert_eq!(
            aimed(Keys::OnTab("active"), Some("pointed"), Some("active")),
            None
        );
        // On a folder's row, no tab is aimed at, and none under the pointer.
        assert_eq!(aimed(Keys::OnOther, Some("pointed"), Some("active")), None);
    }

    #[test]
    fn a_key_on_a_tab_picked_with_others_acts_on_all_of_them() {
        let picked = ["a", "b", "c"];
        assert_eq!(
            spread(Command::CloseTab, Some("b"), &picked),
            Some(picked.to_vec())
        );
        // On a tab that is not picked, on that tab alone.
        assert_eq!(spread(Command::CloseTab, Some("d"), &picked), None);
        assert_eq!(spread(Command::CloseTab, None, &picked), None);
        // One tab picked is no selection.
        assert_eq!(spread(Command::TogglePinned, Some("a"), &["a"]), None);
        // Naming a tab and ending its split stay about one tab.
        assert_eq!(spread(Command::RenameTab, Some("a"), &picked), None);
        assert_eq!(spread(Command::UnsplitView, Some("a"), &picked), None);
        for command in [
            Command::CloseTab,
            Command::DuplicateTab,
            Command::TogglePinned,
            Command::ToggleFavorite,
            Command::PutTabToSleep,
            Command::ToggleMuted,
            Command::Reload,
            Command::ReloadFresh,
            Command::CopyAddress,
            Command::SplitView,
        ] {
            assert!(spreads(command), "{command:?}");
        }
        assert!(!spreads(Command::NewTab));
    }

    #[test]
    fn only_the_commands_about_one_tab_follow_the_pointer() {
        for command in [
            Command::CloseTab,
            Command::TogglePinned,
            Command::ToggleMuted,
            Command::DuplicateTab,
            Command::RenameTab,
            Command::ToggleFavorite,
            Command::PutTabToSleep,
            Command::UnsplitView,
            Command::Reload,
            Command::ReloadFresh,
            Command::CopyAddress,
        ] {
            assert!(follows(command), "{command:?}");
        }
        for command in [
            Command::NewTab,
            Command::Back,
            Command::ZoomIn,
            Command::FindInPage,
            Command::NextTab,
            Command::SelectTab(1),
            Command::MoveTabEarlier,
            Command::MoveTabLater,
            Command::SplitView,
            Command::ClosePeek,
            Command::ReopenClosedTab,
            Command::ShowCommands,
        ] {
            assert!(!follows(command), "{command:?}");
        }
    }
}
