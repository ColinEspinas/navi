//! The rows the command bar offers for what is typed.

use crate::{
    BuiltIn, Command, History, Session, TabId,
    address::{self, Destination, Search},
    history::Timestamp,
    mod_commands::PaletteEntry,
    settings_sections::{self, Place},
};

/// How many open tabs are offered at most, so that they never crowd out the rest.
const TABS_OFFERED: usize = 3;
/// How many commands are offered among the places to go.
const COMMANDS_OFFERED: usize = 2;
/// A command is offered among the places to go once this much of its name is typed.
const COMMAND_QUERY_LENGTH: usize = 2;
/// How many places of the settings are offered among the places to go,
/// after the commands, once as much is typed as for a command.
const SETTINGS_OFFERED: usize = 2;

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
}

#[derive(Clone, Debug, PartialEq)]
pub enum Suggestion {
    /// Go where the typed text leads. Always the first row when text is typed,
    /// so that Enter does what the text says.
    Go(Destination),
    /// Switch to a tab that is already open.
    SwitchToTab {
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
    } = *sources;
    let query = input.trim().to_lowercase();
    let mut rows = Vec::new();
    let mut offered_urls: Vec<String> = Vec::new();

    if let Some(destination) = address::resolve(input, search) {
        if let Destination::Address(url) = &destination {
            offered_urls.push(url.clone());
        }
        rows.push(Suggestion::Go(destination));
    }

    if !query.is_empty() {
        // The tabs of every space: going to one in another space shows it.
        let matching_tabs = session
            .all_tabs()
            .filter(|tab| Some(tab.id()) != session.active_id())
            // A new tab page is nowhere to go back to.
            .filter(|tab| tab.built_in() != Some(BuiltIn::NewTab))
            // By the name the user gave it too.
            .filter(|tab| {
                tab.label().to_lowercase().contains(&query)
                    || tab.title().to_lowercase().contains(&query)
                    || address::display(tab.url()).to_lowercase().contains(&query)
            })
            .take(TABS_OFFERED);
        for tab in matching_tabs {
            offered_urls.push(tab.url().to_string());
            rows.push(Suggestion::SwitchToTab {
                tab: tab.id(),
                title: tab.label().to_string(),
                url: tab.url().to_string(),
            });
        }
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
        };
        super::suggestions(input, &sources, limit)
    }

    fn kinds(rows: &[Suggestion]) -> Vec<&'static str> {
        rows.iter()
            .map(|row| match row {
                Suggestion::Go(Destination::Address(_)) => "address",
                Suggestion::Go(Destination::Search { .. }) => "search",
                Suggestion::SwitchToTab { .. } => "tab",
                Suggestion::Visited { .. } => "visited",
                Suggestion::Run(_) | Suggestion::Entry(_) => "command",
                Suggestion::Setting(_) => "setting",
            })
            .collect()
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
        assert_eq!(all.len(), Command::LISTED.len() - 1);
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
        let all = commands("", &palette, usize::MAX);
        assert_eq!(all.len(), Command::LISTED.len() - 1 + 2);
        assert_eq!(
            titles(all)[Command::LISTED.len() - 1..],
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
        };
        let rows = super::suggestions("check ma", &sources, 8);
        assert_eq!(kinds(&rows), ["search", "command"]);
        assert!(matches!(&rows[1], Suggestion::Entry(entry) if entry.title == "Check mail"));
    }
}
