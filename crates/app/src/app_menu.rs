//! The menu bar a Mac shows for the application.
//!
//! It is short: what the system expects of any application, and what a
//! page cannot be told otherwise. A page hears of Cut, Copy, Paste and
//! Select All from the menu's items, which the system sends to whatever has
//! the keyboard; without them their keys do nothing in a page. Of the
//! browser's own commands, which are in the command bar with their keys,
//! only the windows' are listed, where a Mac's user looks for them: opening
//! one, and moving a tab to a new one. The "Window" menu also lists the
//! windows open, as the system fills it.
//!
//! Other systems show no such bar, and nothing is installed there.

use browser_core::{Chord, Command, Keymap};
use fndn::text_actions;
use gpui::{
    Action, App, KeyBinding, KeyBindingContextPredicate, Menu, MenuItem, OsAction, SystemMenuType,
    Window, actions,
};

actions!(
    navi,
    [
        Quit,
        Hide,
        HideOthers,
        ShowAll,
        Undo,
        Redo,
        Minimize,
        Zoom,
        NewWindow,
        NewPrivateWindow,
        MoveTabToNewWindow,
    ]
);

/// The name the menu bar shows for the application.
const NAME: &str = "Navi";

/// The context of the bindings that only show a command's keys next to its
/// item. No element has it, so the toolkit never runs them: the keys run
/// the command from the browser's keymap, as everywhere, and once.
const SHOWN_ONLY: &str = "MenuBarItem";

/// Installs the menu bar and the keys of its items, where the system has one.
pub fn install(cx: &mut App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-z", Undo, None),
        KeyBinding::new("shift-cmd-z", Redo, None),
    ]);
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    cx.on_action(|_: &Minimize, cx| in_window(cx, |window, _| window.minimize_window()));
    cx.on_action(|_: &Zoom, cx| in_window(cx, |window, _| window.zoom_window()));
    // Each window closes as when its own button is pressed, and the
    // application ends once the last has.
    cx.on_action(|_: &Quit, cx| crate::browser::quit_from_menu(cx));
    cx.on_action(|_: &NewWindow, cx| crate::browser::run_from_menu(Command::NewWindow, cx));
    cx.on_action(|_: &NewPrivateWindow, cx| {
        crate::browser::run_from_menu(Command::NewPrivateWindow, cx)
    });
    cx.on_action(|_: &MoveTabToNewWindow, cx| {
        crate::browser::run_from_menu(Command::MoveTabToNewWindow, cx)
    });
    cx.set_menus(menus());
}

/// The browser's commands the menu bar lists, each with its item's action.
fn commands() -> [(Command, Box<dyn Action>); 3] {
    [
        (Command::NewWindow, Box::new(NewWindow)),
        (Command::NewPrivateWindow, Box::new(NewPrivateWindow)),
        (Command::MoveTabToNewWindow, Box::new(MoveTabToNewWindow)),
    ]
}

/// Shows next to the items of the browser's commands the keys `keymap`
/// gives them, in place of those it gave before.
pub fn show_keys(keymap: &Keymap, cx: &mut App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let listed = commands();
    let is_listed = |binding: &KeyBinding| {
        listed
            .iter()
            .any(|(_, action)| action.partial_eq(binding.action()))
    };
    let kept: Vec<KeyBinding> = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|binding| !is_listed(binding))
        .cloned()
        .collect();
    let shown = listed.iter().filter_map(|(command, action)| {
        let chord = keymap.chord_for(*command)?;
        let predicate = KeyBindingContextPredicate::parse(SHOWN_ONLY).ok()?;
        KeyBinding::load(
            &keystrokes_of(chord),
            action.boxed_clone(),
            Some(predicate.into()),
            false,
            None,
            cx,
        )
        .ok()
    });
    let shown: Vec<KeyBinding> = shown.collect();
    cx.clear_key_bindings();
    cx.bind_keys(kept.into_iter().chain(shown));
    // The menu bar takes the keys of its items as it is made.
    cx.set_menus(menus());
}

/// `chord` as the toolkit writes keys: its modifiers, then its key.
fn keystrokes_of(chord: &Chord) -> String {
    let modifiers = [
        (chord.ctrl, "ctrl-"),
        (chord.alt, "alt-"),
        (chord.shift, "shift-"),
        (chord.cmd, "cmd-"),
    ];
    let mut keystrokes: String = modifiers
        .iter()
        .filter(|(held, _)| *held)
        .map(|(_, name)| *name)
        .collect();
    keystrokes.push_str(&chord.key);
    keystrokes
}

fn menus() -> Vec<Menu> {
    vec![
        Menu {
            name: NAME.into(),
            items: vec![
                MenuItem::os_submenu("Services", SystemMenuType::Services),
                MenuItem::separator(),
                MenuItem::action(format!("Hide {NAME}"), Hide),
                MenuItem::action("Hide Others", HideOthers),
                MenuItem::action("Show All", ShowAll),
                MenuItem::separator(),
                MenuItem::action(format!("Quit {NAME}"), Quit),
            ],
            disabled: false,
        },
        Menu {
            name: "File".into(),
            items: vec![
                MenuItem::action("New Window", NewWindow),
                MenuItem::action("New Private Window", NewPrivateWindow),
            ],
            disabled: false,
        },
        Menu {
            name: "Edit".into(),
            items: vec![
                MenuItem::os_action("Undo", Undo, OsAction::Undo),
                MenuItem::os_action("Redo", Redo, OsAction::Redo),
                MenuItem::separator(),
                MenuItem::os_action("Cut", text_actions::Cut, OsAction::Cut),
                MenuItem::os_action("Copy", text_actions::Copy, OsAction::Copy),
                MenuItem::os_action("Paste", text_actions::Paste, OsAction::Paste),
                MenuItem::os_action("Select All", text_actions::SelectAll, OsAction::SelectAll),
            ],
            disabled: false,
        },
        // Named so, the toolkit makes it the application's windows menu,
        // which the system lists the windows in, after these items.
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Move Tab to New Window", MoveTabToNewWindow),
            ],
            disabled: false,
        },
    ]
}

/// The window the user is in, or the only one there is.
fn front_window(cx: &App) -> Option<gpui::AnyWindowHandle> {
    cx.active_window().or_else(|| cx.windows().first().copied())
}

fn in_window(cx: &mut App, act: impl FnOnce(&mut Window, &mut App)) {
    if let Some(window) = front_window(cx) {
        let _ = window.update(cx, |_, window, cx| act(window, cx));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chord_is_written_as_the_toolkit_reads_keys() {
        let mut chord = Chord::new("n", false, true, true);
        chord.cmd = true;
        assert_eq!(keystrokes_of(&chord), "alt-shift-cmd-n");
        assert_eq!(
            keystrokes_of(&Chord::new("t", true, false, false)),
            "ctrl-t"
        );
        // Which the toolkit reads as the chord.
        let parsed = gpui::Keystroke::parse("alt-shift-cmd-n").expect("a keystroke");
        assert!(parsed.modifiers.alt && parsed.modifiers.shift && parsed.modifiers.platform);
        assert_eq!(parsed.key, "n");
    }
}
