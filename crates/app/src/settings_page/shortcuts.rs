//! The keyboard shortcuts of the settings: every command that can have a
//! key, in a card for what it acts on (tabs, spaces, the page, the window,
//! the browser's tools), then the commands of each mod under its name. A
//! field above them finds a command by its name, or by its keys typed as
//! `ctrl+t`.
//!
//! A command's keys show as the keyboard's chips, in a box the size of a
//! field, as fndn's editable shows a value: pointed at, it takes the hover
//! fill and shows its pencil. Clicked, the box is a field with its ring
//! that waits for the keys, and shows the ones held as they are pressed.
//! The first chord that can be given a command becomes the command's one
//! key. One that another command has is held there: the row says which
//! command, and the user takes the chord from it ("Use anyway", or Enter)
//! or leaves it. One that cannot be given is refused with why, and the
//! box waits on. Escape, the box's cancel button or a press anywhere else
//! leaves the keys as they were; Backspace, Delete or the box's other
//! button leaves the command with no key.
//!
//! A command whose keys the user changed has a button that gives it back
//! the ones it had before: the browser's, or a mod's when a mod set them,
//! which the row says while the user has not changed them. "Reset all", at
//! the bottom, asks first. The changes are the settings' own: see
//! [`KeyChanges`](browser_core::KeyChanges).

use super::{Group, card};
use crate::{
    keys,
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Chord, Command, Invocation, KeyChanges, KeyQuery, Keyboard, Keymap, command::CommandGroup,
    settings::Settings,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, EmptyState, EmptyStateSize,
    Icon, IconName, InputGroup, Kbd, Shape, TextField,
    motion::{self, mix},
    tokens,
};
use gpui::{
    AnyElement, App, ElementId, Entity, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, Modifiers, ModifiersChangedEvent, MouseButton, ParentElement as _, Rgba,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// How many chords are shown for a command that has several.
const CHORDS_SHOWN: usize = 2;
/// The box's height: a small field's.
const HEIGHT: f32 = 28.;
/// The width the box takes at least while it waits for the keys, room for
/// the words that say so and its buttons.
const WAITING_WIDTH: f32 = 220.;
/// Nothing: what the box is filled with at rest, under no pointer.
const CLEAR: Rgba = Rgba {
    r: 0.,
    g: 0.,
    b: 0.,
    a: 0.,
};
/// The keys that are only held: pressed, they make no chord of their own.
const HELD_KEYS: &[&str] = &[
    "control", "shift", "alt", "platform", "cmd", "meta", "super", "fn", "capslock",
];

/// What the section keeps while it is shown.
#[derive(Default)]
struct Editing {
    /// The command whose keys the box waits for.
    waiting: Option<Invocation>,
    /// What is held while it waits, shown as it is pressed.
    held: Modifiers,
    /// Keys pressed that another command has, until the user says whether
    /// to take them from it.
    clash: Option<Clash>,
    /// What the section last said, by the command it said it of.
    said: Option<(Invocation, Said)>,
    /// "Reset all" was pressed, and waits to be confirmed.
    resetting_all: bool,
    /// The box of keys the waiting started from: the keys go back to it
    /// once it stops.
    back: Option<FocusHandle>,
}

#[derive(Clone)]
struct Clash {
    chord: Chord,
    /// The command that has it.
    other: Invocation,
}

#[derive(Clone)]
enum Said {
    /// Why the keys pressed were not taken.
    Problem(&'static str),
    /// What else giving the keys changed.
    Note(SharedString),
}

/// What the field above the cards looks for: a command's name, its mod's
/// name, or its keys.
struct Query {
    /// In small letters, without the spaces around it.
    text: String,
    keys: Option<KeyQuery>,
}

impl Query {
    fn new(text: &str) -> Self {
        Self {
            text: text.trim().to_lowercase(),
            keys: KeyQuery::read(text),
        }
    }

    /// Whether the command called `label`, of the mod called `of_mod`, with
    /// `chords`, is one looked for.
    fn finds<'a>(
        &self,
        label: &str,
        of_mod: Option<&str>,
        mut chords: impl Iterator<Item = &'a Chord>,
    ) -> bool {
        self.text.is_empty()
            || label.to_lowercase().contains(&self.text)
            || of_mod.is_some_and(|name| name.to_lowercase().contains(&self.text))
            || self
                .keys
                .as_ref()
                .is_some_and(|keys| chords.any(|chord| keys.matches(chord)))
    }
}

/// The commands of one card: its title, the mod it is of, and them.
struct List<'a> {
    title: SharedString,
    of_mod: Option<&'a str>,
    commands: Vec<Invocation>,
}

