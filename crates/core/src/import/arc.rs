//! Arc's sidebar: its spaces, the pinned tabs and folders of each, and the
//! favorites, which are the whole window's.
//!
//! Arc keeps it in `StorableSidebar.json`, beside its Chromium profiles.
//! The file is Arc's own and was never documented; this reads it as the
//! tools people wrote to leave Arc read it, in the two shapes it has had:
//!
//! - `sidebar.containers`: one of them holds `spaces` and `items`;
//! - `sidebarSyncState`: `spaceModels` and `items`, each wrapped in a
//!   `value`, and the order of the spaces in `container`.
//!
//! The lists alternate an id and its object; only the objects are read.
//! An item has an `id`, its `parentID`, its children in order as
//! `childrenIds`, a `title` the user gave it, and `data`: `tab` (with
//! `savedURL` and `savedTitle`) for a tab, `list` for a folder,
//! `splitView` for tabs shown side by side, `itemContainer` for the lists
//! of a space and the favorites. A space names its lists in
//! `containerIDs` (`"pinned"`, then the list's id) or `newContainerIDs`
//! (`{"pinned": {}}`, then the id). Its mark is in `customInfo`: an emoji
//! or the name of an icon, and its theme's colours.

use super::{ImportedSpace, chromium::is_kept};
use crate::{SpaceColor, SpaceIcon, session::PinnedTree};
use anyhow::{Context as _, Result, bail};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// What Arc's sidebar holds.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Sidebar {
    pub(super) spaces: Vec<ImportedSpace>,
    pub(super) favorites: Vec<PinnedTree>,
}

/// An object of a list, out of the `value` it may be wrapped in.
fn unwrapped(value: &Value) -> Option<&Value> {
    let object = value.as_object()?;
    match object.get("value") {
        Some(inner) if inner.get("id").is_some() => Some(inner),
        _ => Some(value),
    }
}

fn objects(list: Option<&Value>) -> impl Iterator<Item = &Value> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(unwrapped)
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// Each item of the sidebar, by its id.
struct Items<'a> {
    by_id: HashMap<&'a str, &'a Value>,
    /// The items in the order of the file, for those with no
    /// `childrenIds`.
    all: Vec<&'a Value>,
}

impl<'a> Items<'a> {
    /// The children of the item `id`, in their order.
    fn children(&self, id: &str) -> Vec<&'a Value> {
        let item = self.by_id.get(id);
        let named = item
            .and_then(|item| item.get("childrenIds"))
            .and_then(Value::as_array);
        match named {
            Some(ids) => ids
                .iter()
                .filter_map(Value::as_str)
                .filter_map(|id| self.by_id.get(id).copied())
                .collect(),
            None => self
                .all
                .iter()
                .filter(|item| text(item, "parentID") == Some(id))
                .copied()
                .collect(),
        }
    }

    /// The trees under the item `id`, `seen` keeping a file that loops
    /// from looping here.
    fn trees(&self, id: &str, seen: &mut HashSet<String>) -> Vec<PinnedTree> {
        if !seen.insert(id.to_string()) {
            return Vec::new();
        }
        let mut trees = Vec::new();
        for child in self.children(id) {
            let Some(child_id) = text(child, "id") else {
                continue;
            };
            let data = child.get("data");
            let title = text(child, "title").map(str::trim).unwrap_or_default();
            if let Some(tab) = data.and_then(|data| data.get("tab")) {
                let Some(url) = text(tab, "savedURL").filter(|url| is_kept(url)) else {
                    continue;
                };
                let title = match title {
                    "" => text(tab, "savedTitle").unwrap_or_default(),
                    title => title,
                };
                trees.push(PinnedTree::Tab {
                    url: url.to_string(),
                    title: title.to_string(),
                });
            } else if data.is_some_and(|data| data.get("splitView").is_some()) {
                // Tabs side by side are each a pinned tab here.
                trees.extend(self.trees(child_id, seen));
            } else if data.is_some_and(|data| data.get("list").is_some())
                || !self.children(child_id).is_empty()
            {
                trees.push(PinnedTree::Folder {
                    name: title.to_string(),
                    entries: self.trees(child_id, seen),
                });
            }
        }
        trees
    }
}

