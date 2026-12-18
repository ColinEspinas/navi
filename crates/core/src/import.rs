//! What the user brings from another browser installed: Arc's spaces and
//! pinned tabs, the bookmarks of the browsers made on Chromium and of
//! Firefox, their history, and the addresses they fill forms with.
//!
//! A bookmark becomes a pinned tab, asleep until it is gone to, in a folder
//! named for where the other browser kept it. Passwords, cards and cookies
//! are never read here: the logins have a path of their own, from a file
//! the user exports, and the other two are encrypted with keys only that
//! browser may use.
//!
//! [`detect`] finds the browsers and their profiles under the folders the
//! system keeps programs' data in, given as [`Roots`]; [`read`] reads what
//! one profile has. Their databases are read from a copy, as the browser
//! may have them open. Nothing is written to them.

mod arc;
mod chromium;
mod chromium_addresses;
mod detect;
mod firefox;
mod firefox_addresses;
mod sqlite;

use crate::{
    SpaceColor, SpaceIcon,
    autofill::Address,
    history::{History, Visited},
    session::{PinnedTree, Session, SpaceId},
};
use anyhow::Result;
pub use detect::{Roots, detect};
use std::path::PathBuf;

/// A browser something can be imported from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Browser {
    Arc,
    Chrome,
    Edge,
    Brave,
    Vivaldi,
    Helium,
    Opera,
    Chromium,
    Firefox,
    Zen,
}

impl Browser {
    pub fn name(self) -> &'static str {
        match self {
            Browser::Arc => "Arc",
            Browser::Chrome => "Chrome",
            Browser::Edge => "Edge",
            Browser::Brave => "Brave",
            Browser::Vivaldi => "Vivaldi",
            Browser::Helium => "Helium",
            Browser::Opera => "Opera",
            Browser::Chromium => "Chromium",
            Browser::Firefox => "Firefox",
            Browser::Zen => "Zen",
        }
    }

    fn engine(self) -> Engine {
        match self {
            Browser::Arc => Engine::Arc,
            Browser::Firefox | Browser::Zen => Engine::Firefox,
            _ => Engine::Chromium,
        }
    }
}

/// How a browser keeps what is imported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Engine {
    /// Its sidebar in a file of its own, its history as Chromium has it.
    Arc,
    /// `Bookmarks`, a JSON file, and `History`, a database, in each profile.
    Chromium,
    /// `places.sqlite`, which holds both, in each profile.
    Firefox,
}

/// One profile of a browser: the folder it keeps its user's data in.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub browser: Browser,
    /// What the browser calls it.
    pub name: String,
    pub dir: PathBuf,
    /// Arc's sidebar, which is the whole browser's.
    sidebar: Option<PathBuf>,
}

impl Profile {
    /// What this profile has to import.
    pub fn offers(&self) -> Bring {
        let has = |name: &str| self.dir.join(name).is_file();
        match self.browser.engine() {
            Engine::Arc => Bring {
                spaces: self.sidebar.as_ref().is_some_and(|file| file.is_file()),
                bookmarks: false,
                history: has("History"),
                addresses: has("Web Data"),
            },
            Engine::Chromium => Bring {
                spaces: false,
                bookmarks: has("Bookmarks"),
                history: has("History"),
                addresses: has("Web Data"),
            },
            Engine::Firefox => Bring {
                spaces: false,
                bookmarks: has("places.sqlite"),
                history: has("places.sqlite"),
                addresses: has("autofill-profiles.json"),
            },
        }
    }

    /// The name to show for it: the browser's, and the profile's when the
    /// browser has more than its first.
    pub fn label(&self) -> String {
        match self.name.as_str() {
            "" => self.browser.name().to_string(),
            name => format!("{} – {name}", self.browser.name()),
        }
    }
}

/// What to bring, or what there is to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Bring {
    /// Arc's spaces, with their pinned tabs and folders, and its favorites.
    pub spaces: bool,
    pub bookmarks: bool,
    pub history: bool,
    /// The addresses it fills forms with.
    pub addresses: bool,
}

impl Bring {
    pub fn any(self) -> bool {
        self.spaces || self.bookmarks || self.history || self.addresses
    }

    /// What of `self` `other` has too.
    pub fn and(self, other: Bring) -> Bring {
        Bring {
            spaces: self.spaces && other.spaces,
            bookmarks: self.bookmarks && other.bookmarks,
            history: self.history && other.history,
            addresses: self.addresses && other.addresses,
        }
    }
}

