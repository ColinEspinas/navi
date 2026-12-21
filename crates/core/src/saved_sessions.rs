//! Saved sessions: tabs the user put aside under a name, to open again
//! later, as Vivaldi's sessions and OneTab keep them.
//!
//! A saved session holds the tabs of one space of a window, or of all of
//! them, as they were when it was saved: each tab's address, title and
//! the name the user gave it, in their order, grouped by the space they
//! were in, with its name and mark. Pinned tabs and favorites are not
//! among them (they stay where they are, and come back by themselves),
//! nor private tabs, nor tabs on a built-in page.
//!
//! The sessions are kept in the profile, apart from the window's own
//! session. Opened, a saved session stays saved: it is opened again as
//! often as the user likes, until they delete it. It opens in a new space
//! (one for each space it holds), or in the space shown.

use crate::{
    Session, SpaceId,
    archive::worth_keeping,
    calendar::Clock,
    session::Brought,
    space::{self, SpaceColor, SpaceIcon},
};
use serde::{Deserialize, Serialize};

/// The longest name a saved session keeps, in characters.
pub const NAME_MOST: usize = 80;

/// Tells a saved session from the others, for as long as it is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SavedSessionId(u64);

impl SavedSessionId {
    pub fn as_u64(self) -> u64 {
        self.0
    }
}

/// The saved sessions of a profile, as the file keeps them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSessions {
    /// In the order they were saved.
    #[serde(default)]
    sessions: Vec<SavedSession>,
    /// The id the last session saved was given.
    #[serde(default)]
    last_id: u64,
}

/// Tabs the user saved under a name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSession {
    pub id: SavedSessionId,
    #[serde(default)]
    pub name: String,
    /// When it was saved, in seconds since the Unix epoch.
    #[serde(default)]
    pub saved_at: u64,
    /// The spaces its tabs were in, in their order. None is empty.
    #[serde(default)]
    pub spaces: Vec<SavedSpace>,
}

/// The tabs of one space, as a session saved them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedSpace {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub icon: SpaceIcon,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "space::read_color"
    )]
    pub color: Option<SpaceColor>,
    #[serde(default)]
    pub tabs: Vec<SavedTab>,
}

/// A tab as a session saved it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    #[serde(default)]
    pub title: String,
    /// The name the user gave the tab, if they gave it one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// What of a window a session is saved from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SaveScope {
    /// The space shown.
    #[default]
    ShownSpace,
    /// Every space of the window.
    AllSpaces,
}

/// Where a saved session opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OpenInto {
    /// In a space of its own, one for each space it holds.
    #[default]
    NewSpace,
    /// After the tabs of the space shown.
    ShownSpace,
}

impl SavedSessions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    /// Keeps `spaces` under the name `typed`, or `fallback` when nothing
    /// was typed, saved at `now`, and tells its id. Spaces with no tab are
    /// left out: `None` when no tab is left to save.
    pub fn save(
        &mut self,
        typed: &str,
        fallback: &str,
        spaces: Vec<SavedSpace>,
        now: u64,
    ) -> Option<SavedSessionId> {
        let spaces: Vec<SavedSpace> = spaces
            .into_iter()
            .filter(|space| !space.tabs.is_empty())
            .collect();
        if spaces.is_empty() {
            return None;
        }
        let name = session_name(typed)
            .or_else(|| session_name(fallback))
            .unwrap_or_else(|| "Saved tabs".to_string());
        self.last_id = self.next_id();
        let id = SavedSessionId(self.last_id);
        self.sessions.push(SavedSession {
            id,
            name,
            saved_at: now,
            spaces,
        });
        Some(id)
    }

    /// An id no session kept has: a file written by hand may hold ids past
    /// the last one it says was given.
    fn next_id(&self) -> u64 {
        let highest = self.sessions.iter().map(|saved| saved.id.0).max();
        self.last_id.max(highest.unwrap_or(0)) + 1
    }

    /// The sessions, the last saved first.
    pub fn listed(&self) -> Vec<&SavedSession> {
        let mut listed: Vec<&SavedSession> = self.sessions.iter().collect();
        listed.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(b.id.cmp(&a.id)));
        listed
    }

    pub fn get(&self, id: SavedSessionId) -> Option<&SavedSession> {
        self.sessions.iter().find(|saved| saved.id == id)
    }

    /// Names a session anew. A name of nothing but spaces leaves it as it
    /// was.
    pub fn rename(&mut self, id: SavedSessionId, typed: &str) {
        if let (Some(name), Some(saved)) = (
            session_name(typed),
            self.sessions.iter_mut().find(|saved| saved.id == id),
        ) {
            saved.name = name;
        }
    }

    /// Deletes a session, and gives it back.
    pub fn delete(&mut self, id: SavedSessionId) -> Option<SavedSession> {
        let at = self.sessions.iter().position(|saved| saved.id == id)?;
        Some(self.sessions.remove(at))
    }

    /// Forgets every session.
    pub fn clear(&mut self) {
        self.sessions.clear();
    }
}

