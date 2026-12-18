//! The keyboard shortcuts of the settings: every command with its keys,
//! which the user changes there.
//!
//! A command's keys show as the keyboard's chips, in a box the size of a
//! field, as fndn's editable shows a value: pointed at, it takes the hover
//! fill. Clicked, the box is a field with its ring that waits for the keys:
//! the first chord pressed that can be given a command becomes the
//! command's one key, and the command that had it loses it, which the row
//! says. One that cannot is refused with why, and the box waits on. Escape,
//! the box's cancel button or a press anywhere else leaves the keys as they
//! were; its other button leaves the command with no key.
//!
//! A command whose keys the user changed has a button that gives it back
//! the ones it came with. The changes are the settings' own: see
//! [`KeyChanges`](browser_core::KeyChanges).

use super::Group;
use crate::{
    keys,
    shell::{Intent, IntentHandler},
};
use browser_core::{Chord, Command, Invocation, Keyboard, Keymap, settings::Settings};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Kbd, Shape,
    focus_ring,
    motion::{self, mix},
    tokens,
};
use gpui::{
    AnyElement, App, Entity, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Rgba, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

/// How many chords are shown for a command that has several.
const CHORDS_SHOWN: usize = 2;
/// The box's height: a small field's.
const HEIGHT: f32 = 28.;
/// The width the box takes while it waits for the keys, room for the
/// words that say so and its two buttons.
const WAITING_WIDTH: f32 = 220.;
/// Nothing: what the box is filled with at rest, under no pointer.
const CLEAR: Rgba = Rgba {
    r: 0.,
    g: 0.,
    b: 0.,
    a: 0.,
};

/// What the section keeps while it is shown: the command whose keys it
/// waits for, and what it last said, by the command it said it of.
#[derive(Default)]
struct Editing {
    waiting: Option<Invocation>,
    said: Option<(Invocation, Said)>,
}

#[derive(Clone)]
enum Said {
    /// Why the keys pressed were not taken.
    Problem(&'static str),
    /// What else giving the keys changed.
    Note(SharedString),
}

/// The shortcuts section, its rows built from the keymap in force over
/// `base`, the keys before the user's changes.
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
    let keyboard = Keyboard::here();
    let changed_any = !settings.keys.is_empty();
    let shared = Rc::new(Shared {
        settings: settings.clone(),
        base: base.clone(),
        editing: editing.clone(),
        focus,
        on_intent: on_intent.clone(),
    });
    // The rows of `commands`, the first of them the `first`th of the
    // section's.
    let rows_of = |commands: Vec<Invocation>, first: usize, window: &mut Window, cx: &mut App| {
        let last = commands.len().saturating_sub(1);
        commands
            .into_iter()
            .enumerate()
            .map(|(place, command)| {
                let row = Row {
                    index: first + place,
                    chords: keymap
                        .chords_for(command.clone())
                        .take(CHORDS_SHOWN)
                        .map(|chord| chord.shown(keyboard).into())
                        .collect(),
                    changed: settings.keys.changes(base, command.clone()),
                    command,
                };
                row.render(&shared, place < last, window, cx)
            })
            .collect::<Vec<AnyElement>>()
    };
    let browser: Vec<Invocation> = Command::LISTED
        .iter()
        .map(|&command| command.into())
        .collect();
    let mut first = browser.len();
    let rows = rows_of(browser, 0, window, cx);
    // The commands of each mod, under its name.
    let mut mods: Vec<(&str, &str, Vec<Invocation>)> = Vec::new();
    for command in base.mod_commands() {
        match mods.last_mut() {
            Some((id, _, commands)) if *id == command.mod_id => commands.push(command.invocation()),
            _ => mods.push((
                &command.mod_id,
                &command.mod_name,
                vec![command.invocation()],
            )),
        }
    }
    let mod_groups: Vec<AnyElement> = mods
        .into_iter()
        .map(|(_, name, commands)| {
            let count = commands.len();
            let rows = rows_of(commands, first, window, cx);
            first += count;
            Group::new()
                .title(name.to_string())
                .children(rows)
                .into_any_element()
        })
        .collect();

    let reset_all = changed_any.then(|| {
        let mut back = settings.clone();
        back.keys = Default::default();
        let (editing, on_intent) = (editing.clone(), on_intent.clone());
        Button::new("shortcuts-reset-all")
            .label("Reset all")
            .variant(ButtonVariant::Ghost)
            .size(ButtonSize::Sm)
            .on_click(move |_, window, cx| {
                editing.update(cx, |editing, _| *editing = Editing::default());
                on_intent(Intent::ChangeSettings(back.clone()), window, cx);
            })
    });
    std::iter::once(
        Group::new()
            .title("Keyboard shortcuts")
            .description("Click a shortcut to change it. Yours override the ones mods set.")
            .children(rows)
            .children(reset_all.map(|button| {
                div()
                    .flex()
                    .justify_end()
                    .pt(px(tokens::SPACE_2))
                    .child(button)
            }))
            .into_any_element(),
    )
    .chain(mod_groups)
    .collect()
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
        change: impl FnOnce(&mut browser_core::KeyChanges, &Keymap) -> Option<Said>,
        command: Invocation,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut changed = self.settings.clone();
        let said = change(&mut changed.keys, &self.base);
        self.editing.update(cx, |editing, cx| {
            editing.waiting = None;
            editing.said = said.map(|said| (command, said));
            cx.notify();
        });
        (self.on_intent)(Intent::ChangeSettings(changed), window, cx);
        // The row stops listening: the keys go back to the window.
        (self.on_intent)(Intent::ReturnKeys, window, cx);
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
        let (waiting, said) = {
            let editing = shared.editing.read(cx);
            (
                editing.waiting.as_ref() == Some(&self.command),
                editing
                    .said
                    .clone()
                    .filter(|(command, _)| *command == self.command)
                    .map(|(_, said)| said),
            )
        };
        let said = said.map(|said| match said {
            Said::Problem(problem) => div()
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.red)
                .child(problem),
            Said::Note(note) => div()
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_2)
                .child(note),
        });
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
                    .children(said),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .children(reset)
                    .child(self.recorder(shared, waiting, window, cx)),
            )
            .into_any_element()
    }

    /// The box of the command's keys, which waits for others when clicked.
    fn recorder(
        self,
        shared: &Rc<Shared>,
        waiting: bool,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let colors = cx.theme().colors();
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
        if !waiting {
            let start = {
                let (editing, focus) = (shared.editing.clone(), shared.focus.clone());
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    editing.update(cx, |editing, cx| {
                        editing.waiting = Some(command.clone());
                        editing.said = None;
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
            return at_rest
                .bg(mix(CLEAR, colors.hover, hovered))
                .cursor_pointer()
                .on_hover(on_hover)
                .on_click(start)
                .child(keys)
                .into_any_element();
        }

        let leave = {
            let editing = shared.editing.clone();
            let on_intent = shared.on_intent.clone();
            move |window: &mut Window, cx: &mut App| {
                editing.update(cx, |editing, cx| {
                    editing.waiting = None;
                    cx.notify();
                });
                on_intent(Intent::ReturnKeys, window, cx);
            }
        };
        let keyed = {
            let shared = shared.clone();
            let leave = leave.clone();
            let command = command.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                cx.stop_propagation();
                let keystroke = &event.keystroke;
                if keystroke.key == "escape" && !keystroke.modifiers.modified() {
                    leave(window, cx);
                    return;
                }
                // A key held with the Windows key is the system's.
                let Some(chord) = keys::chord_of_keystroke(keystroke) else {
                    return;
                };
                give(&shared, command.clone(), chord, window, cx);
            }
        };
        let take_away = {
            let shared = shared.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                shared.change(
                    |keys, base| {
                        keys.take_away(base, command.clone());
                        None
                    },
                    command.clone(),
                    window,
                    cx,
                );
            }
        };
        let cancel = {
            let leave = leave.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| leave(window, cx)
        };
        at_rest
            .w(px(WAITING_WIDTH))
            .pr(px(2.))
            .justify_between()
            .bg(colors.surface)
            .elevated(
                px(tokens::RADIUS_CONTROL),
                focus_ring(colors.accent, colors.accent_tint),
            )
            .track_focus(&shared.focus)
            .on_key_down(keyed)
            // Pressed anywhere else, the box gives up waiting.
            .on_mouse_down_out(move |_, window, cx| leave(window, cx))
            .child(
                div()
                    .pl(px(2.))
                    .text_color(colors.ink_3)
                    .child("Press the keys"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        Button::new(("shortcut-none", self.index))
                            .icon(IconName::MinusCircle)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .shape(Shape::Rounded)
                            .muted()
                            .tooltip("No key", None::<SharedString>)
                            .on_click(take_away),
                    )
                    .child(
                        Button::new(("shortcut-cancel", self.index))
                            .icon(IconName::X)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .shape(Shape::Rounded)
                            .muted()
                            .tooltip("Cancel", Some("Esc"))
                            .on_click(cancel),
                    ),
            )
            .into_any_element()
    }
}

/// Gives `command` the keys pressed, or says why it cannot have them.
fn give(shared: &Shared, command: Invocation, chord: Chord, window: &mut Window, cx: &mut App) {
    let keyboard = Keyboard::here();
    if let Err(not) = chord.givable(keyboard) {
        shared.editing.update(cx, |editing, cx| {
            editing.said = Some((command, Said::Problem(not.message(keyboard))));
            cx.notify();
        });
        return;
    }
    let shown = chord.shown(keyboard);
    let given = command.clone();
    shared.change(
        move |keys, base| {
            keys.give(base, given, &chord).map(|had| {
                Said::Note(
                    format!(
                        "{shown} was a key of “{}”: it is this one's now.",
                        base.label(&had)
                    )
                    .into(),
                )
            })
        },
        command,
        window,
        cx,
    );
}
