//! The bookmarks and the history of Firefox, and of the browsers made on
//! it, as Zen: both are in `places.sqlite`.
//!
//! `moz_places` has a row for each page, with how often and when it was
//! last visited. `moz_bookmarks` is the tree of the bookmarks: each row has
//! its parent and its place there, and is a bookmark of a page, a folder or
//! a separator. Its roots are named by fixed ids: the menu, the toolbar,
//! the other bookmarks, the phone's. The tags are a root too, left out.

use super::{
    chromium::{PAGES_TAKEN, is_kept},
    sqlite::Copy,
};
use crate::{history::Visited, session::PinnedTree};
use anyhow::Result;
use std::{collections::HashMap, path::Path};

/// The roots brought, in their order, and what each is called.
const ROOTS: [(&str, &str); 4] = [
    ("toolbar_____", "Bookmarks toolbar"),
    ("menu________", "Bookmarks menu"),
    ("unfiled_____", "Other bookmarks"),
    ("mobile______", "Mobile bookmarks"),
];

/// A bookmark's kind in `moz_bookmarks`.
const BOOKMARK: i64 = 1;
const FOLDER: i64 = 2;

struct Row {
    id: i64,
    kind: i64,
    parent: i64,
    position: i64,
    title: String,
    url: Option<String>,
    guid: String,
}

/// The bookmarks of `places.sqlite`: a folder for each root that holds
/// some.
pub(super) fn bookmarks(path: &Path) -> Result<Vec<PinnedTree>> {
    let copy = Copy::of(path)?;
    let mut query = copy.connection().prepare(
        "SELECT b.id, b.type, b.parent, b.position, b.title, p.url, b.guid \
         FROM moz_bookmarks b LEFT JOIN moz_places p ON b.fk = p.id",
    )?;
    let rows = query.query_map([], |row| {
        Ok(Row {
            id: row.get(0)?,
            kind: row.get(1)?,
            parent: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
            position: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
            title: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            url: row.get(5)?,
            guid: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
        })
    })?;
    let mut children: HashMap<i64, Vec<Row>> = HashMap::new();
    let mut roots: HashMap<String, i64> = HashMap::new();
    for row in rows {
        let row = row?;
        if ROOTS.iter().any(|(guid, _)| *guid == row.guid) {
            roots.insert(row.guid.clone(), row.id);
        }
        children.entry(row.parent).or_default().push(row);
    }
    for rows in children.values_mut() {
        rows.sort_by_key(|row| row.position);
    }
    Ok(ROOTS
        .iter()
        .filter_map(|(guid, name)| {
            let id = *roots.get(*guid)?;
            let entries = trees_under(id, &mut children, 0);
            (!entries.is_empty()).then(|| PinnedTree::Folder {
                name: name.to_string(),
                entries,
            })
        })
        .collect())
}

/// How deep folders are followed: a tree that loops is cut there.
const DEEPEST: usize = 32;

fn trees_under(id: i64, children: &mut HashMap<i64, Vec<Row>>, depth: usize) -> Vec<PinnedTree> {
    if depth > DEEPEST {
        return Vec::new();
    }
    let rows = children.remove(&id).unwrap_or_default();
    rows.into_iter()
        .filter_map(|row| match row.kind {
            BOOKMARK => {
                let url = row.url.filter(|url| is_kept(url))?;
                Some(PinnedTree::Tab {
                    url,
                    title: row.title,
                })
            }
            FOLDER => Some(PinnedTree::Folder {
                name: row.title,
                entries: trees_under(row.id, children, depth + 1),
            }),
            _ => None,
        })
        .collect()
}

