//! Which key runs which command.
//!
//! A key can reach the browser from the shell's own window or from a page that
//! has the keyboard. Both are turned into a [`Chord`] and looked up here, so a
//! shortcut behaves the same wherever the keyboard is.

use crate::Command;
use std::{collections::HashMap, fmt, str::FromStr};

/// A key pressed with modifiers, as in `ctrl-shift-t`.
///
/// The key is named in lower case: a letter or digit, or a name such as `tab`,
/// `left`, `f5`, `=`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    pub fn new(key: impl Into<String>, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self {
            key: key.into().to_lowercase(),
            ctrl,
            shift,
            alt,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseChordError(String);

impl fmt::Display for ParseChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "not a key chord: {:?}", self.0)
    }
}

impl std::error::Error for ParseChordError {}

impl FromStr for Chord {
    type Err = ParseChordError;

    /// Parses `ctrl-shift-t`. Modifiers come first, in any order; the key is last.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let error = || ParseChordError(text.to_string());
        // The key itself may be `-`, as in `ctrl--`.
        let (modifiers, key) = if text == "-" {
            ("", "-")
        } else if let Some(modifiers) = text.strip_suffix("--") {
            (modifiers, "-")
        } else {
            text.rsplit_once('-').unwrap_or(("", text))
        };
        if key.is_empty() {
            return Err(error());
        }
        let mut chord = Chord::new(key, false, false, false);
        for modifier in modifiers.split('-').filter(|modifier| !modifier.is_empty()) {
            let flag = match modifier {
                "ctrl" => &mut chord.ctrl,
                "shift" => &mut chord.shift,
                "alt" => &mut chord.alt,
                _ => return Err(error()),
            };
            if std::mem::replace(flag, true) {
                return Err(error());
            }
        }
        Ok(chord)
    }
}

impl fmt::Display for Chord {
    /// The chord as shown to the user: `Ctrl+Shift+T`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ] {
            if held {
                write!(f, "{name}+")?;
            }
        }
        let key = match self.key.as_str() {
            "left" => "←".to_string(),
            "right" => "→".to_string(),
            "pageup" => "Page Up".to_string(),
            "pagedown" => "Page Down".to_string(),
            key if key.chars().count() == 1 => key.to_uppercase(),
            key => {
                let mut name = key.to_string();
                name[..1].make_ascii_uppercase();
                name
            }
        };
        f.write_str(&key)
    }
}

/// The chords that run commands.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    commands: HashMap<Chord, Command>,
    /// In the order they were bound, so that a command's first chord is the
    /// one shown next to it.
    bindings: Vec<(Chord, Command)>,
    /// The chords pages also use: a page that has the keyboard receives
    /// them, and they run their command only when it made nothing of them.
    page_first: Vec<Chord>,
}

