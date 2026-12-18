//! One name for a key press, wherever it was made.
//!
//! A key reaches the shell from the UI toolkit when the shell has the
//! keyboard, and from the engine when a page has it. Both become a core
//! [`Chord`], which the keymap turns into a command.

use browser_core::{Chord, Keyboard};
use engine::KeyPress;
use gpui::Keystroke;

/// `None` for a key held with the Windows key: those belong to the system.
/// On a Mac the key in its place is Command, which gives the browser's
/// commands.
pub fn chord_of_keystroke(keystroke: &Keystroke) -> Option<Chord> {
    chord_at(keystroke, Keyboard::here())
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
    fn a_chord_survives_the_trip_through_the_engine() {
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            for chord in Keymap::standard_for(keyboard).chords() {
                assert_eq!(&chord_of_press(&press_of_chord(chord)), chord);
            }
        }
    }
}
