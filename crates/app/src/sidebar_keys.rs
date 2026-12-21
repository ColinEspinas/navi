//! The sidebar from the keyboard.
//!
//! The keys come to the sidebar by a command (F6 goes from the page to the
//! sidebar and on to the address, as in other browsers) and go over its
//! rows, from the favorites at the top to the row that opens a tab: one row
//! at a time has them, and wears the focus ring inside its edge. Its
//! buttons are reached with Tab, as anywhere else.
//!
//! - Up and Down go to the row before or after, Home and End to the first
//!   and the last. The list does not go round its ends: it is an outline.
//! - Enter opens what the row is, and gives the keys to its page; on a
//!   folder it opens or closes it.
//! - Space shows a tab and leaves the keys on its row; on a folder it opens
//!   or closes it.
//! - Right opens a closed folder, or goes into an open one; Left closes an
//!   open folder, or goes out to the folder a row is in.
//! - Delete closes a tab, F2 renames the row, and Shift+F10 or the Menu key
//!   opens its menu, as the other button of the pointer does.
//! - Escape gives the keys back to the page.
//!
//! What each key does is worked out here, from the rows as they are listed
//! and the one the keys are on; the shell does it.

use browser_core::{Chord, FolderId, TabId, session::live_folders::LiveFolderId};
use fndn::ActiveTheme as _;
use gpui::{App, Bounds, IntoElement, ParentElement as _, Pixels, Styled as _, canvas};
use std::cell::Cell;

/// The key that renames the row the keys are on: a tab, a folder, a live
/// folder.
pub const RENAME: &str = "f2";
/// The key that closes the tab of the row the keys are on.
pub const CLOSE: &str = "delete";

/// A key of the rows, pressed alone, as a menu shows it.
pub fn row_chord(key: &str) -> Chord {
    Chord::new(key, false, false, false)
}

/// A row of the sidebar that the keys can be on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spot {
    Favorite(TabId),
    LiveFolder(LiveFolderId),
    /// An item of a live folder, by its id in the folder.
    LiveItem(LiveFolderId, String),
    Folder(FolderId),
    Tab(TabId),
    /// The row that opens a tab.
    NewTab,
}

/// What a row is, as the keys treat it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A tab, or a favorite: shown, closed, renamed, with a menu.
    Tab,
    /// A folder, open or closed: renamed, with a menu.
    Folder { open: bool },
    /// What is only opened: an item of a live folder, the row that opens a
    /// tab.
    Opened,
}

/// A row as the keys go over it: what it is, and how far in the outline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line<S> {
    pub spot: S,
    pub depth: usize,
    pub kind: Kind,
}

impl<S> Line<S> {
    pub fn new(spot: S, depth: usize, kind: Kind) -> Self {
        Self { spot, depth, kind }
    }
}

/// What a key asks of the sidebar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act<S> {
    /// The keys go to this row.
    Go(S),
    /// Opens what the row is, and gives the keys to its page.
    Open(S),
    /// Shows the row's tab, the keys staying on its row.
    Show(S),
    /// Opens the folder, or closes it.
    Toggle(S),
    /// Closes the row's tab.
    Close(S),
    Rename(S),
    /// Opens the row's menu.
    Menu(S),
    /// Gives the keys back to the page.
    Leave,
}

