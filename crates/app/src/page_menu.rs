//! The page's menu: what can be done with what the user pointed at in a
//! page, opened where the pointer is.
//!
//! What it offers depends on what was pointed at: a link, an image, text
//! that is selected, a field the user writes in, or the page itself. That
//! choice is made here, by [`groups`], and tested without a window. The
//! menu itself is fndn's, and decides nothing: it tells the shell which
//! action was pointed at or chosen, as an [`Intent`].
//!
//! While it is open the keys are the menu's: the arrows move over the
//! actions that can be taken, Enter or Space takes the one they are on, and
//! Escape closes the menu.

use crate::{
    navigation::shortcut,
    shell::{Intent, IntentHandler},
};
use browser_core::{Command, Keymap};
use engine::{Edit, Pointed};
use fndn::{MenuItem, MenuPanel};
use gpui::{
    App, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Window, div,
    prelude::FluentBuilder as _,
};

/// The most of a selected text that the menu repeats.
const QUOTED: usize = 24;

/// What an action of the menu does.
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
    /// Opens the developer tools on what was pointed at.
    Inspect,
}

/// One action of the menu, as it is shown.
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
    fn new(label: impl Into<SharedString>, action: Action) -> Self {
        Self {
            label: label.into(),
            keys: None,
            enabled: true,
            action,
        }
    }

    fn keys(mut self, keys: Option<impl Into<SharedString>>) -> Self {
        self.keys = keys.map(Into::into);
        self
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// What the page in the tab can do now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Here {
    pub can_go_back: bool,
    pub can_go_forward: bool,
}

/// The actions for what was pointed at, in the groups the menu rules off.
/// The last group is always there: no place in a page has an empty menu.
pub fn groups(pointed: &Pointed, here: Here, keymap: &Keymap) -> Vec<Vec<Item>> {
    let mut groups = Vec::new();
    if let Some(link) = &pointed.link {
        groups.push(vec![
            Item::new("Open link in new tab", Action::Open(link.clone())),
            Item::new("Download link", Action::Download(link.clone())),
            Item::new(
                "Copy link address",
                Action::Copy {
                    text: link.clone(),
                    told: "Link copied",
                },
            ),
        ]);
    }
    if let Some(image) = &pointed.image {
        groups.push(vec![
            Item::new("Open image in new tab", Action::Open(image.clone())),
            Item::new("Save image", Action::Download(image.clone())),
            Item::new(
                "Copy image address",
                Action::Copy {
                    text: image.clone(),
                    told: "Address copied",
                },
            ),
        ]);
    }
    // The keys of these are the page's own, not the keymap's: every page
    // has them.
    if let Some(field) = pointed.field {
        groups.push(vec![
            Item::new("Cut", Action::Edit(Edit::Cut))
                .keys(Some("Ctrl+X"))
                .enabled(field.can_cut),
            Item::new("Copy", Action::Edit(Edit::Copy))
                .keys(Some("Ctrl+C"))
                .enabled(field.can_copy),
            Item::new("Paste", Action::Edit(Edit::Paste))
                .keys(Some("Ctrl+V"))
                .enabled(field.can_paste),
            Item::new("Select all", Action::Edit(Edit::SelectAll))
                .keys(Some("Ctrl+A"))
                .enabled(field.can_select_all),
        ]);
    } else if let Some(selection) = pointed.selection.as_deref().map(one_line) {
        groups.push(vec![
            Item::new("Copy", Action::Edit(Edit::Copy)).keys(Some("Ctrl+C")),
            Item::new(
                format!("Search for \u{201c}{}\u{201d}", shortened(&selection)),
                Action::Search(selection.clone()),
            ),
        ]);
    }
    if groups.is_empty() {
        let run = |command: Command| {
            Item::new(command.label(), Action::Run(command)).keys(shortcut(keymap, command))
        };
        groups.push(vec![
            run(Command::Back).enabled(here.can_go_back),
            run(Command::Forward).enabled(here.can_go_forward),
            run(Command::Reload),
            run(Command::Print),
        ]);
    }
    groups.push(vec![Item::new("Inspect", Action::Inspect)]);
    groups
}