impl Keymap {
    /// The keys the browser comes with. They follow what browsers have taught
    /// people, and leave alone the chords that web applications rely on
    /// (`ctrl-k`, `ctrl-b`, `ctrl-s`). The chords that find, the one that
    /// prints, the one that pins and the one that shows a page's source are
    /// the page's first: an editor in a page has its own way to find and to
    /// print, and its own use for `ctrl-d` and `ctrl-u`.
    pub fn standard() -> Self {
        let mut keymap = Self::default();
        let bindings = [
            ("ctrl-t", Command::NewTab),
            ("ctrl-shift-n", Command::NewPrivateTab),
            ("ctrl-w", Command::CloseTab),
            ("ctrl-f4", Command::CloseTab),
            ("ctrl-shift-t", Command::ReopenClosedTab),
            ("ctrl-tab", Command::NextTab),
            ("ctrl-pagedown", Command::NextTab),
            ("ctrl-shift-tab", Command::PreviousTab),
            ("ctrl-pageup", Command::PreviousTab),
            ("ctrl-shift-pageup", Command::MoveTabEarlier),
            ("ctrl-shift-pagedown", Command::MoveTabLater),
            ("ctrl-d", Command::TogglePinned),
            ("ctrl-9", Command::SelectLastTab),
            ("ctrl-l", Command::EditAddress),
            ("alt-d", Command::EditAddress),
            ("f6", Command::EditAddress),
            ("ctrl-shift-c", Command::CopyAddress),
            ("ctrl-p", Command::Print),
            ("ctrl-f", Command::FindInPage),
            ("f3", Command::FindNext),
            ("shift-f3", Command::FindPrevious),
            ("ctrl-g", Command::FindNext),
            ("ctrl-shift-g", Command::FindPrevious),
            ("ctrl-shift-b", Command::ToggleSidebar),
            ("f11", Command::ToggleFullScreen),
            ("alt-left", Command::Back),
            ("alt-right", Command::Forward),
            ("ctrl-r", Command::Reload),
            ("f5", Command::Reload),
            ("ctrl-shift-r", Command::ReloadFresh),
            ("ctrl-f5", Command::ReloadFresh),
            ("ctrl-=", Command::ZoomIn),
            ("ctrl--", Command::ZoomOut),
            ("ctrl-0", Command::ResetZoom),
            ("f12", Command::OpenDevTools),
            ("ctrl-shift-i", Command::OpenDevTools),
            ("ctrl-u", Command::ViewSource),
            ("ctrl-shift-p", Command::ShowCommands),
            ("ctrl-h", Command::ShowHistory),
            ("ctrl-j", Command::ShowDownloads),
            ("alt-shift-a", Command::GoToPrompt),
            ("ctrl-,", Command::OpenSettings),
        ];
        for (chord, command) in bindings {
            keymap.bind(
                chord.parse().expect("the standard chords are well formed"),
                command,
            );
        }
        for position in 1..=8u8 {
            let chord = Chord::new(position.to_string(), true, false, false);
            keymap.bind(chord, Command::SelectTab(position));
        }
        keymap.page_first = vec![
            Chord::new("d", true, false, false),
            Chord::new("p", true, false, false),
            Chord::new("u", true, false, false),
            Chord::new("f", true, false, false),
            Chord::new("g", true, false, false),
            Chord::new("g", true, true, false),
        ];
        keymap
    }

    /// Makes `chord` run `command`, instead of what it ran before.
    pub fn bind(&mut self, chord: Chord, command: Command) {
        self.bindings.retain(|(bound, _)| *bound != chord);
        self.bindings.push((chord.clone(), command));
        self.commands.insert(chord, command);
    }

    pub fn command_for(&self, chord: &Chord) -> Option<Command> {
        self.commands.get(chord).copied()
    }

    /// The chord to show next to `command`: the first one bound to it.
    pub fn chord_for(&self, command: Command) -> Option<&Chord> {
        self.bindings
            .iter()
            .find_map(|(chord, bound)| (*bound == command).then_some(chord))
    }

    /// Every chord that runs a command.
    /// Every chord that runs `command`, the first one bound first.
    pub fn chords_for(&self, command: Command) -> impl Iterator<Item = &Chord> {
        self.bindings
            .iter()
            .filter_map(move |(chord, bound)| (*bound == command).then_some(chord))
    }

    pub fn chords(&self) -> impl Iterator<Item = &Chord> {
        self.bindings.iter().map(|(chord, _)| chord)
    }

    /// The chords a page never receives: the browser takes them first.
    pub fn reserved(&self) -> impl Iterator<Item = &Chord> {
        self.chords()
            .filter(|chord| !self.page_first.contains(chord))
    }

    /// The chords a page that has the keyboard receives first: they run
    /// their command only when the page made nothing of them.
    pub fn page_first(&self) -> impl Iterator<Item = &Chord> {
        self.chords()
            .filter(|chord| self.page_first.contains(chord))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        text.parse().expect("a well formed chord")
    }

    #[test]
    fn a_chord_is_read_from_text() {
        assert_eq!(chord("ctrl-shift-t"), Chord::new("t", true, true, false));
        assert_eq!(chord("shift-ctrl-t"), Chord::new("t", true, true, false));
        assert_eq!(chord("f5"), Chord::new("f5", false, false, false));
        assert_eq!(chord("alt-left"), Chord::new("left", false, false, true));
    }

