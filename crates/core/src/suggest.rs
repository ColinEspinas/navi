//! The rows the command bar offers for what is typed.

use crate::{
    BuiltIn, Command, History, Session, Tab, TabId,
    address::{self, Destination, Search, SearchEngine},
    closed_window::ClosedWindow,
    history::Timestamp,
    mod_commands::PaletteEntry,
    settings_sections::{self, Place},
};
use std::sync::Arc;

/// How many open tabs are offered at most, so that they never crowd out the rest.
const TABS_OFFERED: usize = 3;
/// How many open tabs are offered at most for the pane of a split before
/// anything is typed: a screenful of the bar.
const TABS_OFFERED_FOR_PANE: usize = 6;
/// How many commands are offered among the places to go.
const COMMANDS_OFFERED: usize = 2;
/// A command is offered among the places to go once this much of its name is typed.
const COMMAND_QUERY_LENGTH: usize = 2;
/// How many places of the settings are offered among the places to go,
/// after the commands, once as much is typed as for a command.
const SETTINGS_OFFERED: usize = 2;
/// How many of the tabs and the window closed are offered at most, the
/// last closed first: a few, as a browser's "Recently closed" lists.
const CLOSED_OFFERED: usize = 3;

/// What suggestions are made from.
pub struct Sources<'a> {
    pub session: &'a Session,
    pub history: &'a History,
    /// The sites that can be searched, and the one a search without a bang
    /// goes to.
    pub search: &'a Search,
    pub now: Timestamp,
    /// The rows the mods add to the command bar: their commands, and the
    /// entries of their palettes.
    pub palette: &'a [PaletteEntry],
    /// The normal windows closed while the browser ran, the last closed
    /// first: offered among what was closed, to reopen whole.
    pub closed_windows: &'a [&'a ClosedWindow],
    /// The tabs of the other windows of the window's kind, their own:
    /// offered after the window's, going to one brings its window forward.
    pub elsewhere: &'a [&'a Tab],
    /// The new tab of a split the bar is open in, for the user to say what
    /// goes in its pane: the open tabs offered are those that may go there
    /// (see [`Session::tabs_for_pane`]), and choosing one puts it there.
    pub filling: Option<TabId>,
    /// The site whose name the field completes the text to, if it does: see
    /// [`completion`]. It is then what Enter goes to, before what the text
    /// alone says.
    pub completion: Option<&'a Completion>,
}

/// A site whose name what is typed begins, and that the user goes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Completion {
    /// What is left to type of the name.
    pub rest: String,
    /// The first page of the site.
    pub url: String,
}