/// The id after the marker `kind` in a space's list of its lists.
fn list_of<'a>(space: &'a Value, kind: &str) -> Option<&'a str> {
    for key in ["newContainerIDs", "containerIDs"] {
        let Some(ids) = space.get(key).and_then(Value::as_array) else {
            continue;
        };
        let marker = ids.iter().position(|id| match id {
            Value::String(name) => name == kind,
            Value::Object(object) => object.contains_key(kind),
            _ => false,
        });
        if let Some(id) = marker
            .and_then(|at| ids.get(at + 1))
            .and_then(Value::as_str)
        {
            return Some(id);
        }
    }
    None
}

/// The icon of a space's mark that comes nearest Arc's: its emoji or the
/// name of its icon.
fn icon_of(space: &Value) -> Option<SpaceIcon> {
    let kind = space.pointer("/customInfo/iconType")?;
    if let Some(emoji) = text(kind, "emoji_v2").or_else(|| text(kind, "emoji")) {
        let emoji = emoji.trim_end_matches('\u{fe0f}');
        return Some(match emoji {
            "🌐" | "🌍" | "🌎" | "🌏" => SpaceIcon::Globe,
            "🏠" | "🏡" => SpaceIcon::House,
            "📁" | "📂" | "🗂" => SpaceIcon::Folder,
            "👥" | "👪" | "🧑‍🤝‍🧑" => SpaceIcon::Users,
            "💻" | "🖥" | "⌨" | "🧑‍💻" | "👨‍💻" | "👩‍💻" => {
                SpaceIcon::Code
            }
            "📰" | "📚" | "📖" | "📝" | "📄" => SpaceIcon::Article,
            "💬" | "🗨" => SpaceIcon::ChatCircle,
            "🎨" | "🖌" => SpaceIcon::Palette,
            "💡" => SpaceIcon::Lightbulb,
            "🚀" | "✈" => SpaceIcon::RocketLaunch,
            "⭐" | "🌟" | "✨" => SpaceIcon::Star,
            "❤" | "💜" | "💙" | "💚" | "🧡" | "💛" => SpaceIcon::Heart,
            "☀" | "🌞" | "🌅" => SpaceIcon::Sun,
            "🌙" | "🌜" | "🌛" => SpaceIcon::Moon,
            _ => return None,
        });
    }
    let name = text(kind, "icon")?.to_lowercase();
    let by_word: [(&[&str], SpaceIcon); 14] = [
        (&["globe", "network"], SpaceIcon::Globe),
        (&["house", "home"], SpaceIcon::House),
        (&["folder", "archive", "tray"], SpaceIcon::Folder),
        (&["person", "people", "user"], SpaceIcon::Users),
        (
            &["code", "terminal", "curlybraces", "hammer"],
            SpaceIcon::Code,
        ),
        (&["book", "doc", "newspaper", "text"], SpaceIcon::Article),
        (&["bubble", "message", "chat"], SpaceIcon::ChatCircle),
        (&["paint", "palette", "brush", "pencil"], SpaceIcon::Palette),
        (&["lightbulb", "bolt"], SpaceIcon::Lightbulb),
        (
            &["rocket", "airplane", "paperplane"],
            SpaceIcon::RocketLaunch,
        ),
        (&["star", "sparkle"], SpaceIcon::Star),
        (&["heart"], SpaceIcon::Heart),
        (&["sun"], SpaceIcon::Sun),
        (&["moon"], SpaceIcon::Moon),
    ];
    by_word
        .into_iter()
        .find(|(words, _)| words.iter().any(|word| name.contains(word)))
        .map(|(_, icon)| icon)
}

/// The first colour of a theme: an object with `red`, `green` and `blue`
/// from 0 to 1, wherever it is.
fn first_color(value: &Value) -> Option<(f64, f64, f64)> {
    match value {
        Value::Object(object) => {
            let channel = |name: &str| object.get(name).and_then(Value::as_f64);
            if let (Some(red), Some(green), Some(blue)) =
                (channel("red"), channel("green"), channel("blue"))
            {
                return Some((red, green, blue));
            }
            object.values().find_map(first_color)
        }
        Value::Array(values) => values.iter().find_map(first_color),
        _ => None,
    }
}