/// The shortcuts section, its rows built from the keymap in force over
/// `base`, the keys before the user's changes: the browser's, as the mods
/// changed them.
pub(super) fn section(
    settings: &Settings,
    base: &Keymap,
    keymap: &Keymap,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let editing = window.use_keyed_state("shortcuts-editing", cx, |_, _| Editing::default());
    let focus = window
        .use_keyed_state("shortcuts-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    let search = window.use_keyed_state("shortcuts-search", cx, |window, cx| {
        TextField::new(window, cx).placeholder("Search by name or keys, as Ctrl+T")
    });
    let query = Query::new(search.read(cx).text());
    let keyboard = Keyboard::here();
    let shared = Rc::new(Shared {
        settings: settings.clone(),
        base: base.clone(),
        editing: editing.clone(),
        focus,
        on_intent: on_intent.clone(),
    });

    let mut lists: Vec<List> = CommandGroup::ALL
        .into_iter()
        .map(|group| List {
            title: group.label().into(),
            of_mod: None,
            commands: Command::LISTED
                .iter()
                .filter(|command| command.group() == group)
                .map(|&command| command.into())
                .collect(),
        })
        .collect();
    // The commands of each mod, under its name.
    for command in base.mod_commands() {
        match lists.last_mut() {
            Some(list) if list.of_mod == Some(command.mod_name.as_str()) => {
                list.commands.push(command.invocation());
            }
            _ => lists.push(List {
                title: command.mod_name.clone().into(),
                of_mod: Some(&command.mod_name),
                commands: vec![command.invocation()],
            }),
        }
    }

    let mut cards = vec![
        InputGroup::new("shortcuts-search", search.clone())
            .start(IconName::MagnifyingGlass)
            .into_any_element(),
    ];
    // Each row is numbered among all of them, found or not, so that what it
    // keeps between frames stays its own.
    let mut index = 0;
    let mut found_any = false;
    let mut changed = 0;
    for list in lists {
        let first = index;
        index += list.commands.len();
        let found: Vec<(usize, Invocation)> = list
            .commands
            .into_iter()
            .enumerate()
            .filter(|(_, command)| {
                query.finds(
                    &base.label(command),
                    list.of_mod,
                    keymap.chords_for(command.clone()),
                )
            })
            .map(|(place, command)| (first + place, command))
            .collect();
        changed += found
            .iter()
            .filter(|(_, command)| settings.keys.changes(base, command.clone()))
            .count();
        if found.is_empty() {
            continue;
        }
        found_any = true;
        let last = found.len() - 1;
        let rows: Vec<AnyElement> = found
            .into_iter()
            .enumerate()
            .map(|(place, (index, command))| {
                let row = Row {
                    index,
                    chords: keymap
                        .chords_for(command.clone())
                        .take(CHORDS_SHOWN)
                        .map(|chord| chord.shown(keyboard).into())
                        .collect(),
                    changed: settings.keys.changes(base, command.clone()),
                    // A mod's own commands are under its name already.
                    set_by: base
                        .set_by(command.clone())
                        .filter(|by| Some(*by) != list.of_mod)
                        .map(str::to_string),
                    command,
                };
                row.render(&shared, place < last, window, cx)
            })
            .collect();
        cards.push(
            Group::new()
                .title(list.title)
                .children(rows)
                .into_any_element(),
        );
    }
    if !found_any {
        let example = Chord::primary("t", keyboard).shown(keyboard);
        cards.push(
            Group::new()
                .child(
                    div().py(px(tokens::SPACE_6)).child(
                        EmptyState::new("No shortcuts match")
                            .hint(format!("Try a command's name, or keys such as {example}."))
                            .icon(IconName::MagnifyingGlass)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element(),
        );
    }
    if !settings.keys.is_empty() && query.text.is_empty() {
        cards.push(reset_all(&shared, changed, cx));
    }
    cards
}

/// The card that gives every command back its keys, after asking.
fn reset_all(shared: &Rc<Shared>, changed: usize, cx: &App) -> AnyElement {
    let asking = shared.editing.read(cx).resetting_all;
    let ask = |asking: bool| {
        let editing = shared.editing.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            editing.update(cx, |editing, cx| {
                editing.resetting_all = asking;
                cx.notify();
            });
        }
    };
    let lost = match changed {
        // Only changes written by hand in the settings' file.
        0 => "Your changes in settings.json".to_string(),
        1 => "1 changed shortcut".to_string(),
        changed => format!("{changed} changed shortcuts"),
    };
    let row = if asking {
        let reset = {
            let shared = shared.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                let mut back = shared.settings.clone();
                back.keys = KeyChanges::default();
                shared.editing.update(cx, |editing, cx| {
                    *editing = Editing::default();
                    cx.notify();
                });
                (shared.on_intent)(Intent::ChangeSettings(back), window, cx);
            }
        };
        SettingRow::new(
            "Reset all shortcuts?",
            format!("{lost} will be lost. Keys set by mods stay."),
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(
                    Button::new("shortcuts-reset-all-cancel")
                        .label("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(ask(false)),
                )
                .child(
                    Button::new("shortcuts-reset-all-confirm")
                        .label("Reset all")
                        .variant(ButtonVariant::Danger)
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(reset),
                ),
        )
    } else {
        SettingRow::new(
            "Reset all shortcuts",
            format!("{lost}. Goes back to the browser's keys and those your mods set."),
            Button::new("shortcuts-reset-all")
                .label("Reset all…")
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(ask(true)),
        )
    };
    card(Group::new(), vec![row])
}