/// The name of a site of the history that `input` begins: `gi` is completed
/// to `github.com` for who goes there. Its `www.` and its scheme may be typed
/// or not. `None` for anything else: past its name, where to go on a site is
/// for the rows to offer.
pub fn completion(input: &str, history: &History, now: Timestamp) -> Option<Completion> {
    let typed = input.trim_start().to_lowercase();
    let (scheme, name) = match typed.split_once("://") {
        Some((scheme, name)) => (Some(scheme), name),
        None => (None, typed.as_str()),
    };
    let name = name.strip_prefix("www.").unwrap_or(name);
    let page = &history.site_starting(name, scheme, now)?.url;
    Some(Completion {
        rest: address::site_of(page).get(name.len()..)?.to_string(),
        url: address::home_of(page)?,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Suggestion {
    /// Go where the typed text leads. Always the first row when text is typed,
    /// so that Enter does what the text says: the text as the field completes
    /// it, when it does, and then as it was typed.
    Go(Destination),
    /// Switch to a tab that is already open: in another window, which
    /// comes forward on it, when `elsewhere`.
    SwitchToTab {
        tab: TabId,
        title: String,
        url: String,
        elsewhere: bool,
    },
    /// Put a tab that is already open in the pane of a split the bar is
    /// open in: see [`Sources::filling`].
    PutInSplit {
        tab: TabId,
        title: String,
        url: String,
    },
    /// Go back to a page visited before.
    Visited { title: String, url: String },
    /// Run a command.
    Run(Command),
    /// Run what a row a mod adds runs: one of its commands, or an entry of
    /// its palette.
    Entry(PaletteEntry),
    /// Open the settings on a section, at the card of a setting.
    Setting(&'static Place),
    /// Reopen what was closed: a tab of the window, or a window.
    Reopen(Closed),
    /// Search with the image in the bar on this engine, and with these
    /// words when it takes some.
    SearchImage {
        engine: Arc<SearchEngine>,
        words: String,
    },
}

/// What the command bar offers while it has an image.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WithImage {
    /// A search with it on each engine that takes it, the one Enter should
    /// go to first.
    pub rows: Vec<Suggestion>,
    /// Said over the rows when the engine that would have been searched
    /// does not take it: the user picks another, and nothing is sent to one
    /// they did not see.
    pub cannot: Option<String>,
}

/// The searches to offer with an image in the bar, for the words typed
/// beside it: on the engine a bang names, or the one images are searched
/// on, then on the others that take it. `on_the_web` says whether the image
/// has an address a site could fetch it at.
pub fn with_image(input: &str, search: &Search, on_the_web: bool) -> WithImage {
    let (named, words) = address::without_bang(input, search);
    let wanted = named.unwrap_or_else(|| {
        search
            .chosen_for_images()
            .unwrap_or_else(|| search.chosen())
            .clone()
    });
    let mut taking = search.taking_image(on_the_web);
    let cannot = match taking.iter().position(|engine| *engine == wanted) {
        Some(at) => {
            let first = taking.remove(at);
            taking.insert(0, first);
            None
        }
        None if taking.is_empty() => {
            Some("None of your search engines can search with this image.".to_string())
        }
        None => {
            let name = &wanted.name;
            let why = if wanted.images().is_some() {
                format!("{name} only searches images that are on the web.")
            } else {
                format!("{name} can't search by image.")
            };
            Some(format!("{why} Pick an engine for this search."))
        }
    };
    let rows = taking
        .into_iter()
        .map(|engine| Suggestion::SearchImage {
            engine,
            words: words.clone(),
        })
        .collect();
    WithImage { rows, cannot }
}

/// Something closed that the command bar offers to reopen.
#[derive(Clone, Debug, PartialEq)]
pub enum Closed {
    /// A tab of the window, closed `back` tabs before the last one: see
    /// [`Session::reopen_closed_at`].
    Tab {
        back: usize,
        title: String,
        url: String,
    },
    /// A normal window closed `back` windows before the last one, while
    /// another stayed open: "Window · 3 tabs", with the names of its
    /// spaces.
    Window {
        back: usize,
        label: String,
        spaces: String,
    },
}

/// The places to go for `input`, at most `limit` of them, best first. A
/// command whose name is being typed is offered among them.
pub fn suggestions(input: &str, sources: &Sources, limit: usize) -> Vec<Suggestion> {
    let Sources {
        session,
        history,
        search,
        now,
        palette,
        closed_windows,
        elsewhere,
        filling,
        completion,
    } = *sources;
    let query = input.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut offered_urls: Vec<String> = Vec::new();

    if let Some(completion) = completion {
        offered_urls.push(completion.url.clone());
        rows.push(Suggestion::Go(Destination::Address(completion.url.clone())));
    }
    if let Some(destination) = address::resolve(input, search) {
        if let Destination::Address(url) = &destination {
            offered_urls.push(url.clone());
        }
        rows.push(Suggestion::Go(destination));
    }

    if let Some(blank) = filling {
        // The tabs that may go in the pane, all of them before anything is
        // typed: they are what the user most likely wants there.
        let offered = if query.is_empty() {
            TABS_OFFERED_FOR_PANE
        } else {
            TABS_OFFERED
        };
        let matching_tabs = session
            .tabs_for_pane(blank)
            .into_iter()
            .filter_map(|tab| session.tab(tab))
            .filter(|tab| answers(tab, &query))
            .take(offered);
        for tab in matching_tabs {
            offered_urls.push(tab.url().to_string());
            rows.push(Suggestion::PutInSplit {
                tab: tab.id(),
                title: tab.label().to_string(),
                url: tab.url().to_string(),
            });
        }
    } else if !query.is_empty() {
        // The tabs of every space: going to one in another space shows it.
        // Then those of the other windows.
        let here = session
            .all_tabs()
            .filter(|tab| Some(tab.id()) != session.active_id())
            .map(|tab| (tab, false));
        let others = elsewhere.iter().map(|tab| (*tab, true));
        let matching_tabs = here
            .chain(others)
            // A new tab page is nowhere to go back to.
            .filter(|(tab, _)| tab.built_in() != Some(BuiltIn::NewTab))
            .filter(|(tab, _)| answers(tab, &query))
            .take(TABS_OFFERED);
        for (tab, elsewhere) in matching_tabs {
            offered_urls.push(tab.url().to_string());
            rows.push(Suggestion::SwitchToTab {
                tab: tab.id(),
                title: tab.label().to_string(),
                url: tab.url().to_string(),
                elsewhere,
            });
        }
    }

    for closed in closed(&query, session, closed_windows) {
        if let Closed::Tab { url, .. } = &closed {
            offered_urls.push(url.clone());
        }
        rows.push(Suggestion::Reopen(closed));
    }

    if query.chars().count() >= COMMAND_QUERY_LENGTH {
        rows.extend(commands(&query, palette, COMMANDS_OFFERED));
        rows.extend(settings(&query, SETTINGS_OFFERED));
    }

    for visited in history.matching(&query, now, limit) {
        if rows.len() >= limit {
            break;
        }
        if offered_urls.iter().any(|url| same_page(url, &visited.url)) {
            continue;
        }
        rows.push(Suggestion::Visited {
            title: visited.title.clone(),
            url: visited.url.clone(),
        });
    }
    rows.truncate(limit);
    rows
}

/// Whether an open tab answers `query`: by the name the user gave it, its
/// title or its address. Every tab answers nothing typed.
fn answers(tab: &Tab, query: &str) -> bool {
    tab.label().to_lowercase().contains(query)
        || tab.title().to_lowercase().contains(query)
        || address::display(tab.url()).to_lowercase().contains(query)
}

/// What was closed that `query` names, the windows first, then the
/// window's own tabs, the last closed first: up to a few of them, all
/// named when nothing is typed. A tab is named by its name, its title or
/// its address; a window by "window" or the names of its spaces. A
/// private window keeps none of its closed tabs, so none is ever offered,
/// there or elsewhere.
fn closed(query: &str, session: &Session, windows: &[&ClosedWindow]) -> Vec<Closed> {
    let windows = windows
        .iter()
        .enumerate()
        .filter(|(_, window)| names(&format!("{} {}", window.label(), window.spaces()), query))
        .map(|(back, window)| Closed::Window {
            back,
            label: window.label(),
            spaces: window.spaces(),
        });
    let tabs = session
        .recently_closed(usize::MAX)
        .into_iter()
        .filter(|tab| {
            tab.label().to_lowercase().contains(query)
                || tab.title.to_lowercase().contains(query)
                || address::display(&tab.url).to_lowercase().contains(query)
        })
        .map(|tab| Closed::Tab {
            back: tab.back,
            title: tab.label().to_string(),
            url: tab.url,
        });
    windows.chain(tabs).take(CLOSED_OFFERED).collect()
}

/// The commands whose name answers `input`, in the order they are listed, at
/// most `limit` of them: all of them when nothing is typed. The browser's
/// come first, then the rows of `palette`, which the mods add. These are
/// the rows of the command palette.
pub fn commands(input: &str, palette: &[PaletteEntry], limit: usize) -> Vec<Suggestion> {
    let query = input.trim().to_lowercase();
    let browser = Command::LISTED
        .iter()
        // The palette does not offer to open itself.
        .filter(|command| **command != Command::ShowCommands)
        .filter(|command| command.is_offered())
        .filter(|command| names(command.label(), &query))
        .map(|command| Suggestion::Run(*command));
    let mods = palette
        .iter()
        .filter(|entry| entry.answers(&query))
        .map(|entry| Suggestion::Entry(entry.clone()));
    browser.chain(mods).take(limit).collect()
}

/// The sections and the settings of the settings page that `input` names,
/// at most `limit` of them: see [`settings_sections::find`]. None when
/// nothing is typed.
pub fn settings(input: &str, limit: usize) -> Vec<Suggestion> {
    settings_sections::find(input, limit)
        .into_iter()
        .map(Suggestion::Setting)
        .collect()
}

/// Whether every word typed starts a word of `label`.
fn names(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    query
        .split_whitespace()
        .all(|typed| label.split_whitespace().any(|word| word.starts_with(typed)))
}

/// Whether two URLs show the same page to the user, whatever their scheme
/// and trailing slash.
fn same_page(a: &str, b: &str) -> bool {
    address::display(a) == address::display(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Placement;

    const NOW: Timestamp = 1_000_000;

    fn history(urls: &[&str]) -> History {
        let mut history = History::new();
        for url in urls {
            history.record_visit(url, NOW);
        }
        history
    }

    fn suggestions(
        input: &str,
        session: &Session,
        history: &History,
        now: Timestamp,
        limit: usize,
    ) -> Vec<Suggestion> {
        let sources = Sources {
            session,
            history,
            search: &crate::mods::Mods::shipped().search("ddg"),
            now,
            palette: &[],
            closed_windows: &[],
            elsewhere: &[],
            filling: None,
            completion: None,
        };
        super::suggestions(input, &sources, limit)
    }

    fn kinds(rows: &[Suggestion]) -> Vec<&'static str> {
        rows.iter()
            .map(|row| match row {
                Suggestion::Go(Destination::Address(_)) => "address",
                Suggestion::Go(Destination::Search { .. }) => "search",
                Suggestion::SwitchToTab { .. } => "tab",
                Suggestion::PutInSplit { .. } => "tab for the split",
                Suggestion::Visited { .. } => "visited",
                Suggestion::Run(_) | Suggestion::Entry(_) => "command",
                Suggestion::SearchImage { .. } => "image",
                Suggestion::Setting(_) => "setting",
                Suggestion::Reopen(Closed::Tab { .. }) => "closed tab",
                Suggestion::Reopen(Closed::Window { .. }) => "closed window",
            })
            .collect()
    }

    /// A session whose tabs on `urls` were opened, then closed in their
    /// order, and that is left on one more tab.
    fn closed(urls: &[&str]) -> Session {
        let mut session = Session::new();
        for url in urls {
            let tab = session.open(*url, Placement::End, true);
            session.close(tab);
        }
        session.open("https://kept.example/", Placement::End, true);
        session
    }

    #[test]
    fn nothing_typed_offers_a_few_closed_tabs_before_the_visited_pages() {
        let session = closed(&[
            "https://a.example/",
            "https://b.example/",
            "https://c.example/",
            "https://d.example/",
        ]);
        // A page offered to reopen is not offered again as visited.
        let history = history(&["https://visited.example/", "https://d.example/"]);
        let rows = suggestions("", &session, &history, NOW, 8);
        assert_eq!(
            kinds(&rows),
            ["closed tab", "closed tab", "closed tab", "visited"]
        );
        // The last closed first, each with how far back it was closed.
        let closed: Vec<(usize, &str)> = rows
            .iter()
            .filter_map(|row| match row {
                Suggestion::Reopen(Closed::Tab { back, url, .. }) => Some((*back, url.as_str())),
                _ => None,
            })
            .collect();
        assert_eq!(
            closed,
            [
                (0, "https://d.example/"),
                (1, "https://c.example/"),
                (2, "https://b.example/")
            ]
        );
    }

    #[test]
    fn a_closed_tab_is_offered_when_named_and_not_again_as_visited() {
        let session = closed(&["https://docs.example/guide", "https://news.example/"]);
        let history = history(&["https://docs.example/guide"]);
        let rows = suggestions("docs", &session, &history, NOW, 8);
        assert_eq!(kinds(&rows), ["search", "closed tab"]);
        assert!(matches!(
            &rows[1],
            Suggestion::Reopen(Closed::Tab { back: 1, url, .. }) if url == "https://docs.example/guide"
        ));
        let rows = suggestions("nothing like it", &session, &history, NOW, 8);
        assert_eq!(kinds(&rows), ["search"]);
    }

    #[test]
    fn a_closed_window_comes_first_and_is_named_by_its_spaces() {
        let mut main = Session::new();
        main.open("https://a.example/", Placement::End, true);
        let window = ClosedWindow::of(&main, None, 1_000).expect("kept");
        // From a private window, which keeps no closed tab of its own.
        let mut private = Session::private(crate::TabIds::new());
        let tab = private.open("https://secret.example/", Placement::End, true);
        private.close(tab);
        private.open("https://other.example/", Placement::End, true);
        let offered = |input: &str| {
            let sources = Sources {
                session: &private,
                history: &History::new(),
                search: &crate::mods::Mods::shipped().search("ddg"),
                now: NOW,
                palette: &[],
                closed_windows: &[&window],
                elsewhere: &[],
                filling: None,
                completion: None,
            };
            super::suggestions(input, &sources, 8)
        };
        assert_eq!(
            offered(""),
            [Suggestion::Reopen(Closed::Window {
                back: 0,
                label: "Window · 1 tab".into(),
                spaces: "Space 1".into()
            })]
        );
        // After where the text leads, before the commands it names.
        assert_eq!(kinds(&offered("space 1"))[..2], ["search", "closed window"]);
        assert_eq!(kinds(&offered("wind"))[..2], ["search", "closed window"]);
        assert_eq!(kinds(&offered("secret")), ["search"]);
    }

    #[test]
    fn a_setting_being_named_is_offered_after_the_commands() {
        use crate::settings_sections::Section;
        let rows = suggestions("shortcuts", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search", "setting"]);
        assert!(matches!(
            rows[1],
            Suggestion::Setting(place) if place.section == Section::Shortcuts && place.card.is_none()
        ));
        let rows = suggestions("privacy", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search", "command", "setting"]);
        let rows = suggestions("theme", &Session::new(), &History::new(), NOW, 8);
        assert!(matches!(
            rows[1],
            Suggestion::Setting(place) if place.card == Some("Appearance")
        ));
        // Too little typed to mean a setting.
        let rows = suggestions("t", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search"]);
        assert!(settings("", usize::MAX).is_empty());
    }

    #[test]
    fn the_first_row_does_what_the_text_says() {
        let rows = suggestions("rust book", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search"]);
        let rows = suggestions("example.com", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(
            rows,
            [Suggestion::Go(Destination::Address(
                "https://example.com".into()
            ))]
        );
    }

    /// A history of sites gone to this many times each.
    fn gone_to(sites: &[(&str, u32)]) -> History {
        let mut history = History::new();
        for (url, times) in sites {
            for _ in 0..*times {
                history.record_visit(url, NOW);
            }
        }
        history
    }

    fn completed(input: &str, history: &History) -> Option<(String, String)> {
        completion(input, history, NOW).map(|completion| (completion.rest, completion.url))
    }

    fn to(rest: &str, url: &str) -> Option<(String, String)> {
        Some((rest.to_string(), url.to_string()))
    }

    #[test]
    fn the_start_of_a_site_s_name_is_completed() {
        let history = gone_to(&[
            ("https://github.com/rust-lang/rust", 3),
            ("https://www.youtube.com/", 2),
            ("http://nas.local:8080/files", 2),
        ]);
        assert_eq!(
            completed("gi", &history),
            to("thub.com", "https://github.com/")
        );
        assert_eq!(
            completed("Gi", &history),
            to("thub.com", "https://github.com/")
        );
        // At the host that was gone to, its `www.` typed or not.
        let youtube = "https://www.youtube.com/";
        assert_eq!(completed("you", &history), to("tube.com", youtube));
        assert_eq!(completed("www.you", &history), to("tube.com", youtube));
        assert_eq!(
            completed("https://www.you", &history),
            to("tube.com", youtube)
        );
        assert_eq!(
            completed("nas", &history),
            to(".local:8080", "http://nas.local:8080/")
        );
        assert_eq!(completed("https://nas", &history), None);
    }

    #[test]
    fn what_begins_no_name_is_not_completed() {
        let history = gone_to(&[
            ("https://github.com/", 9),
            ("https://github.com.example/", 9),
            ("https://once.example/", 1),
        ]);
        for typed in [
            "",
            " ",
            "www.",
            "https://",
            "hub",
            "gi ",
            "gi thub",
            "!g gi",
            // A whole name is a place of its own.
            "github.com",
            "github.com/",
            // Come across once.
            "onc",
        ] {
            assert_eq!(completed(typed, &history), None, "{typed:?}");
        }
    }

    #[test]
    fn the_site_gone_to_most_is_the_one_completed_to() {
        // Over all its pages.
        let history = gone_to(&[
            ("https://gitlab.example/", 3),
            ("https://github.com/a", 2),
            ("https://github.com/b", 2),
            ("https://github.com/c", 2),
        ]);
        assert_eq!(
            completed("git", &history),
            to("hub.com", "https://github.com/")
        );
        assert_eq!(
            completed("gitl", &history),
            to("ab.example", "https://gitlab.example/")
        );
    }

    #[test]
    fn a_completed_text_goes_to_the_site_before_it_is_searched_for() {
        let history = gone_to(&[("https://github.com/", 2), ("https://github.com/a", 2)]);
        let completion = completion("gi", &history, NOW);
        let sources = Sources {
            session: &Session::new(),
            history: &history,
            search: &crate::mods::Mods::shipped().search("ddg"),
            now: NOW,
            palette: &[],
            closed_windows: &[],
            elsewhere: &[],
            filling: None,
            completion: completion.as_ref(),
        };
        let rows = super::suggestions("gi", &sources, 8);
        // The site is not offered a second time as a page visited.
        assert_eq!(kinds(&rows), ["address", "search", "visited"]);
        assert_eq!(
            rows[0],
            Suggestion::Go(Destination::Address("https://github.com/".into()))
        );
        // Not completed, as when the user took it back: the search is first.
        let rows = suggestions("gi", &Session::new(), &history, NOW, 8);
        assert_eq!(kinds(&rows)[0], "search");
    }

    #[test]
    fn an_open_tab_that_matches_is_offered_but_not_the_active_one() {
        let mut session = Session::new();
        session.open("https://docs.example/guide", Placement::End, true);
        session.open("https://docs.example/api", Placement::End, true);
        let rows = suggestions("docs", &session, &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search", "tab"]);
        assert!(matches!(
            &rows[1],
            Suggestion::SwitchToTab { url, .. } if url == "https://docs.example/guide"
        ));
    }

    #[test]
    fn a_tab_of_another_window_is_offered_after_the_windows_own() {
        let mut here = Session::new();
        here.open("https://docs.example/guide", Placement::End, true);
        here.open("https://other.example/", Placement::End, true);
        let mut there = Session::new();
        let api = there.open("https://docs.example/api", Placement::End, true);
        let elsewhere = [there.tab(api).expect("a tab")];
        let sources = Sources {
            session: &here,
            history: &History::new(),
            search: &crate::mods::Mods::shipped().search("ddg"),
            now: NOW,
            palette: &[],
            closed_windows: &[],
            elsewhere: &elsewhere,
            filling: None,
            completion: None,
        };
        let rows = super::suggestions("docs", &sources, 8);
        assert_eq!(kinds(&rows), ["search", "tab", "tab"]);
        assert!(matches!(
            &rows[1],
            Suggestion::SwitchToTab { elsewhere: false, url, .. } if url == "https://docs.example/guide"
        ));
        assert!(matches!(
            &rows[2],
            Suggestion::SwitchToTab { elsewhere: true, tab, .. } if *tab == api
        ));
    }

    #[test]
    fn visited_pages_follow_open_tabs() {
        let mut session = Session::new();
        session.open("https://docs.example/guide", Placement::End, true);
        session.open("https://other.example/", Placement::End, true);
        let history = history(&["https://docs.example/reference"]);
        let rows = suggestions("docs", &session, &history, NOW, 8);
        assert_eq!(kinds(&rows), ["search", "tab", "visited"]);
    }

    #[test]
    fn a_page_is_not_offered_twice() {
        let mut session = Session::new();
        session.open("https://docs.example/guide", Placement::End, true);
        session.open("https://other.example/", Placement::End, true);
        let history = history(&["https://docs.example/guide", "http://example.com/"]);

        let rows = suggestions("docs", &session, &history, NOW, 8);
        assert_eq!(kinds(&rows), ["search", "tab"]);
        let rows = suggestions("example.com", &session, &history, NOW, 8);
        assert_eq!(kinds(&rows), ["address"]);
    }

    #[test]
    fn nothing_typed_offers_the_most_visited_pages() {
        let history = history(&["https://a.example/", "https://b.example/"]);
        let rows = suggestions("", &Session::new(), &history, NOW, 8);
        assert_eq!(kinds(&rows), ["visited", "visited"]);
    }

    #[test]
    fn a_forgotten_page_is_no_longer_offered() {
        let mut history = history(&["https://docs.example/guide", "https://docs.example/api"]);
        history.forget("https://docs.example/guide");
        let rows = suggestions("", &Session::new(), &history, NOW, 8);
        assert_eq!(
            rows,
            [Suggestion::Visited {
                title: String::new(),
                url: "https://docs.example/api".into()
            }]
        );
        let rows = suggestions("guide", &Session::new(), &history, NOW, 8);
        assert_eq!(kinds(&rows), ["search"]);
    }

    #[test]
    fn there_are_never_more_rows_than_asked_for() {
        let urls: Vec<String> = (0..20)
            .map(|n| format!("https://docs.example/{n}"))
            .collect();
        let history = history(&urls.iter().map(String::as_str).collect::<Vec<_>>());
        let rows = suggestions("docs", &Session::new(), &history, NOW, 5);
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn a_plain_search_goes_to_the_engine_of_the_sources() {
        let wikipedia = crate::mods::Mods::shipped().search("w");
        let sources = Sources {
            session: &Session::new(),
            history: &History::new(),
            search: &wikipedia,
            now: NOW,
            palette: &[],
            closed_windows: &[],
            elsewhere: &[],
            filling: None,
            completion: None,
        };
        assert_eq!(
            super::suggestions("rust book", &sources, 8),
            [Suggestion::Go(Destination::Search {
                query: "rust book".into(),
                engine: wikipedia.chosen().clone()
            })]
        );
    }

    #[test]
    fn a_command_being_named_is_offered_after_where_the_text_leads() {
        let rows = suggestions("sett", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(
            rows[1..],
            [
                Suggestion::Run(Command::OpenSettings),
                Suggestion::Run(Command::ShowSiteSettings)
            ],
            "Enter still does what the text says"
        );
        assert_eq!(kinds(&rows), ["search", "command", "command"]);
        // Too little typed to mean a command.
        let rows = suggestions("s", &Session::new(), &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search"]);
    }

    #[test]
    fn a_new_tab_page_is_not_a_tab_to_switch_to() {
        let mut session = Session::new();
        session.open("about:newtab", Placement::End, true);
        session.open("https://other.example/", Placement::End, true);
        let rows = suggestions("new tab page", &session, &History::new(), NOW, 8);
        assert_eq!(kinds(&rows), ["search"]);
    }

    #[test]
    fn the_palette_lists_every_command_until_one_is_named() {
        let all = commands("", &[], usize::MAX);
        let offered = Command::LISTED
            .iter()
            .filter(|command| command.is_offered());
        assert_eq!(all.len(), offered.count() - 1);
        assert!(!all.contains(&Suggestion::Run(Command::ShowCommands)));
        assert_eq!(
            commands("re", &[], usize::MAX),
            [
                Suggestion::Run(Command::ReopenClosedTab),
                Suggestion::Run(Command::RenameTab),
                Suggestion::Run(Command::RenameSpace),
                Suggestion::Run(Command::ReaderView),
                Suggestion::Run(Command::RestyleSite),
                Suggestion::Run(Command::Reload),
                Suggestion::Run(Command::ReloadFresh),
                Suggestion::Run(Command::ResetZoom),
                Suggestion::Run(Command::ShowPrivacyReport),
                Suggestion::Run(Command::RestartInSafeMode),
            ]
        );
        assert_eq!(
            commands("tab cl", &[], usize::MAX),
            [
                Suggestion::Run(Command::CloseTab),
                Suggestion::Run(Command::ReopenClosedTab)
            ]
        );
        assert_eq!(commands("nothing like it", &[], usize::MAX), []);
    }

    #[test]
    fn the_palette_lists_the_rows_of_mods_after_the_browser_s_commands() {
        let mods = crate::mods::Mods::shipped().read(
            vec![crate::mods::Source::of(
                "mail",
                r#"{
                    "name": "Mail",
                    "commands": [{ "id": "check", "title": "Check mail", "words": ["inbox"] }],
                    "palette": [{
                        "title": "Open my mail",
                        "command": "open",
                        "args": { "url": "https://mail.example/" }
                    }]
                }"#,
            )],
            &crate::mods::Switched::default(),
        );
        let palette = mods.palette();
        let titles = |rows: Vec<Suggestion>| -> Vec<String> {
            rows.into_iter()
                .map(|row| match row {
                    Suggestion::Run(command) => command.label().to_string(),
                    Suggestion::Entry(entry) => format!("{} ({})", entry.title, entry.source),
                    _ => unreachable!("only commands are listed"),
                })
                .collect()
        };
        // The browser's own: all listed but the palette itself and those
        // this system is not offered.
        let own = Command::LISTED
            .iter()
            .filter(|command| **command != Command::ShowCommands && command.is_offered())
            .count();
        let all = commands("", &palette, usize::MAX);
        assert_eq!(all.len(), own + 2);
        assert_eq!(
            titles(all)[own..],
            ["Check mail (Mail)", "Open my mail (Mail)"]
        );
        // Found by their words and by the name of their mod.
        assert_eq!(
            titles(commands("inbox", &palette, usize::MAX)),
            ["Check mail (Mail)"]
        );
        assert_eq!(titles(commands("mail", &palette, usize::MAX)).len(), 2);
        // Among the places to go too, once named.
        let sources = Sources {
            session: &Session::new(),
            history: &History::new(),
            search: &mods.search("ddg"),
            now: NOW,
            palette: &palette,
            closed_windows: &[],
            elsewhere: &[],
            filling: None,
            completion: None,
        };
        let rows = super::suggestions("check ma", &sources, 8);
        assert_eq!(kinds(&rows), ["search", "command"]);
        assert!(matches!(&rows[1], Suggestion::Entry(entry) if entry.title == "Check mail"));
    }

    #[test]
    fn the_bar_of_a_new_pane_offers_the_tabs_that_may_go_there() {
        let mut session = Session::new();
        let docs = session.open("https://docs.example/", Placement::End, true);
        let mail = session.open("https://mail.example/", Placement::End, true);
        let blank = session.open(BuiltIn::NewTab.url(), Placement::End, true);
        session.split(docs, blank);
        let history = history(&["https://mail.example/inbox"]);
        let search = crate::mods::Mods::shipped().search("ddg");
        let sources = |filling| Sources {
            session: &session,
            history: &history,
            search: &search,
            now: NOW,
            palette: &[],
            closed_windows: &[],
            elsewhere: &[],
            filling,
            completion: None,
        };
        // Before anything is typed, the tab that is not in the split.
        let rows = super::suggestions("", &sources(Some(blank)), 8);
        assert_eq!(kinds(&rows), ["tab for the split", "visited"]);
        assert!(matches!(&rows[0], Suggestion::PutInSplit { tab, .. } if *tab == mail));
        // Typed, what answers comes after what the text says.
        let rows = super::suggestions("mail", &sources(Some(blank)), 8);
        assert_eq!(kinds(&rows), ["search", "tab for the split", "visited"]);
        assert!(
            super::suggestions("docs", &sources(Some(blank)), 8)
                .iter()
                .all(|row| !matches!(row, Suggestion::PutInSplit { .. }))
        );
        // Elsewhere, the same tab is one to switch to.
        let rows = super::suggestions("mail", &sources(None), 8);
        assert_eq!(kinds(&rows), ["search", "tab", "visited"]);
    }

    #[test]
    fn an_image_is_offered_to_the_engines_that_take_it() {
        let mods = crate::mods::Mods::shipped();
        let said = |input: &str, chosen: &str| {
            let offered = with_image(input, &mods.search(chosen), false);
            let rows: Vec<_> = offered
                .rows
                .iter()
                .map(|row| match row {
                    Suggestion::SearchImage { engine, words } => {
                        (engine.name.clone(), words.clone())
                    }
                    other => panic!("{other:?}"),
                })
                .collect();
            (rows, offered.cannot)
        };
        let on = |name: &str, words: &str| (name.to_string(), words.to_string());
        assert_eq!(
            said("red lamp", "g"),
            (vec![on("Google", "red lamp"), on("Bing", "red lamp")], None)
        );
        assert_eq!(
            said("!b red", "g"),
            (vec![on("Bing", "red"), on("Google", "red")], None)
        );
        let (rows, cannot) = said("", "ddg");
        assert_eq!(rows, [on("Google", ""), on("Bing", "")]);
        assert_eq!(
            cannot.as_deref(),
            Some("DuckDuckGo can't search by image. Pick an engine for this search.")
        );
        // The engine a bang names is the one spoken of.
        let (_, cannot) = said("!w", "g");
        assert!(cannot.expect("a reason").starts_with("Wikipedia can't"));
        let none = Search::new(Vec::new(), "ddg");
        let offered = with_image("", &none, true);
        assert!(offered.rows.is_empty() && offered.cannot.is_some());
    }
}
