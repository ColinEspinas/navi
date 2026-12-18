//! Which key runs which command.
//!
//! A key can reach the browser from the shell's own window or from a page that
//! has the keyboard. Both are turned into a [`Chord`] and looked up here, so a
//! shortcut behaves the same wherever the keyboard is.

use crate::{
    Command,
    invocation::Invocation,
    key_context::{self, KeyContext},
    mod_commands::ModCommand,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    str::FromStr,
    sync::Arc,
};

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

    /// The chord as a file writes it, `ctrl-shift-t`: as [`FromStr`] reads
    /// it back.
    pub fn written(&self) -> String {
        let mut written = String::new();
        for (held, name) in [
            (self.ctrl, "ctrl-"),
            (self.alt, "alt-"),
            (self.shift, "shift-"),
            (self.cmd, "cmd-"),
        ] {
            if held {
                written.push_str(name);
            }
        }
        written.push_str(&self.key);
        written
    }

    /// Whether the user may give the chord a command at `keyboard`. A key
    /// pressed alone or with Shift types, in a page or in a field, so a
    /// chord holds the key commands are given with, or Alt, unless it is a
    /// function key. Some chords are the system's.
    pub fn givable(&self, keyboard: Keyboard) -> Result<(), NotGivable> {
        let function_key = self
            .key
            .strip_prefix('f')
            .and_then(|number| number.parse::<u8>().ok())
            .is_some_and(|number| (1..=24).contains(&number));
        if !(self.ctrl || self.alt || self.cmd || function_key) {
            return Err(NotGivable::Types);
        }
        // Control and Alt together are AltGr on many keyboards, which
        // types the characters a key has beyond its two.
        if keyboard == Keyboard::Pc && self.ctrl && self.alt {
            return Err(NotGivable::TypesOnSomeKeyboards);
        }
        let written = self.written();
        let systems = match keyboard {
            Keyboard::Pc => ["alt-f4", "ctrl-alt-delete", "alt-tab"].as_slice(),
            Keyboard::Mac => [
                "cmd-q",
                "cmd-tab",
                "cmd-h",
                "alt-cmd-h",
                "cmd-m",
                "cmd-space",
            ]
            .as_slice(),
        };
        if systems.contains(&written.as_str()) {
            return Err(NotGivable::Systems);
        }
        // Given a command, they would no longer copy, paste or undo in a
        // field or a page.
        if self.edits_text(keyboard) {
            return Err(NotGivable::Edits);
        }
        Ok(())
    }

    /// Whether the chord is one every program edits text with at
    /// `keyboard`: copy, cut, paste, select all, undo, redo. A Mac redoes
    /// with Shift+Command+Z alone: its browsers show the history with
    /// Command+Y. While a text field has the keys, these are the field's.
    pub fn edits_text(&self, keyboard: Keyboard) -> bool {
        let (primary, redo) = match keyboard {
            Keyboard::Pc => ("ctrl-", ["ctrl-shift-z", "ctrl-y"].as_slice()),
            Keyboard::Mac => ("cmd-", ["shift-cmd-z"].as_slice()),
        };
        let written = self.written();
        ["c", "x", "v", "a", "z"]
            .iter()
            .map(|key| format!("{primary}{key}"))
            .chain(redo.iter().map(|redo| redo.to_string()))
            .any(|edit| edit == written)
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
            "up" => shown.push('↑'),
            "down" => shown.push('↓'),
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

/// Keys typed to look a chord up by, as a person writes them: `ctrl+t`,
/// `Ctrl Shift T`, `alt-left`, `⇧⌘T`, `Ctrl+Page Down`, or only what is
/// held, `ctrl+shift`, for every chord that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyQuery {
    /// What is held, its key unused.
    held: Chord,
    /// The key itself, when one is named.
    key: Option<String>,
}

impl KeyQuery {
    /// The keys `text` names, or `None` when it names none, or more than
    /// one key that is not held.
    pub fn read(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        // The words, each sign of a Mac's a word of its own. A `+` or `-`
        // right after another is the key itself, as in `ctrl++`; after a
        // sign, it only joins, as in `⌘+,`.
        let mut words: Vec<String> = Vec::new();
        let mut word = String::new();
        let mut parted = false;
        for character in text.chars() {
            match character {
                '⌘' | '⌥' | '⇧' | '⌃' => {
                    words.extend((!word.is_empty()).then(|| std::mem::take(&mut word)));
                    words.push(character.to_string());
                    parted = false;
                }
                '+' | '-' if word.is_empty() && parted => {
                    words.push(character.to_string());
                    parted = false;
                }
                '+' | '-' | ' ' => {
                    if !word.is_empty() {
                        words.push(std::mem::take(&mut word));
                    }
                    parted = true;
                }
                _ => {
                    word.push(character);
                    parted = false;
                }
            }
        }
        words.extend((!word.is_empty()).then_some(word));
        let mut held = Chord::new("", false, false, false);
        let mut key = String::new();
        for word in &words {
            let flag = match word.as_str() {
                "ctrl" | "control" | "⌃" => &mut held.ctrl,
                "alt" | "option" | "opt" | "⌥" => &mut held.alt,
                "shift" | "⇧" => &mut held.shift,
                "cmd" | "command" | "⌘" => &mut held.cmd,
                // A key named in two words, as `page down`.
                part => {
                    key.push_str(part);
                    continue;
                }
            };
            *flag = true;
        }
        let key = match key.as_str() {
            "" => None,
            "esc" => Some("escape".to_string()),
            "del" => Some("delete".to_string()),
            "return" => Some("enter".to_string()),
            "←" => Some("left".to_string()),
            "→" => Some("right".to_string()),
            "↑" => Some("up".to_string()),
            "↓" => Some("down".to_string()),
            _ => Some(key),
        };
        let held_any = held.ctrl || held.alt || held.shift || held.cmd;
        (held_any || key.is_some()).then_some(Self { held, key })
    }

