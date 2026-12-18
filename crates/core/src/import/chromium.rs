//! The bookmarks and the history of a browser made on Chromium: Chrome,
//! Edge, Brave, Vivaldi, Helium, Opera, Arc.
//!
//! The bookmarks are a JSON file, `Bookmarks`, with a tree under each of
//! its roots: the bookmarks bar, the other bookmarks, those of the phone.
//! The history is a database, `History`, whose `urls` table has a row for
//! each page with how often and when it was last visited.

use super::sqlite::Copy;
use crate::{history::Visited, session::PinnedTree};
use anyhow::Result;
use serde::Deserialize;
use std::path::Path;

/// How many pages of history are taken at most: the last visited.
pub(super) const PAGES_TAKEN: usize = 5000;

/// The roots of the bookmarks, in the order they are brought, and the
/// name of each when the file gives none.
const ROOTS: [(&str, &str); 3] = [
    ("bookmark_bar", "Bookmarks bar"),
    ("other", "Other bookmarks"),
    ("synced", "Mobile bookmarks"),
];

#[derive(Deserialize)]
struct File {
    roots: serde_json::Map<String, serde_json::Value>,
}

#[derive(Deserialize)]
struct Node {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    children: Vec<Node>,
}

/// Whether a bookmark's address is one to keep: a page of the web. A
/// script run from the bar, `javascript:`, is not.
pub(super) fn is_kept(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn tree_of(node: Node) -> Option<PinnedTree> {
    match node.kind.as_str() {
        "url" if is_kept(&node.url) => Some(PinnedTree::Tab {
            url: node.url,
            title: node.name,
        }),
        "folder" => Some(PinnedTree::Folder {
            name: node.name,
            entries: node.children.into_iter().filter_map(tree_of).collect(),
        }),
        _ => None,
    }
}

/// The bookmarks of a `Bookmarks` file: a folder for each root that holds
/// some, under the name the browser gives it.
pub(super) fn bookmarks(file: &str) -> Result<Vec<PinnedTree>> {
    let mut file: File = serde_json::from_str(file)?;
    let mut roots = Vec::new();
    for (key, default) in ROOTS {
        let Some(root) = file.roots.remove(key) else {
            continue;
        };
        let Ok(root) = serde_json::from_value::<Node>(root) else {
            continue;
        };
        let entries: Vec<PinnedTree> = root.children.into_iter().filter_map(tree_of).collect();
        if entries.is_empty() {
            continue;
        }
        let name = match root.name.trim() {
            "" => default.to_string(),
            name => name.to_string(),
        };
        roots.push(PinnedTree::Folder { name, entries });
    }
    Ok(roots)
}

/// Seconds between 1601, where Chromium counts its times from, and 1970.
const FROM_1601: i64 = 11_644_473_600;

/// The pages of a `History` database, the last visited first.
pub(super) fn history(path: &Path) -> Result<Vec<Visited>> {
    let copy = Copy::of(path)?;
    let mut query = copy.connection().prepare(
        "SELECT url, title, visit_count, last_visit_time FROM urls \
         WHERE hidden = 0 ORDER BY last_visit_time DESC LIMIT ?1",
    )?;
    let rows = query.query_map([PAGES_TAKEN as i64], |row| {
        let url: String = row.get(0)?;
        let title: Option<String> = row.get(1)?;
        let visits: i64 = row.get(2)?;
        let last: i64 = row.get(3)?;
        Ok(Visited {
            url,
            title: title.unwrap_or_default(),
            visits: u32::try_from(visits).unwrap_or(u32::MAX),
            last_visit: u64::try_from(last / 1_000_000 - FROM_1601).unwrap_or(0),
        })
    })?;
    let mut pages = Vec::new();
    for row in rows {
        let page = row?;
        if is_kept(&page.url) {
            pages.push(page);
        }
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(trees: &[PinnedTree]) -> Vec<String> {
        trees
            .iter()
            .map(|tree| match tree {
                PinnedTree::Tab { url, .. } => url.clone(),
                PinnedTree::Folder { name, entries } => {
                    format!("{name}({})", names(entries).join(", "))
                }
            })
            .collect()
    }

    #[test]
    fn each_root_of_the_bookmarks_is_a_folder_of_its_own() {
        let file = include_str!("fixtures/Bookmarks");
        let roots = bookmarks(file).expect("the file reads");
        assert_eq!(
            names(&roots),
            [
                "Bookmarks bar(https://news.example/, Tools(https://docs.example/, \
                 Deep(https://deep.example/)))",
                "Other bookmarks(https://later.example/)",
            ]
        );
        // The title of each bookmark comes with it.
        let PinnedTree::Folder { entries, .. } = &roots[0] else {
            panic!("a folder");
        };
        assert_eq!(
            entries[0],
            PinnedTree::Tab {
                url: "https://news.example/".into(),
                title: "News".into()
            }
        );
    }

    #[test]
    fn a_file_that_is_not_bookmarks_is_refused() {
        assert!(bookmarks("{}").is_err());
        assert!(bookmarks("not json").is_err());
        assert_eq!(bookmarks(r#"{ "roots": {} }"#).expect("no roots"), []);
    }

    #[test]
    fn the_history_is_read_from_a_copy_the_last_visited_first() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("History");
        {
            let db = rusqlite::Connection::open(&path).expect("a database");
            db.execute_batch(
                "CREATE TABLE urls (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR, \
                 visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
                 INSERT INTO urls VALUES (1, 'https://old.example/', 'Old', 2, 0, 13300000000000000, 0);
                 INSERT INTO urls VALUES (2, 'https://new.example/', 'New', 7, 1, 13400000000000000, 0);
                 INSERT INTO urls VALUES (3, 'https://frame.example/', NULL, 1, 0, 13400000000000001, 1);
                 INSERT INTO urls VALUES (4, 'chrome://settings/', 'Settings', 1, 0, 13400000000000002, 0);",
            )
            .expect("rows");
        }
        let pages = history(&path).expect("the history reads");
        let urls: Vec<&str> = pages.iter().map(|page| page.url.as_str()).collect();
        assert_eq!(urls, ["https://new.example/", "https://old.example/"]);
        assert_eq!(pages[0].visits, 7);
        // 13 400 000 000 seconds after 1601 is in 2025.
        assert_eq!(pages[0].last_visit, 13_400_000_000 - 11_644_473_600);
        // The copy is gone, the database where it was.
        assert!(path.is_file());
    }
}
