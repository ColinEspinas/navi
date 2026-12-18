//! What the windows of the browser have between them: which one holds the
//! page of each pinned tab and favorite, and which one is under a point of
//! the screen.
//!
//! The pinned tabs and the favorites are the same in every window, but
//! the page of one is in one window at a time: the window that went to it
//! last holds it, and the others have the tab asleep. A window that wants
//! one awake claims it, and the window that held it gives it up: see
//! [`Holders::claim`].

use crate::TabId;
use std::collections::HashMap;

/// Which window of the browser a window is, as the application numbers
/// them while they are open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WindowKey(pub u64);

/// Which window holds the page of each pinned tab and favorite that is
/// awake somewhere.
#[derive(Clone, Debug, Default)]
pub struct Holders {
    held: HashMap<TabId, WindowKey>,
}

impl Holders {
    /// The window `window` wants the tabs `wanted` awake, and no other of
    /// the pinned tabs and favorites: it holds them from now on. Tells the
    /// tabs another window held, with that window, for it to give them up;
    /// those this window held and wants no more, it holds no more.
    pub fn claim(&mut self, window: WindowKey, wanted: &[TabId]) -> Vec<(TabId, WindowKey)> {
        self.held
            .retain(|tab, holder| *holder != window || wanted.contains(tab));
        let mut taken = Vec::new();
        for tab in wanted {
            match self.held.insert(*tab, window) {
                Some(holder) if holder != window => taken.push((*tab, holder)),
                _ => {}
            }
        }
        taken
    }

    /// The window `window` closed: it holds nothing any more.
    pub fn release_window(&mut self, window: WindowKey) {
        self.held.retain(|_, holder| *holder != window);
    }

    /// The window that holds the page of `tab`, when one does.
    pub fn holder_of(&self, tab: TabId) -> Option<WindowKey> {
        self.held.get(&tab).copied()
    }

    /// The tabs a window holds the page of.
    pub fn held(&self) -> impl Iterator<Item = TabId> + '_ {
        self.held.keys().copied()
    }
}

/// A rectangle of the screen, in the coordinates the system gives windows
/// in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Frame {
    /// Whether the point (`x`, `y`) is inside it.
    pub fn holds(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.width && y < self.y + self.height
    }
}

/// The window of the browser under the point (`x`, `y`) of the screen.
/// `frames` are the windows of the screen from the front to the back, each
/// with its key when it is one of the browser's and `None` when it is
/// another program's: the first whose frame holds the point is the one
/// under it, and a window of another program in front of the browser's
/// hides what is behind it.
pub fn under(x: f32, y: f32, frames: &[(Option<WindowKey>, Frame)]) -> Option<WindowKey> {
    frames
        .iter()
        .find(|(_, frame)| frame.holds(x, y))
        .and_then(|(key, _)| *key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: WindowKey = WindowKey(1);
    const B: WindowKey = WindowKey(2);

    fn tab(id: u64) -> TabId {
        TabId::from_u64(id)
    }

    fn frame(x: f32, y: f32, width: f32, height: f32) -> Frame {
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn a_tab_claimed_by_a_second_window_is_taken_from_the_first() {
        let mut holders = Holders::default();
        assert_eq!(holders.claim(A, &[tab(1), tab(2)]), vec![]);
        assert_eq!(holders.holder_of(tab(1)), Some(A));
        assert_eq!(holders.claim(B, &[tab(1)]), vec![(tab(1), A)]);
        assert_eq!(holders.holder_of(tab(1)), Some(B));
        assert_eq!(holders.holder_of(tab(2)), Some(A));
        // Claimed again by the window that holds it, nothing is taken.
        assert_eq!(holders.claim(B, &[tab(1)]), vec![]);
    }

    #[test]
    fn a_tab_a_window_wants_no_more_is_held_by_none() {
        let mut holders = Holders::default();
        holders.claim(A, &[tab(1), tab(2)]);
        holders.claim(A, &[tab(2)]);
        assert_eq!(holders.holder_of(tab(1)), None);
        assert_eq!(holders.holder_of(tab(2)), Some(A));
    }

    #[test]
    fn a_window_that_closes_holds_nothing() {
        let mut holders = Holders::default();
        holders.claim(A, &[tab(1)]);
        holders.claim(B, &[tab(2)]);
        holders.release_window(A);
        assert_eq!(holders.holder_of(tab(1)), None);
        assert_eq!(holders.holder_of(tab(2)), Some(B));
    }

    #[test]
    fn the_window_under_the_pointer_is_the_frontmost_whose_frame_holds_it() {
        let frames = [
            (Some(A), frame(100., 100., 400., 300.)),
            (Some(B), frame(0., 0., 800., 600.)),
        ];
        assert_eq!(under(150., 150., &frames), Some(A));
        assert_eq!(under(50., 50., &frames), Some(B));
        assert_eq!(under(900., 50., &frames), None);
        // The right and bottom edges are the next window's.
        assert_eq!(under(500., 150., &frames), Some(B));
    }

    #[test]
    fn a_window_of_another_program_in_front_hides_the_one_behind() {
        let frames = [
            (None, frame(0., 0., 300., 300.)),
            (Some(A), frame(0., 0., 800., 600.)),
        ];
        assert_eq!(under(100., 100., &frames), None);
        assert_eq!(under(400., 100., &frames), Some(A));
    }
}