    /// Whether `chord` is the one named, or holds what is named held when
    /// no key is.
    pub fn matches(&self, chord: &Chord) -> bool {
        let held = &self.held;
        match &self.key {
            Some(key) => {
                *key == chord.key
                    && (held.ctrl, held.alt, held.shift, held.cmd)
                        == (chord.ctrl, chord.alt, chord.shift, chord.cmd)
            }
            None => {
                (!held.ctrl || chord.ctrl)
                    && (!held.alt || chord.alt)
                    && (!held.shift || chord.shift)
                    && (!held.cmd || chord.cmd)
            }
        }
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

/// Why a chord cannot be given a command: see [`Chord::givable`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotGivable {
    /// Pressed, it types.
    Types,
    /// It types on many keyboards.
    TypesOnSomeKeyboards,
    /// The system answers it before the browser could.
    Systems,
    /// It edits text: copies, cuts, pastes, selects all, undoes or redoes.
    Edits,
}

impl NotGivable {
    /// What the user is told, at `keyboard`.
    pub fn message(self, keyboard: Keyboard) -> &'static str {
        match (self, keyboard) {
            (NotGivable::Types, Keyboard::Pc) => {
                "Add Ctrl or Alt, or use a function key. A key alone types text."
            }
            (NotGivable::Types, Keyboard::Mac) => {
                "Add ⌘, ⌃ or ⌥, or use a function key. A key alone types text."
            }
            (NotGivable::TypesOnSomeKeyboards, _) => {
                "Ctrl+Alt types characters on many keyboards. Use only one of them."
            }
            (NotGivable::Systems, _) => "Your system reserves these keys.",
            (NotGivable::Edits, _) => "These keys copy, paste or undo everywhere. Choose others.",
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

/// The chords that run commands, in each [`KeyContext`].
///
/// It knows the commands the mods in force give: a chord bound to a mod's
/// command that no mod in force gives is left as it was, so that a key
/// given to a mod turned off goes back to what it did before.
#[derive(Clone, Debug, Default)]
pub struct Keymap {
    /// What a chord runs in a context. In a context other than the global
    /// one, `None` runs nothing there, whatever the global chord runs.
    commands: HashMap<Chord, BTreeMap<KeyContext, Option<Invocation>>>,
    /// In the order they were bound, so that a command's first chord is the
    /// one shown next to it.
    bindings: Vec<(KeyContext, Chord, Invocation)>,
    /// The chords pages also use: a page that has the keyboard receives
    /// them, and they run their command only when it made nothing of them.
    page_first: Vec<Chord>,
    /// The commands the mods in force give.
    known: Arc<Vec<ModCommand>>,
    /// The commands whose keys a mod changed, given a key or had one taken,
    /// with the name of the last mod that did.
    set_by: HashMap<Invocation, String>,
}

impl Keymap {
    /// The keys the browser comes with. They are Arc's where Arc has one,
    /// and otherwise what other browsers have taught people (Search's,
    /// Chrome's, Edge's), and leave alone the chords that web applications
    /// rely on (`ctrl-k`, `ctrl-b`). The chords that find, the one that
    /// prints, the one that pins and the one that shows a page's source are
    /// the page's first: an editor in a page has its own way to find and to
    /// print, and its own use for `ctrl-d` and `ctrl-u`. So is Arc's chord
    /// that folds the sidebar, `ctrl-s`: a page that saves with it keeps
    /// it. So are the two of a peek: Escape closes what a page has open
    /// before it closes the peek the page is in, and a page that opens a
    /// file with `ctrl-o` keeps it. So are the chords that duplicate a tab,
    /// go from tab to tab and from space to space with the arrows, fill a
    /// password and mute a tab: chat applications, code editors and word
    /// processors in pages use them too, and calls mute the microphone with
    /// the last.
    ///
    /// On a Mac they are the ones its browsers have taught instead: given
    /// with Command, and without the function keys, which are the system's
    /// there. `ctrl-alt` is AltGr on a PC and gives no command there, so
    /// what a Mac gives with Control and Option a PC gives with Alt and
    /// Shift, and Arc's `ctrl-alt` arrows are `alt-shift` ones. Stop has no
    /// key on a PC: Escape, its key in other browsers, closes the peek. Arc
    /// has no Little Arc on a PC, and its key there would hold `ctrl-alt`:
    /// the mini window has a key on a Mac alone.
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
        keymap.bind_all(MAC_KEYS);
        keymap.bind_places(Keyboard::Mac);
        keymap.undo_reopens(Keyboard::Mac);
        // The same chords as at another keyboard, as a Mac has them.
        keymap.page_first = [
            "cmd-s",
            "cmd-alt-down",
            "cmd-alt-up",
            "cmd-alt-right",
            "cmd-alt-left",
            "cmd-d",
            "cmd-p",
            "cmd-alt-u",
            "cmd-f",
            "cmd-g",
            "cmd-shift-g",
            "escape",
            "cmd-o",
            "cmd-shift-k",
            "ctrl-alt-right",
            "ctrl-alt-left",
            "cmd-shift-l",
            "cmd-shift-m",
            "cmd-e",
            "cmd-shift-s",
            "cmd-shift-o",
        ]
        .map(|chord| chord.parse().expect("the standard chords are well formed"))
        .to_vec();
        keymap
    }

    fn standard_pc() -> Self {
        let mut keymap = Self::default();
        keymap.bind_all(PC_KEYS);
        keymap.bind_places(Keyboard::Pc);
        keymap.undo_reopens(Keyboard::Pc);
        keymap.page_first = vec![
            Chord::new("s", true, false, false),
            Chord::new("down", false, true, true),
            Chord::new("up", false, true, true),
            Chord::new("d", true, false, false),
            Chord::new("p", true, false, false),
            Chord::new("u", true, false, false),
            Chord::new("f", true, false, false),
            Chord::new("g", true, false, false),
            Chord::new("g", true, true, false),
            Chord::new("escape", false, false, false),
            Chord::new("o", true, false, false),
            Chord::new("k", true, true, false),
            Chord::new("right", false, true, true),
            Chord::new("left", false, true, true),
            Chord::new("l", true, true, false),
            Chord::new("m", true, true, false),
            Chord::new("e", true, false, false),
            Chord::new("s", true, true, false),
            Chord::new("o", true, true, false),
        ];
        keymap
    }

    /// The keys that go to a tab or a space by its place, as Arc has them:
    /// the first eight tabs with the key commands are given with and a
    /// digit (the ninth is the last tab's, in the lists), the first nine
    /// spaces with Control and a digit on a Mac, Alt and a digit at a PC.
    fn bind_places(&mut self, keyboard: Keyboard) {
        for position in 1..=8u8 {
            let chord = Chord::primary(position.to_string(), keyboard);
            self.bind(chord, Command::SelectTab(position));
        }
        for position in 1..=PLACED_SPACES {
            let digit = position.to_string();
            let chord = match keyboard {
                Keyboard::Mac => Chord::new(digit, true, false, false),
                Keyboard::Pc => Chord::new(digit, false, false, true),
            };
            self.bind(chord, Invocation::ShowSpace(position));
        }
    }

    /// Undo, where no text is edited, brings back the tab closed last, as
    /// in a text editor (the Search browser does so). It is a second chord of
    /// the command, after the one shown. A page keeps it, for its fields
    /// and its own undo: it runs nothing while a page has the keys, nor
    /// while the command bar does, and so is never taken from a page. The
    /// shell leaves it to a text field of its own that has the keys (see
    /// [`Chord::edits_text`]).
    fn undo_reopens(&mut self, keyboard: Keyboard) {
        let undo = Chord::primary("z", keyboard);
        self.bind(undo.clone(), Command::ReopenClosedTab);
        for context in [KeyContext::Page, KeyContext::CommandBar] {
            self.rebind_in(context, undo.clone(), None);
        }
    }

    fn bind_all(&mut self, bindings: &[(&str, Command)]) {
        for (chord, command) in bindings {
            self.bind(
                chord.parse().expect("the standard chords are well formed"),
                *command,
            );
        }
    }

    /// Makes `chord` run `command` anywhere, instead of what it ran before.
    pub fn bind(&mut self, chord: Chord, command: impl Into<Invocation>) {
        let command = command.into();
        let context = KeyContext::Global;
        self.bindings
            .retain(|(at, bound, _)| (*at, bound) != (context, &chord));
        self.bindings
            .push((context, chord.clone(), command.clone()));
        self.commands
            .entry(chord)
            .or_default()
            .insert(context, Some(command));
    }

    /// Changes what `chord` does anywhere: see [`Keymap::rebind_in`].
    pub fn rebind(&mut self, chord: Chord, command: Option<Command>) {
        self.rebind_in(KeyContext::Global, chord, command.map(Invocation::from));
    }

    /// Changes what `chord` does in `context`, as a mod or the user asks:
    /// it runs `command`, or nothing at all for `None`. Given a command, it
    /// is the chord shown next to it from now on, before the ones that ran
    /// it already. Given a command of a mod that no mod in force gives, it
    /// stays as it was.
    ///
    /// A chord that was the page's first stays so; any other is taken
    /// before a page sees it.
    pub fn rebind_in(&mut self, context: KeyContext, chord: Chord, command: Option<Invocation>) {
        if !self.binds(command.as_ref()) {
            return;
        }
        self.bindings
            .retain(|(at, bound, _)| (*at, bound) != (context, &chord));
        let here = self.commands.entry(chord.clone()).or_default();
        match command {
            Some(command) => {
                here.insert(context, Some(command.clone()));
                self.bindings.insert(0, (context, chord, command));
            }
            None if context == KeyContext::Global => {
                here.remove(&context);
            }
            None => {
                here.insert(context, None);
            }
        }
    }

    /// As [`Keymap::rebind_in`], for the mod named `by`: the command the
    /// chord ran there and the one it runs now are told as the mod's to
    /// change, by [`Keymap::set_by`].
    pub fn rebind_by(
        &mut self,
        by: &str,
        context: KeyContext,
        chord: Chord,
        command: Option<Invocation>,
    ) {
        if !self.binds(command.as_ref()) {
            return;
        }
        let had = self.action_for(&chord, &[context]).cloned();
        if had != command {
            for changed in had.iter().chain(&command) {
                self.set_by.insert(changed.clone(), by.to_string());
            }
        }
        self.rebind_in(context, chord, command);
    }

    /// The name of the mod that changed the keys of `command`, when one
    /// did: the last of them.
    pub fn set_by(&self, command: impl Into<Invocation>) -> Option<&str> {
        self.set_by.get(&command.into()).map(String::as_str)
    }

    /// Whether `command` can be bound: a mod's command only while a mod in
    /// force gives it.
    fn binds(&self, command: Option<&Invocation>) -> bool {
        match command {
            Some(Invocation::Mod { name, .. }) => {
                self.known.iter().any(|known| known.name() == *name)
            }
            _ => true,
        }
    }

    /// Has the keymap know the commands the mods in force give, before
    /// their keys are bound.
    pub fn know(&mut self, commands: Vec<ModCommand>) {
        self.known = Arc::new(commands);
    }

    /// The commands the mods in force give, those of one mod together.
    pub fn mod_commands(&self) -> &[ModCommand] {
        &self.known
    }

    /// What `command` is called where the user reads of it.
    pub fn label(&self, command: &Invocation) -> String {
        command.label(&self.known)
    }

    /// The browser's command `chord` runs anywhere, with no context.
    pub fn command_for(&self, chord: &Chord) -> Option<Command> {
        match self.action_for(chord, &[]) {
            Some(Invocation::Command(command)) => Some(*command),
            _ => None,
        }
    }

    /// What `chord` runs when `contexts` hold, besides the global one: the
    /// most specific of them that names the chord says.
    pub fn action_for(&self, chord: &Chord, contexts: &[KeyContext]) -> Option<&Invocation> {
        let named = self.commands.get(chord)?;
        KeyContext::BY_SPECIFICITY
            .iter()
            .filter(|context| **context == KeyContext::Global || contexts.contains(context))
            .find_map(|context| named.get(context))
            .and_then(Option::as_ref)
    }

    /// The chord to show next to `command`: the first one bound to it.
    pub fn chord_for(&self, command: impl Into<Invocation>) -> Option<&Chord> {
        self.chords_for(command).next()
    }

    /// Every chord that runs `command`, the first one bound first.
    pub fn chords_for(&self, command: impl Into<Invocation>) -> impl Iterator<Item = &Chord> {
        let command = command.into();
        self.bindings
            .iter()
            .filter_map(move |(_, chord, bound)| (*bound == command).then_some(chord))
    }

    /// Every chord bound, in every context, with what it runs there.
    pub fn bindings(&self) -> impl Iterator<Item = (KeyContext, &Chord, &Invocation)> {
        self.bindings
            .iter()
            .map(|(context, chord, command)| (*context, chord, command))
    }

    /// Every chord that runs a command, in any context.
    pub fn chords(&self) -> impl Iterator<Item = &Chord> {
        self.bindings.iter().map(|(_, chord, _)| chord)
    }

    /// The chords bound, each once.
    fn distinct_chords(&self) -> Vec<&Chord> {
        let mut chords: Vec<&Chord> = Vec::new();
        for chord in self.chords() {
            if !chords.contains(&chord) {
                chords.push(chord);
            }
        }
        chords
    }

    /// The chords a page never receives: the browser takes them first.
    /// They run a command while a page has the keys.
    pub fn reserved(&self) -> impl Iterator<Item = &Chord> {
        self.distinct_chords().into_iter().filter(|chord| {
            !self.page_first.contains(chord)
                && self.action_for(chord, &[KeyContext::Page]).is_some()
        })
    }

    /// The chords a page that has the keyboard receives first: they run
    /// their command only when the page made nothing of them. So do those
    /// that run one only while a peek is open: a page that is no peek
    /// keeps them.
    pub fn page_first(&self) -> impl Iterator<Item = &Chord> {
        self.distinct_chords().into_iter().filter(|chord| {
            let in_page = self.action_for(chord, &[KeyContext::Page]).is_some();
            let in_peek = self
                .action_for(chord, &[KeyContext::Peek, KeyContext::Page])
                .is_some();
            (in_page && self.page_first.contains(chord)) || (!in_page && in_peek)
        })
    }
}

/// How many spaces have a key that goes to them by their place.
const PLACED_SPACES: u8 = 9;

/// The keys a Mac comes with, but those that go to a tab or a space by its
/// place.
const MAC_KEYS: &[(&str, Command)] = &[
    ("cmd-t", Command::NewTab),
    ("cmd-shift-n", Command::NewPrivateTab),
    ("alt-shift-cmd-n", Command::NewPrivateWindow),
    ("cmd-w", Command::CloseTab),
    ("cmd-shift-t", Command::ReopenClosedTab),
    ("ctrl-tab", Command::RecentTab),
    // Arc's: the tabs go down the sidebar, the spaces across it.
    ("cmd-alt-down", Command::NextTab),
    ("ctrl-pagedown", Command::NextTab),
    ("ctrl-shift-tab", Command::RecentTabBack),
    ("cmd-alt-up", Command::PreviousTab),
    ("ctrl-pageup", Command::PreviousTab),
    ("ctrl-shift-pageup", Command::MoveTabEarlier),
    ("ctrl-shift-pagedown", Command::MoveTabLater),
    ("cmd-shift-k", Command::DuplicateTab),
    ("cmd-d", Command::TogglePinned),
    ("cmd-shift-m", Command::ToggleMuted),
    ("ctrl-alt-p", Command::PictureInPicture),
    ("ctrl-alt-v", Command::SplitView),
    ("ctrl-alt-u", Command::UnsplitView),
    ("cmd-alt-right", Command::NextSpace),
    ("ctrl-alt-right", Command::NextSpace),
    ("cmd-alt-left", Command::PreviousSpace),
    ("ctrl-alt-left", Command::PreviousSpace),
    // Arc's Little Arc.
    ("cmd-alt-n", Command::NewMiniWindow),
    ("cmd-9", Command::SelectLastTab),
    ("cmd-l", Command::EditAddress),
    ("cmd-shift-c", Command::CopyAddress),
    ("cmd-p", Command::Print),
    ("cmd-shift-s", Command::CapturePage),
    ("cmd-f", Command::FindInPage),
    ("cmd-g", Command::FindNext),
    ("cmd-shift-g", Command::FindPrevious),
    // Arc's, Search's and Helium's.
    ("cmd-s", Command::ToggleSidebar),
    ("cmd-shift-b", Command::ToggleSidebar),
    ("cmd-alt-s", Command::FocusSidebar),
    ("cmd-alt-]", Command::FocusNextArea),
    ("cmd-alt-[", Command::FocusPreviousArea),
    ("ctrl-cmd-f", Command::ToggleFullScreen),
    ("cmd-[", Command::Back),
    ("cmd-]", Command::Forward),
    ("cmd-r", Command::Reload),
    ("cmd-shift-r", Command::ReloadFresh),
    ("cmd-.", Command::Stop),
    ("cmd-=", Command::ZoomIn),
    ("cmd--", Command::ZoomOut),
    ("cmd-0", Command::ResetZoom),
    ("cmd-alt-i", Command::OpenDevTools),
    ("cmd-alt-u", Command::ViewSource),
    ("cmd-shift-p", Command::ShowCommands),
    ("cmd-y", Command::ShowHistory),
    ("cmd-shift-backspace", Command::ClearBrowsingData),
    ("cmd-alt-l", Command::ShowDownloads),
    ("ctrl-shift-a", Command::GoToPrompt),
    ("cmd-,", Command::OpenSettings),
    ("cmd-shift-l", Command::FillPassword),
    ("cmd-e", Command::ToggleChat),
    ("cmd-shift-o", Command::ToggleNotes),
    ("cmd-alt-r", Command::ReaderView),
    ("escape", Command::ClosePeek),
    ("cmd-o", Command::KeepPeek),
];

/// The keys any other keyboard comes with, but those that go to a tab or a
/// space by its place.
const PC_KEYS: &[(&str, Command)] = &[
    ("ctrl-t", Command::NewTab),
    ("ctrl-shift-n", Command::NewPrivateTab),
    ("alt-shift-n", Command::NewPrivateWindow),
    ("ctrl-w", Command::CloseTab),
    ("ctrl-f4", Command::CloseTab),
    ("ctrl-shift-t", Command::ReopenClosedTab),
    ("ctrl-tab", Command::RecentTab),
    ("ctrl-pagedown", Command::NextTab),
    // Arc's `ctrl-alt` arrows, given as the spaces' are at a PC.
    ("alt-shift-down", Command::NextTab),
    ("ctrl-shift-tab", Command::RecentTabBack),
    ("ctrl-pageup", Command::PreviousTab),
    ("alt-shift-up", Command::PreviousTab),
    ("ctrl-shift-pageup", Command::MoveTabEarlier),
    ("ctrl-shift-pagedown", Command::MoveTabLater),
    ("ctrl-shift-k", Command::DuplicateTab),
    ("ctrl-d", Command::TogglePinned),
    ("ctrl-shift-m", Command::ToggleMuted),
    ("alt-shift-p", Command::PictureInPicture),
    ("alt-shift-v", Command::SplitView),
    ("alt-shift-u", Command::UnsplitView),
    ("alt-shift-right", Command::NextSpace),
    ("alt-shift-left", Command::PreviousSpace),
    ("ctrl-9", Command::SelectLastTab),
    ("ctrl-l", Command::EditAddress),
    ("alt-d", Command::EditAddress),
    ("f6", Command::FocusNextArea),
    ("shift-f6", Command::FocusPreviousArea),
    ("ctrl-shift-c", Command::CopyAddress),
    ("ctrl-p", Command::Print),
    ("ctrl-shift-s", Command::CapturePage),
    ("ctrl-f", Command::FindInPage),
    ("f3", Command::FindNext),
    ("shift-f3", Command::FindPrevious),
    ("ctrl-g", Command::FindNext),
    ("ctrl-shift-g", Command::FindPrevious),
    // Arc's. A page that saves with it keeps it.
    ("ctrl-s", Command::ToggleSidebar),
    ("ctrl-shift-b", Command::ToggleSidebar),
    // As Chrome goes to its toolbar.
    ("alt-shift-t", Command::FocusSidebar),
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
    ("ctrl-shift-delete", Command::ClearBrowsingData),
    ("ctrl-j", Command::ShowDownloads),
    ("alt-shift-a", Command::GoToPrompt),
    ("escape", Command::ClosePeek),
    ("ctrl-o", Command::KeepPeek),
    ("ctrl-,", Command::OpenSettings),
    ("ctrl-shift-l", Command::FillPassword),
    ("ctrl-e", Command::ToggleChat),
    ("ctrl-shift-o", Command::ToggleNotes),
    ("alt-shift-r", Command::ReaderView),
];

/// The user's own changes to which key runs which command, made in the
/// settings or in `settings.json`. They come after the mods', so the user
/// has the last word: a chord runs the command given, or nothing.
///
/// Each change is kept by its context and its chord, written as a file
/// writes it: flat when every change is global, in sections otherwise (see
/// [`key_context::sections`]). One the browser cannot read, a command it
/// does not have or a chord it cannot make out, is let go when the
/// settings are read. One given to a mod's command is kept while that mod
/// is gone or off, and applies again once it is back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Value", into = "Value")]
pub struct KeyChanges(BTreeMap<(KeyContext, String), Option<Invocation>>);

impl From<Value> for KeyChanges {
    fn from(written: Value) -> Self {
        let Value::Object(keys) = written else {
            return Self::default();
        };
        let Ok(sections) = key_context::sections(keys) else {
            return Self::default();
        };
        let read = sections.into_iter().flat_map(|(context, entries)| {
            entries.into_iter().filter_map(move |(chord, command)| {
                let chord: Chord = chord.parse().ok()?;
                let command = match command {
                    Value::Null => None,
                    written => Some(Invocation::read(&written).ok()?),
                };
                Some(((context, chord.written()), command))
            })
        });
        Self(read.collect())
    }
}

impl From<KeyChanges> for Value {
    fn from(changes: KeyChanges) -> Self {
        let mut sections: BTreeMap<KeyContext, Map<String, Value>> = BTreeMap::new();
        for ((context, chord), command) in changes.0 {
            let command = command.as_ref().map_or(Value::Null, Invocation::written);
            sections.entry(context).or_default().insert(chord, command);
        }
        key_context::written(sections.into_iter().collect())
    }
}

impl KeyChanges {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// `base`, the keys the browser comes with as the mods changed them,
    /// changed as the user asked.
    pub fn applied_to(&self, mut base: Keymap) -> Keymap {
        for ((context, chord), command) in self.read() {
            base.rebind_in(context, chord, command.cloned());
        }
        base
    }