/// What `key`, with Shift held or not, asks of the sidebar whose rows are
/// `lines`, the keys on the row `at`. `None` for a key that is not the
/// sidebar's: it goes on to the commands. A key of the sidebar with nothing
/// to do (Up on the first row) asks to stay where it is.
pub fn act<S: Clone + PartialEq>(
    key: &str,
    shift: bool,
    lines: &[Line<S>],
    at: Option<&S>,
) -> Option<Act<S>> {
    let here = at.and_then(|at| lines.iter().position(|line| line.spot == *at));
    let stay = || at.cloned().map(Act::Go);
    let line = here.map(|here| &lines[here]);
    let go = |to: Option<usize>| to.map(|to| Act::Go(lines[to].spot.clone()));
    let first = (!lines.is_empty()).then_some(0);
    let last = lines.len().checked_sub(1);
    Some(match (key, shift) {
        ("escape", false) => Act::Leave,
        ("down", false) => {
            let next = match here {
                Some(here) => Some((here + 1).min(lines.len() - 1)),
                None => first,
            };
            return go(next).or_else(stay);
        }
        ("up", false) => {
            let previous = match here {
                Some(here) => Some(here.saturating_sub(1)),
                None => last,
            };
            return go(previous).or_else(stay);
        }
        ("home", false) => return go(first).or_else(stay),
        ("end", false) => return go(last).or_else(stay),
        ("right", false) => {
            let (here, line) = here.zip(line)?;
            return match line.kind {
                Kind::Folder { open: false } => Some(Act::Toggle(line.spot.clone())),
                // Into an open folder: its first row, when it holds one.
                Kind::Folder { open: true } => lines
                    .get(here + 1)
                    .filter(|next| next.depth > line.depth)
                    .map(|next| Act::Go(next.spot.clone()))
                    .or_else(stay),
                _ => stay(),
            };
        }
        ("left", false) => {
            let (here, line) = here.zip(line)?;
            if line.kind == (Kind::Folder { open: true }) {
                return Some(Act::Toggle(line.spot.clone()));
            }
            // Out to the folder the row is in.
            return lines[..here]
                .iter()
                .rev()
                .find(|before| {
                    before.depth < line.depth && matches!(before.kind, Kind::Folder { .. })
                })
                .map(|folder| Act::Go(folder.spot.clone()))
                .or_else(stay);
        }
        ("enter", false) => {
            let line = line?;
            match line.kind {
                Kind::Folder { .. } => Act::Toggle(line.spot.clone()),
                Kind::Tab | Kind::Opened => Act::Open(line.spot.clone()),
            }
        }
        ("space", false) => {
            let line = line?;
            match line.kind {
                Kind::Folder { .. } => Act::Toggle(line.spot.clone()),
                Kind::Tab => Act::Show(line.spot.clone()),
                Kind::Opened => Act::Open(line.spot.clone()),
            }
        }
        (CLOSE, false) => match line? {
            Line {
                spot,
                kind: Kind::Tab,
                ..
            } => Act::Close(spot.clone()),
            _ => return stay(),
        },
        (RENAME, false) => match line? {
            Line {
                kind: Kind::Opened, ..
            } => return stay(),
            line => Act::Rename(line.spot.clone()),
        },
        ("f10", true) | ("menu", false) => match line? {
            Line {
                kind: Kind::Opened, ..
            } => return stay(),
            line => Act::Menu(line.spot.clone()),
        },
        _ => return None,
    })
}

/// The row the keys are on once the rows changed under them: the same row
/// while it is listed, or the one now at its place `was`, or the last.
pub fn kept<S: Clone + PartialEq>(lines: &[Line<S>], at: &S, was: usize) -> Option<S> {
    if lines.iter().any(|line| line.spot == *at) {
        return Some(at.clone());
    }
    lines
        .get(was.min(lines.len().saturating_sub(1)))
        .map(|line| line.spot.clone())
}

