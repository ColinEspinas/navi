//! The page's menu: what can be done with what the user pointed at in a
//! page.
//!
//! What it offers depends on what was pointed at: a link, an image, text
//! that is selected, a field the user writes in, or the page itself. That
//! choice is made here, by [`groups`], and tested without a window.

use crate::{
    context_menu::{Action, Item},
    navigation::shortcut,
};
use browser_core::{Command, Keymap};
use engine::{Edit, Editable, Pointed};

/// The most of a selected text that the menu repeats.
const QUOTED: usize = 24;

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
    if let Some(field) = pointed.field {
        groups.push(edits(field));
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
    groups.push(vec![Item::new("Inspect", Action::Inspect(pointed.at))]);
    groups
}

/// What can be done to the text of a field the user writes in: one in a
/// page, or one of the browser's own, which has the same menu.
///
/// The keys of these are not the keymap's: every field has them.
pub fn edits(field: Editable) -> Vec<Item> {
    vec![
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
    ]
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
}