    /// Makes `chord` the one key of `command`, anywhere, over `base`: the
    /// keys it had run nothing any more. Says which other command had the
    /// chord, which has it no more.
    pub fn give(
        &mut self,
        base: &Keymap,
        command: impl Into<Invocation>,
        chord: &Chord,
    ) -> Option<Invocation> {
        let command = command.into();
        let had = self.conflict(base, command.clone(), chord);
        let now = self.applied_to(base.clone());
        for (context, old, _) in now.bindings().filter(|(context, old, bound)| {
            **bound == command && (*context, *old) != (KeyContext::Global, chord)
        }) {
            self.0.insert((context, old.written()), None);
        }
        self.0
            .insert((KeyContext::Global, chord.written()), Some(command));
        self.tidy(base);
        had
    }

    /// The other command `chord` runs anywhere, over `base` as the user
    /// changed it: the one that giving the chord to `command` would take
    /// it from.
    pub fn conflict(
        &self,
        base: &Keymap,
        command: impl Into<Invocation>,
        chord: &Chord,
    ) -> Option<Invocation> {
        let command = command.into();
        self.applied_to(base.clone())
            .action_for(chord, &[])
            .filter(|had| **had != command)
            .cloned()
    }

    /// Takes every key of `command` away, over `base`.
    pub fn take_away(&mut self, base: &Keymap, command: impl Into<Invocation>) {
        let command = command.into();
        let now = self.applied_to(base.clone());
        for (context, old, _) in now.bindings().filter(|(_, _, bound)| **bound == command) {
            self.0.insert((context, old.written()), None);
        }
        self.tidy(base);
    }