    #[test]
    fn the_minus_key_can_be_bound() {
        assert_eq!(chord("ctrl--"), Chord::new("-", true, false, false));
        assert_eq!(chord("-"), Chord::new("-", false, false, false));
    }

    #[test]
    fn malformed_chords_are_refused() {
        for text in ["", "ctrl-", "super-t", "ctrl-ctrl-t"] {
            assert!(text.parse::<Chord>().is_err(), "{text:?} should not parse");
        }
    }

    #[test]
    fn a_key_is_named_the_same_in_any_case() {
        assert_eq!(Chord::new("T", true, false, false), chord("ctrl-t"));
    }

    #[test]
    fn the_standard_keys_run_their_commands() {
        let keymap = Keymap::standard();
        assert_eq!(keymap.command_for(&chord("ctrl-t")), Some(Command::NewTab));
        assert_eq!(
            keymap.command_for(&chord("ctrl-3")),
            Some(Command::SelectTab(3))
        );
        assert_eq!(
            keymap.command_for(&chord("ctrl-9")),
            Some(Command::SelectLastTab)
        );
        assert_eq!(
            keymap.command_for(&chord("ctrl-shift-tab")),
            Some(Command::PreviousTab)
        );
        assert_eq!(keymap.command_for(&chord("t")), None);
    }

    #[test]
    fn the_keys_that_go_to_the_next_tab_move_the_tab_with_shift() {
        let keymap = Keymap::standard();
        assert_eq!(
            keymap.command_for(&chord("ctrl-shift-pageup")),
            Some(Command::MoveTabEarlier)
        );
        assert_eq!(
            keymap.command_for(&chord("ctrl-shift-pagedown")),
            Some(Command::MoveTabLater)
        );
        // No page receives them: they are the browser's.
        for text in ["ctrl-shift-pageup", "ctrl-shift-pagedown"] {
            assert!(keymap.reserved().any(|reserved| *reserved == chord(text)));
        }
        let shown = keymap
            .chord_for(Command::MoveTabLater)
            .map(ToString::to_string);
        assert_eq!(shown.as_deref(), Some("Ctrl+Shift+Page Down"));
    }

    #[test]
    fn a_private_tab_has_a_chord_no_page_takes() {
        let keymap = Keymap::standard();
        let private = chord("ctrl-shift-n");
        assert_eq!(keymap.command_for(&private), Some(Command::NewPrivateTab));
        assert!(keymap.page_first().all(|chord| *chord != private));
    }

    #[test]
    fn the_chord_that_pins_is_the_page_s_first() {
        let keymap = Keymap::standard();
        let pin = chord("ctrl-d");
        assert_eq!(keymap.command_for(&pin), Some(Command::TogglePinned));
        // A page that duplicates with it, or ends a terminal's input, keeps
        // it: the tab is pinned when the page made nothing of it.
        assert!(keymap.page_first().any(|chord| *chord == pin));
        assert!(keymap.reserved().all(|chord| *chord != pin));
        let shown = keymap
            .chord_for(Command::TogglePinned)
            .map(ToString::to_string);
        assert_eq!(shown.as_deref(), Some("Ctrl+D"));
    }

    #[test]
    fn the_chord_that_shows_a_page_s_source_is_the_page_s_first() {
        let keymap = Keymap::standard();
        let source = chord("ctrl-u");
        assert_eq!(keymap.command_for(&source), Some(Command::ViewSource));
        // A page that underlines with it, or clears a line of a terminal,
        // keeps it: the source is shown when the page made nothing of it.
        assert!(keymap.page_first().any(|chord| *chord == source));
        assert!(keymap.reserved().all(|chord| *chord != source));
        let shown = keymap
            .chord_for(Command::ViewSource)
            .map(ToString::to_string);
        assert_eq!(shown.as_deref(), Some("Ctrl+U"));
    }

