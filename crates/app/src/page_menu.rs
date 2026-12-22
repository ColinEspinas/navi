//! The page's menu: what can be done with what the user pointed at in a
//! page.
//!
//! What it offers depends on what was pointed at: a link, an image, text
//! that is selected, a field the user writes in and a word misspelled in
//! it, or the page itself. That
//! choice is made here, by [`groups`], and tested without a window.

use crate::context_menu::{Action, Item};
use browser_core::{Chord, Command, Keyboard, Keymap, address::SearchEngine};
use engine::{Edit, Editable, Misspelling, Pointed};
use std::sync::Arc;

/// The most of a selected text that the menu repeats.
const QUOTED: usize = 24;
/// The most words offered in place of a misspelled one: the checker lists
/// the likeliest first, and the rest is rarely what was meant.
const CORRECTIONS: usize = 5;

/// What the page in the tab can do now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Here {
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// The page is a peek's: a link in it is followed in it, and there is
    /// no peek over a peek to offer.
    pub in_peek: bool,
    /// Where the image pointed at can be searched, when one was.
    pub image_engines: ImageEngines,
}

/// The engines an image can be searched on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImageEngines {
    /// The one images are searched on, when it takes this one.
    pub settled: Option<Arc<SearchEngine>>,
    /// All that take it.
    pub taking: Vec<Arc<SearchEngine>>,
}

impl ImageEngines {
    /// What the menu offers for the image at `image`: a search on the engine
    /// the user has them searched on, or the choice of one, when theirs
    /// takes none. Nothing where no engine does.
    fn item(&self, image: &str) -> Option<Item> {
        let on = |engine: &Arc<SearchEngine>, label: String| {
            let action = Action::SearchImage {
                engine: engine.clone(),
                image: image.to_string(),
            };
            Item::new(label, action)
        };
        if let Some(engine) = &self.settled {
            return Some(on(engine, format!("Search image with {}", engine.name)));
        }
        let taking = self.taking.iter();
        let items: Vec<Item> = taking.map(|one| on(one, one.name.clone())).collect();
        (!items.is_empty()).then(|| Item::sub_menu("Search image with", [items]))
    }
}

/// The actions for what was pointed at, in the groups the menu rules off.
/// The last group is always there: no place in a page has an empty menu.
pub fn groups(pointed: &Pointed, here: Here, keymap: &Keymap) -> Vec<Vec<Item>> {
    let mut groups = Vec::new();
    if let Some(link) = &pointed.link {
        let mut items = vec![Item::new(
            "Open link in new tab",
            Action::Open(link.clone()),
        )];
        if !here.in_peek {
            items.push(Item::new("Peek at link", Action::Peek(link.clone())));
        }
        items.extend([
            Item::new("Download link", Action::Download(link.clone())),
            Item::new(
                "Copy link address",
                Action::Copy {
                    text: link.clone(),
                    told: "Link copied",
                },
            ),
        ]);
        groups.push(items);
    }
    if let Some(image) = &pointed.image {
        let search = here.image_engines.item(image);
        groups.push(
            search
                .into_iter()
                .chain([
                    Item::new("Open image in new tab", Action::Open(image.clone())),
                    Item::new("Save image", Action::Download(image.clone())),
                    Item::new("Copy image", Action::CopyImage(image.clone())),
                    Item::new(
                        "Copy image address",
                        Action::Copy {
                            text: image.clone(),
                            told: "Address copied",
                        },
                    ),
                ])
                .collect(),
        );
    }
    if let Some(misspelling) = &pointed.misspelling {
        groups.push(corrections(misspelling));
    }
    if let Some(field) = pointed.field {
        groups.push(edits(field));
    } else if let Some(selected) = pointed.selection.as_deref() {
        let selection = one_line(selected);
        let mut items = vec![
            Item::new("Copy", Action::Edit(Edit::Copy)).keys(held("c")),
            Item::new(
                format!("Search for \u{201c}{}\u{201d}", shortened(&selection)),
                Action::Search(selection.clone()),
            ),
        ];
        // The quote keeps its lines. A peek's page is not the tab's: what
        // is added is the tab's own.
        if !here.in_peek {
            items.push(Item::new(
                "Add to notes",
                Action::AddToNotes(Some(selected.to_string())),
            ));
        }
        groups.push(items);
    }
    if groups.is_empty() {
        let run = |command: Command| {
            Item::new(command.label(), Action::Run(command)).shortcut(keymap, command)
        };
        groups.push(vec![
            run(Command::Back).enabled(here.can_go_back),
            run(Command::Forward).enabled(here.can_go_forward),
            run(Command::Reload),
            run(Command::Print),
        ]);
        if !here.in_peek {
            groups.push(vec![
                Item::new("Add page to notes", Action::AddToNotes(None))
                    .shortcut(keymap, Command::AddPageToNotes),
            ]);
        }
    }
    groups.push(vec![Item::new("Inspect", Action::Inspect(pointed.at))]);
    groups
}