    /// Gives `command` back the keys `base` has for it, from whichever
    /// command was given one of them, and only those.
    pub fn reset(&mut self, base: &Keymap, command: impl Into<Invocation>) {
        let command = command.into();
        self.0.retain(|(context, chord), given| {
            !Self::touches(base, *context, chord, given.as_ref(), &command)
        });
    }

    /// Whether the user changed the keys of `command` from `base`'s.
    pub fn changes(&self, base: &Keymap, command: impl Into<Invocation>) -> bool {
        let command = command.into();
        self.0.iter().any(|((context, chord), given)| {
            Self::touches(base, *context, chord, given.as_ref(), &command)
        })
    }

    /// Whether the change of `chord` to `given` in `context` is one of
    /// `command`'s: it gives the command a key, or changes one it has in
    /// `base` there.
    fn touches(
        base: &Keymap,
        context: KeyContext,
        chord: &str,
        given: Option<&Invocation>,
        command: &Invocation,
    ) -> bool {
        given == Some(command)
            || Self::read_chord(chord)
                .is_some_and(|chord| base.action_for(&chord, &[context]) == Some(command))
    }

    /// Lets go of the changes that change nothing from `base`: a key taken
    /// from no command, and a key given to the command it is already the
    /// first of.
    fn tidy(&mut self, base: &Keymap) {
        self.0.retain(|(context, chord), given| {
            let Some(read) = Self::read_chord(chord) else {
                return false;
            };
            match given {
                None => base.action_for(&read, &[*context]).is_some(),
                Some(given) => {
                    let first = base
                        .bindings()
                        .find(|(at, _, bound)| at == context && *bound == given)
                        .map(|(_, chord, _)| chord);
                    first != Some(&read)
                }
            }
        });
    }

    fn read(&self) -> impl Iterator<Item = ((KeyContext, Chord), Option<&Invocation>)> + '_ {
        self.0.iter().filter_map(|((context, chord), command)| {
            Some(((*context, Self::read_chord(chord)?), command.as_ref()))
        })
    }

    fn read_chord(written: &str) -> Option<Chord> {
        written.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        text.parse().expect("a well formed chord")
    }

