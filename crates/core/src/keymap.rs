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
    /// The Command key of a Mac's keyboard. No chord of another keyboard
    /// holds it: its like there, the Windows key, is the system's.
    pub cmd: bool,
}

impl Chord {
    pub fn new(key: impl Into<String>, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self {
            key: key.into().to_lowercase(),
            ctrl,
            shift,
            alt,
            cmd: false,
        }
    }

    /// The key held with what `keyboard` holds to give a command: Command
    /// on a Mac, Control elsewhere. It is how the keys every program shares
    /// are written, such as the one that copies.
    pub fn primary(key: impl Into<String>, keyboard: Keyboard) -> Self {
        let mut chord = Self::new(key, false, false, false);
        match keyboard {
            Keyboard::Mac => chord.cmd = true,
            Keyboard::Pc => chord.ctrl = true,
        }
        chord
    }

    /// Reads a chord as a mod writes one for every keyboard: as
    /// `ctrl-shift-t` is read, with `primary` for the key that gives
    /// commands at `keyboard`, Command on a Mac and Control elsewhere.
    pub fn read_for(text: &str, keyboard: Keyboard) -> Result<Self, ParseChordError> {
        let primary = match keyboard {
            Keyboard::Mac => "cmd",
            Keyboard::Pc => "ctrl",
        };
        // The key itself is last: only what comes before it is looked at.
        let mut words: Vec<&str> = text.split('-').collect();
        let held = words.len().saturating_sub(1);
        for word in &mut words[..held] {
            if *word == "primary" {
                *word = primary;
            }
        }
        words
            .join("-")
            .parse()
            .map_err(|_| ParseChordError(text.to_string()))
    }

    /// The chord as shown to someone at `keyboard`, its keys joined by `+`:
    /// `Ctrl+Shift+T`, or `⇧+⌘+T` on a Mac, where the keys that are held
    /// are shown by their signs and in the order its menus have them.
    pub fn shown(&self, keyboard: Keyboard) -> String {
        let held: [(bool, &str); 4] = match keyboard {
            Keyboard::Pc => [
                (self.ctrl, "Ctrl"),
                (self.alt, "Alt"),
                (self.shift, "Shift"),
                (self.cmd, "Cmd"),
            ],
            Keyboard::Mac => [
                (self.ctrl, "⌃"),
                (self.alt, "⌥"),
                (self.shift, "⇧"),
                (self.cmd, "⌘"),
            ],
        };
        let mut shown = String::new();
        for (_, name) in held.iter().filter(|(held, _)| *held) {
            shown.push_str(name);
            shown.push('+');
        }
        match self.key.as_str() {
            "left" => shown.push('←'),
            "right" => shown.push('→'),
            "pageup" => shown.push_str("Page Up"),
            "pagedown" => shown.push_str("Page Down"),
            "escape" => shown.push_str("Esc"),
            key if key.chars().count() == 1 => shown.push_str(&key.to_uppercase()),
            key => {
                let mut name = key.to_string();
                name[..1].make_ascii_uppercase();
                shown.push_str(&name);
            }
        }
        shown
    }
}

/// The keyboard the browser is used with, as far as its chords go: which
/// key is held to give a command, and how keys are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keyboard {
    /// A Mac's: commands are given with Command.
    Mac,
    /// Any other: commands are given with Control.
    Pc,
}

