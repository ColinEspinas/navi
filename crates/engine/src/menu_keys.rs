//! Whether a page's menu was asked for with the keys.
//!
//! Chromium says that a menu is asked for, and where, not how. From the
//! keyboard there are two ways to ask: the key made for it, and Shift+F10.
//! A page's keys pass here before the page has them, so a menu asked for
//! while one of these is held, or just after it was let go, is taken to be
//! asked with it. Which of the two moments Chromium asks at differs from one
//! system to the next.

use std::time::{Duration, Instant};

/// For how long after the key is let go a menu is still taken to be asked
/// with it. The page hears of the key, and the menu of the page, one after
/// the other: this is ample for that, and short of a press of the pointer's
/// button that follows.
const AFTER: Duration = Duration::from_millis(400);

// Windows' virtual key codes, which are also what CEF names keys by on the
// other systems.
const MENU_KEY: i32 = 0x5D;
const F10: i32 = 0x79;

/// What a page's keys said about asking for its menu.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuKeys {
    held: bool,
    let_go: Option<Instant>,
}

impl MenuKeys {
    /// A key went down in the page.
    pub fn pressed(&mut self, virtual_key: i32, shift: bool) {
        if virtual_key == MENU_KEY || (virtual_key == F10 && shift) {
            self.held = true;
            self.let_go = None;
        } else {
            // Another key since: the menu that comes is not this one's.
            *self = Self::default();
        }
    }

    /// A key came up in the page.
    pub fn released(&mut self, virtual_key: i32, now: Instant) {
        // Shift may be let go before F10 is: the key alone says it.
        if self.held && (virtual_key == MENU_KEY || virtual_key == F10) {
            self.held = false;
            self.let_go = Some(now);
        }
    }

    /// The page's menu is asked for: whether with the keys. One press asks
    /// for one menu.
    pub fn asked(&mut self, now: Instant) -> bool {
        let said = std::mem::take(self);
        said.held
            || said
                .let_go
                .is_some_and(|at| now.saturating_duration_since(at) < AFTER)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_asked_while_its_key_is_held_or_just_let_go_is_asked_with_the_keys() {
        let start = Instant::now();
        let mut keys = MenuKeys::default();
        keys.pressed(MENU_KEY, false);
        assert!(keys.asked(start));

        // Where the menu is asked for as the key comes up.
        keys.pressed(F10, true);
        keys.released(F10, start);
        assert!(keys.asked(start + Duration::from_millis(30)));
    }

    #[test]
    fn one_press_asks_for_one_menu() {
        let start = Instant::now();
        let mut keys = MenuKeys::default();
        keys.pressed(MENU_KEY, false);
        assert!(keys.asked(start));
        assert!(!keys.asked(start));
    }

    #[test]
    fn a_menu_asked_with_the_pointer_is_not_asked_with_the_keys() {
        let start = Instant::now();
        let mut keys = MenuKeys::default();
        assert!(!keys.asked(start));

        // F10 alone is not a way to ask.
        keys.pressed(F10, false);
        assert!(!keys.asked(start));

        // A page that made nothing of the key, and the pointer long after.
        keys.pressed(MENU_KEY, false);
        keys.released(MENU_KEY, start);
        assert!(!keys.asked(start + Duration::from_secs(2)));

        // Another key since.
        keys.pressed(MENU_KEY, false);
        keys.pressed(0x41, false);
        assert!(!keys.asked(start));
    }
}