    #[test]
    fn a_chord_is_written_as_it_is_read() {
        for written in [
            "ctrl-shift-t",
            "alt-left",
            "f5",
            "ctrl--",
            "ctrl-alt-shift-cmd-k",
        ] {
            assert_eq!(chord(written).written(), written);
        }
        // Whatever order it was read in.
        assert_eq!(chord("shift-ctrl-t").written(), "ctrl-shift-t");
    }

    #[test]
    fn a_chord_that_types_is_given_no_command() {
        let pc = Keyboard::Pc;
        assert_eq!(chord("k").givable(pc), Err(NotGivable::Types));
        assert_eq!(chord("shift-k").givable(pc), Err(NotGivable::Types));
        assert_eq!(
            chord("ctrl-alt-k").givable(pc),
            Err(NotGivable::TypesOnSomeKeyboards)
        );
        assert_eq!(chord("alt-f4").givable(pc), Err(NotGivable::Systems));
        assert_eq!(chord("ctrl-k").givable(pc), Ok(()));
        assert_eq!(chord("alt-shift-k").givable(pc), Ok(()));
        assert_eq!(chord("f7").givable(pc), Ok(()));
        assert_eq!(chord("shift-f7").givable(pc), Ok(()));
        // A Mac's Option and Control together type nothing.
        assert_eq!(chord("ctrl-alt-k").givable(Keyboard::Mac), Ok(()));
        assert_eq!(
            chord("cmd-q").givable(Keyboard::Mac),
            Err(NotGivable::Systems)
        );
        assert_eq!(chord("ctrl-c").givable(pc), Err(NotGivable::Edits));
        assert_eq!(chord("ctrl-shift-z").givable(pc), Err(NotGivable::Edits));
        assert_eq!(
            chord("shift-cmd-z").givable(Keyboard::Mac),
            Err(NotGivable::Edits)
        );
        // A Mac's Control is not its editing key.
        assert_eq!(chord("ctrl-c").givable(Keyboard::Mac), Ok(()));
        // Ctrl+Y redoes on a PC; Command+Y shows the history on a Mac.
        assert_eq!(chord("ctrl-y").givable(pc), Err(NotGivable::Edits));
        assert_eq!(chord("cmd-y").givable(Keyboard::Mac), Ok(()));
    }