impl Keyboard {
    /// The keyboard of the system the browser was built for.
    pub fn here() -> Self {
        if cfg!(target_os = "macos") {
            Keyboard::Mac
        } else {
            Keyboard::Pc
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
                "cmd" => &mut chord.cmd,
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
    /// The chord as shown to the user at this system's keyboard: see
    /// [`Chord::shown`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.shown(Keyboard::here()))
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
    /// print, and its own use for `ctrl-d` and `ctrl-u`. So are the two of
    /// a peek: Escape closes what a page has open before it closes the peek
    /// the page is in, and a page that opens a file with `ctrl-o` keeps it.
    ///
    /// On a Mac they are the ones its browsers have taught instead: given
    /// with Command, and without the function keys, which are the system's
    /// there.
    pub fn standard() -> Self {
        Self::standard_for(Keyboard::here())
    }

    /// The keys the browser comes with at `keyboard`.
    pub fn standard_for(keyboard: Keyboard) -> Self {
        match keyboard {
            Keyboard::Pc => Self::standard_pc(),
            Keyboard::Mac => Self::standard_mac(),
        }
    }

    fn standard_mac() -> Self {
        let mut keymap = Self::default();
        let bindings = [
            ("cmd-t", Command::NewTab),
            ("cmd-shift-n", Command::NewPrivateTab),
            ("cmd-w", Command::CloseTab),
            ("cmd-shift-t", Command::ReopenClosedTab),
            ("ctrl-tab", Command::NextTab),
            ("cmd-alt-right", Command::NextTab),
            ("ctrl-pagedown", Command::NextTab),
            ("ctrl-shift-tab", Command::PreviousTab),
            ("cmd-alt-left", Command::PreviousTab),
            ("ctrl-pageup", Command::PreviousTab),
            ("ctrl-shift-pageup", Command::MoveTabEarlier),
            ("ctrl-shift-pagedown", Command::MoveTabLater),
            ("cmd-d", Command::TogglePinned),
            ("cmd-9", Command::SelectLastTab),
            ("cmd-l", Command::EditAddress),
            ("cmd-shift-c", Command::CopyAddress),
            ("cmd-p", Command::Print),
            ("cmd-f", Command::FindInPage),
            ("cmd-g", Command::FindNext),
            ("cmd-shift-g", Command::FindPrevious),
            ("cmd-shift-b", Command::ToggleSidebar),
            ("ctrl-cmd-f", Command::ToggleFullScreen),
            ("cmd-[", Command::Back),
            ("cmd-]", Command::Forward),
            ("cmd-r", Command::Reload),
            ("cmd-shift-r", Command::ReloadFresh),
            ("cmd-=", Command::ZoomIn),
            ("cmd--", Command::ZoomOut),
            ("cmd-0", Command::ResetZoom),
            ("cmd-alt-i", Command::OpenDevTools),
            ("cmd-alt-u", Command::ViewSource),
            ("cmd-shift-p", Command::ShowCommands),
            ("cmd-y", Command::ShowHistory),
            ("cmd-shift-j", Command::ShowDownloads),
            ("ctrl-shift-a", Command::GoToPrompt),
            ("cmd-,", Command::OpenSettings),
            ("escape", Command::ClosePeek),
            ("cmd-o", Command::KeepPeek),
        ];
        for (chord, command) in bindings {
            keymap.bind(
                chord.parse().expect("the standard chords are well formed"),
                command,
            );
        }
        for position in 1..=8u8 {
            let chord = Chord::primary(position.to_string(), Keyboard::Mac);
            keymap.bind(chord, Command::SelectTab(position));
        }
        // The same chords as at another keyboard, as a Mac has them.
        keymap.page_first = [
            "cmd-d",
            "cmd-p",
            "cmd-alt-u",
            "cmd-f",
            "cmd-g",
            "cmd-shift-g",
            "escape",
            "cmd-o",
        ]
        .map(|chord| chord.parse().expect("the standard chords are well formed"))
        .to_vec();
        keymap
    }

    fn standard_pc() -> Self {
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
            ("escape", Command::ClosePeek),
            ("ctrl-o", Command::KeepPeek),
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
            Chord::new("escape", false, false, false),
            Chord::new("o", true, false, false),
        ];
        keymap
    }

    /// Makes `chord` run `command`, instead of what it ran before.
    pub fn bind(&mut self, chord: Chord, command: Command) {
        self.bindings.retain(|(bound, _)| *bound != chord);
        self.bindings.push((chord.clone(), command));
        self.commands.insert(chord, command);
    }

    /// Changes what `chord` does, as a mod asks: it runs `command`, or
    /// nothing at all for `None`. Given a command, it is the chord shown
    /// next to it from now on, before the ones that ran it already.
    ///
    /// A chord that was the page's first stays so; any other is taken
    /// before a page sees it.
    pub fn rebind(&mut self, chord: Chord, command: Option<Command>) {
        self.bindings.retain(|(bound, _)| *bound != chord);
        match command {
            Some(command) => {
                self.bindings.insert(0, (chord.clone(), command));
                self.commands.insert(chord, command);
            }
            None => {
                self.commands.remove(&chord);
            }
        }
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
    fn a_mod_writes_one_chord_for_every_keyboard() {
        let read = |text: &str, keyboard| Chord::read_for(text, keyboard);
        assert_eq!(
            read("primary-shift-y", Keyboard::Pc),
            Ok(chord("ctrl-shift-y"))
        );
        assert_eq!(
            read("primary-shift-y", Keyboard::Mac),
            Ok(chord("cmd-shift-y"))
        );
        assert_eq!(
            read("shift-primary--", Keyboard::Mac),
            Ok(chord("cmd-shift--"))
        );
        // Anything else is read as it always is.
        assert_eq!(read("f5", Keyboard::Mac), Ok(chord("f5")));
        assert_eq!(read("-", Keyboard::Pc), Ok(chord("-")));
        assert_eq!(
            read("ctrl-alt-left", Keyboard::Pc),
            Ok(chord("ctrl-alt-left"))
        );
        // The key that gives commands is held once.
        assert!(read("primary-ctrl-y", Keyboard::Pc).is_err());
        assert!(read("hyper-y", Keyboard::Pc).is_err());
    }

    #[test]
    fn a_chord_can_be_given_another_command_or_none() {
        let mut keymap = Keymap::standard_for(Keyboard::Pc);
        keymap.rebind(chord("ctrl-shift-y"), Some(Command::ShowHistory));
        assert_eq!(
            keymap.command_for(&chord("ctrl-shift-y")),
            Some(Command::ShowHistory)
        );
        assert_eq!(
            keymap.chord_for(Command::ShowHistory),
            Some(&chord("ctrl-shift-y"))
        );
        assert!(
            keymap
                .reserved()
                .any(|reserved| *reserved == chord("ctrl-shift-y"))
        );

        keymap.rebind(chord("ctrl-t"), None);
        assert_eq!(keymap.command_for(&chord("ctrl-t")), None);
        assert!(!keymap.chords().any(|bound| *bound == chord("ctrl-t")));

        // A chord that is the page's first stays so under another command.
        keymap.rebind(chord("ctrl-f"), Some(Command::ShowDownloads));
        assert!(keymap.page_first().any(|first| *first == chord("ctrl-f")));
    }

    #[test]
    fn malformed_chords_are_refused() {
        for text in ["", "ctrl-", "super-t", "ctrl-ctrl-t"] {
            assert!(text.parse::<Chord>().is_err(), "{text:?} should not parse");
        }
    }

    #[test]
    fn a_mac_gives_its_commands_with_command() {
        let (mac, pc) = (
            Keymap::standard_for(Keyboard::Mac),
            Keymap::standard_for(Keyboard::Pc),
        );
        assert_eq!(mac.command_for(&chord("cmd-t")), Some(Command::NewTab));
        assert_eq!(
            mac.command_for(&chord("cmd-3")),
            Some(Command::SelectTab(3))
        );
        assert_eq!(mac.command_for(&chord("ctrl-t")), None);
        // Going from tab to tab is with Control there too.
        assert_eq!(mac.command_for(&chord("ctrl-tab")), Some(Command::NextTab));
        // Every command with keys at one keyboard has some at the other.
        for (keymap, other) in [(&pc, &mac), (&mac, &pc)] {
            for bound in keymap.chords() {
                let command = keymap.command_for(bound).expect("a bound chord");
                assert!(
                    other.chord_for(command).is_some(),
                    "{command:?} has no keys"
                );
            }
        }
        // The keys that are the system's on a Mac are left to it.
        for taken in ["cmd-q", "cmd-h", "cmd-m", "cmd-tab", "cmd-space"] {
            assert_eq!(mac.command_for(&chord(taken)), None, "{taken}");
        }
        // The same commands are the page's first at both.
        let page_first = |keymap: &Keymap| {
            let mut commands: Vec<String> = keymap
                .page_first()
                .filter_map(|chord| keymap.command_for(chord))
                .map(|command| format!("{command:?}"))
                .collect();
            commands.sort();
            commands.dedup();
            commands
        };
        assert_eq!(page_first(&mac), page_first(&pc));
    }

    #[test]
    fn a_chord_is_shown_as_its_keyboard_writes_it() {
        let reopen = chord("ctrl-shift-t");
        assert_eq!(reopen.shown(Keyboard::Pc), "Ctrl+Shift+T");
        assert_eq!(chord("cmd-shift-t").shown(Keyboard::Mac), "⇧+⌘+T");
        assert_eq!(chord("ctrl-cmd-f").shown(Keyboard::Mac), "⌃+⌘+F");
        assert_eq!(chord("cmd-alt-left").shown(Keyboard::Mac), "⌥+⌘+←");
        assert_eq!(chord("cmd-,").shown(Keyboard::Mac), "⌘+,");
        // What copies is held with the key that gives commands.
        assert_eq!(
            Chord::primary("c", Keyboard::Pc).shown(Keyboard::Pc),
            "Ctrl+C"
        );
        assert_eq!(
            Chord::primary("c", Keyboard::Mac).shown(Keyboard::Mac),
            "⌘+C"
        );
    }

    #[test]
    fn a_key_is_named_the_same_in_any_case() {
        assert_eq!(Chord::new("T", true, false, false), chord("ctrl-t"));
    }

    #[test]
    fn the_standard_keys_run_their_commands() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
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
        let keymap = Keymap::standard_for(Keyboard::Pc);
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
            .map(|chord| chord.shown(Keyboard::Pc));
        assert_eq!(shown.as_deref(), Some("Ctrl+Shift+Page Down"));
    }

    #[test]
    fn a_private_tab_has_a_chord_no_page_takes() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let private = chord("ctrl-shift-n");
        assert_eq!(keymap.command_for(&private), Some(Command::NewPrivateTab));
        assert!(keymap.page_first().all(|chord| *chord != private));
    }