/// The colour of the space's mark nearest the first of its theme's. A
/// colour that is grey, or nearly, is none.
fn color_of(space: &Value) -> Option<SpaceColor> {
    let (red, green, blue) = first_color(space.pointer("/customInfo/windowTheme")?)?;
    // Some themes count to 255.
    let scale = if red.max(green).max(blue) > 1. {
        255.
    } else {
        1.
    };
    let (red, green, blue) = (red / scale, green / scale, blue / scale);
    let most = red.max(green).max(blue);
    let least = red.min(green).min(blue);
    let chroma = most - least;
    if most <= 0. || chroma / most < 0.2 {
        return None;
    }
    let hue = if most == red {
        60. * ((green - blue) / chroma).rem_euclid(6.)
    } else if most == green {
        60. * ((blue - red) / chroma + 2.)
    } else {
        60. * ((red - green) / chroma + 4.)
    };
    Some(match hue {
        h if !(15. ..345.).contains(&h) => SpaceColor::Red,
        h if h < 40. => SpaceColor::Orange,
        h if h < 70. => SpaceColor::Yellow,
        h if h < 160. => SpaceColor::Green,
        h if h < 200. => SpaceColor::Cyan,
        h if h < 255. => SpaceColor::Blue,
        h if h < 300. => SpaceColor::Purple,
        _ => SpaceColor::Pink,
    })
}