/// A space of the other browser, as it comes.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportedSpace {
    pub name: String,
    /// None when nothing comes near what the other browser had.
    pub icon: Option<SpaceIcon>,
    pub color: Option<SpaceColor>,
    pub pinned: Vec<PinnedTree>,
}

/// What was read of a profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Imported {
    pub spaces: Vec<ImportedSpace>,
    /// Arc's favorites, which are of no space.
    pub favorites: Vec<PinnedTree>,
    /// A folder for each place the browser keeps bookmarks in.
    pub bookmarks: Vec<PinnedTree>,
    pub history: Vec<Visited>,
    /// The addresses, the one used last first: the browser adds them to
    /// those it fills forms with, as [`take_in`] does not.
    pub addresses: Vec<Address>,
}

/// What an import added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    pub spaces: usize,
    pub favorites: usize,
    pub tabs: usize,
    pub pages: usize,
    pub addresses: usize,
}

impl Counts {
    /// The few words that tell the user what came.
    pub fn told(self) -> String {
        let plural = |count: usize, one: &str, many: &str| match count {
            1 => format!("1 {one}"),
            count => format!("{count} {many}"),
        };
        let mut parts = Vec::new();
        if self.spaces > 0 {
            parts.push(plural(self.spaces, "space", "spaces"));
        }
        if self.favorites > 0 {
            parts.push(plural(self.favorites, "favorite", "favorites"));
        }
        if self.tabs > 0 {
            parts.push(plural(self.tabs, "pinned tab", "pinned tabs"));
        }
        if self.pages > 0 {
            parts.push(plural(self.pages, "page of history", "pages of history"));
        }
        if self.addresses > 0 {
            parts.push(plural(self.addresses, "address", "addresses"));
        }
        match parts.as_slice() {
            [] => "Nothing to import".to_string(),
            [one] => format!("Imported {one}"),
            [first @ .., last] => format!("Imported {} and {last}", first.join(", ")),
        }
    }
}

/// Reads what `bring` asks for of `profile`, of what it has.
pub fn read(profile: &Profile, bring: Bring) -> Result<Imported> {
    let bring = bring.and(profile.offers());
    let mut imported = Imported::default();
    match profile.browser.engine() {
        Engine::Arc => {
            if bring.spaces
                && let Some(sidebar) = &profile.sidebar
            {
                let sidebar = arc::read(&std::fs::read_to_string(sidebar)?)?;
                imported.spaces = sidebar.spaces;
                imported.favorites = sidebar.favorites;
            }
            if bring.history {
                imported.history = chromium::history(&profile.dir.join("History"))?;
            }
            if bring.addresses {
                imported.addresses = chromium_addresses::addresses(&profile.dir.join("Web Data"))?;
            }
        }
        Engine::Chromium => {
            if bring.bookmarks {
                let file = std::fs::read_to_string(profile.dir.join("Bookmarks"))?;
                imported.bookmarks = chromium::bookmarks(&file)?;
            }
            if bring.history {
                imported.history = chromium::history(&profile.dir.join("History"))?;
            }
            if bring.addresses {
                imported.addresses = chromium_addresses::addresses(&profile.dir.join("Web Data"))?;
            }
        }
        Engine::Firefox => {
            let places = profile.dir.join("places.sqlite");
            if bring.bookmarks {
                imported.bookmarks = firefox::bookmarks(&places)?;
            }
            if bring.history {
                imported.history = firefox::history(&places)?;
            }
            if bring.addresses {
                let file = std::fs::read_to_string(profile.dir.join("autofill-profiles.json"))?;
                imported.addresses = firefox_addresses::addresses(&file)?;
            }
        }
    }
    Ok(imported)
}

/// The addresses of the tabs `trees` hold, each with its title, in order:
/// what the folders they are in say is let go.
fn addresses_in(trees: Vec<PinnedTree>, into: &mut Vec<(String, String)>) {
    for tree in trees {
        match tree {
            PinnedTree::Tab { url, title } => into.push((url, title)),
            PinnedTree::Folder { entries, .. } => addresses_in(entries, into),
        }
    }
}