/// A text on one line: its runs of blanks, line ends among them, are one
/// space each.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The start of a text, cut where the menu has no more room for it.
fn shortened(text: &str) -> String {
    if text.chars().count() <= QUOTED {
        return text.to_string();
    }
    let start: String = text.chars().take(QUOTED).collect();
    format!("{}\u{2026}", start.trim_end())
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
pub struct PageMenu {
    groups: Vec<Vec<Item>>,
    highlighted: Option<usize>,
    /// The menu is open: one that is leaving takes neither keys nor presses.
    open: bool,
    focus: FocusHandle,
    on_intent: IntentHandler,
}

impl PageMenu {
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

impl RenderOnce for PageMenu {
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

        let mut panel = MenuPanel::new("page-menu-panel").highlighted(self.highlighted);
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
            .id("page-menu")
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
    use engine::Editable;

    fn labels(groups: &[Vec<Item>]) -> Vec<Vec<String>> {
        groups
            .iter()
            .map(|group| group.iter().map(|item| item.label.to_string()).collect())
            .collect()
    }

    fn pointed() -> Pointed {
        Pointed {
            at: (10, 20),
            link: None,
            image: None,
            selection: None,
            field: None,
        }
    }

    #[test]
    fn a_bare_place_in_a_page_offers_the_way_back_and_on() {
        let here = Here {
            can_go_back: true,
            can_go_forward: false,
        };
        let groups = groups(&pointed(), here, &Keymap::standard());
        assert_eq!(
            labels(&groups),
            [vec!["Back", "Forward", "Reload", "Print"], vec!["Inspect"]]
        );
        let enabled: Vec<bool> = groups[0].iter().map(|item| item.enabled).collect();
        assert_eq!(enabled, [true, false, true, true]);
        assert_eq!(groups[0][2].keys.as_deref(), Some("Ctrl+R"));
    }

    #[test]
    fn a_link_with_an_image_offers_both_and_not_the_page() {
        let pointed = Pointed {
            link: Some("https://example.org/a".into()),
            image: Some("https://example.org/a.png".into()),
            ..pointed()
        };
        let groups = groups(&pointed, Here::default(), &Keymap::standard());
        assert_eq!(
            labels(&groups),
            [
                vec!["Open link in new tab", "Download link", "Copy link address"],
                vec!["Open image in new tab", "Save image", "Copy image address"],
                vec!["Inspect"],
            ]
        );
        assert_eq!(
            groups[0][0].action,
            Action::Open("https://example.org/a".into())
        );
    }

    #[test]
    fn selected_text_is_copied_or_searched_for_on_one_line_and_cut_short() {
        let pointed = Pointed {
            selection: Some("the quick brown\n  fox jumps over the lazy dog".into()),
            ..pointed()
        };
        let groups = groups(&pointed, Here::default(), &Keymap::standard());
        assert_eq!(
            labels(&groups)[0],
            [
                "Copy",
                "Search for \u{201c}the quick brown fox jump\u{2026}\u{201d}"
            ]
        );
        assert_eq!(
            groups[0][1].action,
            Action::Search("the quick brown fox jumps over the lazy dog".into())
        );
    }

    #[test]
    fn a_field_offers_what_can_be_done_to_its_text() {
        let pointed = Pointed {
            // What is selected in a field is edited, not searched for.
            selection: Some("word".into()),
            field: Some(Editable {
                can_cut: false,
                can_copy: false,
                can_paste: true,
                can_select_all: true,
            }),
            ..pointed()
        };
        let groups = groups(&pointed, Here::default(), &Keymap::standard());
        assert_eq!(
            labels(&groups),
            [vec!["Cut", "Copy", "Paste", "Select all"], vec!["Inspect"]]
        );
        let enabled: Vec<bool> = groups[0].iter().map(|item| item.enabled).collect();
        assert_eq!(enabled, [false, false, true, true]);
    }

    #[test]
    fn the_keys_step_over_what_cannot_be_taken_and_around_the_ends() {
        let item = |enabled| Item::new("", Action::Inspect).enabled(enabled);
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