    #[test]
    fn a_key_given_is_the_commands_one_and_taken_from_another() {
        let base = Keymap::standard_for(Keyboard::Pc);
        let mut changes = KeyChanges::default();
        // Ctrl+T opens a new tab; Ctrl+Shift+Y runs nothing.
        let had = changes.give(&base, Command::ShowHistory, &chord("ctrl-t"));
        assert_eq!(had, Some(Command::NewTab.into()));
        let keymap = changes.applied_to(base.clone());
        assert_eq!(
            keymap.command_for(&chord("ctrl-t")),
            Some(Command::ShowHistory)
        );
        assert_eq!(keymap.chords_for(Command::ShowHistory).count(), 1);
        assert_eq!(keymap.chord_for(Command::NewTab), None);
        assert!(changes.changes(&base, Command::ShowHistory));
        assert!(changes.changes(&base, Command::NewTab));

        // Back as they came.
        changes.reset(&base, Command::ShowHistory);
        changes.reset(&base, Command::NewTab);
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn keys_taken_away_run_nothing_until_they_are_reset() {
        let base = Keymap::standard_for(Keyboard::Pc);
        let reload: Vec<Chord> = base.chords_for(Command::Reload).cloned().collect();
        assert!(reload.len() > 1, "F5 and Ctrl+R");
        let mut changes = KeyChanges::default();
        changes.take_away(&base, Command::Reload);
        let keymap = changes.applied_to(base.clone());
        assert!(
            reload
                .iter()
                .all(|chord| keymap.command_for(chord).is_none())
        );
        changes.reset(&base, Command::Reload);
        assert!(changes.is_empty());
    }

    #[test]
    fn giving_a_command_its_own_first_key_changes_nothing() {
        let base = Keymap::standard_for(Keyboard::Pc);
        let first = base.chord_for(Command::NewTab).cloned().expect("a key");
        let mut changes = KeyChanges::default();
        assert_eq!(changes.give(&base, Command::NewTab, &first), None);
        assert!(!changes.changes(&base, Command::NewTab));
    }

    #[test]
    fn changes_are_saved_by_chord_and_command_names() {
        let base = Keymap::standard_for(Keyboard::Pc);
        let mut changes = KeyChanges::default();
        changes.give(&base, Command::ShowHistory, &chord("shift-ctrl-y"));
        let written = serde_json::to_string(&changes).expect("written");
        // Its own key runs nothing any more.
        assert_eq!(written, r#"{"ctrl-h":null,"ctrl-shift-y":"show-history"}"#);
        // What cannot be made out is let go of; the rest is kept.
        let read: KeyChanges = serde_json::from_str(
            r#"{"ctrl-h":null,"ctrl-shift-y":"show-history","ctrl-q":"no-such","??-x":null}"#,
        )
        .expect("read");
        assert_eq!(read, changes);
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
        assert_eq!(
            mac.command_for(&chord("ctrl-tab")),
            Some(Command::RecentTab)
        );
        // Every command with keys at one keyboard has some at the other,
        // but stop, as Escape, its key at a PC, closes the peek there, and
        // the mini window, Arc's Little Arc, which has none at a PC.
        for (keymap, other) in [(&pc, &mac), (&mac, &pc)] {
            for bound in keymap.chords() {
                let command = keymap.action_for(bound, &[]).expect("a bound chord");
                if [Command::Stop, Command::NewMiniWindow]
                    .map(Invocation::from)
                    .contains(command)
                {
                    continue;
                }
                assert!(
                    other.chord_for(command.clone()).is_some(),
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
            Some(Command::RecentTabBack)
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
    fn duplicating_a_tab_is_edge_s_chord_and_the_page_s_first() {
        for (keyboard, text, shown) in [
            (Keyboard::Pc, "ctrl-shift-k", "Ctrl+Shift+K"),
            (Keyboard::Mac, "cmd-shift-k", "⇧+⌘+K"),
        ] {
            let keymap = Keymap::standard_for(keyboard);
            let duplicate = chord(text);
            assert_eq!(keymap.command_for(&duplicate), Some(Command::DuplicateTab));
            // A chat in a page that lists its conversations with it keeps it.
            assert!(keymap.page_first().any(|first| *first == duplicate));
            let first = keymap.chord_for(Command::DuplicateTab);
            assert_eq!(
                first.map(|chord| chord.shown(keyboard)).as_deref(),
                Some(shown)
            );
        }
    }

    /// The commands the browser comes with no key for, at either keyboard:
    /// rare ones, ones that delete, and ones no browser has taught a key
    /// for. Stop and the mini window have one on a Mac alone.
    const KEYLESS: &[Command] = &[
        Command::PutTabToSleep,
        Command::ToggleBlocking,
        Command::ShowBlocking,
        Command::ShowSiteSettings,
        Command::NewSpace,
        Command::RenameSpace,
        Command::DeleteSpace,
        Command::NewFolder,
        Command::NewLiveFolder,
        Command::ImportFromBrowser,
        Command::ShowPasswords,
        Command::ShowAutofill,
        Command::ShowMods,
        Command::AddMod,
        Command::ShowPrivacyReport,
        // "Downloads" has the key browsers teach for them.
        Command::ShowAllDownloads,
        Command::RestartInSafeMode,
        // Vivaldi and Edge have none.
        Command::AddWebPanel,
        // Arc has none for these.
        Command::ToggleFavorite,
        Command::ShowArchive,
        Command::RenameTab,
        Command::RestyleSite,
        // One that deletes, and is asked first.
        Command::ForgetSite,
        // Neither Chrome nor Firefox teaches one.
        Command::TranslatePage,
        // Chrome and Edge have none.
        Command::InstallSiteAsApp,
        Command::ShowApps,
        // Chrome and Edge have none for this one.
        Command::ShareQrCode,
        // Seen once, on a new profile.
        Command::ShowWelcome,
        // Shown from the notice of an update.
        Command::ShowWhatsNew,
        // Off until the user turns summaries on; the peek's head has its
        // button.
        Command::SummarizePeek,
        // Vivaldi has none for its sessions.
        Command::SaveSession,
        Command::OpenSession,
        Command::ShowSessions,
        // The notes have their key; what is done in them is done from
        // their panel, the page's menu or the command bar.
        Command::NewNote,
        Command::AddPageToNotes,
        Command::ExportNotes,
    ];

    #[test]
    fn every_command_but_a_few_has_a_key_at_both_keyboards() {
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            let keymap = Keymap::standard_for(keyboard);
            for &command in Command::LISTED {
                // Arc has no Little Arc on a PC, and its key would hold
                // Ctrl and Alt there, which type letters on many keyboards.
                let mac_only = [Command::Stop, Command::NewMiniWindow];
                let keyless = KEYLESS.contains(&command)
                    || (mac_only.contains(&command) && keyboard == Keyboard::Pc);
                assert_eq!(
                    keymap.chord_for(command).is_none(),
                    keyless,
                    "{command:?} at {keyboard:?}"
                );
            }
        }
    }

    #[test]
    fn the_standard_chords_are_givable_and_bound_once() {
        for (keyboard, keys) in [(Keyboard::Pc, PC_KEYS), (Keyboard::Mac, MAC_KEYS)] {
            let keymap = Keymap::standard_for(keyboard);
            // Binding a chord again would replace what it ran: the list
            // names each chord once, and none of a tab's place.
            let mut seen = std::collections::HashSet::new();
            for (text, _) in keys {
                assert!(seen.insert(chord(text)), "{text} is bound twice");
            }
            // Eight tabs and nine spaces by their place, and undo, which
            // reopens a tab.
            assert_eq!(
                keymap.chords().count(),
                keys.len() + 9 + usize::from(PLACED_SPACES)
            );
            let undo = Chord::primary("z", keyboard);
            for chord in keymap.chords() {
                // Escape closes a peek, as it closes anything a page opens;
                // undo is left to a page and to a text field.
                if chord.written() != "escape" && *chord != undo {
                    assert_eq!(chord.givable(keyboard), Ok(()), "{chord:?}");
                }
            }
            // Each chord a page receives first runs a command.
            for first in &keymap.page_first {
                assert!(keymap.command_for(first).is_some(), "{first:?}");
            }
        }
    }

    #[test]
    fn undo_reopens_a_tab_outside_a_page_and_a_page_keeps_it() {
        for (keyboard, text, shown) in [
            (Keyboard::Pc, "ctrl-z", "ctrl-shift-t"),
            (Keyboard::Mac, "cmd-z", "cmd-shift-t"),
        ] {
            let keymap = Keymap::standard_for(keyboard);
            let undo = chord(text);
            assert!(undo.edits_text(keyboard));
            let reopen = Invocation::from(Command::ReopenClosedTab);
            assert_eq!(keymap.action_for(&undo, &[]), Some(&reopen));
            assert_eq!(keymap.action_for(&undo, &[KeyContext::Peek]), Some(&reopen));
            // A page, and the command bar's field, undo with it.
            for context in [KeyContext::Page, KeyContext::CommandBar] {
                assert_eq!(keymap.action_for(&undo, &[context]), None, "{context:?}");
            }
            assert!(keymap.reserved().all(|reserved| *reserved != undo));
            assert!(keymap.page_first().all(|first| *first != undo));
            // The chord shown beside the command is still the browsers'.
            assert_eq!(
                keymap.chord_for(Command::ReopenClosedTab),
                Some(&chord(shown))
            );
        }
    }

    #[test]
    fn the_chords_that_edit_text_are_known_at_each_keyboard() {
        for text in ["ctrl-c", "ctrl-x", "ctrl-v", "ctrl-a", "ctrl-z", "ctrl-y"] {
            assert!(chord(text).edits_text(Keyboard::Pc), "{text}");
        }
        assert!(chord("ctrl-shift-z").edits_text(Keyboard::Pc));
        assert!(!chord("ctrl-shift-t").edits_text(Keyboard::Pc));
        assert!(!chord("ctrl-z").edits_text(Keyboard::Mac));
        assert!(chord("shift-cmd-z").edits_text(Keyboard::Mac));
        assert!(!chord("cmd-y").edits_text(Keyboard::Mac));
    }

    #[test]
    fn the_spaces_and_the_split_are_given_with_alt_and_shift_at_a_pc() {
        let (pc, mac) = (
            Keymap::standard_for(Keyboard::Pc),
            Keymap::standard_for(Keyboard::Mac),
        );
        for (command, at_pc, at_mac) in [
            (Command::NextSpace, "alt-shift-right", "ctrl-alt-right"),
            (Command::PreviousSpace, "alt-shift-left", "ctrl-alt-left"),
            (Command::SplitView, "alt-shift-v", "ctrl-alt-v"),
            (Command::UnsplitView, "alt-shift-u", "ctrl-alt-u"),
            (Command::NewPrivateWindow, "alt-shift-n", "alt-shift-cmd-n"),
            (Command::PictureInPicture, "alt-shift-p", "ctrl-alt-p"),
        ] {
            assert_eq!(pc.command_for(&chord(at_pc)), Some(command), "{at_pc}");
            assert_eq!(mac.command_for(&chord(at_mac)), Some(command), "{at_mac}");
        }
        // Stop is Safari's and Arc's key at a Mac, and so is Arc's Little
        // Arc's for the mini window.
        assert_eq!(mac.command_for(&chord("cmd-.")), Some(Command::Stop));
        assert_eq!(
            mac.command_for(&chord("cmd-alt-n")),
            Some(Command::NewMiniWindow)
        );
        assert_eq!(pc.chord_for(Command::NewMiniWindow), None);
    }

    #[test]
    fn chords_that_web_applications_use_are_left_to_the_page() {
        let keymap = Keymap::standard_for(Keyboard::Pc);
        for text in ["ctrl-k", "ctrl-b"] {
            assert_eq!(keymap.command_for(&chord(text)), None, "{text} is taken");
        }
        // The chords every program edits with, and the one that pastes
        // without the formatting, are no command's.
        for text in [
            "ctrl-shift-v",
            "ctrl-a",
            "ctrl-c",
            "ctrl-v",
            "ctrl-x",
            "ctrl-y",
        ] {
            assert_eq!(keymap.command_for(&chord(text)), None, "{text} is taken");
        }
        // Undo reopens a tab only where no page has the keys (see
        // `undo_reopens`): a page keeps it.
        assert_eq!(
            keymap.action_for(&chord("ctrl-z"), &[KeyContext::Page]),
            None,
            "ctrl-z is taken from a page"
        );
    }

    #[test]
    fn the_sidebar_folds_with_arc_s_chord_which_a_page_that_saves_keeps() {
        for (keyboard, text, shown) in [
            (Keyboard::Pc, "ctrl-s", "Ctrl+S"),
            (Keyboard::Mac, "cmd-s", "⌘+S"),
        ] {
            let keymap = Keymap::standard_for(keyboard);
            let fold = chord(text);
            assert_eq!(keymap.command_for(&fold), Some(Command::ToggleSidebar));
            assert!(keymap.page_first().any(|first| *first == fold));
            assert!(keymap.reserved().all(|reserved| *reserved != fold));
            let first = keymap.chord_for(Command::ToggleSidebar);
            assert_eq!(
                first.map(|chord| chord.shown(keyboard)).as_deref(),
                Some(shown)
            );
        }
        // Chrome's, which shows its bookmarks bar, folds it too.
        let pc = Keymap::standard_for(Keyboard::Pc);
        assert_eq!(
            pc.command_for(&chord("ctrl-shift-b")),
            Some(Command::ToggleSidebar)
        );
    }

    #[test]
    fn spaces_are_gone_to_by_their_place_as_in_arc() {
        let (pc, mac) = (
            Keymap::standard_for(Keyboard::Pc),
            Keymap::standard_for(Keyboard::Mac),
        );
        for position in 1..=9u8 {
            let space = Invocation::ShowSpace(position);
            let at_pc = chord(&format!("alt-{position}"));
            let at_mac = chord(&format!("ctrl-{position}"));
            assert_eq!(pc.action_for(&at_pc, &[]), Some(&space), "{at_pc:?}");
            assert_eq!(mac.action_for(&at_mac, &[]), Some(&space), "{at_mac:?}");
            // No page takes them before the browser.
            assert!(pc.reserved().any(|reserved| *reserved == at_pc));
        }
        // The tabs keep the key commands are given with.
        assert_eq!(
            pc.command_for(&chord("ctrl-1")),
            Some(Command::SelectTab(1))
        );
        assert_eq!(
            mac.command_for(&chord("cmd-1")),
            Some(Command::SelectTab(1))
        );
        assert_eq!(pc.action_for(&chord("alt-0"), &[]), None);
    }

    #[test]
    fn the_tabs_go_down_and_the_spaces_across_as_in_arc() {
        let (pc, mac) = (
            Keymap::standard_for(Keyboard::Pc),
            Keymap::standard_for(Keyboard::Mac),
        );
        for (command, at_pc, at_mac) in [
            (Command::NextTab, "alt-shift-down", "cmd-alt-down"),
            (Command::PreviousTab, "alt-shift-up", "cmd-alt-up"),
            (Command::NextSpace, "alt-shift-right", "cmd-alt-right"),
            (Command::PreviousSpace, "alt-shift-left", "cmd-alt-left"),
        ] {
            for (keymap, text) in [(&pc, at_pc), (&mac, at_mac)] {
                let arrow = chord(text);
                assert_eq!(keymap.command_for(&arrow), Some(command), "{text}");
                // An editor in a page moves lines with them: it keeps them.
                assert!(keymap.page_first().any(|first| *first == arrow), "{text}");
            }
        }
        assert_eq!(chord("alt-shift-down").shown(Keyboard::Pc), "Alt+Shift+↓");
        assert_eq!(chord("cmd-alt-up").shown(Keyboard::Mac), "⌥+⌘+↑");
        // The keys that go from tab to tab elsewhere still do.
        assert_eq!(
            mac.command_for(&chord("ctrl-pagedown")),
            Some(Command::NextTab)
        );
        assert_eq!(
            mac.command_for(&chord("ctrl-tab")),
            Some(Command::RecentTab)
        );
    }

    #[test]
    fn no_standard_chord_types_with_altgr_or_hides_shift_on_a_mac() {
        // Ctrl and Alt together are AltGr at a PC: on AZERTY and QWERTZ they
        // type `@`, `€`, `[`, `{` and more.
        for chord in Keymap::standard_for(Keyboard::Pc).chords() {
            assert!(!(chord.ctrl && chord.alt), "{chord:?} types with AltGr");
            assert!(!chord.cmd, "{chord:?} holds the Windows key");
        }
        // On a Mac's AZERTY a digit is typed with Shift: Command, Shift and
        // a digit cannot be told from Command and the digit there.
        for chord in Keymap::standard_for(Keyboard::Mac).chords() {
            let digit = chord.key.chars().all(|key| key.is_ascii_digit());
            assert!(!(digit && chord.shift), "{chord:?}");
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
        // Every chord is one or the other, but undo, which a page keeps
        // and never gives back.
        assert_eq!(
            keymap.reserved().count() + keymap.page_first().count() + 1,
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

    fn timer_commands() -> Vec<ModCommand> {
        vec![ModCommand {
            mod_id: "focus-timer".into(),
            mod_name: "Focus timer".into(),
            id: "start".into(),
            title: "Start focus timer".into(),
            words: vec![],
        }]
    }

    fn start() -> Invocation {
        Invocation::Mod {
            name: "focus-timer.start".into(),
            args: None,
        }
    }

    #[test]
    fn a_chord_runs_what_its_most_specific_context_says() {
        let mut keymap = Keymap::standard_for(Keyboard::Pc);
        keymap.rebind_in(KeyContext::Page, chord("ctrl-w"), None);
        keymap.rebind_in(
            KeyContext::CommandBar,
            chord("alt-0"),
            Some(Invocation::Open("https://a.example/".into())),
        );
        keymap.rebind_in(
            KeyContext::Peek,
            chord("ctrl-k"),
            Some(Command::KeepPeek.into()),
        );
        let close = Invocation::from(Command::CloseTab);
        // Anywhere, Ctrl+W closes the tab; in a page it is the page's.
        assert_eq!(keymap.action_for(&chord("ctrl-w"), &[]), Some(&close));
        assert_eq!(
            keymap.action_for(&chord("ctrl-w"), &[KeyContext::Page]),
            None
        );
        assert!(
            keymap
                .reserved()
                .all(|reserved| *reserved != chord("ctrl-w"))
        );
        // Alt+0 does something only while the command bar is open, and no
        // page loses it.
        assert_eq!(keymap.action_for(&chord("alt-0"), &[]), None);
        assert!(
            keymap
                .action_for(&chord("alt-0"), &[KeyContext::CommandBar])
                .is_some()
        );
        assert!(
            keymap
                .reserved()
                .all(|reserved| *reserved != chord("alt-0"))
        );
        assert!(keymap.page_first().all(|first| *first != chord("alt-0")));
        // Ctrl+K keeps a peek, but a page that is none keeps it first.
        assert_eq!(
            keymap.action_for(&chord("ctrl-k"), &[KeyContext::Peek, KeyContext::Page]),
            Some(&Command::KeepPeek.into())
        );
        assert_eq!(
            keymap.action_for(&chord("ctrl-k"), &[KeyContext::Page]),
            None
        );
        assert!(keymap.page_first().any(|first| *first == chord("ctrl-k")));
        // The chord shown next to a command is its first in any context.
        assert_eq!(keymap.chord_for(Command::KeepPeek), Some(&chord("ctrl-k")));
    }

    #[test]
    fn a_key_given_to_a_mod_s_command_binds_only_while_the_mod_gives_it() {
        let mut keymap = Keymap::standard_for(Keyboard::Pc);
        // No mod in force gives it: Ctrl+T still opens a tab.
        keymap.rebind_in(KeyContext::Global, chord("ctrl-t"), Some(start()));
        assert_eq!(keymap.command_for(&chord("ctrl-t")), Some(Command::NewTab));

        let mut keymap = Keymap::standard_for(Keyboard::Pc);
        keymap.know(timer_commands());
        keymap.rebind_in(KeyContext::Global, chord("ctrl-t"), Some(start()));
        assert_eq!(keymap.action_for(&chord("ctrl-t"), &[]), Some(&start()));
        assert_eq!(keymap.label(&start()), "Start focus timer");
        assert_eq!(keymap.chord_for(start()), Some(&chord("ctrl-t")));
    }

    #[test]
    fn the_user_gives_keys_to_a_mod_s_commands_and_takes_them_back() {
        let mut base = Keymap::standard_for(Keyboard::Pc);
        base.know(timer_commands());
        let mut changes = KeyChanges::default();
        let had = changes.give(&base, start(), &chord("ctrl-shift-y"));
        assert_eq!(had, None);
        let keymap = changes.applied_to(base.clone());
        assert_eq!(
            keymap.action_for(&chord("ctrl-shift-y"), &[]),
            Some(&start())
        );
        assert!(changes.changes(&base, start()));
        let written = serde_json::to_string(&changes).expect("written");
        assert_eq!(written, r#"{"ctrl-shift-y":"focus-timer.start"}"#);

        // The mod gone, the key binds nothing, but the change is kept.
        let without = changes.applied_to(Keymap::standard_for(Keyboard::Pc));
        assert_eq!(without.action_for(&chord("ctrl-shift-y"), &[]), None);
        assert!(!changes.is_empty());

        // Given a key of a command of the browser's, it takes it from it.
        let had = changes.give(&base, start(), &chord("ctrl-h"));
        assert_eq!(had, Some(Command::ShowHistory.into()));
        changes.reset(&base, start());
        changes.reset(&base, Command::ShowHistory);
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn changes_with_contexts_and_arguments_are_kept_in_sections() {
        let read: KeyChanges = serde_json::from_str(
            r#"{
                "global": {
                    "alt-m": { "command": "open", "args": { "url": "https://mail.example/" } },
                    "alt-2": { "command": "show-space", "args": { "position": 2 } }
                },
                "page": { "ctrl-w": null },
                "command-bar": { "alt-q": "no-such" }
            }"#,
        )
        .expect("read");
        let keymap = read.applied_to(Keymap::standard_for(Keyboard::Pc));
        assert_eq!(
            keymap.action_for(&chord("alt-m"), &[]),
            Some(&Invocation::Open("https://mail.example/".into()))
        );
        assert_eq!(
            keymap.action_for(&chord("alt-2"), &[]),
            Some(&Invocation::ShowSpace(2))
        );
        assert_eq!(
            keymap.action_for(&chord("ctrl-w"), &[KeyContext::Page]),
            None
        );
        assert_eq!(
            keymap.command_for(&chord("ctrl-w")),
            Some(Command::CloseTab)
        );
        // What could not be read is let go; the rest is written back.
        let written = serde_json::to_value(&read).expect("written");
        assert_eq!(
            written,
            serde_json::json!({
                "global": {
                    "alt-2": { "command": "show-space", "args": { "position": 2 } },
                    "alt-m": { "command": "open", "args": { "url": "https://mail.example/" } }
                },
                "page": { "ctrl-w": null }
            })
        );
    }

    #[test]
    fn a_chord_shown_is_read_back_as_typed() {
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            for bound in Keymap::standard_for(keyboard).chords() {
                let query = KeyQuery::read(&bound.shown(keyboard))
                    .unwrap_or_else(|| panic!("{bound:?} at {keyboard:?}"));
                assert!(query.matches(bound), "{bound:?} at {keyboard:?}");
                // As a file writes it, too.
                let written = KeyQuery::read(&bound.written()).expect("written");
                assert!(written.matches(bound), "{bound:?} written");
            }
        }
    }

    #[test]
    fn keys_typed_find_their_chord_alone() {
        let query = |text: &str| KeyQuery::read(text).expect(text);
        assert!(query("ctrl+t").matches(&chord("ctrl-t")));
        assert!(query("Ctrl T").matches(&chord("ctrl-t")));
        assert!(query("shift ctrl t").matches(&chord("ctrl-shift-t")));
        assert!(!query("ctrl+t").matches(&chord("ctrl-shift-t")));
        assert!(!query("ctrl+t").matches(&chord("ctrl-tab")));
        assert!(query("ctrl+-").matches(&chord("ctrl--")));
        assert!(query("⌘+,").matches(&chord("cmd-,")));
        assert!(query("⇧⌘T").matches(&chord("cmd-shift-t")));
        assert!(query("option command i").matches(&chord("cmd-alt-i")));
        assert!(query("ctrl+page down").matches(&chord("ctrl-pagedown")));
        assert!(query("esc").matches(&chord("escape")));
        assert!(query("f5").matches(&chord("f5")));
        // What is held alone finds every chord that holds it.
        let held = query("ctrl+shift");
        assert!(held.matches(&chord("ctrl-shift-t")));
        assert!(held.matches(&chord("ctrl-alt-shift-k")));
        assert!(!held.matches(&chord("ctrl-t")));
        assert_eq!(KeyQuery::read("  "), None);
        assert_eq!(KeyQuery::read("+"), None);
    }

    #[test]
    fn a_conflict_names_the_command_that_has_the_chord() {
        let base = Keymap::standard_for(Keyboard::Pc);
        let mut changes = KeyChanges::default();
        let new_tab = Some(Invocation::from(Command::NewTab));
        assert_eq!(
            changes.conflict(&base, Command::ReaderView, &chord("ctrl-t")),
            new_tab
        );
        // Its own key, or one no command has, is no conflict.
        assert_eq!(
            changes.conflict(&base, Command::NewTab, &chord("ctrl-t")),
            None
        );
        assert_eq!(
            changes.conflict(&base, Command::ReaderView, &chord("ctrl-shift-y")),
            None
        );
        // Over the user's changes: the chord given away is free again, and
        // the one given is the new command's.
        changes.give(&base, Command::ReaderView, &chord("ctrl-shift-y"));
        assert_eq!(
            changes.conflict(&base, Command::NewTab, &chord("alt-shift-r")),
            None
        );
        assert_eq!(
            changes.conflict(&base, Command::NewTab, &chord("ctrl-shift-y")),
            Some(Command::ReaderView.into())
        );
    }

    #[test]
    fn the_user_comes_before_a_mod_and_a_mod_before_the_browser() {
        // A mod gives Reader view Ctrl+Shift+Y.
        let mut base = Keymap::standard_for(Keyboard::Pc);
        base.rebind_by(
            "Reading",
            KeyContext::Global,
            chord("ctrl-shift-y"),
            Some(Command::ReaderView.into()),
        );
        assert_eq!(base.set_by(Command::ReaderView), Some("Reading"));
        assert_eq!(base.set_by(Command::NewTab), None);
        assert_eq!(
            base.chord_for(Command::ReaderView),
            Some(&chord("ctrl-shift-y"))
        );
        // The browser's own key still runs it, after the mod's.
        assert_eq!(
            base.command_for(&chord("alt-shift-r")),
            Some(Command::ReaderView)
        );

        // The user gives it another: theirs is the one.
        let mut changes = KeyChanges::default();
        changes.give(&base, Command::ReaderView, &chord("alt-shift-q"));
        let keymap = changes.applied_to(base.clone());
        assert_eq!(
            keymap.chords_for(Command::ReaderView).collect::<Vec<_>>(),
            [&chord("alt-shift-q")]
        );
        assert_eq!(keymap.command_for(&chord("ctrl-shift-y")), None);

        // Reset, the mod's keys are back, not the browser's alone.
        changes.reset(&base, Command::ReaderView);
        assert!(changes.is_empty(), "{changes:?}");
        let keymap = changes.applied_to(base.clone());
        assert_eq!(
            keymap.chord_for(Command::ReaderView),
            Some(&chord("ctrl-shift-y"))
        );
    }

    #[test]
    fn a_mod_that_takes_a_key_away_is_told_as_its_setter() {
        let mut base = Keymap::standard_for(Keyboard::Pc);
        base.rebind_by("Quiet", KeyContext::Global, chord("ctrl-h"), None);
        assert_eq!(base.set_by(Command::ShowHistory), Some("Quiet"));
        // Giving a chord the command it already runs changes nothing.
        base.rebind_by(
            "Same",
            KeyContext::Global,
            chord("ctrl-t"),
            Some(Command::NewTab.into()),
        );
        assert_eq!(base.set_by(Command::NewTab), None);
        // A key given in a context is the mod's change too.
        base.rebind_by("Pages", KeyContext::Page, chord("ctrl-w"), None);
        assert_eq!(base.set_by(Command::CloseTab), Some("Pages"));
    }

    #[test]
    fn reset_all_is_no_change_at_all() {
        let base = Keymap::standard_for(Keyboard::Pc);
        let mut changes = KeyChanges::default();
        changes.give(&base, Command::ReaderView, &chord("ctrl-t"));
        changes.take_away(&base, Command::Reload);
        let written = serde_json::to_value(&changes).expect("written");
        let read: KeyChanges = serde_json::from_value(written).expect("read");
        assert_eq!(read, changes);
        let all = KeyChanges::default();
        assert_eq!(
            serde_json::to_value(&all).expect("written"),
            serde_json::json!({})
        );
        let keymap = all.applied_to(base.clone());
        assert_eq!(keymap.command_for(&chord("ctrl-t")), Some(Command::NewTab));
        assert_eq!(keymap.command_for(&chord("f5")), Some(Command::Reload));
    }

    #[test]
    fn giving_a_command_a_key_takes_its_keys_in_every_context() {
        let mut base = Keymap::standard_for(Keyboard::Pc);
        base.rebind_in(
            KeyContext::Page,
            chord("f9"),
            Some(Command::ShowHistory.into()),
        );
        let mut changes = KeyChanges::default();
        changes.give(&base, Command::ShowHistory, &chord("ctrl-shift-y"));
        let keymap = changes.applied_to(base.clone());
        assert_eq!(keymap.action_for(&chord("f9"), &[KeyContext::Page]), None);
        assert_eq!(
            keymap.chords_for(Command::ShowHistory).collect::<Vec<_>>(),
            [&chord("ctrl-shift-y")]
        );
        changes.reset(&base, Command::ShowHistory);
        assert!(changes.is_empty(), "{changes:?}");
    }
}