/// What can be done to the text of a field the user writes in: one in a
/// page, or one of the browser's own, which has the same menu.
///
/// What can be done about a misspelled word: the words it may have been
/// meant as, each written in its place when chosen, and having the checker
/// know it as it is. A word the checker has nothing for says so, in a row
/// that cannot be chosen: the menu was asked on that word, and silence
/// would read as the word being right.
fn corrections(misspelling: &Misspelling) -> Vec<Item> {
    let mut items: Vec<Item> = misspelling
        .suggestions
        .iter()
        .filter(|word| !word.trim().is_empty())
        .take(CORRECTIONS)
        .map(|word| Item::new(word.clone(), Action::Correct(word.clone())))
        .collect();
    if items.is_empty() {
        // The action is never taken: the row is not enabled.
        let none = Action::Correct(misspelling.word.clone());
        items.push(Item::new("No suggestions", none).enabled(false));
    }
    items.push(Item::new(
        "Add to dictionary",
        Action::LearnWord(misspelling.word.clone()),
    ));
    items
}

/// The keys that every program has for what is done in a field, as this
/// system's keyboard gives them: `key` held with Control, or with Command
/// on a Mac.
fn held(key: &str) -> Option<Chord> {
    Some(Chord::primary(key, Keyboard::here()))
}