thread_local! {
    /// Where the row the keys are on was last drawn: a menu asked for with
    /// the keys opens there. One window at a time has the keys.
    static DRAWN: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

/// Notes where the row the keys are on is drawn.
pub fn note_drawn(bounds: Bounds<Pixels>) {
    DRAWN.with(|drawn| drawn.set(Some(bounds)));
}

/// Where the row the keys are on was last drawn.
pub fn drawn() -> Option<Bounds<Pixels>> {
    DRAWN.with(Cell::get)
}

/// The ring of the row the keys are on, inside its edge, as fndn's tree
/// rows wear it: put it in the row, which must be positioned. Where it is
/// drawn is noted, for a menu asked for with the keys.
pub fn ring(radius: f32, cx: &App) -> impl IntoElement + use<> {
    fndn::focus::inset_ring(radius, cx.theme().colors().accent).child(
        canvas(|bounds, _, _| note_drawn(bounds), |_, (), _, _| {})
            .absolute()
            .size_full(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(spot: &'static str, depth: usize) -> Line<&'static str> {
        Line::new(spot, depth, Kind::Tab)
    }

    /// A favorite, a folder holding a tab when open, a pinned tab, a tab and
    /// the row that opens one.
    fn outline(open: bool) -> Vec<Line<&'static str>> {
        let mut lines = vec![
            tab("favorite", 0),
            Line::new("folder", 0, Kind::Folder { open }),
        ];
        if open {
            lines.push(tab("inside", 1));
        }
        lines.extend([
            tab("pinned", 0),
            tab("tab", 0),
            Line::new("new tab", 0, Kind::Opened),
        ]);
        lines
    }

    fn keyed(key: &str, at: Option<&'static str>, open: bool) -> Option<Act<&'static str>> {
        act(key, false, &outline(open), at.as_ref())
    }

    #[test]
    fn the_arrows_go_from_row_to_row_and_stop_at_the_ends() {
        assert_eq!(keyed("down", None, true), Some(Act::Go("favorite")));
        assert_eq!(keyed("up", None, true), Some(Act::Go("new tab")));
        assert_eq!(
            keyed("down", Some("favorite"), true),
            Some(Act::Go("folder"))
        );
        assert_eq!(keyed("down", Some("folder"), true), Some(Act::Go("inside")));
        // The ends hold: an outline does not go round.
        assert_eq!(
            keyed("up", Some("favorite"), true),
            Some(Act::Go("favorite"))
        );
        assert_eq!(
            keyed("down", Some("new tab"), true),
            Some(Act::Go("new tab"))
        );
        assert_eq!(
            keyed("end", Some("favorite"), true),
            Some(Act::Go("new tab"))
        );
        assert_eq!(keyed("home", Some("tab"), true), Some(Act::Go("favorite")));
        // Not the sidebar's: they go on to the commands.
        assert_eq!(keyed("t", None, true), None);
        assert_eq!(act("down", true, &outline(true), None), None);
        // With no rows, nowhere to go.
        assert_eq!(act::<&str>("down", false, &[], None), None);
    }

    #[test]
    fn right_and_left_open_close_and_go_in_and_out_of_folders() {
        assert_eq!(
            keyed("right", Some("folder"), false),
            Some(Act::Toggle("folder"))
        );
        // A closed folder has nothing to close.
        assert_eq!(
            keyed("left", Some("folder"), false),
            Some(Act::Go("folder"))
        );
        assert_eq!(
            keyed("right", Some("folder"), true),
            Some(Act::Go("inside"))
        );
        assert_eq!(
            keyed("left", Some("folder"), true),
            Some(Act::Toggle("folder"))
        );
        assert_eq!(keyed("left", Some("inside"), true), Some(Act::Go("folder")));
        // A row in no folder stays where it is.
        assert_eq!(keyed("left", Some("tab"), true), Some(Act::Go("tab")));
        assert_eq!(keyed("right", Some("tab"), true), Some(Act::Go("tab")));
        // An open folder that holds nothing is gone into no further.
        let empty = [
            Line::new("folder", 0, Kind::Folder { open: true }),
            tab("tab", 0),
        ];
        assert_eq!(
            act("right", false, &empty, Some(&"folder")),
            Some(Act::Go("folder"))
        );
    }

    #[test]
    fn an_item_of_a_live_folder_is_opened_and_goes_out_to_its_folder() {
        let lines = [
            Line::new("live", 0, Kind::Folder { open: true }),
            Line::new("post", 1, Kind::Opened),
            tab("tab", 0),
        ];
        let keyed = |key: &str| act(key, false, &lines, Some(&"post"));
        assert_eq!(keyed("left"), Some(Act::Go("live")));
        assert_eq!(keyed("enter"), Some(Act::Open("post")));
        assert_eq!(keyed("space"), Some(Act::Open("post")));
        // Neither renamed nor closed nor given a menu: it is a post.
        assert_eq!(keyed("f2"), Some(Act::Go("post")));
        assert_eq!(keyed("delete"), Some(Act::Go("post")));
        assert_eq!(keyed("menu"), Some(Act::Go("post")));
    }

    #[test]
    fn enter_opens_a_tab_and_space_shows_it_while_both_fold_a_folder() {
        assert_eq!(keyed("enter", Some("tab"), true), Some(Act::Open("tab")));
        assert_eq!(keyed("space", Some("tab"), true), Some(Act::Show("tab")));
        assert_eq!(
            keyed("enter", Some("folder"), true),
            Some(Act::Toggle("folder"))
        );
        assert_eq!(
            keyed("space", Some("folder"), true),
            Some(Act::Toggle("folder"))
        );
        assert_eq!(
            keyed("enter", Some("new tab"), true),
            Some(Act::Open("new tab"))
        );
        // With the keys on no row, Enter has nothing to open.
        assert_eq!(keyed("enter", None, true), None);
        assert_eq!(keyed("escape", Some("tab"), true), Some(Act::Leave));
    }

    #[test]
    fn delete_f2_and_the_menu_key_are_for_tabs_and_folders() {
        assert_eq!(keyed("delete", Some("tab"), true), Some(Act::Close("tab")));
        assert_eq!(
            keyed("delete", Some("folder"), true),
            Some(Act::Go("folder"))
        );
        assert_eq!(
            keyed("f2", Some("folder"), true),
            Some(Act::Rename("folder"))
        );
        assert_eq!(keyed("f2", Some("tab"), true), Some(Act::Rename("tab")));
        assert_eq!(keyed("menu", Some("tab"), true), Some(Act::Menu("tab")));
        assert_eq!(
            act("f10", true, &outline(true), Some(&"folder")),
            Some(Act::Menu("folder"))
        );
        // F10 alone is the system's.
        assert_eq!(keyed("f10", Some("folder"), true), None);
        assert_eq!(
            keyed("menu", Some("new tab"), true),
            Some(Act::Go("new tab"))
        );
    }

    #[test]
    fn the_keys_stay_on_their_row_or_take_the_one_in_its_place() {
        let lines = outline(false);
        assert_eq!(kept(&lines, &"tab", 0), Some("tab"));
        // The tab in a folder that closed: the row now at its place.
        assert_eq!(kept(&lines, &"inside", 2), Some("pinned"));
        assert_eq!(kept(&lines, &"inside", 40), Some("new tab"));
        assert_eq!(kept::<&str>(&[], &"inside", 0), None);
    }
}
