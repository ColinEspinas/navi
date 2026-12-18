//! One name for a key press, wherever it was made.
//!
//! A key reaches the shell from the UI toolkit when the shell has the
//! keyboard, and from the engine when a page has it. Both become a core
//! [`Chord`], which the keymap turns into a command.

use browser_core::{Chord, Keyboard};
use engine::KeyPress;
use gpui::{App, Keystroke};
use std::{collections::HashMap, hash::BuildHasher};

/// `None` for a key held with the Windows key: those belong to the system.
/// On a Mac the key in its place is Command, which gives the browser's
/// commands.
///
/// A key of the number row is named by its digit on a layout that types
/// something else with it, as AZERTY: what Ctrl+1 does, the key of `1`
/// does there. On Windows the platform names it so; on a Mac the layout's
/// own table says which key a shortcut on a digit is typed with, as the
/// system's menus have it.
pub fn chord_of_keystroke(keystroke: &Keystroke, cx: &App) -> Option<Chord> {
    let mut chord = chord_at(keystroke, Keyboard::here())?;
    let digit = cx
        .keyboard_mapper()
        .get_key_equivalents()
        .and_then(|equivalents| digit_typed_as(&chord.key, equivalents));
    if let Some(digit) = digit {
        chord.key = digit;
    }
    Some(chord)
}

/// The digit a layout's shortcuts type with the key that gives `key`, by
/// its table of key equivalents: a digit's shortcut and the key it is typed
/// with there, `1` and `&` on a Mac's AZERTY.
fn digit_typed_as<S: BuildHasher>(
    key: &str,
    equivalents: &HashMap<char, char, S>,
) -> Option<String> {
    let mut characters = key.chars();
    let typed = characters.next()?;
    if characters.next().is_some() {
        return None;
    }
    ('0'..='9')
        .find(|digit| equivalents.get(digit) == Some(&typed))
        .map(String::from)
}

fn chord_at(keystroke: &Keystroke, keyboard: Keyboard) -> Option<Chord> {
    let modifiers = keystroke.modifiers;
    if modifiers.platform && keyboard == Keyboard::Pc {
        return None;
    }
    let mut chord = Chord::new(
        keystroke.key.as_str(),
        modifiers.control,
        modifiers.shift,
        modifiers.alt,
    );
    chord.cmd = modifiers.platform;
    Some(chord)
}

/// Whether `chord` is one every program edits text with, at this system's
/// keyboard: copy, cut, paste, select all, undo, redo. While a text field
/// of the shell has the keys, it is the field's and runs no command.
pub fn edits_text(chord: &Chord) -> bool {
    chord.edits_text(Keyboard::here())
}

pub fn chord_of_press(press: &KeyPress) -> Chord {
    let mut chord = Chord::new(press.key.as_str(), press.ctrl, press.shift, press.alt);
    chord.cmd = press.cmd;
    chord
}

pub fn press_of_chord(chord: &Chord) -> KeyPress {
    KeyPress {
        key: chord.key.clone(),
        ctrl: chord.ctrl,
        shift: chord.shift,
        alt: chord.alt,
        cmd: chord.cmd,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{Command, Keymap};

    fn keystroke(source: &'static str) -> Keystroke {
        Keystroke::parse(source).expect("a well formed keystroke")
    }

    #[test]
    fn a_keystroke_of_the_toolkit_runs_the_command_bound_to_it() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let command = |source: &'static str| {
            chord_at(&keystroke(source), Keyboard::Pc).and_then(|chord| keymap.command_for(&chord))
        };
        assert_eq!(command("ctrl-t"), Some(Command::NewTab));
        assert_eq!(command("ctrl-shift-t"), Some(Command::ReopenClosedTab));
        assert_eq!(command("alt-left"), Some(Command::Back));
        assert_eq!(command("f5"), Some(Command::Reload));
        assert_eq!(command("ctrl-k"), None);
    }

    #[test]
    fn keys_held_with_the_windows_key_are_left_to_the_system() {
        assert_eq!(chord_at(&keystroke("cmd-t"), Keyboard::Pc), None);
    }

    #[test]
    fn a_mac_s_command_key_gives_the_browser_s_commands() {
        let keymap = Keymap::standard_for(Keyboard::Mac);
        let command = |source: &'static str| {
            chord_at(&keystroke(source), Keyboard::Mac).and_then(|chord| keymap.command_for(&chord))
        };
        assert_eq!(command("cmd-t"), Some(Command::NewTab));
        assert_eq!(command("cmd-shift-t"), Some(Command::ReopenClosedTab));
        assert_eq!(command("ctrl-tab"), Some(Command::RecentTab));
        assert_eq!(command("ctrl-t"), None);
    }

    #[test]
    fn a_layout_that_types_no_digit_on_the_number_row_still_gives_it() {
        // A part of the table of a Mac's French layout: a digit's shortcut,
        // and the key it is typed with.
        let french: HashMap<char, char> = [('1', '&'), ('8', '!'), ('!', '1'), ('0', 'à')]
            .into_iter()
            .collect();
        let digit = |key: &str| digit_typed_as(key, &french);
        assert_eq!(digit("&").as_deref(), Some("1"));
        assert_eq!(digit("!").as_deref(), Some("8"));
        assert_eq!(digit("à").as_deref(), Some("0"));
        // A digit typed is left as it is, and so is any other key.
        assert_eq!(digit("1"), None);
        assert_eq!(digit("t"), None);
        assert_eq!(digit("pagedown"), None);
    }

    #[test]
    fn a_chord_survives_the_trip_through_the_engine() {
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            for chord in Keymap::standard_for(keyboard).chords() {
                assert_eq!(&chord_of_press(&press_of_chord(chord)), chord);
            }
        }
    }
}