impl SavedSession {
    /// How many tabs it holds, in all its spaces.
    pub fn tab_count(&self) -> usize {
        self.spaces.iter().map(|space| space.tabs.len()).sum()
    }

    /// Its tabs, in all its spaces, in their order.
    pub fn tabs(&self) -> impl Iterator<Item = &SavedTab> {
        self.spaces.iter().flat_map(|space| space.tabs.iter())
    }

    /// What it holds, in a few words: "3 tabs", or "5 tabs in 2 spaces".
    pub fn summary(&self) -> String {
        let tabs = tab_count_words(self.tab_count());
        match self.spaces.len() {
            0 | 1 => tabs,
            spaces => format!("{tabs} in {spaces} spaces"),
        }
    }

    /// Whether it is one of those the user looks for with `query`: every
    /// word of it is in its name, or in the title or the address of one of
    /// its tabs.
    pub fn matches(&self, query: &str) -> bool {
        let mut within = self.name.to_lowercase();
        for tab in self.tabs() {
            within.push(' ');
            within.push_str(&tab.title.to_lowercase());
            within.push(' ');
            within.push_str(&tab.url.to_lowercase());
        }
        query
            .to_lowercase()
            .split_whitespace()
            .all(|word| within.contains(word))
    }
}

impl SavedTab {
    /// What to call it: the name the user gave it, its title, or its
    /// address when it had neither.
    pub fn label(&self) -> &str {
        if let Some(name) = self.name.as_deref() {
            return name;
        }
        match self.title.trim() {
            "" => crate::address::display(&self.url),
            title => title,
        }
    }
}

/// "1 tab", "4 tabs".
pub fn tab_count_words(count: usize) -> String {
    match count {
        1 => "1 tab".to_string(),
        count => format!("{count} tabs"),
    }
}

/// The name a session is kept under for `typed`: what was typed, on one
/// line, without the spaces around it, and no longer than [`NAME_MOST`].
/// `None` for nothing.
pub fn session_name(typed: &str) -> Option<String> {
    let name = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    let name: String = name.chars().take(NAME_MOST).collect();
    let name = name.trim_end().to_string();
    (!name.is_empty()).then_some(name)
}

/// The name offered for a session saved from `scope` of `session` on the
/// day `clock` says: the name of the space and the date, as "Home · 18
/// Dec", or "All spaces · 18 Dec".
pub fn offered_name(session: &Session, scope: SaveScope, clock: &Clock) -> String {
    let what = match scope {
        SaveScope::ShownSpace => session.shown_space().name(),
        SaveScope::AllSpaces => "All spaces",
    };
    format!("{what} · {}", clock.date(clock.today()))
}

/// The tabs of `space` a session keeps: not pinned, not private, and on a
/// page of a site or a file. A favorite is of no space, and never among
/// them.
pub fn tabs_to_save(session: &Session, space: SpaceId) -> Vec<crate::TabId> {
    session
        .space(space)
        .into_iter()
        .flat_map(|space| space.tabs())
        .filter(|tab| !tab.is_pinned() && !tab.is_private() && !tab.is_favorite())
        .filter(|tab| worth_keeping(tab.url()))
        .map(|tab| tab.id())
        .collect()
}