/// The keys of these are not the keymap's: every field has them.
pub fn edits(field: Editable) -> Vec<Item> {
    vec![
        Item::new("Cut", Action::Edit(Edit::Cut))
            .keys(held("x"))
            .enabled(field.can_cut),
        Item::new("Copy", Action::Edit(Edit::Copy))
            .keys(held("c"))
            .enabled(field.can_copy),
        Item::new("Paste", Action::Edit(Edit::Paste))
            .keys(held("v"))
            .enabled(field.can_paste),
        Item::new("Select all", Action::Edit(Edit::SelectAll))
            .keys(held("a"))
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
            misspelling: None,
        }
    }

    #[test]
    fn a_misspelled_word_is_offered_what_it_may_have_been_meant_as() {
        let field = Editable {
            can_cut: false,
            can_copy: false,
            can_paste: true,
            can_select_all: true,
        };
        let words = [
            "receive", "relieve", "recipe", "reprieve", "revive", "recite",
        ];
        let pointed = Pointed {
            field: Some(field),
            misspelling: Some(Misspelling {
                word: "recieve".into(),
                suggestions: words.iter().map(|word| word.to_string()).collect(),
            }),
            ..pointed()
        };
        let groups = groups(&pointed, Here::default(), &Keymap::standard());
        assert_eq!(
            labels(&groups),
            [
                vec![
                    "receive",
                    "relieve",
                    "recipe",
                    "reprieve",
                    "revive",
                    "Add to dictionary"
                ],
                vec!["Cut", "Copy", "Paste", "Select all"],
                vec!["Inspect"],
            ]
        );
        assert_eq!(groups[0][0].action, Action::Correct("receive".into()));
        assert_eq!(groups[0][5].action, Action::LearnWord("recieve".into()));
    }

    #[test]
    fn a_misspelled_word_with_nothing_to_offer_says_so() {
        let pointed = Pointed {
            misspelling: Some(Misspelling {
                word: "xqzt".into(),
                suggestions: Vec::new(),
            }),
            ..pointed()
        };
        let groups = groups(&pointed, Here::default(), &Keymap::standard());
        assert_eq!(labels(&groups)[0], ["No suggestions", "Add to dictionary"]);
        assert!(!groups[0][0].enabled && groups[0][1].enabled);
    }

    #[test]
    fn a_bare_place_in_a_page_offers_the_way_back_and_on() {
        let here = Here {
            can_go_back: true,
            can_go_forward: false,
            in_peek: false,
            ..Here::default()
        };
        let groups = groups(&pointed(), here, &Keymap::standard());
        assert_eq!(
            labels(&groups),
            [
                vec!["Back", "Forward", "Reload", "Print"],
                vec!["Add page to notes"],
                vec!["Inspect"]
            ]
        );
        assert_eq!(groups[1][0].action, Action::AddToNotes(None));
        let enabled: Vec<bool> = groups[0].iter().map(|item| item.enabled).collect();
        assert_eq!(enabled, [true, false, true, true]);
        // As the keymap has it for this system's keyboard.
        let reload = Keymap::standard().chord_for(Command::Reload).cloned();
        assert_eq!(groups[0][2].keys, reload);
        assert!(reload.is_some());
    }

    #[test]
    fn a_page_s_menu_shows_the_keys_as_the_user_set_them() {
        let mut keymap = Keymap::standard();
        // Reload given another key first: it is the one shown. Print's
        // keys taken away: none are.
        let reload: Chord = "alt-shift-f9".parse().expect("a chord");
        keymap.rebind(reload.clone(), Some(Command::Reload));
        for chord in keymap
            .chords_for(Command::Print)
            .cloned()
            .collect::<Vec<_>>()
        {
            keymap.rebind(chord, None);
        }
        let groups = groups(&pointed(), Here::default(), &keymap);
        assert_eq!(groups[0][2].label.as_ref(), "Reload");
        assert_eq!(groups[0][2].keys, Some(reload));
        assert_eq!(groups[0][3].label.as_ref(), "Print");
        assert_eq!(groups[0][3].keys, None);
        // Given a key, a command that had none shows it.
        assert_eq!(groups[1][0].keys, None);
        let notes: Chord = "alt-shift-f8".parse().expect("a chord");
        keymap.rebind(notes.clone(), Some(Command::AddPageToNotes));
        let groups = super::groups(&pointed(), Here::default(), &keymap);
        assert_eq!(groups[1][0].keys, Some(notes));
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
                vec![
                    "Open link in new tab",
                    "Peek at link",
                    "Download link",
                    "Copy link address"
                ],
                vec![
                    "Open image in new tab",
                    "Save image",
                    "Copy image",
                    "Copy image address"
                ],
                vec!["Inspect"],
            ]
        );
        assert_eq!(
            groups[0][0].action,
            Action::Open("https://example.org/a".into())
        );
        assert_eq!(
            groups[0][1].action,
            Action::Peek("https://example.org/a".into())
        );
    }

    #[test]
    fn a_link_in_a_peek_is_not_offered_a_peek_of_its_own() {
        let pointed = Pointed {
            link: Some("https://example.org/a".into()),
            ..pointed()
        };
        let here = Here {
            in_peek: true,
            ..Here::default()
        };
        let groups = groups(&pointed, here.clone(), &Keymap::standard());
        assert_eq!(
            labels(&groups)[0],
            ["Open link in new tab", "Download link", "Copy link address"]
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
                "Search for \u{201c}the quick brown fox jump\u{2026}\u{201d}",
                "Add to notes"
            ]
        );
        assert_eq!(
            groups[0][1].action,
            Action::Search("the quick brown fox jumps over the lazy dog".into())
        );
        // The quote keeps its lines.
        assert_eq!(
            groups[0][2].action,
            Action::AddToNotes(Some(
                "the quick brown\n  fox jumps over the lazy dog".into()
            ))
        );
    }

    #[test]
    fn a_peek_adds_nothing_to_the_notes() {
        let here = Here {
            in_peek: true,
            ..Here::default()
        };
        let selected = Pointed {
            selection: Some("words".into()),
            ..pointed()
        };
        for pointed in [pointed(), selected] {
            let groups = groups(&pointed, here.clone(), &Keymap::standard());
            assert!(
                groups
                    .iter()
                    .flatten()
                    .all(|item| !matches!(item.action, Action::AddToNotes(_)))
            );
        }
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
    fn an_image_is_searched_on_the_engine_for_images_or_on_one_picked() {
        let search = browser_core::mods::Mods::shipped().search("ddg");
        let google = search.with_bang("g").expect("Google").clone();
        let image = Pointed {
            image: Some("https://a.com/b.png".into()),
            ..pointed()
        };
        let offered = |settled: Option<Arc<SearchEngine>>, taking| {
            let here = Here {
                image_engines: ImageEngines { settled, taking },
                ..Here::default()
            };
            groups(&image, here, &Keymap::standard())[0][0].clone()
        };
        let item = offered(Some(google.clone()), search.taking_image(true));
        assert_eq!(item.label, "Search image with Google");
        assert_eq!(
            item.action,
            Action::SearchImage {
                engine: google,
                image: "https://a.com/b.png".into()
            }
        );
        let item = offered(None, search.taking_image(true));
        assert_eq!(item.label, "Search image with");
        let engines = &item.sub_menu.expect("a sub-menu")[0].items;
        let named: Vec<_> = engines.iter().map(|item| item.label.as_ref()).collect();
        assert_eq!(named, ["Google", "Bing"]);
        // With no engine that takes it, it is not offered.
        assert_eq!(offered(None, Vec::new()).label, "Open image in new tab");
    }
}