/// What every row needs to change the keys.
struct Shared {
    settings: Settings,
    base: Keymap,
    editing: Entity<Editing>,
    focus: FocusHandle,
    on_intent: IntentHandler,
}

impl Shared {
    /// Saves the settings with the keys changed by `change`, and says what
    /// it gives back.
    fn change(
        &self,
        change: impl FnOnce(&mut KeyChanges, &Keymap) -> Option<Said>,
        command: Invocation,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut changed = self.settings.clone();
        let said = change(&mut changed.keys, &self.base);
        self.editing.update(cx, |editing, cx| {
            editing.waiting = None;
            editing.held = Modifiers::default();
            editing.clash = None;
            editing.said = said.map(|said| (command, said));
            cx.notify();
        });
        (self.on_intent)(Intent::ChangeSettings(changed), window, cx);
        // The row stops listening: the keys go back to the window.
        (self.on_intent)(Intent::ReturnKeys, window, cx);
        self.go_back(window, cx);
    }

    /// Makes `chord` the one key of `command`, taken from the command that
    /// had it, which the row says.
    fn give(&self, command: Invocation, chord: Chord, window: &mut Window, cx: &mut App) {
        let given = command.clone();
        self.change(
            move |keys, base| {
                keys.give(base, given, &chord).map(|had| {
                    Said::Note(format!("Removed from \u{201c}{}\u{201d}.", base.label(&had)).into())
                })
            },
            command,
            window,
            cx,
        );
    }

    /// Leaves `command` with no key.
    fn take_away(&self, command: Invocation, window: &mut Window, cx: &mut App) {
        let taken = command.clone();
        self.change(
            move |keys, base| {
                keys.take_away(base, taken);
                None
            },
            command,
            window,
            cx,
        );
    }

    /// Stops waiting for keys, leaving them as they were. With `back`, the
    /// keys go back to the box; a press elsewhere leaves them there.
    fn leave(&self, back: bool, window: &mut Window, cx: &mut App) {
        self.editing.update(cx, |editing, cx| {
            editing.waiting = None;
            editing.held = Modifiers::default();
            editing.clash = None;
            cx.notify();
        });
        (self.on_intent)(Intent::ReturnKeys, window, cx);
        if back {
            self.go_back(window, cx);
        } else {
            self.editing.update(cx, |editing, _| editing.back = None);
        }
    }

    /// The keys go back to the box the waiting started from.
    fn go_back(&self, window: &mut Window, cx: &mut App) {
        if let Some(back) = self.editing.update(cx, |editing, _| editing.back.take()) {
            window.focus(&back, cx);
        }
    }

