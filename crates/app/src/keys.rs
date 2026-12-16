//! One name for a key press, wherever it was made.
//!
//! A key reaches the shell from the UI toolkit when the shell has the
//! keyboard, and from the engine when a page has it. Both become a core
//! [`Chord`], which the keymap turns into a command.

use browser_core::Chord;
use engine::KeyPress;
use gpui::Keystroke;

/// `None` for a key held with the platform key (Windows, Command): those
/// belong to the system.
pub fn chord_of_keystroke(keystroke: &Keystroke) -> Option<Chord> {
    let modifiers = keystroke.modifiers;
    (!modifiers.platform).then(|| {
        Chord::new(
            keystroke.key.as_str(),
            modifiers.control,
            modifiers.shift,
            modifiers.alt,
        )
    })
}

pub fn chord_of_press(press: &KeyPress) -> Chord {
    Chord::new(press.key.as_str(), press.ctrl, press.shift, press.alt)
}

pub fn press_of_chord(chord: &Chord) -> KeyPress {
    KeyPress {
        key: chord.key.clone(),
        ctrl: chord.ctrl,
        shift: chord.shift,
        alt: chord.alt,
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
        let keymap = Keymap::standard();
        let command = |source: &'static str| {
            chord_of_keystroke(&keystroke(source)).and_then(|chord| keymap.command_for(&chord))
        };
        assert_eq!(command("ctrl-t"), Some(Command::NewTab));
        assert_eq!(command("ctrl-shift-t"), Some(Command::ReopenClosedTab));
        assert_eq!(command("alt-left"), Some(Command::Back));
        assert_eq!(command("f5"), Some(Command::Reload));
        assert_eq!(command("ctrl-k"), None);
    }

    #[test]
    fn keys_held_with_the_platform_key_are_left_to_the_system() {
        assert_eq!(chord_of_keystroke(&keystroke("cmd-t")), None);
    }

    #[test]
    fn a_chord_survives_the_trip_through_the_engine() {
        for chord in Keymap::standard().chords() {
            assert_eq!(&chord_of_press(&press_of_chord(chord)), chord);
        }
    }
}
