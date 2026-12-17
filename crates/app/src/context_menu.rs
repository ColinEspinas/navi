//! A context menu: what can be done with what the user pointed at, opened
//! where the pointer is.
//!
//! What a menu offers is its caller's to say, as groups of [`Item`]s: see
//! [`crate::page_menu`] for a place in a page and [`crate::tab_menu`] for
//! a tab. The menu itself is fndn's, and decides nothing: it tells the shell
//! which action was pointed at or chosen, as an [`Intent`].
//!
//! While it is open the keys are the menu's: the arrows move over the
//! actions that can be taken, Enter or Space takes the one they are on, and
//! Escape closes the menu.

use crate::shell::{Intent, IntentHandler};
use browser_core::Command;
use engine::Edit;
use fndn::{MenuItem, MenuPanel};
use gpui::{
    App, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};

/// What an action of a menu does. Those of a tab's menu are done to that
/// tab, those of a page's to the page it was asked in.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Opens an address in a new tab, behind the one in view.
    Open(String),
    /// Keeps the file at an address in the downloads.
    Download(String),
    /// Puts a text on the clipboard, and tells the user so in these words.
    Copy {
        text: String,
        told: &'static str,
    },
    /// Searches the web for a text, in a new tab.
    Search(String),
    /// Edits the text the user is in, in the page.
    Edit(Edit),
    Run(Command),
    /// Opens the developer tools on what is at this place of the page.
    Inspect((i32, i32)),
    /// Loads the tab's page again.
    ReloadTab,
    /// Opens the tab's address in one more tab, next to it.
    DuplicateTab,
    CloseTab,
    /// Closes every tab but this one.
    CloseOtherTabs,
}

/// One action of a menu, as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub label: SharedString,
    /// The keys that do the same.
    pub keys: Option<SharedString>,
    /// The action can be taken now.
    pub enabled: bool,
    pub action: Action,
}

impl Item {
    pub fn new(label: impl Into<SharedString>, action: Action) -> Self {
        Self {
            label: label.into(),
            keys: None,
            enabled: true,
            action,
        }
    }

    pub fn keys(mut self, keys: Option<impl Into<SharedString>>) -> Self {
        self.keys = keys.map(Into::into);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// The action after `from` that can be taken, going `forward` or back, and
/// around the ends. From nowhere, the first, or the last going back.
pub fn step(items: &[&Item], from: Option<usize>, forward: bool) -> Option<usize> {
    let count = items.len();
    let order: Vec<usize> = match (from, forward) {
        (Some(from), true) => (1..=count).map(|by| (from + by) % count).collect(),
        (Some(from), false) => (1..=count)
            .map(|by| (from + count - by % count) % count)
            .collect(),
        (None, true) => (0..count).collect(),
        (None, false) => (0..count).rev().collect(),
    };
    order.into_iter().find(|at| items[*at].enabled)
}

#[derive(IntoElement)]
pub struct ContextMenu {
    groups: Vec<Vec<Item>>,
    highlighted: Option<usize>,
    /// The menu is open: one that is leaving takes neither keys nor presses.
    open: bool,
    focus: FocusHandle,
    on_intent: IntentHandler,
}

impl ContextMenu {
    /// `focus` is what has the keys while the menu is open.
    pub fn new(
        groups: Vec<Vec<Item>>,
        highlighted: Option<usize>,
        open: bool,
        focus: FocusHandle,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            groups,
            highlighted,
            open,
            focus,
            on_intent,
        }
    }
}

impl RenderOnce for ContextMenu {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let open = self.open;
        let intent = |on_intent: &IntentHandler| {
            let on_intent = on_intent.clone();
            move |intent: Intent, window: &mut Window, cx: &mut App| {
                if open {
                    on_intent(intent, window, cx);
                }
            }
        };
        let on_key = {
            let tell = intent(&self.on_intent);
            let items: Vec<Item> = self.groups.iter().flatten().cloned().collect();
            let highlighted = self.highlighted;
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let items: Vec<&Item> = items.iter().collect();
                let intent = match event.keystroke.key.as_str() {
                    "down" => Intent::PointInMenu(step(&items, highlighted, true)),
                    "up" => Intent::PointInMenu(step(&items, highlighted, false)),
                    "enter" | "space" => match highlighted {
                        Some(action) => Intent::ChooseInMenu(action),
                        None => return,
                    },
                    "escape" => Intent::DismissMenu,
                    _ => return,
                };
                cx.stop_propagation();
                tell(intent, window, cx);
            }
        };

        let mut panel = MenuPanel::new("context-menu-panel").highlighted(self.highlighted);
        for (at, group) in self.groups.into_iter().enumerate() {
            if at > 0 {
                panel = panel.separator();
            }
            for item in group {
                panel = panel.item(
                    MenuItem::new(item.label)
                        .keys(item.keys)
                        .disabled(!item.enabled),
                );
            }
        }
        let point = intent(&self.on_intent);
        let choose = intent(&self.on_intent);
        let leave = intent(&self.on_intent);
        let dismiss = intent(&self.on_intent);
        div()
            .id("context-menu")
            .track_focus(&self.focus)
            .on_key_down(on_key)
            // The highlight leaves with the pointer.
            .on_hover(move |hovered, window, cx| {
                if !*hovered {
                    leave(Intent::PointInMenu(None), window, cx);
                }
            })
            .when(open, |menu| {
                menu.on_mouse_down_out(move |_, window, cx| {
                    dismiss(Intent::DismissMenu, window, cx)
                })
            })
            .child(
                panel
                    .on_point(move |action, window, cx| {
                        point(Intent::PointInMenu(Some(action)), window, cx)
                    })
                    .on_choose(move |action, window, cx| {
                        choose(Intent::ChooseInMenu(action), window, cx)
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_step_over_what_cannot_be_taken_and_around_the_ends() {
        let item = |enabled| Item::new("", Action::CloseTab).enabled(enabled);
        let items = [item(false), item(true), item(false), item(true)];
        let items: Vec<&Item> = items.iter().collect();
        assert_eq!(step(&items, None, true), Some(1));
        assert_eq!(step(&items, None, false), Some(3));
        assert_eq!(step(&items, Some(1), true), Some(3));
        assert_eq!(step(&items, Some(3), true), Some(1));
        assert_eq!(step(&items, Some(1), false), Some(3));
        let none = [item(false)];
        assert_eq!(step(&none.iter().collect::<Vec<_>>(), None, true), None);
    }
}