    /// The keys pressed for `command`: given to it, held while another
    /// command has them, or refused with why.
    fn pressed(&self, command: Invocation, chord: Chord, window: &mut Window, cx: &mut App) {
        let keyboard = Keyboard::here();
        if let Err(not) = chord.givable(keyboard) {
            self.editing.update(cx, |editing, cx| {
                editing.clash = None;
                editing.said = Some((command, Said::Problem(not.message(keyboard))));
                cx.notify();
            });
            return;
        }
        match self
            .settings
            .keys
            .conflict(&self.base, command.clone(), &chord)
        {
            Some(other) => self.editing.update(cx, |editing, cx| {
                editing.held = Modifiers::default();
                editing.clash = Some(Clash { chord, other });
                editing.said = None;
                cx.notify();
            }),
            None => self.give(command, chord, window, cx),
        }
    }
}

/// One command's row.
struct Row {
    index: usize,
    command: Invocation,
    /// Its keys as shown.
    chords: Vec<SharedString>,
    /// The user changed its keys.
    changed: bool,
    /// The mod that changed its keys, when one did.
    set_by: Option<String>,
}

impl Row {
    fn render(
        self,
        shared: &Rc<Shared>,
        divided: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let (waiting, said, clash) = {
            let editing = shared.editing.read(cx);
            let waiting = editing.waiting.as_ref() == Some(&self.command);
            (
                waiting,
                editing
                    .said
                    .clone()
                    .filter(|(command, _)| *command == self.command)
                    .map(|(_, said)| said),
                editing.clash.clone().filter(|_| waiting),
            )
        };
        let line = |color: Rgba, text: SharedString| {
            div()
                .text_size(px(tokens::TEXT_XS))
                .text_color(color)
                .child(text)
        };
        let under = match (said, &clash, &self.set_by) {
            (Some(Said::Problem(problem)), _, _) => Some(line(colors.red, problem.into())),
            (Some(Said::Note(note)), _, _) => Some(line(colors.ink_2, note)),
            (None, Some(clash), _) => Some(line(
                colors.orange,
                format!(
                    "Already used by \u{201c}{}\u{201d}.",
                    shared.base.label(&clash.other)
                )
                .into(),
            )),
            (None, None, Some(by)) if !self.changed => {
                Some(line(colors.ink_3, format!("Set by the {by} mod").into()))
            }
            _ => None,
        };
        let reset = (self.changed && !waiting).then(|| {
            let shared = shared.clone();
            let command = self.command.clone();
            Button::new(("shortcut-reset", self.index))
                .icon(IconName::ArrowCounterClockwise)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip("Reset", None::<SharedString>)
                .on_click(move |_, window, cx| {
                    shared.change(
                        |keys, base| {
                            keys.reset(base, command.clone());
                            None
                        },
                        command.clone(),
                        window,
                        cx,
                    );
                })
        });
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_4))
            .min_h(px(40.))
            .px(px(tokens::SPACE_3))
            .py(px(tokens::SPACE_1))
            .text_size(px(tokens::TEXT_SM))
            .border_color(colors.line_soft)
            .when(divided, |row| row.border_b_1())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(shared.base.label(&self.command))
                    .children(under),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .children(reset)
                    .child(self.recorder(shared, waiting, clash, window, cx)),
            )
            .into_any_element()
    }

    /// The box of the command's keys, which waits for others when clicked.
    fn recorder(
        self,
        shared: &Rc<Shared>,
        waiting: bool,
        clash: Option<Clash>,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let keyboard = Keyboard::here();
        let command = self.command.clone();
        let (hovered, on_hover) = motion::hover(("shortcut-hover", self.index), window, cx);
        let at_rest = div()
            .id(("shortcut-keys", self.index))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(tokens::SPACE_1))
            .h(px(HEIGHT))
            .px(px(6.))
            .rounded(px(tokens::RADIUS_CONTROL));
        // The box is reached with Tab, and Enter or Space has it wait for
        // keys, as a press of the pointer does. Its place in the order is
        // kept while it waits, for the keys to come back to it.
        let chip = fndn::focus::handle(
            &ElementId::from(("shortcut-keys", self.index)),
            !waiting,
            window,
            cx,
        );
        if !waiting {
            let ringed = fndn::focus::shows(&chip, window);
            let start = {
                let (editing, focus) = (shared.editing.clone(), shared.focus.clone());
                let chip = chip.clone();
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    editing.update(cx, |editing, cx| {
                        editing.waiting = Some(command.clone());
                        editing.held = Modifiers::default();
                        editing.clash = None;
                        editing.said = None;
                        editing.back = Some(chip.clone());
                        cx.notify();
                    });
                    window.focus(&focus, cx);
                }
            };
            let keys: AnyElement = if self.chords.is_empty() {
                div()
                    .text_color(colors.ink_3)
                    .child("No key")
                    .into_any_element()
            } else {
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .children(
                        self.chords
                            .into_iter()
                            .enumerate()
                            .flat_map(|(place, chord)| {
                                // Each chord's keys are chips of their own: a word
                                // tells one chord from the next.
                                let or = (place > 0).then(|| {
                                    div()
                                        .px(px(2.))
                                        .text_size(px(tokens::TEXT_XS))
                                        .text_color(colors.ink_3)
                                        .child("or")
                                        .into_any_element()
                                });
                                or.into_iter()
                                    .chain(std::iter::once(Kbd::new(chord).into_any_element()))
                            }),
                    )
                    .into_any_element()
            };
            // The pencil says the keys can be changed, once pointed at or
            // reached with the keys.
            let pencil = div()
                .flex()
                .items_center()
                .opacity(if ringed { 1. } else { hovered })
                .child(
                    Icon::new(IconName::PencilSimple)
                        .size(px(12.))
                        .color(colors.ink_3),
                );
            return at_rest
                .bg(mix(CLEAR, colors.hover, hovered))
                .cursor_pointer()
                .track_focus(&chip)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                // The ring of a field with the keys, as the box has while it
                // waits.
                .when(ringed, |chip| {
                    chip.elevated(
                        px(tokens::RADIUS_CONTROL),
                        fndn::focus::field_ring(colors.accent, colors.accent_tint),
                    )
                    .relative()
                    .child(fndn::focus::noted())
                })
                .on_hover(on_hover)
                .on_click(start)
                .child(keys)
                .child(pencil)
                .into_any_element();
        }

        let keyed = {
            let shared = shared.clone();
            let command = command.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let keystroke = &event.keystroke;
                let alone = !keystroke.modifiers.modified();
                let clash = shared.editing.read(cx).clash.clone();
                match keystroke.key.as_str() {
                    "escape" if alone => return shared.leave(true, window, cx),
                    "enter" if alone && clash.is_some() => {
                        if let Some(clash) = clash {
                            shared.give(command.clone(), clash.chord, window, cx);
                        }
                        return;
                    }
                    "backspace" | "delete" if alone => {
                        return shared.take_away(command.clone(), window, cx);
                    }
                    key if HELD_KEYS.contains(&key) => return,
                    _ => {}
                }
                // A key held with the Windows key is the system's.
                let Some(chord) = keys::chord_of_keystroke(keystroke, cx) else {
                    return;
                };
                shared.pressed(command.clone(), chord, window, cx);
            }
        };
        let held = {
            let editing = shared.editing.clone();
            move |event: &ModifiersChangedEvent, _: &mut Window, cx: &mut App| {
                editing.update(cx, |editing, cx| {
                    if editing.held != event.modifiers {
                        editing.held = event.modifiers;
                        cx.notify();
                    }
                });
            }
        };
        let cancel = {
            let shared = shared.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                shared.leave(true, window, cx)
            }
        };
        let leave = {
            let shared = shared.clone();
            move |_: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                shared.leave(false, window, cx)
            }
        };
        // On a Mac the menu bar hears Command+Z before the box does: it is
        // told to the box as the chord it is, refused as any key that edits
        // text, and does not reach the window, where it would reopen a tab.
        let undo = {
            let shared = shared.clone();
            let command = command.clone();
            move |_: &crate::app_menu::Undo, window: &mut Window, cx: &mut App| {
                let chord = Chord::primary("z", Keyboard::Mac);
                shared.pressed(command.clone(), chord, window, cx);
            }
        };
        let held_now = shared.editing.read(cx).held;
        // What the box shows: the keys that clash, the ones held, or that
        // it waits.
        let shown: AnyElement = match (&clash, held_shown(&held_now, keyboard)) {
            (Some(clash), _) => Kbd::new(clash.chord.shown(keyboard)).into_any_element(),
            (None, Some(held)) => Kbd::new(held).into_any_element(),
            (None, None) => div()
                .text_color(colors.ink_3)
                .child("Press keys")
                .into_any_element(),
        };
        let cancel_button = Button::new(("shortcut-cancel", self.index))
            .icon(IconName::X)
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .muted()
            .tooltip("Cancel", Some("Esc"))
            .on_click(cancel);
        let action = match clash {
            Some(clash) => {
                let shared = shared.clone();
                Button::new(("shortcut-use-anyway", self.index))
                    .label("Use anyway")
                    .size(ButtonSize::Xs)
                    .shape(Shape::Rounded)
                    .tooltip("Use anyway", Some("Enter"))
                    .on_click(move |_, window, cx| {
                        shared.give(command.clone(), clash.chord.clone(), window, cx);
                    })
            }
            None => {
                let shared = shared.clone();
                Button::new(("shortcut-none", self.index))
                    .icon(IconName::MinusCircle)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .shape(Shape::Rounded)
                    .muted()
                    .tooltip(
                        "No key",
                        Some(match keyboard {
                            Keyboard::Mac => "⌫",
                            Keyboard::Pc => "Backspace",
                        }),
                    )
                    .on_click(move |_, window, cx| shared.take_away(command.clone(), window, cx))
            }
        };
        at_rest
            .min_w(px(WAITING_WIDTH))
            .pl(px(8.))
            .pr(px(2.))
            .justify_between()
            .gap(px(tokens::SPACE_2))
            .bg(colors.surface)
            .elevated(
                px(tokens::RADIUS_CONTROL),
                fndn::focus::field_ring(colors.accent, colors.accent_tint),
            )
            .track_focus(&shared.focus)
            .on_key_down(keyed)
            .on_action(undo)
            .on_modifiers_changed(held)
            // Pressed anywhere else, the box gives up waiting.
            .on_mouse_down_out(leave)
            .child(shown)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(action)
                    .child(cancel_button),
            )
            .into_any_element()
    }
}