/// The spaces of `session` that `scope` names, with the tabs of each a
/// session keeps (see [`tabs_to_save`]). A space with none is left out.
pub fn spaces_to_save(session: &Session, scope: SaveScope) -> Vec<SavedSpace> {
    if session.is_private() {
        return Vec::new();
    }
    let shown = session.shown_space_id();
    session
        .spaces()
        .iter()
        .filter(|space| scope == SaveScope::AllSpaces || space.id() == shown)
        .map(|space| SavedSpace {
            name: space.name().to_string(),
            icon: space.icon(),
            color: space.color(),
            tabs: tabs_to_save(session, space.id())
                .into_iter()
                .filter_map(|id| session.tab(id))
                .map(|tab| SavedTab {
                    url: tab.url().to_string(),
                    title: tab.title().to_string(),
                    name: tab.name().map(str::to_string),
                })
                .collect(),
        })
        .filter(|space| !space.tabs.is_empty())
        .collect()
}

/// Opens `saved` in `session`, its tabs asleep, and goes to its first tab,
/// which wakes: in a new space for each of its spaces, the first of them
/// shown, or after the tabs of the space shown. A new space of a session
/// of one space is named after the session; each of a session of several
/// is named as its space was. A private session has no other space: it
/// opens in the one shown. Tells the tab gone to, `None` for a session
/// with no tab.
pub fn open(session: &mut Session, saved: &SavedSession, into: OpenInto) -> Option<crate::TabId> {
    fn brought(tab: &SavedTab) -> Brought<'_> {
        Brought {
            url: &tab.url,
            title: &tab.title,
            name: tab.name.as_deref(),
        }
    }
    let mut first = None;
    if into == OpenInto::NewSpace && !session.is_private() {
        let alone = saved.spaces.len() == 1;
        for space in saved.spaces.iter().filter(|space| !space.tabs.is_empty()) {
            let name = if alone { &saved.name } else { &space.name };
            let Some(id) = session.add_space(name.as_str(), space.icon, space.color) else {
                break;
            };
            let opened = session.bring_back_tabs(id, space.tabs.iter().map(brought));
            first = first.or(opened.first().copied());
        }
    } else {
        let shown = session.shown_space_id();
        first = session
            .bring_back_tabs(shown, saved.tabs().map(brought))
            .first()
            .copied();
    }
    if let Some(first) = first {
        // Going to it shows its space.
        session.activate(first);
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Placement;

    const NOW: u64 = 1_766_000_000;

    fn clock() -> Clock {
        Clock {
            now: NOW,
            utc_offset: 0,
        }
    }

    fn tab(url: &str) -> SavedTab {
        SavedTab {
            url: url.to_string(),
            title: String::new(),
            name: None,
        }
    }

    fn space(name: &str, urls: &[&str]) -> SavedSpace {
        SavedSpace {
            name: name.to_string(),
            icon: SpaceIcon::Code,
            color: Some(SpaceColor::Green),
            tabs: urls.iter().map(|url| tab(url)).collect(),
        }
    }

    #[test]
    fn what_is_saved_is_read_back() {
        let mut sessions = SavedSessions::new();
        let mut work = space("Work", &["https://a.example/", "https://b.example/"]);
        work.tabs[1].name = Some("Bee".into());
        work.tabs[0].title = "A page".into();
        sessions.save("Research", "", vec![work], NOW);
        let text = serde_json::to_string(&sessions).expect("written");
        let read: SavedSessions = serde_json::from_str(&text).expect("read");
        assert_eq!(read, sessions);
    }

    #[test]
    fn a_file_from_before_a_field_existed_or_from_a_later_version_is_read() {
        // Fields it lacks take their defaults, fields it does not know are
        // passed over, and a colour or an icon it does not know is none.
        let text = r#"{
            "sessions": [{
                "id": 4,
                "name": "Old",
                "spaces": [{
                    "name": "Home",
                    "icon": "a-later-icon",
                    "color": "ultraviolet",
                    "tabs": [{ "url": "https://a.example/", "pinned": true }],
                    "splits": []
                }],
                "something-new": 1
            }]
        }"#;
        let read: SavedSessions = serde_json::from_str(text).expect("read");
        let old = &read.listed()[0];
        assert_eq!(old.name, "Old");
        assert_eq!(old.saved_at, 0);
        assert_eq!(old.spaces[0].icon, SpaceIcon::Globe);
        assert_eq!(old.spaces[0].color, None);
        assert_eq!(old.tab_count(), 1);
        // The next one saved is not given an id that is taken.
        let mut read = read;
        let id = read
            .save("New", "", vec![space("Home", &["https://b.example/"])], NOW)
            .expect("saved");
        assert_eq!(id.as_u64(), 5);
        // Nothing at all is no sessions.
        let empty: SavedSessions = serde_json::from_str("{}").expect("read");
        assert!(empty.is_empty());
    }

    #[test]
    fn the_last_saved_is_listed_first() {
        let mut sessions = SavedSessions::new();
        sessions.save("First", "", vec![space("A", &["https://a.example/"])], NOW);
        sessions.save(
            "Second",
            "",
            vec![space("A", &["https://a.example/"])],
            NOW + 60,
        );
        // Saved in the same second: the one saved after comes first.
        sessions.save(
            "Third",
            "",
            vec![space("A", &["https://a.example/"])],
            NOW + 60,
        );
        let names: Vec<&str> = sessions.listed().iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Third", "Second", "First"]);
    }

    #[test]
    fn a_session_is_named_as_typed_on_one_line_or_as_offered() {
        let mut sessions = SavedSessions::new();
        let tabs = || vec![space("A", &["https://a.example/"])];
        let typed = sessions
            .save("  Trip \n to   Lyon ", "Home · 18 Dec", tabs(), NOW)
            .expect("saved");
        assert_eq!(
            sessions.get(typed).map(|s| s.name.as_str()),
            Some("Trip to Lyon")
        );
        let offered = sessions
            .save("   ", "Home · 18 Dec", tabs(), NOW)
            .expect("saved");
        assert_eq!(
            sessions.get(offered).map(|s| s.name.as_str()),
            Some("Home · 18 Dec")
        );
        let long = "x".repeat(200);
        let cut = sessions.save(&long, "", tabs(), NOW).expect("saved");
        assert_eq!(
            sessions.get(cut).map(|s| s.name.chars().count()),
            Some(NAME_MOST)
        );
        // Renamed, and not to nothing.
        sessions.rename(typed, "Lyon");
        sessions.rename(typed, "  ");
        assert_eq!(sessions.get(typed).map(|s| s.name.as_str()), Some("Lyon"));
    }

    #[test]
    fn a_session_with_no_tab_is_not_saved() {
        let mut sessions = SavedSessions::new();
        assert_eq!(sessions.save("Empty", "", vec![space("A", &[])], NOW), None);
        assert!(sessions.is_empty());
    }

    #[test]
    fn a_deleted_session_is_gone() {
        let mut sessions = SavedSessions::new();
        let id = sessions
            .save("One", "", vec![space("A", &["https://a.example/"])], NOW)
            .expect("saved");
        assert_eq!(sessions.delete(id).map(|s| s.name), Some("One".to_string()));
        assert!(sessions.get(id).is_none());
        assert_eq!(sessions.delete(id), None);
    }

    #[test]
    fn the_tabs_of_a_space_saved_leave_out_pinned_private_and_built_in_ones() {
        let mut session = Session::new();
        let pinned = session.open("https://pinned.example/", Placement::End, true);
        session.pin(pinned);
        session.open("about:settings", Placement::End, true);
        session.open_private("https://private.example/", Placement::End, true);
        let kept = session.open("https://kept.example/", Placement::End, true);
        session.rename_tab(kept, "Mine");
        let favorite = session.open("https://favorite.example/", Placement::End, true);
        session.add_favorite(favorite, None);
        let saved = spaces_to_save(&session, SaveScope::ShownSpace);
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "Space 1");
        assert_eq!(
            saved[0].tabs,
            [SavedTab {
                url: "https://kept.example/".into(),
                title: "kept.example".into(),
                name: Some("Mine".into()),
            }]
        );
    }

    #[test]
    fn all_spaces_are_saved_when_asked_and_empty_ones_left_out() {
        let mut session = Session::new();
        session.open("https://home.example/", Placement::End, true);
        let work = session
            .add_space("Work", SpaceIcon::Code, None)
            .expect("a space");
        session.add_space("Empty", SpaceIcon::Star, None);
        session.show_space(work);
        session.open("https://work.example/", Placement::End, true);
        let shown = spaces_to_save(&session, SaveScope::ShownSpace);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].name, "Work");
        let all = spaces_to_save(&session, SaveScope::AllSpaces);
        let names: Vec<&str> = all.iter().map(|space| space.name.as_str()).collect();
        assert_eq!(names, ["Space 1", "Work"]);
        // A private window keeps nothing.
        let private = Session::private(crate::TabIds::new());
        assert!(spaces_to_save(&private, SaveScope::AllSpaces).is_empty());
    }

    #[test]
    fn the_name_offered_is_the_space_s_and_the_day_s() {
        let session = Session::new();
        let today = clock().date(clock().today());
        assert_eq!(
            offered_name(&session, SaveScope::ShownSpace, &clock()),
            format!("Space 1 · {today}")
        );
        assert_eq!(
            offered_name(&session, SaveScope::AllSpaces, &clock()),
            format!("All spaces · {today}")
        );
    }

    #[test]
    fn a_session_opens_in_a_new_space_named_after_it() {
        let mut session = Session::new();
        session.open("https://here.example/", Placement::End, true);
        let saved = SavedSession {
            id: SavedSessionId(1),
            name: "Trip".into(),
            saved_at: NOW,
            spaces: vec![space("Home", &["https://a.example/", "https://b.example/"])],
        };
        let first = open(&mut session, &saved, OpenInto::NewSpace).expect("opened");
        assert_eq!(session.spaces().len(), 2);
        let shown = session.shown_space();
        assert_eq!(shown.name(), "Trip");
        assert_eq!(shown.icon(), SpaceIcon::Code);
        assert_eq!(shown.tabs().len(), 2);
        assert_eq!(session.active_id(), Some(first));
        assert!(session.active().is_some_and(|tab| tab.is_awake()));
        // The other tab sleeps until it is gone to.
        assert!(!shown.tabs()[1].is_awake());
    }

    #[test]
    fn a_session_of_several_spaces_opens_one_space_for_each() {
        let mut session = Session::new();
        let saved = SavedSession {
            id: SavedSessionId(1),
            name: "Everything".into(),
            saved_at: NOW,
            spaces: vec![
                space("Home", &["https://a.example/"]),
                space("Work", &["https://b.example/", "https://c.example/"]),
            ],
        };
        open(&mut session, &saved, OpenInto::NewSpace).expect("opened");
        let names: Vec<&str> = session.spaces().iter().map(|space| space.name()).collect();
        assert_eq!(names, ["Space 1", "Home", "Work"]);
        // The first of them is shown.
        assert_eq!(session.shown_space().id(), session.spaces()[1].id());
        assert_eq!(session.spaces()[2].tabs().len(), 2);
    }

    #[test]
    fn a_session_opens_after_the_tabs_of_the_space_shown_when_asked() {
        let mut session = Session::new();
        session.open("https://here.example/", Placement::End, true);
        let saved = SavedSession {
            id: SavedSessionId(1),
            name: "Everything".into(),
            saved_at: NOW,
            spaces: vec![
                space("Home", &["https://a.example/"]),
                space("Work", &["https://b.example/"]),
            ],
        };
        let first = open(&mut session, &saved, OpenInto::ShownSpace).expect("opened");
        assert_eq!(session.spaces().len(), 1);
        let urls: Vec<&str> = session.tabs().iter().map(|tab| tab.url()).collect();
        assert_eq!(
            urls,
            [
                "https://here.example/",
                "https://a.example/",
                "https://b.example/"
            ]
        );
        assert_eq!(session.active_id(), Some(first));
        // A private window has no other space: it opens there, private.
        let mut private = Session::private(crate::TabIds::new());
        open(&mut private, &saved, OpenInto::NewSpace).expect("opened");
        assert_eq!(private.spaces().len(), 1);
        assert!(private.tabs().iter().all(|tab| tab.is_private()));
    }

    #[test]
    fn what_a_session_holds_is_said_shortly_and_it_is_found_by_its_tabs() {
        let mut saved = SavedSession {
            id: SavedSessionId(1),
            name: "Trip".into(),
            saved_at: NOW,
            spaces: vec![space("Home", &["https://lyon.example/"])],
        };
        assert_eq!(saved.summary(), "1 tab");
        saved
            .spaces
            .push(space("Work", &["https://a.example/", "https://b.example/"]));
        assert_eq!(saved.summary(), "3 tabs in 2 spaces");
        assert!(saved.matches("trip"));
        assert!(saved.matches("LYON trip"));
        assert!(!saved.matches("paris"));
    }
}