    #[test]
    fn the_chord_that_pins_is_the_page_s_first() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let pin = chord("ctrl-d");
        assert_eq!(keymap.command_for(&pin), Some(Command::TogglePinned));
        // A page that duplicates with it, or ends a terminal's input, keeps
        // it: the tab is pinned when the page made nothing of it.
        assert!(keymap.page_first().any(|chord| *chord == pin));
        assert!(keymap.reserved().all(|chord| *chord != pin));
        let shown = keymap
            .chord_for(Command::TogglePinned)
            .map(|chord| chord.shown(Keyboard::Pc));
        assert_eq!(shown.as_deref(), Some("Ctrl+D"));
    }

    #[test]
    fn the_chord_that_shows_a_page_s_source_is_the_page_s_first() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let source = chord("ctrl-u");
        assert_eq!(keymap.command_for(&source), Some(Command::ViewSource));
        // A page that underlines with it, or clears a line of a terminal,
        // keeps it: the source is shown when the page made nothing of it.
        assert!(keymap.page_first().any(|chord| *chord == source));
        assert!(keymap.reserved().all(|chord| *chord != source));
        let shown = keymap
            .chord_for(Command::ViewSource)
            .map(|chord| chord.shown(Keyboard::Pc));
        assert_eq!(shown.as_deref(), Some("Ctrl+U"));
    }

    #[test]
    fn duplicating_a_tab_has_no_chord_until_it_is_given_one() {
        // Browsers have taught no chord for it: it is run by its name, in
        // the command bar.
        let mut keymap = Keymap::standard_for(Keyboard::Pc);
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
            .map(|chord| chord.shown(Keyboard::Pc));
        assert_eq!(shown.as_deref(), Some("Ctrl+Shift+K"));
    }

    #[test]
    fn chords_that_web_applications_use_are_left_to_the_page() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        for text in ["ctrl-k", "ctrl-b", "ctrl-s"] {
            assert_eq!(keymap.command_for(&chord(text)), None, "{text} is taken");
        }
    }

    #[test]
    fn the_key_that_gives_the_whole_screen_is_not_a_page_s() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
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
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let print = chord("ctrl-p");
        assert_eq!(keymap.command_for(&print), Some(Command::Print));
        assert!(keymap.page_first().any(|chord| *chord == print));
        assert!(keymap.reserved().all(|chord| *chord != print));
    }

    #[test]
    fn the_chords_that_find_are_the_page_s_first() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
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
    fn the_keys_of_a_peek_are_the_page_s_first() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let close = chord("escape");
        let keep = chord("ctrl-o");
        assert_eq!(keymap.command_for(&close), Some(Command::ClosePeek));
        assert_eq!(keymap.command_for(&keep), Some(Command::KeepPeek));
        // A page closes what it has open with Escape, and leaves full
        // screen with it: the peek is closed when the page made nothing of
        // the key. Escape with a modifier is not the peek's.
        for chord in [&close, &keep] {
            assert!(keymap.page_first().any(|first| first == chord));
            assert!(keymap.reserved().all(|reserved| reserved != chord));
        }
        assert_eq!(keymap.command_for(&chord("shift-escape")), None);
        let shown = |command| {
            keymap
                .chord_for(command)
                .map(|chord| chord.shown(Keyboard::Pc))
        };
        assert_eq!(shown(Command::ClosePeek).as_deref(), Some("Esc"));
        assert_eq!(shown(Command::KeepPeek).as_deref(), Some("Ctrl+O"));
    }

    #[test]
    fn binding_a_chord_again_replaces_its_command() {
        let mut keymap = Keymap::standard_for(Keyboard::Pc);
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
        let keymap = Keymap::standard_for(Keyboard::Pc);
        let shown = keymap
            .chord_for(Command::Reload)
            .map(|chord| chord.shown(Keyboard::Pc));
        assert_eq!(shown.as_deref(), Some("Ctrl+R"));
        let back = keymap
            .chord_for(Command::Back)
            .map(|chord| chord.shown(Keyboard::Pc));
        assert_eq!(back.as_deref(), Some("Alt+←"));
        assert_eq!(
            chord("ctrl-shift-tab").shown(Keyboard::Pc),
            "Ctrl+Shift+Tab"
        );
        assert_eq!(chord("f12").shown(Keyboard::Pc), "F12");
        assert_eq!(chord("ctrl-pagedown").shown(Keyboard::Pc), "Ctrl+Page Down");
    }
}