/// The pages of `places.sqlite`, the last visited first.
pub(super) fn history(path: &Path) -> Result<Vec<Visited>> {
    let copy = Copy::of(path)?;
    let mut query = copy.connection().prepare(
        "SELECT url, title, visit_count, last_visit_date FROM moz_places \
         WHERE last_visit_date IS NOT NULL AND hidden = 0 \
         ORDER BY last_visit_date DESC LIMIT ?1",
    )?;
    let rows = query.query_map([PAGES_TAKEN as i64], |row| {
        let visits: i64 = row.get(2)?;
        let last: i64 = row.get(3)?;
        Ok(Visited {
            url: row.get(0)?,
            title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
            visits: u32::try_from(visits).unwrap_or(u32::MAX),
            // Microseconds since 1970.
            last_visit: u64::try_from(last / 1_000_000).unwrap_or(0),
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

    /// A tiny `places.sqlite`: the tables and columns read, as Firefox has
    /// them, with a few pages and bookmarks.
    fn places(dir: &Path) -> (std::path::PathBuf, rusqlite::Connection) {
        let path = dir.join("places.sqlite");
        let db = rusqlite::Connection::open(&path).expect("a database");
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url LONGVARCHAR, title LONGVARCHAR,
               visit_count INTEGER DEFAULT 0, hidden INTEGER DEFAULT 0 NOT NULL,
               last_visit_date INTEGER);
             CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER DEFAULT NULL,
               parent INTEGER, position INTEGER, title LONGVARCHAR, guid TEXT);
             INSERT INTO moz_places VALUES (1, 'https://docs.example/', 'Docs', 4, 0, 1700000000000000);
             INSERT INTO moz_places VALUES (2, 'https://news.example/', 'News', 9, 0, 1750000000000000);
             INSERT INTO moz_places VALUES (3, 'https://never.example/', 'Never', 0, 0, NULL);
             INSERT INTO moz_places VALUES (4, 'place:sort=8', NULL, 0, 1, NULL);
             INSERT INTO moz_bookmarks VALUES (1, 2, NULL, 0, 0, '', 'root________');
             INSERT INTO moz_bookmarks VALUES (2, 2, NULL, 1, 0, 'menu', 'menu________');
             INSERT INTO moz_bookmarks VALUES (3, 2, NULL, 1, 1, 'toolbar', 'toolbar_____');
             INSERT INTO moz_bookmarks VALUES (4, 2, NULL, 1, 2, 'tags', 'tags________');
             INSERT INTO moz_bookmarks VALUES (5, 2, NULL, 1, 3, 'unfiled', 'unfiled_____');
             INSERT INTO moz_bookmarks VALUES (10, 1, 2, 3, 1, 'News on the bar', 'b1');
             INSERT INTO moz_bookmarks VALUES (11, 2, NULL, 3, 0, 'Work', 'f1');
             INSERT INTO moz_bookmarks VALUES (12, 1, 1, 11, 0, 'Docs', 'b2');
             INSERT INTO moz_bookmarks VALUES (13, 3, NULL, 3, 2, NULL, 's1');
             INSERT INTO moz_bookmarks VALUES (14, 1, 3, 5, 0, 'Never seen', 'b3');
             INSERT INTO moz_bookmarks VALUES (15, 1, 4, 3, 3, 'Smart folder', 'b4');
             INSERT INTO moz_bookmarks VALUES (16, 2, NULL, 4, 0, 'a-tag', 't1');",
        )
        .expect("the tables");
        // Kept open, as Firefox keeps it: what is not yet written into the
        // database is in its journal, which is read with it.
        (path, db)
    }

    #[test]
    fn the_bookmarks_come_by_root_in_their_folders_and_order() {
        let dir = tempfile::tempdir().expect("a folder");
        let (path, _open) = places(dir.path());
        let roots = bookmarks(&path).expect("the bookmarks read");
        let tab = |url: &str, title: &str| PinnedTree::Tab {
            url: url.into(),
            title: title.into(),
        };
        assert_eq!(
            roots,
            [
                PinnedTree::Folder {
                    name: "Bookmarks toolbar".into(),
                    entries: vec![
                        PinnedTree::Folder {
                            name: "Work".into(),
                            entries: vec![tab("https://docs.example/", "Docs")],
                        },
                        tab("https://news.example/", "News on the bar"),
                    ],
                },
                PinnedTree::Folder {
                    name: "Other bookmarks".into(),
                    entries: vec![tab("https://never.example/", "Never seen")],
                },
            ]
        );
    }

    #[test]
    fn the_history_has_the_pages_visited_the_last_first() {
        let dir = tempfile::tempdir().expect("a folder");
        let (path, _open) = places(dir.path());
        let pages = history(&path).expect("the history reads");
        let urls: Vec<&str> = pages.iter().map(|page| page.url.as_str()).collect();
        assert_eq!(urls, ["https://news.example/", "https://docs.example/"]);
        assert_eq!(pages[0].visits, 9);
        assert_eq!(pages[0].last_visit, 1_750_000_000);
    }
}