/// The keys `modifiers` holds, as a chord shows them at `keyboard`; `None`
/// for none. The Windows key is the system's, and not shown.
fn held_shown(modifiers: &Modifiers, keyboard: Keyboard) -> Option<String> {
    let held: [(bool, &str); 4] = match keyboard {
        Keyboard::Pc => [
            (modifiers.control, "Ctrl"),
            (modifiers.alt, "Alt"),
            (modifiers.shift, "Shift"),
            (false, ""),
        ],
        Keyboard::Mac => [
            (modifiers.control, "⌃"),
            (modifiers.alt, "⌥"),
            (modifiers.shift, "⇧"),
            (modifiers.platform, "⌘"),
        ],
    };
    let names: Vec<&str> = held
        .iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| *name)
        .collect();
    (!names.is_empty()).then(|| names.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(text: &str) -> Chord {
        text.parse().expect("a well formed chord")
    }

    #[test]
    fn a_command_is_found_by_its_name_its_mod_or_its_keys() {
        let finds = |text: &str, label: &str, of_mod: Option<&str>, chords: &[Chord]| {
            Query::new(text).finds(label, of_mod, chords.iter())
        };
        let new_tab = [chord("ctrl-t")];
        assert!(finds("", "New tab", None, &new_tab));
        assert!(finds("new", "New tab", None, &new_tab));
        assert!(finds(" TAB ", "New tab", None, &new_tab));
        assert!(finds("ctrl+t", "New tab", None, &new_tab));
        assert!(finds("Ctrl+T", "New tab", None, &new_tab));
        assert!(!finds("ctrl+t", "Close tab", None, &[chord("ctrl-w")]));
        assert!(!finds("ctrl+shift+t", "New tab", None, &new_tab));
        assert!(finds("ctrl", "New tab", None, &new_tab));
        assert!(finds("timer", "Start", Some("Focus timer"), &[]));
        assert!(!finds("reader", "New tab", None, &new_tab));
    }

    #[test]
    fn the_keys_held_are_shown_as_a_chord_shows_them() {
        let held = Modifiers {
            control: true,
            shift: true,
            ..Modifiers::default()
        };
        assert_eq!(
            held_shown(&held, Keyboard::Pc).as_deref(),
            Some("Ctrl+Shift")
        );
        let mac = Modifiers {
            shift: true,
            platform: true,
            ..Modifiers::default()
        };
        assert_eq!(held_shown(&mac, Keyboard::Mac).as_deref(), Some("⇧+⌘"));
        // The Windows key is the system's.
        let windows = Modifiers {
            platform: true,
            ..Modifiers::default()
        };
        assert_eq!(held_shown(&windows, Keyboard::Pc), None);
        assert_eq!(held_shown(&Modifiers::default(), Keyboard::Pc), None);
    }
}
