//! Naming the keys the engine reports, from Windows virtual-key codes.

use crate::KeyPress;

// From CEF's `cef_event_flags_t`.
const SHIFT_DOWN: u32 = 1 << 1;
const CONTROL_DOWN: u32 = 1 << 2;
const ALT_DOWN: u32 = 1 << 3;
const COMMAND_DOWN: u32 = 1 << 7;

/// The key press behind a key-down of the engine. `None` for a key that has
/// no name here, such as a modifier pressed on its own.
pub fn key_press(virtual_key: i32, modifiers: u32) -> Option<KeyPress> {
    // The digits of the keypad held with Alt alone type a character by its
    // code on Windows (Alt, 0, 2, 3, 3 is `é`): they stay the page's, and
    // are not the digits of the number row a command may be given with.
    let keypad_digit = (0x60..=0x69).contains(&virtual_key);
    if keypad_digit && modifiers & ALT_DOWN != 0 && modifiers & CONTROL_DOWN == 0 {
        return None;
    }
    Some(KeyPress {
        key: key_name(virtual_key)?,
        ctrl: modifiers & CONTROL_DOWN != 0,
        shift: modifiers & SHIFT_DOWN != 0,
        alt: modifiers & ALT_DOWN != 0,
        cmd: modifiers & COMMAND_DOWN != 0,
    })
}

/// Whether Shift is held, by the flags of a key event of the engine.
pub fn has_shift(modifiers: u32) -> bool {
    modifiers & SHIFT_DOWN != 0
}

/// Escape pressed alone.
pub fn escape() -> KeyPress {
    KeyPress {
        key: "escape".to_string(),
        ctrl: false,
        shift: false,
        alt: false,
        cmd: false,
    }
}

fn key_name(virtual_key: i32) -> Option<String> {
    let name = match virtual_key {
        0x30..=0x39 | 0x41..=0x5A => {
            let character = u8::try_from(virtual_key).ok()? as char;
            return Some(character.to_ascii_lowercase().to_string());
        }
        // The digits of the numeric keypad.
        0x60..=0x69 => return Some((virtual_key - 0x60).to_string()),
        0x70..=0x87 => return Some(format!("f{}", virtual_key - 0x6F)),
        0x08 => "backspace",
        0x09 => "tab",
        0x0D => "enter",
        0x1B => "escape",
        0x20 => "space",
        0x21 => "pageup",
        0x22 => "pagedown",
        0x23 => "end",
        0x24 => "home",
        0x25 => "left",
        0x26 => "up",
        0x27 => "right",
        0x28 => "down",
        0x2D => "insert",
        0x2E => "delete",
        // The plus and minus keys of the main block and of the keypad: the
        // same chord zooms from either.
        0xBB | 0x6B => "=",
        0xBD | 0x6D => "-",
        0xBC => ",",
        0xDB => "[",
        0xDD => "]",
        0xBE => ".",
        0xBF => "/",
        _ => return None,
    };
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(virtual_key: i32) -> Option<String> {
        key_press(virtual_key, 0).map(|press| press.key)
    }

    #[test]
    fn escape_alone_is_told_from_escape_with_a_modifier() {
        assert_eq!(key_press(0x1B, 0), Some(escape()));
        assert_ne!(key_press(0x1B, SHIFT_DOWN), Some(escape()));
    }

    #[test]
    fn letters_and_digits_are_named_in_lower_case() {
        assert_eq!(name(0x54).as_deref(), Some("t"));
        assert_eq!(name(0x39).as_deref(), Some("9"));
        assert_eq!(name(0x61).as_deref(), Some("1"));
    }

    #[test]
    fn the_keypad_s_digits_with_alt_type_a_character_by_its_code() {
        // Alt and the number row's 1 goes to a space; Alt and the keypad's
        // types.
        assert_eq!(
            key_press(0x31, ALT_DOWN).map(|press| press.key).as_deref(),
            Some("1")
        );
        assert_eq!(key_press(0x61, ALT_DOWN), None);
        // Ctrl and the keypad's 1 still goes to the first tab.
        assert_eq!(
            key_press(0x61, CONTROL_DOWN)
                .map(|press| press.key)
                .as_deref(),
            Some("1")
        );
    }

    #[test]
    fn function_and_navigation_keys_are_named() {
        assert_eq!(name(0x70).as_deref(), Some("f1"));
        assert_eq!(name(0x74).as_deref(), Some("f5"));
        assert_eq!(name(0x7B).as_deref(), Some("f12"));
        assert_eq!(name(0x09).as_deref(), Some("tab"));
        assert_eq!(name(0x25).as_deref(), Some("left"));
        assert_eq!(name(0x22).as_deref(), Some("pagedown"));
    }

    #[test]
    fn plus_and_minus_are_the_same_on_the_keypad() {
        assert_eq!(name(0xBB), name(0x6B));
        assert_eq!(name(0xBD), name(0x6D));
        assert_eq!(name(0xBD).as_deref(), Some("-"));
    }

    #[test]
    fn a_modifier_on_its_own_is_not_a_key_press() {
        // Shift, Control, Alt.
        for virtual_key in [0x10, 0x11, 0x12] {
            assert_eq!(name(virtual_key), None);
        }
    }

    #[test]
    fn modifiers_are_read_from_the_flags() {
        let press = key_press(0x54, CONTROL_DOWN | SHIFT_DOWN).expect("a named key");
        assert!(press.ctrl && press.shift && !press.alt);
    }
}