/// Adds what was imported to `session` and `history`. Each space imported
/// is a new space; the favorites are favorites, after those the session
/// has, an address it has one at already left out; bookmarks go to the end
/// of the pinned tabs of `into`, a folder for each place they were kept in.
pub fn take_in(
    imported: Imported,
    session: &mut Session,
    into: SpaceId,
    history: &mut History,
    now: u64,
) -> Counts {
    let mut counts = Counts::default();
    for space in imported.spaces {
        let icon = space.icon.unwrap_or_else(|| session.icon_for_new_space());
        let Some(id) = session.add_space(space.name, icon, space.color) else {
            break;
        };
        counts.spaces += 1;
        counts.tabs += session.pin_trees(id, space.pinned);
    }
    let mut favorites = Vec::new();
    addresses_in(imported.favorites, &mut favorites);
    counts.favorites += session.add_favorite_addresses(favorites);
    counts.tabs += session.pin_trees(into, imported.bookmarks);
    counts.pages = history.take_in(imported.history, now);
    counts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Placement;

    fn tab(url: &str) -> PinnedTree {
        PinnedTree::Tab {
            url: url.into(),
            title: String::new(),
        }
    }

    #[test]
    fn what_was_read_goes_into_new_spaces_and_the_space_chosen() {
        let mut session = Session::new();
        session.open("https://kept.example/", Placement::End, true);
        let into = session.shown_space_id();
        let mut history = History::new();
        let imported = Imported {
            spaces: vec![ImportedSpace {
                name: "Work".into(),
                icon: Some(SpaceIcon::Code),
                color: Some(SpaceColor::Blue),
                pinned: vec![tab("https://a.example/")],
            }],
            favorites: vec![tab("https://fav.example/")],
            bookmarks: vec![PinnedTree::Folder {
                name: "Bookmarks bar".into(),
                entries: vec![tab("https://b.example/"), tab("https://c.example/")],
            }],
            history: vec![Visited {
                url: "https://seen.example/".into(),
                title: "Seen".into(),
                visits: 3,
                last_visit: 100,
            }],
            addresses: Vec::new(),
        };
        let counts = take_in(imported, &mut session, into, &mut history, 200);
        assert_eq!(
            counts,
            Counts {
                spaces: 1,
                favorites: 1,
                tabs: 3,
                pages: 1,
                addresses: 0,
            }
        );
        assert_eq!(session.spaces().len(), 2);
        let work = &session.spaces()[1];
        assert_eq!((work.name(), work.icon()), ("Work", SpaceIcon::Code));
        let urls: Vec<&str> = work.tabs().iter().map(|tab| tab.url()).collect();
        assert_eq!(urls, ["https://a.example/"]);
        // Arc's favorites are favorites, of every space.
        let favorites: Vec<&str> = session.favorites().iter().map(|tab| tab.url()).collect();
        assert_eq!(favorites, ["https://fav.example/"]);
        assert!(!session.favorites()[0].is_awake());
        // The space shown has its tab still, after the bookmarks.
        assert_eq!(session.tabs().len(), 3);
        assert_eq!(session.tabs()[2].url(), "https://kept.example/");
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn favorites_imported_again_are_not_doubled_and_folders_of_them_are_let_go() {
        let mut session = Session::new();
        let into = session.shown_space_id();
        let mut history = History::new();
        let imported = || Imported {
            favorites: vec![
                tab("https://fav.example/"),
                PinnedTree::Folder {
                    name: "Inside".into(),
                    entries: vec![tab("https://inside.example/")],
                },
            ],
            ..Imported::default()
        };
        let first = take_in(imported(), &mut session, into, &mut history, 0);
        assert_eq!(first.favorites, 2);
        let again = take_in(imported(), &mut session, into, &mut history, 0);
        assert_eq!(again.favorites, 0);
        let favorites: Vec<&str> = session.favorites().iter().map(|tab| tab.url()).collect();
        assert_eq!(
            favorites,
            ["https://fav.example/", "https://inside.example/"]
        );
        // No folder was made for them.
        assert!(session.pinned_rows().is_empty());
    }

    #[test]
    fn the_counts_say_what_came_in_few_words() {
        let counts = |spaces, tabs, pages| Counts {
            spaces,
            favorites: 0,
            tabs,
            pages,
            addresses: 0,
        };
        assert_eq!(counts(0, 0, 0).told(), "Nothing to import");
        assert_eq!(counts(0, 1, 0).told(), "Imported 1 pinned tab");
        assert_eq!(
            counts(2, 40, 0).told(),
            "Imported 2 spaces and 40 pinned tabs"
        );
        assert_eq!(
            counts(1, 3, 120).told(),
            "Imported 1 space, 3 pinned tabs and 120 pages of history"
        );
        let with_favorites = Counts {
            favorites: 4,
            ..counts(1, 3, 0)
        };
        assert_eq!(
            with_favorites.told(),
            "Imported 1 space, 4 favorites and 3 pinned tabs"
        );
    }
}
