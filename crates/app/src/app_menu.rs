//! The menu bar a Mac shows for the application.
//!
//! It is short: what the system expects of any application, and what a
//! page cannot be told otherwise. A page hears of Cut, Copy, Paste and
//! Select All from the menu's items, which the system sends to whatever has
//! the keyboard; without them their keys do nothing in a page. The
//! browser's own commands are not listed: they are in the command bar,
//! with their keys.
//!
//! Other systems show no such bar, and nothing is installed there.

use crate::shell::Shell;
use fndn::text_actions;
use gpui::{App, KeyBinding, Menu, MenuItem, OsAction, SystemMenuType, Window, actions};

actions!(
    navi,
    [Quit, Hide, HideOthers, ShowAll, Undo, Redo, Minimize, Zoom]
);

/// The name the menu bar shows for the application.
const NAME: &str = "Navi";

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
    cx.on_action(|_: &Quit, cx| {
        let Some(window) = front_window(cx) else {
            cx.quit();
            return;
        };
        // The window closes as when its own button is pressed, and the
        // application ends once it has.
        let asked = window.update(cx, |root, window, cx| match root.downcast::<Shell>() {
            Ok(shell) => shell.update(cx, |shell, cx| shell.quit_asked(window, cx)),
            Err(_) => window.remove_window(),
        });
        if asked.is_err() {
            cx.quit();
        }
    });
    cx.set_menus(vec![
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
        Menu {
            name: "Window".into(),
            items: vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
            ],
            disabled: false,
        },
    ]);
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