    #[test]
    fn duplicating_a_tab_has_no_chord_until_it_is_given_one() {
        // Browsers have taught no chord for it: it is run by its name, in
        // the command bar.
        let mut keymap = Keymap::standard();
        assert_eq!(keymap.chord_for(Command::DuplicateTab), None);
        assert!(
            keymap
                .chords()
                .all(|chord| keymap.command_for(chord) != Some(Command::DuplicateTab))
        );
        // It takes one as any command does.
        keymap.bind(chord("ctrl-shift-k"), Command::DuplicateTab);
        assert_eq!(
            keymap.command_for(&chord("ctrl-shift-k")),
            Some(Command::DuplicateTab)
        );
        let shown = keymap
            .chord_for(Command::DuplicateTab)
            .map(ToString::to_string);
        assert_eq!(shown.as_deref(), Some("Ctrl+Shift+K"));
    }

    #[test]
    fn chords_that_web_applications_use_are_left_to_the_page() {
        let keymap = Keymap::standard();
        for text in ["ctrl-k", "ctrl-b", "ctrl-s"] {
            assert_eq!(keymap.command_for(&chord(text)), None, "{text} is taken");
        }
    }

    #[test]
    fn the_key_that_gives_the_whole_screen_is_not_a_page_s() {
        let keymap = Keymap::standard();
        let full_screen = chord("f11");
        assert_eq!(
            keymap.command_for(&full_screen),
            Some(Command::ToggleFullScreen)
        );
        // A page takes the screen by asking for it, not with this key.
        assert!(keymap.page_first().all(|chord| *chord != full_screen));
    }

    #[test]
    fn the_chord_that_prints_is_the_page_s_first() {
        let keymap = Keymap::standard();
        let print = chord("ctrl-p");
        assert_eq!(keymap.command_for(&print), Some(Command::Print));
        assert!(keymap.page_first().any(|chord| *chord == print));
        assert!(keymap.reserved().all(|chord| *chord != print));
    }

    #[test]
    fn the_chords_that_find_are_the_page_s_first() {
        let keymap = Keymap::standard();
        let find = chord("ctrl-f");
        assert_eq!(keymap.command_for(&find), Some(Command::FindInPage));
        for text in ["ctrl-f", "ctrl-g", "ctrl-shift-g"] {
            let find = chord(text);
            assert!(keymap.page_first().any(|chord| *chord == find), "{text}");
            assert!(keymap.reserved().all(|chord| *chord != find), "{text}");
        }
        // The function key is no page's: it steps at once.
        assert_eq!(keymap.command_for(&chord("f3")), Some(Command::FindNext));
        assert!(keymap.reserved().any(|reserved| *reserved == chord("f3")));
        // The others are the browser's before any page sees them.
        assert!(
            keymap
                .reserved()
                .any(|reserved| *reserved == chord("ctrl-t"))
        );
        assert_eq!(
            keymap.reserved().count() + keymap.page_first().count(),
            keymap.chords().count()
        );
    }

    #[test]
    fn binding_a_chord_again_replaces_its_command() {
        let mut keymap = Keymap::standard();
        keymap.bind(chord("ctrl-t"), Command::Reload);
        assert_eq!(keymap.command_for(&chord("ctrl-t")), Some(Command::Reload));
        assert_eq!(
            keymap
                .chords()
                .filter(|bound| **bound == chord("ctrl-t"))
                .count(),
            1
        );
    }

    #[test]
    fn a_command_shows_its_first_chord() {
        let keymap = Keymap::standard();
        let shown = keymap.chord_for(Command::Reload).map(ToString::to_string);
        assert_eq!(shown.as_deref(), Some("Ctrl+R"));
        let back = keymap.chord_for(Command::Back).map(ToString::to_string);
        assert_eq!(back.as_deref(), Some("Alt+←"));
        assert_eq!(chord("ctrl-shift-tab").to_string(), "Ctrl+Shift+Tab");
        assert_eq!(chord("f12").to_string(), "F12");
        assert_eq!(chord("ctrl-pagedown").to_string(), "Ctrl+Page Down");
    }
}