/// Reads Arc's sidebar from the text of `StorableSidebar.json`.
pub(super) fn read(file: &str) -> Result<Sidebar> {
    let root: Value = serde_json::from_str(file).context("Arc's sidebar is not JSON")?;
    let (container, spaces, items) = if let Some(containers) = root
        .pointer("/sidebar/containers")
        .and_then(Value::as_array)
    {
        let container = containers
            .iter()
            .find(|container| container.get("spaces").is_some())
            .context("Arc's sidebar has no spaces")?;
        (
            Some(container),
            container.get("spaces"),
            container.get("items"),
        )
    } else if let Some(state) = root.get("sidebarSyncState") {
        let container = state.get("container").and_then(unwrapped);
        (container, state.get("spaceModels"), state.get("items"))
    } else {
        bail!("this is not Arc's sidebar");
    };
    let all: Vec<&Value> = objects(items).collect();
    let items = Items {
        by_id: all
            .iter()
            .filter_map(|item| Some((text(item, "id")?, *item)))
            .collect(),
        all: all.clone(),
    };

    let mut spaces: Vec<&Value> = objects(spaces).collect();
    if let Some(order) = container
        .and_then(|container| container.get("orderedSpaceIDs"))
        .and_then(Value::as_array)
    {
        let place = |space: &&Value| {
            order
                .iter()
                .position(|id| id.as_str() == text(space, "id"))
                .unwrap_or(usize::MAX)
        };
        spaces.sort_by_key(place);
    }
    let mut seen = HashSet::new();
    let imported = spaces
        .iter()
        .enumerate()
        .map(|(at, space)| ImportedSpace {
            name: match text(space, "title").map(str::trim) {
                Some(name) if !name.is_empty() => name.to_string(),
                _ => format!("Space {}", at + 1),
            },
            icon: icon_of(space),
            color: color_of(space),
            pinned: list_of(space, "pinned")
                .map(|list| items.trees(list, &mut seen))
                .unwrap_or_default(),
        })
        .collect();

    // The favorites' lists: named by the container, or known by their kind.
    let mut lists: Vec<&str> = Vec::new();
    if let Some(container) = container {
        lists.extend(
            container
                .get("topAppsContainerIDs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        );
        lists.extend(text(container, "topAppsContainerID"));
    }
    if lists.is_empty() {
        lists.extend(
            all.iter()
                .filter(|item| {
                    item.pointer("/data/itemContainer/containerType/topApps")
                        .is_some()
                })
                .filter_map(|item| text(item, "id")),
        );
    }
    let favorites = lists
        .into_iter()
        .flat_map(|list| items.trees(list, &mut seen))
        .collect();
    Ok(Sidebar {
        spaces: imported,
        favorites,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(url: &str, title: &str) -> PinnedTree {
        PinnedTree::Tab {
            url: url.into(),
            title: title.into(),
        }
    }

    #[test]
    fn the_spaces_come_with_their_pinned_tabs_folders_and_marks() {
        let sidebar = read(include_str!("fixtures/StorableSidebar.json")).expect("the file reads");
        assert_eq!(sidebar.spaces.len(), 2);
        let work = &sidebar.spaces[0];
        assert_eq!(work.name, "Work");
        assert_eq!(work.icon, Some(SpaceIcon::Code));
        assert_eq!(work.color, Some(SpaceColor::Blue));
        assert_eq!(
            work.pinned,
            [
                tab("https://mail.example/", "Mail"),
                PinnedTree::Folder {
                    name: "Projects".into(),
                    entries: vec![
                        tab("https://tracker.example/", "My tracker"),
                        PinnedTree::Folder {
                            name: "Docs".into(),
                            entries: vec![tab("https://docs.example/", "Docs")],
                        },
                        tab("https://left.example/", "Left"),
                        tab("https://right.example/", "Right"),
                    ],
                },
            ]
        );
        // The tabs that are not pinned stay behind.
        let personal = &sidebar.spaces[1];
        assert_eq!(personal.name, "Personal");
        assert_eq!(personal.icon, Some(SpaceIcon::House));
        assert_eq!(personal.color, None);
        assert_eq!(
            personal.pinned,
            [tab("https://recipes.example/", "Recipes")]
        );
        assert_eq!(
            sidebar.favorites,
            [tab("https://calendar.example/", "Calendar")]
        );
    }

    #[test]
    fn the_older_shape_of_the_file_reads_too() {
        let file = r#"{
            "sidebarSyncState": {
                "container": { "value": { "id": "c", "orderedSpaceIDs": ["s2", "s1"],
                    "topAppsContainerID": "top" } },
                "spaceModels": [
                    "s1", { "value": { "id": "s1", "title": "One", "containerIDs": ["pinned", "p1"] } },
                    "s2", { "value": { "id": "s2", "title": "Two", "containerIDs": ["unpinned", "u2", "pinned", "p2"] } }
                ],
                "items": [
                    "p1", { "value": { "id": "p1", "childrenIds": ["t1"], "data": { "itemContainer": {} } } },
                    "t1", { "value": { "id": "t1", "parentID": "p1", "data": { "tab": { "savedURL": "https://one.example/", "savedTitle": "One" } } } },
                    "p2", { "value": { "id": "p2", "childrenIds": [], "data": { "itemContainer": {} } } },
                    "top", { "value": { "id": "top", "childrenIds": ["t2"] } },
                    "t2", { "value": { "id": "t2", "data": { "tab": { "savedURL": "https://fav.example/", "savedTitle": "Fav" } } } }
                ]
            }
        }"#;
        let sidebar = read(file).expect("the file reads");
        let names: Vec<&str> = sidebar
            .spaces
            .iter()
            .map(|space| space.name.as_str())
            .collect();
        assert_eq!(names, ["Two", "One"]);
        assert_eq!(
            sidebar.spaces[1].pinned,
            [tab("https://one.example/", "One")]
        );
        assert_eq!(sidebar.favorites, [tab("https://fav.example/", "Fav")]);
    }

    #[test]
    fn a_file_that_is_not_arcs_sidebar_is_refused() {
        assert!(read("{}").is_err());
        assert!(read("[1, 2]").is_err());
        assert!(read("not json").is_err());
    }

    #[test]
    fn a_theme_colour_is_the_nearest_colour_of_a_mark() {
        let space = |red: f64, green: f64, blue: f64| {
            serde_json::json!({ "customInfo": { "windowTheme": { "background": {
                "single": { "_0": { "style": { "color": { "_0": {
                    "red": red, "green": green, "blue": blue, "alpha": 1 } } } } } } } } })
        };
        assert_eq!(color_of(&space(0.9, 0.2, 0.2)), Some(SpaceColor::Red));
        assert_eq!(color_of(&space(0.2, 0.8, 0.3)), Some(SpaceColor::Green));
        assert_eq!(color_of(&space(0.6, 0.3, 0.9)), Some(SpaceColor::Purple));
        assert_eq!(color_of(&space(230., 120., 20.)), Some(SpaceColor::Orange));
        // A grey has no hue to go by.
        assert_eq!(color_of(&space(0.5, 0.5, 0.52)), None);
    }
}
