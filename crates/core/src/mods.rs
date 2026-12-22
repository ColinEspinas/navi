//! Mods: changes to the browser kept as files, the browser's own among
//! them.
//!
//! A mod is a folder that holds a manifest, `mod.json`. The manifest says
//! who the mod is and what it adds: sites to search, the names of tracking
//! parameters, keys. The folder's name is the mod's id.
//!
//! The browser comes with mods of its own, the shipped ones, which are part
//! of the program: its search engines and the tracking parameters it takes
//! out of links are two of them, written as anybody's mod is. The user's
//! are in a folder of their profile. One of theirs with the id of a shipped
//! one stands in its place, which is how a shipped mod is changed: copied,
//! then edited.
//!
//! Nothing here reads a folder: the shell hands over the manifests it found
//! as [`Source`]s, and asks [`Mods`] what is in force. A manifest that
//! cannot be followed changes nothing: the mod goes on as it last read
//! well, and says what is wrong with its file.

use crate::{
    address::{EngineEntry, EngineFrom, Search, SearchEngine},
    invocation::Invocation,
    key_context::{self, KeyContext},
    keymap::{Chord, Keyboard, Keymap},
    layouts::{self, Arranged, Availability, OptionValues, WindowLayout},
    mod_commands::{
        self, CommandEntry, Declared, Listed, ModCommand, PaletteEntry, PaletteWritten,
    },
    mod_network::Network,
    settings::Settings,
    site_additions::{self, SiteAdditions, SiteScript},
    themes::{self, Theme},
    tracking::{self, Tracking},
};
use serde::{Deserialize, de::IgnoredAny};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub mod compat;
pub mod options;

pub use options::Options;

/// The name of the manifest in a mod's folder.
pub const MANIFEST: &str = "mod.json";

/// A mod the browser comes with, as its files are written.
struct Shipped {
    id: &'static str,
    manifest: &'static str,
    /// The other files of its folder, by name.
    files: &'static [(&'static str, &'static str)],
    /// Whether it is on until the user says otherwise. One that shows
    /// itself, as a view in the sidebar does, waits to be asked for.
    on: bool,
}

/// The mods the browser comes with.
const SHIPPED: &[Shipped] = &[
    Shipped {
        id: "search-engines",
        manifest: include_str!("../../../mods/search-engines/mod.json"),
        files: &[],
        on: true,
    },
    Shipped {
        id: "clean-links",
        manifest: include_str!("../../../mods/clean-links/mod.json"),
        files: &[],
        on: true,
    },
    Shipped {
        id: "layouts",
        manifest: include_str!("../../../mods/layouts/mod.json"),
        files: &[
            (
                "sidebar-left.json",
                include_str!("../../../mods/layouts/sidebar-left.json"),
            ),
            (
                "sidebar-right.json",
                include_str!("../../../mods/layouts/sidebar-right.json"),
            ),
            (
                "tab-strip.json",
                include_str!("../../../mods/layouts/tab-strip.json"),
            ),
            (
                "compact.json",
                include_str!("../../../mods/layouts/compact.json"),
            ),
        ],
        on: true,
    },
    Shipped {
        id: "focus-timer",
        manifest: include_str!("../../../mods/focus-timer/mod.json"),
        files: &[(
            "focus-timer.js",
            include_str!("../../../mods/focus-timer/focus-timer.js"),
        )],
        on: false,
    },
    Shipped {
        id: "tasks",
        manifest: include_str!("../../../mods/tasks/mod.json"),
        files: &[("tasks.js", include_str!("../../../mods/tasks/tasks.js"))],
        on: false,
    },
];

impl Shipped {
    fn files(&self) -> BTreeMap<String, String> {
        self.files
            .iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect()
    }
}

/// The mods the user turned on, and those they turned off, by id. A mod
/// they did neither to is as it comes: on, but for a shipped one that
/// waits to be asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Switched {
    pub on: BTreeSet<String>,
    pub off: BTreeSet<String>,
    /// What the user chose for the options of mods, by the mod's id, then
    /// the option's key.
    pub options: BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
}

impl Switched {
    /// The user turned these off, and no other.
    pub fn off<I: IntoIterator<Item = S>, S: Into<String>>(ids: I) -> Self {
        Self {
            off: ids.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    /// Whether the mod `id` is on, being `by_default` until the user said.
    fn is_on(&self, id: &str, by_default: bool) -> bool {
        if self.off.contains(id) {
            false
        } else {
            by_default || self.on.contains(id)
        }
    }
}

/// The longest a mod's words about itself are shown: a name, and a
/// description.
const NAME_LENGTH: usize = 60;
const DESCRIPTION_LENGTH: usize = 300;

/// Where a mod comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Part of the program.
    Shipped,
    /// A folder among the user's mods.
    User,
}

/// A manifest found among the user's mods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// The name of the mod's folder.
    pub id: String,
    /// What its `mod.json` holds.
    pub manifest: String,
    /// The other files of its folder that a manifest may name, by name:
    /// its stylesheets and scripts.
    pub files: BTreeMap<String, String>,
}

impl Source {
    /// A mod that is its manifest alone.
    pub fn of(id: impl Into<String>, manifest: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            manifest: manifest.into(),
            files: BTreeMap::new(),
        }
    }
}

/// Whether a file of a mod's folder is one a manifest may name: a
/// stylesheet, a script or a layout, by its extension.
pub fn names_file(name: &str) -> bool {
    [Addition::Styles, Addition::Scripts]
        .iter()
        .any(|addition| addition.names(name))
        || is_layout_file(name)
}

/// Whether `name` is that of a layout's file: a `.json` other than the
/// manifest, and not hidden, as the record of where an installed mod came
/// from is.
fn is_layout_file(name: &str) -> bool {
    name.len() > ".json".len()
        && name.ends_with(".json")
        && name != MANIFEST
        && !name.starts_with('.')
}

/// A kind of file a mod adds to the pages of the sites it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Addition {
    Styles,
    Scripts,
}

impl Addition {
    /// The extension of the files of this kind.
    fn extension(self) -> &'static str {
        match self {
            Self::Styles => ".css",
            Self::Scripts => ".js",
        }
    }

    /// Whether `file` is one of this kind, by its extension.
    fn names(self, file: &str) -> bool {
        let extension = self.extension();
        file.len() > extension.len() && file.ends_with(extension)
    }

    /// The name of the manifest's field of this kind.
    fn field(self) -> &'static str {
        match self {
            Self::Styles => "styles",
            Self::Scripts => "scripts",
        }
    }

    /// What a file of this kind is called.
    fn file(self) -> &'static str {
        match self {
            Self::Styles => "stylesheet",
            Self::Scripts => "script",
        }
    }
}

/// One mod, as the browser has it now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mod {
    id: String,
    origin: Origin,
    name: String,
    description: String,
    version: String,
    author: String,
    adds: Contributions,
    problem: Option<String>,
    on: bool,
    /// What each of its options is now, by key.
    options: serde_json::Map<String, serde_json::Value>,
}

impl Mod {
    /// What each of its options is now: what the user chose, or the
    /// default.
    pub fn options(&self) -> &serde_json::Map<String, serde_json::Value> {
        &self.options
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn origin(&self) -> Origin {
        self.origin
    }

    /// What the mod calls itself: its id when its manifest never said.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn description(&self) -> &str {
        &self.description
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn author(&self) -> &str {
        &self.author
    }

    /// What the mod adds: what its manifest said when it last read well.
    pub fn adds(&self) -> &Contributions {
        &self.adds
    }

    /// Why the manifest as it is now is not followed. The mod goes on with
    /// what it added before, which is nothing for one that never read well.
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    /// The user has it on: what it adds is in force.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// What the mod is and adds, in the words the settings show under its
    /// name: its description, what it adds, the hosts its views reach, and
    /// whether it stands in place of a shipped one.
    pub fn summary(&self) -> String {
        let adds = &self.adds;
        let parts = self.additions();
        let mut summary = String::new();
        if !self.description.is_empty() {
            summary.push_str(&self.description);
            summary.push(' ');
        }
        summary.push_str(&match parts.as_slice() {
            [] => "Adds nothing.".to_string(),
            [one] => format!("Adds {one}."),
            [first @ .., last] => format!("Adds {} and {last}.", first.join(", ")),
        });
        // What its views send leaves the browser: the user reads where to.
        if !adds.network.is_empty() {
            summary.push_str(" Connects to ");
            summary.push_str(&listed(adds.network.hosts()));
            summary.push('.');
        }
        // A copy of a shipped mod: the user sees which one it replaced.
        if self.origin == Origin::User && Mods::shipped_manifest(&self.id).is_some() {
            summary.push_str(" It stands in place of the one shipped with Navi.");
        }
        summary
    }

    /// What the mod adds, each in a few words: "2 search engines", "a
    /// page". Its options are not among them: they change it.
    pub fn additions(&self) -> Vec<String> {
        let adds = &self.adds;
        let counted = |count: usize, one: &str, many: &str| match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            count => Some(format!("{count} {many}")),
        };
        [
            counted(adds.search.len(), "search engine", "search engines"),
            counted(
                adds.tracking.len(),
                "tracking parameter",
                "tracking parameters",
            ),
            counted(adds.keys.len(), "key", "keys"),
            counted(adds.themes.len(), "theme", "themes"),
            counted(adds.scripts.len(), "script for a site", "scripts for sites"),
            counted(adds.styles.len(), "style for a site", "styles for sites"),
        ]
        .into_iter()
        .flatten()
        .chain(adds.views.iter().map(|(_, view)| {
            match view.place {
                ViewPlace::Sidebar => "a view in the sidebar",
                ViewPlace::SidebarTop => "a view at the top of the sidebar",
                ViewPlace::NewTab => "a view in the new tab page",
                ViewPlace::Toolbar => "a view in the toolbar",
                ViewPlace::Popover => "a popover",
                ViewPlace::Dialog => "a dialog",
                ViewPlace::Page => "a page",
            }
            .to_string()
        }))
        .chain(counted(adds.layouts.len(), "layout", "layouts"))
        .collect()
    }
}

/// Words listed as a sentence lists them: "a, b and c".
fn listed(words: &[String]) -> String {
    match words {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What a mod adds to the browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contributions {
    search: Vec<Arc<SearchEngine>>,
    tracking: Vec<String>,
    /// A context, a chord as the manifest writes it, and what it runs
    /// there.
    keys: Vec<(KeyContext, String, Option<Invocation>)>,
    /// The commands it gives.
    commands: Vec<Declared>,
    /// The entries it adds to the command bar.
    palette: Vec<Listed>,
    /// A site, and the CSS its pages take.
    styles: Vec<(String, Arc<str>)>,
    /// A site, and the script run in its pages, named by its file.
    scripts: Vec<(String, SiteScript)>,
    themes: Vec<Arc<Theme>>,
    /// Its views, by their ids, in the order the manifest writes them.
    views: Vec<(String, Arc<ViewSource>)>,
    /// The layouts of the window it gives.
    layouts: Vec<Arc<WindowLayout>>,
    /// The hosts its views may reach.
    network: Network,
    /// The options it declares, which the user changes on the Mods page.
    options: Options,
}

/// Where a mod's view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ViewPlace {
    /// Under the tabs, in the layouts with a sidebar: the slot
    /// `sidebar-bottom` of the layout.
    Sidebar,
    /// Under the sites of the new tab page, in every layout.
    NewTab,
    /// Above the tabs: the slot `sidebar-top` of the layout.
    SidebarTop,
    /// In the toolbar, beside the downloads: the sidebar's, or the bar at
    /// the top of the window.
    Toolbar,
    /// Over the window, opened by another view of its mod with
    /// `cx.openOverlay`: a card that hangs from the pointer.
    Popover,
    /// Over the window, opened as a popover is: a dialog in its middle.
    Dialog,
    /// A page of its own in a tab, at `about:mod/<mod>/<view>`.
    Page,
}

impl ViewPlace {
    pub const ALL: [ViewPlace; 7] = [
        ViewPlace::Sidebar,
        ViewPlace::NewTab,
        ViewPlace::SidebarTop,
        ViewPlace::Toolbar,
        ViewPlace::Popover,
        ViewPlace::Dialog,
        ViewPlace::Page,
    ];

    /// What the view is called where the user reads of it: "its sidebar
    /// view".
    pub fn view_named(self) -> &'static str {
        match self {
            ViewPlace::Sidebar | ViewPlace::SidebarTop => "sidebar view",
            ViewPlace::NewTab => "new tab view",
            ViewPlace::Toolbar => "toolbar view",
            ViewPlace::Popover => "popover",
            ViewPlace::Dialog => "dialog",
            ViewPlace::Page => "page",
        }
    }

    /// The manifest's field that adds a view here: the views of the places
    /// that came later are all under `views`.
    pub fn field(self) -> &'static str {
        match self {
            ViewPlace::Sidebar => "sidebar",
            ViewPlace::NewTab => "new-tab",
            _ => "views",
        }
    }

    /// How a manifest's `place` and a layout's `slot` name it.
    pub fn name(self) -> &'static str {
        match self {
            ViewPlace::Sidebar => "sidebar-bottom",
            ViewPlace::NewTab => "new-tab",
            ViewPlace::SidebarTop => "sidebar-top",
            ViewPlace::Toolbar => "toolbar",
            ViewPlace::Popover => "popover",
            ViewPlace::Dialog => "dialog",
            ViewPlace::Page => "page",
        }
    }

    /// The place `name` names.
    /// `sidebar` is another name for the foot of the sidebar.
    pub fn named(name: &str) -> Option<Self> {
        if name == "sidebar" {
            return Some(ViewPlace::Sidebar);
        }
        Self::ALL.into_iter().find(|place| place.name() == name)
    }

    /// The place is a slot of the sidebar.
    pub fn in_sidebar(self) -> bool {
        matches!(self, ViewPlace::Sidebar | ViewPlace::SidebarTop)
    }

    /// A view of this place shows only when it is asked for: opened over
    /// the window, or as a page.
    pub fn on_demand(self) -> bool {
        matches!(
            self,
            ViewPlace::Popover | ViewPlace::Dialog | ViewPlace::Page
        )
    }
}

/// A view a mod adds to the sidebar or the new tab page: a script of its
/// folder, which says what the view shows. See the `mod-views` crate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewSource {
    /// Where it shows, unless a layout names it.
    pub place: ViewPlace,
    /// What a page's tab, a popover or a dialog is called: the mod's name
    /// when it says nothing.
    pub title: Option<String>,
    /// The script's file, in the mod's folder.
    pub file: String,
    /// What the script holds.
    pub script: Arc<str>,
    /// What the manifest gives the view to start with, as JSON: an object,
    /// empty when it gives nothing.
    pub props: String,
    /// The hosts the view may reach: those its mod declares.
    pub network: Network,
}

/// A view of a mod that is on, in one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModView {
    /// The id of the mod.
    pub id: String,
    /// The id of the view, among those of its mod.
    pub view_id: String,
    /// What the mod calls itself.
    pub name: String,
    pub view: Arc<ViewSource>,
    /// What each of the mod's options is now, as a JSON object: the view
    /// reads it as `cx.options()`.
    pub options: String,
}

/// The longest the props of a view are, written as JSON.
const PROPS_LENGTH: usize = 16 * 1024;

impl Contributions {
    /// The first view it adds to a place.
    pub fn view(&self, place: ViewPlace) -> Option<&ViewSource> {
        self.views
            .iter()
            .map(|(_, view)| &**view)
            .find(|view| view.place == place)
    }

    /// Its views, by their ids.
    pub fn views(&self) -> impl Iterator<Item = (&str, &ViewSource)> {
        self.views.iter().map(|(id, view)| (id.as_str(), &**view))
    }

    /// The layouts it gives.
    pub fn layouts(&self) -> &[Arc<WindowLayout>] {
        &self.layouts
    }

    /// What it adds, as the mod `id` adds it: its layouts are named by
    /// that id.
    fn of_mod(mut self, id: &str) -> Self {
        for layout in &mut self.layouts {
            *layout = Arc::new(layout.of_mod(id));
        }
        self
    }

    /// The options it declares.
    pub fn options(&self) -> &Options {
        &self.options
    }

    /// The sites it restyles.
    pub fn styled_sites(&self) -> impl Iterator<Item = &str> {
        self.styles.iter().map(|(site, _)| site.as_str())
    }

    /// The sites it runs a script in.
    pub fn scripted_sites(&self) -> impl Iterator<Item = &str> {
        self.scripts.iter().map(|(site, _)| site.as_str())
    }

    /// The themes it gives the browser.
    pub fn themes(&self) -> &[Arc<Theme>] {
        &self.themes
    }

    /// The sites it has the command bar search.
    pub fn search(&self) -> &[Arc<SearchEngine>] {
        &self.search
    }

    /// The tracking parameters it has taken out of links, as its manifest
    /// writes them: a name, or the start of names followed by `*`.
    pub fn tracking(&self) -> &[String] {
        &self.tracking
    }

    /// How many keys it gives a command, or takes one from.
    pub fn keys(&self) -> usize {
        self.keys.len()
    }

    /// The titles of the commands it gives.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.commands.iter().map(|command| command.title.as_str())
    }

    /// The titles of the entries it adds to the command bar.
    pub fn palette(&self) -> impl Iterator<Item = &str> {
        self.palette.iter().map(|entry| entry.title.as_str())
    }

    /// The hosts its views may reach.
    pub fn network(&self) -> &Network {
        &self.network
    }

    pub fn is_empty(&self) -> bool {
        self.search.is_empty()
            && self.tracking.is_empty()
            && self.keys.is_empty()
            && self.styles.is_empty()
            && self.scripts.is_empty()
            && self.themes.is_empty()
            && self.views.is_empty()
            && self.layouts.is_empty()
            && self.commands.is_empty()
            && self.palette.is_empty()
    }
}

/// The mods the browser has, the shipped ones first, and what they add
/// together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mods {
    mods: Vec<Mod>,
}

impl Mods {
    /// The mods the browser comes with, as they are until the user turns
    /// any on or off.
    pub fn shipped() -> Self {
        let mods = SHIPPED
            .iter()
            .map(|shipped| {
                let (about, adds) = read_mod(shipped.id, shipped.manifest, &shipped.files())
                    .unwrap_or_else(|problem| panic!("shipped mod {}: {problem}", shipped.id));
                let adds = adds.of_mod(shipped.id);
                Mod {
                    id: shipped.id.to_string(),
                    origin: Origin::Shipped,
                    name: about.name,
                    description: about.description,
                    version: about.version,
                    author: about.author,
                    options: adds.options.values(None),
                    adds,
                    problem: None,
                    on: shipped.on,
                }
            })
            .collect();
        Self { mods }
    }

    /// The manifest of a shipped mod as it is written, for a user who wants
    /// one of their own to start from.
    pub fn shipped_manifest(id: &str) -> Option<&'static str> {
        SHIPPED
            .iter()
            .find_map(|shipped| (shipped.id == id).then_some(shipped.manifest))
    }

    /// The other files of a shipped mod's folder, by name: its scripts.
    pub fn shipped_files(id: &str) -> &'static [(&'static str, &'static str)] {
        SHIPPED
            .iter()
            .find_map(|shipped| (shipped.id == id).then_some(shipped.files))
            .unwrap_or_default()
    }

    /// The mods after the user's folder was read: the shipped ones, with
    /// `user`'s in place of those they share an id with and after the
    /// rest, by id. Those `switched` has off add nothing.
    ///
    /// `self` is what was in force until now. A manifest that cannot be
    /// followed leaves its mod adding what the mod of that id added then,
    /// and has it say what is wrong.
    #[must_use]
    pub fn read(&self, mut user: Vec<Source>, switched: &Switched) -> Self {
        let mut mods = Self::shipped().mods;
        user.sort_by(|a, b| a.id.cmp(&b.id));
        user.dedup_by(|later, earlier| later.id == earlier.id);
        for source in user {
            let read = match read_mod(&source.id, &source.manifest, &source.files) {
                Ok((about, adds)) => Mod {
                    adds: adds.of_mod(&source.id),
                    id: source.id,
                    origin: Origin::User,
                    name: about.name,
                    description: about.description,
                    version: about.version,
                    author: about.author,
                    problem: None,
                    on: true,
                    options: serde_json::Map::new(),
                },
                Err(problem) => match self.mods.iter().find(|before| before.id == source.id) {
                    Some(before) => Mod {
                        origin: Origin::User,
                        problem: Some(problem),
                        ..before.clone()
                    },
                    None => Mod {
                        name: source.id.clone(),
                        id: source.id,
                        origin: Origin::User,
                        description: String::new(),
                        version: String::new(),
                        author: String::new(),
                        adds: Contributions::default(),
                        problem: Some(problem),
                        on: true,
                        options: serde_json::Map::new(),
                    },
                },
            };
            match mods.iter_mut().find(|shipped| shipped.id == read.id) {
                Some(shipped) => *shipped = read,
                None => mods.push(read),
            }
        }
        for one in &mut mods {
            // A copy of a shipped mod comes as the shipped one does.
            let by_default = SHIPPED
                .iter()
                .find(|shipped| shipped.id == one.id)
                .is_none_or(|shipped| shipped.on);
            one.on = switched.is_on(&one.id, by_default);
            one.options = one.adds.options.values(switched.options.get(&one.id));
        }
        Self { mods }
    }

    /// The views the mods that are on add to a place, in their order: the
    /// shipped mods' first, then the user's.
    pub fn views(&self, place: ViewPlace) -> Vec<ModView> {
        self.mods
            .iter()
            .filter(|one| one.on)
            .flat_map(|one| {
                one.adds
                    .views
                    .iter()
                    .filter(move |(_, view)| view.place == place)
                    .map(|(view_id, view)| ModView {
                        id: one.id.clone(),
                        view_id: view_id.clone(),
                        name: one.name.clone(),
                        view: view.clone(),
                        options: serde_json::Value::Object(one.options.clone()).to_string(),
                    })
            })
            .collect()
    }

    /// The view `view` of the mod `id`, while that mod is on.
    pub fn view(&self, id: &str, view: &str) -> Option<ModView> {
        let one = self.mods.iter().find(|one| one.on && one.id == id)?;
        let (view_id, source) = one.adds.views.iter().find(|(had, _)| had == view)?;
        Some(ModView {
            id: one.id.clone(),
            view_id: view_id.clone(),
            name: one.name.clone(),
            view: source.clone(),
            options: serde_json::Value::Object(one.options.clone()).to_string(),
        })
    }

    /// Whether the view `view` of the mod `id` can be shown, and why not.
    pub fn availability(&self, id: &str, view: &str) -> Availability {
        match self.mods.iter().find(|one| one.id == id) {
            None => Availability::NotInstalled,
            Some(one) if !one.on => Availability::Off,
            Some(one) if !one.adds.views.iter().any(|(had, _)| had == view) => Availability::NoView,
            Some(_) => Availability::Shown,
        }
    }

    /// The layouts of the window the mods that are on give, the shipped
    /// ones first. Without any, the browser's own default is still there.
    pub fn layouts(&self) -> Vec<Arc<WindowLayout>> {
        let layouts: Vec<_> = self
            .in_force()
            .flat_map(|adds| adds.layouts.iter().cloned())
            .collect();
        if layouts.is_empty() {
            vec![default_layout()]
        } else {
            layouts
        }
    }

    /// The layout `chosen` names. One no mod gives any more is the
    /// default, or the first there is.
    pub fn layout(&self, chosen: &str) -> Arc<WindowLayout> {
        let layouts = self.layouts();
        layouts
            .iter()
            .find(|layout| layout.id() == chosen)
            .or_else(|| {
                layouts
                    .iter()
                    .find(|layout| layout.id() == layouts::DEFAULT)
            })
            .unwrap_or(&layouts[0])
            .clone()
    }

    /// The layout `chosen` names, with `values` for its options, as a
    /// window draws it.
    pub fn arrange(&self, chosen: &str, values: &OptionValues) -> Arranged {
        self.layout(chosen)
            .arrange(values, |id, view| self.availability(id, view))
    }

    /// Every mod, on or off, the shipped ones first.
    pub fn list(&self) -> &[Mod] {
        &self.mods
    }

    fn in_force(&self) -> impl Iterator<Item = &Contributions> {
        self.mods.iter().filter(|one| one.on).map(|one| &one.adds)
    }

    /// The sites that can be searched, a plain search going to the one
    /// whose bang is `chosen`. A bang two mods give is the later mod's.
    pub fn search(&self, chosen: &str) -> Search {
        Search::given(self.engines(), chosen, None)
    }

    /// The sites that can be searched as `settings` have it: with the
    /// engines the user added, after those of the mods, and the engines
    /// they chose. A bang the user gave is theirs, whatever a mod added
    /// since does with it.
    pub fn search_of(&self, settings: &Settings) -> Search {
        let mut engines = self.engines();
        for engine in settings.engines_added() {
            engines.retain(|(had, _)| had.bang != engine.bang);
            engines.push((Arc::new(engine), EngineFrom::User));
        }
        Search::given(engines, settings.search(), settings.image_search())
    }

    fn engines(&self) -> Vec<(Arc<SearchEngine>, EngineFrom)> {
        let mut engines: Vec<(Arc<SearchEngine>, EngineFrom)> = Vec::new();
        for one in self.mods.iter().filter(|one| one.on) {
            let from = match one.origin() {
                Origin::Shipped => EngineFrom::Browser,
                Origin::User => EngineFrom::Mod(one.name().to_string()),
            };
            for engine in &one.adds.search {
                let given = (engine.clone(), from.clone());
                match engines.iter_mut().find(|(had, _)| had.bang == engine.bang) {
                    Some(had) => *had = given,
                    None => engines.push(given),
                }
            }
        }
        engines
    }

    /// What the mods add to the looks of sites.
    pub fn site_styles(&self) -> SiteAdditions {
        SiteAdditions::of(self.in_force().flat_map(|adds| adds.styles.iter().cloned()))
    }

    /// The themes the browser can take, by their names. A name two mods
    /// give is the later mod's theme, as a bang is.
    pub fn themes(&self) -> Vec<Arc<Theme>> {
        let mut themes: Vec<Arc<Theme>> = Vec::new();
        for theme in self.in_force().flat_map(|adds| &adds.themes) {
            match themes.iter_mut().find(|had| had.name == theme.name) {
                Some(had) => *had = theme.clone(),
                None => themes.push(theme.clone()),
            }
        }
        themes
    }

    /// The scripts the mods run in the pages of sites, each named by its
    /// mod's folder and its file. The script of a mod with options reads
    /// them as `navi.options`, a constant of its own scope.
    pub fn site_scripts(&self) -> SiteAdditions<SiteScript> {
        SiteAdditions::of(self.mods.iter().filter(|one| one.on).flat_map(|one| {
            let options = (!one.adds.options.is_empty())
                .then(|| serde_json::Value::Object(one.options.clone()).to_string());
            one.adds.scripts.iter().map(move |(site, script)| {
                let name = format!("{}/{}", one.id, script.name);
                let text = match &options {
                    Some(options) => Arc::from(with_options(&script.text, options)),
                    None => script.text.clone(),
                };
                (site.clone(), SiteScript { name, text })
            })
        }))
    }

    /// The tracking parameters taken out of links.
    pub fn tracking(&self) -> Tracking {
        Tracking::of(self.in_force().flat_map(|adds| &adds.tracking))
    }

    /// The keys that run commands at `keyboard`: the ones the browser comes
    /// with, changed as the mods say, a later mod after an earlier one. A
    /// key a mod gives a command is the one shown next to it.
    ///
    /// The keymap knows the commands the mods in force give: a key given
    /// to the command of a mod that is off or gone binds nothing.
    pub fn keymap(&self, keyboard: Keyboard) -> Keymap {
        let mut keymap = Keymap::standard_for(keyboard);
        keymap.know(self.commands());
        let keys = self
            .mods
            .iter()
            .filter(|one| one.on)
            .flat_map(|one| one.adds.keys.iter().map(move |key| (&one.name, key)));
        for (by, (context, chord, command)) in keys {
            // Read once already, when the manifest was.
            let Ok(chord) = Chord::read_for(chord, keyboard) else {
                continue;
            };
            // No other keyboard than a Mac's has the key.
            if chord.cmd && keyboard != Keyboard::Mac {
                continue;
            }
            keymap.rebind_by(by, *context, chord, command.clone());
        }
        keymap
    }

    /// The commands the mods that are on give, in the order of the mods.
    pub fn commands(&self) -> Vec<ModCommand> {
        self.mods
            .iter()
            .filter(|one| one.on)
            .flat_map(|one| {
                one.adds.commands.iter().map(|declared| ModCommand {
                    mod_id: one.id.clone(),
                    mod_name: one.name.clone(),
                    id: declared.id.clone(),
                    title: declared.title.clone(),
                    words: declared.words.clone(),
                })
            })
            .collect()
    }

    /// The rows the mods that are on add to the command bar: each mod's
    /// commands, then the entries of its palette. An entry that runs the
    /// command of a mod that is off or gone is left out.
    pub fn palette(&self) -> Vec<PaletteEntry> {
        let commands = self.commands();
        let known = |runs: &Invocation| match runs {
            Invocation::Mod { name, .. } => commands.iter().any(|known| known.name() == *name),
            _ => true,
        };
        let mut entries = Vec::new();
        for one in self.mods.iter().filter(|one| one.on) {
            for command in commands.iter().filter(|command| command.mod_id == one.id) {
                entries.push(PaletteEntry {
                    title: command.title.clone(),
                    words: command.words.clone(),
                    source: one.name.clone(),
                    runs: command.invocation(),
                });
            }
            for listed in one.adds.palette.iter().filter(|listed| known(&listed.runs)) {
                entries.push(PaletteEntry {
                    title: listed.title.clone(),
                    words: listed.words.clone(),
                    source: one.name.clone(),
                    runs: listed.runs.clone(),
                });
            }
        }
        entries
    }
}

/// A site script given the values of its mod's options, `options` as a
/// JSON object, as the constant `navi`. The script is in a block of its
/// own under it, which may declare a `navi` of its own, and starts on the
/// same line: its errors keep their lines.
fn with_options(script: &str, options: &str) -> String {
    format!("const navi = Object.freeze({{ options: Object.freeze({options}) }}); {{ {script}\n}}")
}

/// What a manifest says of the mod itself.
struct About {
    name: String,
    description: String,
    version: String,
    author: String,
}

/// A manifest as it is written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    name: String,
    /// The versions of Navi the mod is for: read first, see [`compat`].
    #[serde(default, rename = "navi")]
    _navi: Option<IgnoredAny>,
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    search: Vec<EngineEntry>,
    #[serde(default)]
    tracking: Vec<String>,
    /// A chord, and the command it runs: `null` for none. Flat, or in
    /// sections by context: see [`key_context::sections`].
    #[serde(default)]
    keys: serde_json::Map<String, serde_json::Value>,
    /// The commands the mod gives, which its views run.
    #[serde(default)]
    commands: Vec<CommandEntry>,
    /// Entries of the command bar that run a command with arguments.
    #[serde(default)]
    palette: Vec<PaletteWritten>,
    /// A site, and the stylesheet of the mod's folder its pages take.
    #[serde(default)]
    styles: BTreeMap<String, String>,
    /// A site, and the script of the mod's folder run in its pages.
    #[serde(default)]
    scripts: BTreeMap<String, String>,
    /// A theme's name, and its colours.
    #[serde(default)]
    themes: BTreeMap<String, ThemeEntry>,
    /// A view in the sidebar.
    #[serde(default)]
    sidebar: Option<ViewEntry>,
    /// A view in the new tab page.
    #[serde(default, rename = "new-tab")]
    new_tab: Option<ViewEntry>,
    /// The hosts its views may reach.
    #[serde(default)]
    network: Vec<String>,
    /// Views, by their ids, each in the place it names.
    #[serde(default)]
    views: BTreeMap<String, NamedViewEntry>,
    /// The files of the mod's folder that are layouts of the window.
    #[serde(default)]
    layouts: Vec<String>,
    /// What the user can change of the mod, by key.
    #[serde(default)]
    options: options::Declared,
}

/// The layout the window takes when no mod gives one: the shipped
/// default, as it is written.
fn default_layout() -> Arc<WindowLayout> {
    let json = include_str!("../../../mods/layouts/sidebar-left.json");
    let layout = WindowLayout::read("layouts", "sidebar-left.json", json)
        .unwrap_or_else(|problem| panic!("the default layout: {problem}"));
    Arc::new(layout)
}

/// A view as a manifest's `views` writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NamedViewEntry {
    script: String,
    /// Where it shows.
    place: String,
    #[serde(default)]
    props: Option<serde_json::Map<String, serde_json::Value>>,
    /// What the tab of a page is called.
    #[serde(default)]
    title: Option<String>,
}

/// A view as a manifest writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViewEntry {
    /// The script of the mod's folder that draws it.
    script: String,
    /// What the view is given to start with.
    #[serde(default)]
    props: Option<serde_json::Map<String, serde_json::Value>>,
}

/// A theme as a manifest writes it: the colours of each mode it gives, by
/// their names.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ThemeEntry {
    #[serde(default)]
    light: BTreeMap<String, String>,
    #[serde(default)]
    dark: BTreeMap<String, String>,
}

/// Reads a manifest. The whole of it is refused for one thing that cannot
/// be followed, with words that say which: half a mod is not what its
/// author wrote.
fn read(
    manifest: &str,
    files: &BTreeMap<String, String>,
) -> Result<(About, Contributions), String> {
    // A file saved by some editors starts with a mark that is no part of it.
    let manifest = manifest.trim_start_matches('\u{feff}');
    if let Some(problem) = compat::problem_with(manifest, &compat::running()) {
        return Err(problem);
    }
    let manifest: Manifest = serde_json::from_str(manifest).map_err(|error| error.to_string())?;

    let name = manifest.name.trim();
    if name.is_empty() {
        return Err("the name is empty".into());
    }
    if name.chars().count() > NAME_LENGTH {
        return Err(format!("the name is longer than {NAME_LENGTH} characters"));
    }
    if manifest.description.chars().count() > DESCRIPTION_LENGTH {
        return Err(format!(
            "the description is longer than {DESCRIPTION_LENGTH} characters"
        ));
    }

    let mut search: Vec<Arc<SearchEngine>> = Vec::new();
    for entry in &manifest.search {
        let engine = SearchEngine::of(entry)
            .map_err(|problem| format!("search engine {:?}: {problem}", entry.name))?;
        if search.iter().any(|had| had.bang == engine.bang) {
            return Err(format!("the bang {:?} is given twice", engine.bang));
        }
        search.push(Arc::new(engine));
    }

    for pattern in &manifest.tracking {
        if let Some(problem) = tracking::problem_with(pattern) {
            return Err(format!("tracking parameter {pattern:?}: {problem}"));
        }
    }

    let keys = read_keys(manifest.keys)?;
    let commands = mod_commands::read_commands(manifest.commands)?;
    let palette = mod_commands::read_palette(manifest.palette)?;

    let styles = additions(Addition::Styles, manifest.styles, files)?
        .into_iter()
        .map(|(site, _, text)| (site, text))
        .collect();
    let scripts = additions(Addition::Scripts, manifest.scripts, files)?
        .into_iter()
        .map(|(site, name, text)| (site, SiteScript { name, text }))
        .collect();

    let mut themes = Vec::new();
    for (theme_name, entry) in manifest.themes {
        let theme_name = theme_name.trim().to_string();
        if theme_name.is_empty() || theme_name.chars().count() > NAME_LENGTH {
            return Err(format!(
                "a theme's name has from 1 to {NAME_LENGTH} characters"
            ));
        }
        if entry.light.is_empty() && entry.dark.is_empty() {
            return Err(format!(
                "the theme {theme_name:?} gives no colour: give \"light\", \"dark\" or both"
            ));
        }
        let mode = |mode: &str, written| {
            themes::read_colors(written)
                .map_err(|problem| format!("the theme {theme_name:?}, {mode}: {problem}"))
        };
        let light = mode("light", &entry.light)?;
        let dark = mode("dark", &entry.dark)?;
        themes.push(Arc::new(Theme {
            name: theme_name,
            light,
            dark,
        }));
    }

    let network = Network::read(&manifest.network)?;
    let mut views: Vec<(String, Arc<ViewSource>)> = Vec::new();
    for (place, entry) in [
        (ViewPlace::Sidebar, manifest.sidebar),
        (ViewPlace::NewTab, manifest.new_tab),
    ] {
        if let Some(entry) = entry {
            let source = view(place, place.field(), entry, None, files, &network)?;
            views.push((place.field().to_string(), Arc::new(source)));
        }
    }
    for (id, entry) in manifest.views {
        if !layouts::is_name(&id) {
            return Err(format!(
                "views: {id:?} is not an id: use small letters, digits and -, starting with a letter"
            ));
        }
        if views.iter().any(|(had, _)| *had == id) {
            return Err(format!(
                "views: the id {id:?} is the one of the view the field {id:?} adds"
            ));
        }
        let field = format!("views, {id:?}");
        let place = ViewPlace::named(&entry.place).ok_or_else(|| {
            format!(
                "{field}: there is no place {:?}: a view is in {}",
                entry.place,
                ViewPlace::ALL
                    .map(|place| format!("{:?}", place.name()))
                    .join(", ")
            )
        })?;
        let title = match entry.title.map(|title| title.trim().to_string()) {
            Some(title) if title.is_empty() || title.chars().count() > NAME_LENGTH => {
                return Err(format!(
                    "{field}: the title must be 1 to {NAME_LENGTH} characters"
                ));
            }
            Some(_)
                if !matches!(
                    place,
                    ViewPlace::Page | ViewPlace::Popover | ViewPlace::Dialog
                ) =>
            {
                return Err(format!(
                    "{field}: only a page, a popover or a dialog has a title"
                ));
            }
            title => title,
        };
        let source = view(
            place,
            &field,
            ViewEntry {
                script: entry.script,
                props: entry.props,
            },
            title,
            files,
            &network,
        )?;
        views.push((id, Arc::new(source)));
    }

    let mut window_layouts: Vec<Arc<WindowLayout>> = Vec::new();
    for file in manifest.layouts {
        if !is_layout_file(&file) {
            return Err(format!(
                "layouts: {file:?} is not a layout: name a .json file in the mod's folder"
            ));
        }
        let json = files
            .get(&file)
            .ok_or_else(|| format!("layouts: there is no {file:?} in the mod's folder"))?;
        // The mod's id is not known here: the layout is named by its file
        // until the mod is.
        let layout = WindowLayout::read("", &file, json)
            .map_err(|problem| format!("layouts, {file:?}: {problem}"))?;
        if window_layouts.iter().any(|had| had.id() == layout.id()) {
            return Err(format!("layouts: {file:?} is there twice"));
        }
        window_layouts.push(Arc::new(layout));
    }
    let options = options::read(manifest.options)?;

    Ok((
        About {
            name: name.to_string(),
            description: manifest.description.trim().to_string(),
            version: manifest.version.trim().to_string(),
            author: manifest.author.trim().to_string(),
        },
        Contributions {
            search,
            tracking: manifest.tracking,
            keys,
            commands,
            palette,
            styles,
            scripts,
            themes,
            views,
            layouts: window_layouts,
            network,
            options,
        },
    ))
}

/// Reads the manifest of the mod `id`: as [`read`], and a command of the
/// mod itself that its keys or its palette name has to be one it gives.
fn read_mod(
    id: &str,
    manifest: &str,
    files: &BTreeMap<String, String>,
) -> Result<(About, Contributions), String> {
    let (about, adds) = read(manifest, files)?;
    let own = |runs: &Invocation| match runs.of_a_mod() {
        Some((mod_id, command)) if mod_id == id => {
            adds.commands.iter().any(|declared| declared.id == command)
        }
        _ => true,
    };
    for (_, chord, command) in &adds.keys {
        if let Some(command) = command.as_ref().filter(|command| !own(command)) {
            return Err(format!("key {chord:?}: {}", no_such_command(command)));
        }
    }
    if let Some(listed) = adds.palette.iter().find(|listed| !own(&listed.runs)) {
        return Err(format!(
            "the palette entry {:?}: {}",
            listed.title,
            no_such_command(&listed.runs)
        ));
    }
    Ok((about, adds))
}

fn no_such_command(command: &Invocation) -> String {
    let (_, id) = command.of_a_mod().unwrap_or_default();
    format!("the mod gives no command {id:?}: give it in \"commands\"")
}

/// Reads a manifest's `keys`, flat or in sections by context. Each chord
/// has to be read at every keyboard, and a section gives each key once.
fn read_keys(
    keys: serde_json::Map<String, serde_json::Value>,
) -> Result<Vec<(KeyContext, String, Option<Invocation>)>, String> {
    let mut read = Vec::new();
    for (context, entries) in key_context::sections(keys)? {
        let mut seen: Vec<(Keyboard, Chord, String)> = Vec::new();
        for (written, command) in entries {
            for keyboard in [Keyboard::Pc, Keyboard::Mac] {
                let chord =
                    Chord::read_for(&written, keyboard).map_err(|error| error.to_string())?;
                if let Some((_, _, other)) = seen
                    .iter()
                    .find(|(at, had, _)| *at == keyboard && *had == chord)
                {
                    let at = match keyboard {
                        Keyboard::Pc => "on a PC",
                        Keyboard::Mac => "on a Mac",
                    };
                    return Err(format!(
                        "the keys {other:?} and {written:?} are the same {at}: give each key once"
                    ));
                }
                seen.push((keyboard, chord, written.clone()));
            }
            let command = match command {
                serde_json::Value::Null => None,
                command => Some(
                    Invocation::read(&command)
                        .map_err(|problem| format!("key {written:?}: {problem}"))?,
                ),
            };
            read.push((context, written, command));
        }
    }
    Ok(read)
}

/// The view a manifest adds to a place, with its script from `files`.
/// `field` says where the manifest writes it.
fn view(
    place: ViewPlace,
    field: &str,
    entry: ViewEntry,
    title: Option<String>,
    files: &BTreeMap<String, String>,
    network: &Network,
) -> Result<ViewSource, String> {
    let file = entry.script;
    if !Addition::Scripts.names(&file) {
        return Err(format!(
            "{field}: the script {file:?} is not a script: name a .js file of the mod's folder"
        ));
    }
    let script = files
        .get(&file)
        .ok_or_else(|| format!("{field}: the script: there is no {file:?} in the mod's folder"))?;
    let props = serde_json::Value::Object(entry.props.unwrap_or_default()).to_string();
    if props.len() > PROPS_LENGTH {
        return Err(format!(
            "{field}: the props are longer than {} KiB",
            PROPS_LENGTH / 1024
        ));
    }
    Ok(ViewSource {
        place,
        title,
        file,
        script: Arc::from(script.as_str()),
        props,
        network: network.clone(),
    })
}

/// The additions of one kind a manifest gives the sites it names, as
/// `named` names the files of the mod's folder they are in: each site,
/// with the file and what it holds.
fn additions(
    addition: Addition,
    named: BTreeMap<String, String>,
    files: &BTreeMap<String, String>,
) -> Result<Vec<(String, String, Arc<str>)>, String> {
    let field = addition.field();
    named
        .into_iter()
        .map(|(site, file)| {
            if let Some(problem) = site_additions::problem_with(&site) {
                return Err(format!("{field} for {site:?}: {problem}"));
            }
            if !addition.names(&file) {
                return Err(format!(
                    "{field} for {site:?}: {file:?} is not a {}: name a {} file of the mod's folder",
                    addition.file(),
                    addition.extension(),
                ));
            }
            let text = files.get(&file).ok_or_else(|| {
                format!("{field} for {site:?}: there is no {file:?} in the mod's folder")
            })?;
            Ok((site, file, Arc::from(text.as_str())))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layouts::{OptionValue, Side, Top};
    use crate::{Command, address::Destination};

    fn source(id: &str, manifest: &str) -> Source {
        Source::of(id, manifest)
    }

    fn with_files(id: &str, manifest: &str, files: &[(&str, &str)]) -> Source {
        Source {
            files: files
                .iter()
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .collect(),
            ..Source::of(id, manifest)
        }
    }

    #[test]
    fn a_mod_restyles_the_sites_it_names_with_stylesheets_of_its_folder() {
        let manifest = r#"{
            "name": "Calmer",
            "styles": { "github.com": "github.css", "example.org": "plain.css" }
        }"#;
        let mods = Mods::shipped().read(
            vec![with_files(
                "calmer",
                manifest,
                &[
                    ("github.css", ".header { display: none }"),
                    ("plain.css", "body { font: 16px serif }"),
                ],
            )],
            &Switched::default(),
        );
        let styles = mods.site_styles();
        let for_url = |url| styles.for_url(url).concat();
        assert_eq!(
            for_url("https://gist.github.com/"),
            ".header { display: none }"
        );
        assert_eq!(for_url("https://example.org/"), "body { font: 16px serif }");
        assert_eq!(for_url("https://example.com/"), "");
        let calmer = mods
            .list()
            .iter()
            .find(|one| one.id() == "calmer")
            .expect("listed");
        assert_eq!(calmer.adds().styled_sites().count(), 2);

        let off = Switched::off(["calmer"]);
        assert!(
            Mods::shipped()
                .read(
                    vec![with_files(
                        "calmer",
                        manifest,
                        &[("github.css", ""), ("plain.css", "")]
                    )],
                    &off
                )
                .site_styles()
                .is_empty()
        );
    }

    #[test]
    fn styles_that_cannot_be_followed_say_why() {
        let read_with = |styles: &str, files: &[(&str, &str)]| {
            let manifest = format!(r#"{{ "name": "Styles", "styles": {styles} }}"#);
            let files = files
                .iter()
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .collect();
            read(&manifest, &files).map(|_| ())
        };
        assert!(read_with(r#"{ "github.com": "a.css" }"#, &[("a.css", "")]).is_ok());
        let missing = read_with(r#"{ "github.com": "a.css" }"#, &[]).expect_err("no file");
        assert!(missing.contains("there is no"), "{missing}");
        let script =
            read_with(r#"{ "github.com": "a.js" }"#, &[("a.js", "")]).expect_err("a script");
        assert!(script.contains("not a stylesheet"), "{script}");
        let address = read_with(r#"{ "https://github.com": "a.css" }"#, &[("a.css", "")])
            .expect_err("an address");
        assert!(address.contains("without a scheme"), "{address}");
    }

    #[test]
    fn a_mod_runs_scripts_of_its_folder_in_the_sites_it_names() {
        let manifest = r#"{
            "name": "Quieter",
            "scripts": { "youtube.com": "quiet.js" }
        }"#;
        let mods = Mods::shipped().read(
            vec![with_files(
                "quieter",
                manifest,
                &[("quiet.js", "document.title = 'quiet'")],
            )],
            &Switched::default(),
        );
        let scripts = mods.site_scripts();
        assert_eq!(
            scripts.for_url("https://www.youtube.com/watch"),
            [SiteScript {
                name: "quieter/quiet.js".into(),
                text: Arc::from("document.title = 'quiet'"),
            }]
        );
        assert!(scripts.for_url("https://example.org/").is_empty());
        assert!(mods.site_styles().is_empty());
        let quieter = mods
            .list()
            .iter()
            .find(|one| one.id() == "quieter")
            .expect("listed");
        assert_eq!(quieter.adds().scripted_sites().count(), 1);

        let read_with = |scripts: &str, files: &[(&str, &str)]| {
            let manifest = format!(r#"{{ "name": "Scripts", "scripts": {scripts} }}"#);
            let files = files
                .iter()
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .collect();
            read(&manifest, &files).map(|_| ())
        };
        let stylesheet =
            read_with(r#"{ "github.com": "a.css" }"#, &[("a.css", "")]).expect_err("a stylesheet");
        assert!(stylesheet.contains("not a script"), "{stylesheet}");
        let missing = read_with(r#"{ "github.com": "a.js" }"#, &[]).expect_err("no file");
        assert!(missing.contains("scripts for"), "{missing}");
        assert!(names_file("a.js") && names_file("a.css") && !names_file(".js"));
    }

    #[test]
    fn a_mod_gives_themes_by_name_and_a_later_mod_s_wins() {
        let nord = r##"{
            "name": "Nord",
            "themes": {
                "Nord": { "dark": { "canvas": "#2e3440", "accent": "#88c0d0" } },
                "Paper": { "light": { "canvas": "#fdfaf3" }, "dark": { "canvas": "#222" } }
            }
        }"##;
        let other =
            r##"{ "name": "Other", "themes": { "Nord": { "light": { "ink": "#000" } } } }"##;
        let mods = with(vec![Source::of("nord", nord), Source::of("other", other)]);
        let themes = mods.themes();
        let names: Vec<&str> = themes.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Nord", "Paper"]);
        assert!(themes[0].dark.is_empty() && themes[0].light.contains_key("ink"));
        assert_eq!(themes[1].light.len(), 1);
        let listed = mods
            .list()
            .iter()
            .find(|one| one.id() == "nord")
            .expect("listed");
        assert_eq!(listed.adds().themes().len(), 2);

        for (themes, problem) in [
            (r##"{ "Empty": {} }"##, "gives no colour"),
            (
                r##"{ "Odd": { "dark": { "sky": "#000" } } }"##,
                "there is no colour",
            ),
            (
                r##"{ "Odd": { "dark": { "ink": "blue" } } }"##,
                "not a colour",
            ),
            (
                r##"{ "Odd": { "dim": { "ink": "#000" } } }"##,
                "unknown field",
            ),
            (
                r##"{ " ": { "dark": { "ink": "#000" } } }"##,
                "a theme's name",
            ),
        ] {
            let manifest = format!(r#"{{ "name": "Themes", "themes": {themes} }}"#);
            let error = read(&manifest, &BTreeMap::new())
                .map(|_| ())
                .expect_err(themes);
            assert!(error.contains(problem), "{themes}: {error}");
        }
    }

    fn with(sources: Vec<Source>) -> Mods {
        Mods::shipped().read(sources, &Switched::default())
    }

    fn one<'a>(mods: &'a Mods, id: &str) -> &'a Mod {
        mods.list()
            .iter()
            .find(|one| one.id() == id)
            .unwrap_or_else(|| panic!("no mod {id}"))
    }

    const KAGI: &str = r#"{
        "name": "Kagi",
        "search": [{ "name": "Kagi", "bang": "k", "url": "https://kagi.com/search?q=%s" }]
    }"#;

    #[test]
    fn the_browser_comes_with_its_search_engines_and_its_tracking_names() {
        let mods = Mods::shipped();
        let ids: Vec<_> = mods.list().iter().map(Mod::id).collect();
        assert_eq!(
            ids,
            [
                "search-engines",
                "clean-links",
                "layouts",
                "focus-timer",
                "tasks"
            ]
        );
        assert!(
            mods.list()
                .iter()
                .all(|one| { one.origin() == Origin::Shipped && one.problem().is_none() })
        );
        let search = mods.search("ddg");
        assert_eq!(search.chosen().name, "DuckDuckGo");
        assert_eq!(search.engines().len(), 9);
        assert!(!mods.tracking().is_empty());
    }

    #[test]
    fn a_shipped_mod_that_shows_itself_waits_to_be_turned_on() {
        let mods = Mods::shipped();
        assert!(one(&mods, "search-engines").is_on() && one(&mods, "clean-links").is_on());
        let timer = one(&mods, "focus-timer");
        assert!(!timer.is_on());
        assert!(timer.adds().view(ViewPlace::Sidebar).is_some());
        assert!(mods.views(ViewPlace::Sidebar).is_empty());

        let on = Switched {
            on: BTreeSet::from(["focus-timer".to_string()]),
            ..Switched::default()
        };
        let mods = mods.read(vec![], &on);
        let views = mods.views(ViewPlace::Sidebar);
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].id, "focus-timer");
        assert_eq!(views[0].view.file, "focus-timer.js");
        // Turned on, then off again, it is off.
        let off = Switched {
            off: on.on.clone(),
            ..on
        };
        assert!(!one(&mods.read(vec![], &off), "focus-timer").is_on());
    }

    #[test]
    fn a_mod_adds_a_view_to_the_new_tab_page_apart_from_its_sidebar_view() {
        let manifest = r#"{
            "name": "Notes",
            "sidebar": { "script": "side.js" },
            "new-tab": { "script": "page.js", "props": { "lines": 3 } }
        }"#;
        let mods = with(vec![with_files(
            "notes",
            manifest,
            &[("side.js", "// side"), ("page.js", "// page")],
        )]);
        let page = mods.views(ViewPlace::NewTab);
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].view.file, "page.js");
        assert_eq!(page[0].view.props, r#"{"lines":3}"#);
        assert_eq!(mods.views(ViewPlace::Sidebar)[0].view.file, "side.js");

        let only_page = r#"{ "name": "Page", "new-tab": { "script": "page.js" } }"#;
        let mods = with(vec![with_files("page", only_page, &[("page.js", "")])]);
        assert!(mods.views(ViewPlace::Sidebar).is_empty());
        assert_eq!(mods.views(ViewPlace::NewTab).len(), 1);

        let missing = r#"{ "name": "Page", "new-tab": { "script": "gone.js" } }"#;
        let problem = read(missing, &BTreeMap::new())
            .map(|_| ())
            .expect_err("no file");
        assert!(problem.starts_with("new-tab:"), "{problem}");
    }

    #[test]
    fn a_shipped_mod_has_its_files_to_start_from() {
        for one in Mods::shipped().list() {
            let manifest = Mods::shipped_manifest(one.id()).expect("a shipped mod");
            let files = Mods::shipped_files(one.id())
                .iter()
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .collect();
            assert!(read(manifest, &files).is_ok(), "{}", one.id());
        }
        assert_eq!(Mods::shipped_manifest("kagi"), None);
        assert!(Mods::shipped_files("kagi").is_empty());
    }

    #[test]
    fn a_mod_s_views_reach_the_hosts_it_declares_and_its_summary_names_them() {
        let manifest = r#"{
            "name": "Weather",
            "description": "Today's weather.",
            "network": ["api.example.com", "*.example.org"],
            "new-tab": { "script": "weather.js" }
        }"#;
        let mods = with(vec![with_files(
            "weather",
            manifest,
            &[("weather.js", "export default class {}")],
        )]);
        let views = mods.views(ViewPlace::NewTab);
        let network = &views[0].view.network;
        assert_eq!(network.hosts(), ["api.example.com", "*.example.org"]);
        assert!(network.allows("https://api.example.com/today").is_ok());
        assert!(network.allows("https://elsewhere.example.net/").is_err());
        assert_eq!(
            one(&mods, "weather").summary(),
            "Today's weather. Adds a view in the new tab page. Connects to api.example.com and \
             *.example.org."
        );

        // A mod that declares none reaches none.
        let quiet = r#"{ "name": "Quiet", "sidebar": { "script": "q.js" } }"#;
        let mods = with(vec![with_files("quiet", quiet, &[("q.js", "")])]);
        assert!(mods.views(ViewPlace::Sidebar)[0].view.network.is_empty());
        assert_eq!(one(&mods, "quiet").summary(), "Adds a view in the sidebar.");

        // A host that cannot be declared refuses the manifest.
        let wide = r#"{ "name": "Wide", "network": ["*.com"] }"#;
        let mods = with(vec![source("wide", wide)]);
        let problem = one(&mods, "wide").problem().expect("refused");
        assert!(problem.starts_with("network: \"*.com\""), "{problem}");
    }

    #[test]
    fn a_mod_adds_a_view_to_the_sidebar_drawn_by_a_script_of_its_folder() {
        let manifest = r#"{
            "name": "Clock",
            "sidebar": { "script": "clock.js", "props": { "seconds": true } }
        }"#;
        let mods = with(vec![with_files(
            "clock",
            manifest,
            &[("clock.js", "export default class {}")],
        )]);
        let views = mods.views(ViewPlace::Sidebar);
        assert_eq!(views.len(), 1);
        let clock = &views[0];
        assert_eq!((clock.id.as_str(), clock.name.as_str()), ("clock", "Clock"));
        assert_eq!(&*clock.view.script, "export default class {}");
        assert_eq!(clock.view.props, r#"{"seconds":true}"#);

        // Off, it is not in the sidebar.
        let mods = mods.read(
            vec![with_files(
                "clock",
                manifest,
                &[("clock.js", "export default class {}")],
            )],
            &Switched::off(["clock"]),
        );
        assert!(mods.views(ViewPlace::Sidebar).is_empty());

        let read_with = |sidebar: &str, files: &[(&str, &str)]| {
            let manifest = format!(r#"{{ "name": "View", "sidebar": {sidebar} }}"#);
            let files = files
                .iter()
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .collect();
            read(&manifest, &files).map(|_| ())
        };
        let no_props = read_with(r#"{ "script": "a.js" }"#, &[("a.js", "")]);
        assert!(no_props.is_ok());
        let missing = read_with(r#"{ "script": "a.js" }"#, &[]).expect_err("no file");
        assert!(missing.contains("there is no \"a.js\""), "{missing}");
        let stylesheet =
            read_with(r#"{ "script": "a.css" }"#, &[("a.css", "")]).expect_err("not a script");
        assert!(stylesheet.contains("not a script"), "{stylesheet}");
        let props = read_with(r#"{ "script": "a.js", "props": [1] }"#, &[("a.js", "")])
            .expect_err("props that are not an object");
        assert!(props.contains("map"), "{props}");
        let misspelled =
            read_with(r#"{ "scirpt": "a.js" }"#, &[("a.js", "")]).expect_err("a misspelled field");
        assert!(misspelled.contains("scirpt"), "{misspelled}");
    }

    const WITH_OPTIONS: &str = r#"{
        "name": "Timer",
        "sidebar": { "script": "timer.js" },
        "scripts": { "example.org": "page.js" },
        "options": {
            "warnAt": { "kind": "number", "label": "Warn after", "min": 1, "max": 120, "default": 25, "unit": "min" },
            "sounds": { "kind": "switch", "label": "Play sounds", "default": true }
        }
    }"#;

    fn timer(switched: &Switched) -> Mods {
        Mods::shipped().read(
            vec![with_files(
                "timer",
                WITH_OPTIONS,
                &[("timer.js", "// view"), ("page.js", "go(navi.options)")],
            )],
            switched,
        )
    }

    #[test]
    fn a_mod_s_options_are_its_defaults_until_the_user_chooses() {
        let mods = timer(&Switched::default());
        let declared = one(&mods, "timer").adds().options();
        assert_eq!(declared.iter().count(), 2);
        assert_eq!(one(&mods, "timer").options()["warnAt"], 25);
        let given: serde_json::Value =
            serde_json::from_str(&mods.views(ViewPlace::Sidebar)[0].options).expect("JSON");
        assert_eq!(given, serde_json::json!({ "sounds": true, "warnAt": 25 }));

        let chosen = Switched {
            options: BTreeMap::from([(
                "timer".to_string(),
                serde_json::json!({ "warnAt": 40, "sounds": "loud" })
                    .as_object()
                    .cloned()
                    .expect("an object"),
            )]),
            ..Switched::default()
        };
        let mods = timer(&chosen);
        let values = one(&mods, "timer").options();
        assert_eq!(values["warnAt"], 40);
        // What does not fit gives way to the default.
        assert_eq!(values["sounds"], true);
        // The view keeps its source: it is drawn again, not started again.
        assert_eq!(
            mods.views(ViewPlace::Sidebar)[0].view,
            timer(&Switched::default()).views(ViewPlace::Sidebar)[0].view
        );
    }

    #[test]
    fn a_site_script_reads_its_mod_s_options_on_its_own_first_line() {
        let mods = timer(&Switched::default());
        let scripts = mods.site_scripts();
        let script = &scripts.for_url("https://example.org/")[0];
        let options = serde_json::Value::Object(one(&mods, "timer").options().clone());
        assert_eq!(
            &*script.text,
            format!(
                "const navi = Object.freeze({{ options: Object.freeze({options}) }}); {{ go(navi.options)\n}}"
            )
        );
        // A mod without options has its script as it is written.
        let plain = r#"{ "name": "P", "scripts": { "example.org": "p.js" } }"#;
        let mods = with(vec![with_files("p", plain, &[("p.js", "go()")])]);
        assert_eq!(
            &*mods.site_scripts().for_url("https://example.org/")[0].text,
            "go()"
        );
    }

    #[test]
    fn options_that_cannot_be_followed_refuse_the_manifest() {
        let said = problem(
            r#"{ "name": "A", "options": { "x": { "kind": "number", "label": "X", "max": 1, "default": 2 } } }"#,
        );
        assert!(said.starts_with("option \"x\":"), "{said}");
    }

    #[test]
    fn a_mod_names_its_views_and_says_where_each_shows() {
        let manifest = r#"{
            "name": "Notes",
            "sidebar": { "script": "side.js" },
            "views": {
                "pinned": { "script": "pinned.js", "place": "sidebar-top" },
                "count": { "script": "count.js", "place": "toolbar" },
                "picker": { "script": "picker.js", "place": "popover" },
                "all": { "script": "all.js", "place": "page", "title": "All notes" }
            }
        }"#;
        let files = [
            ("side.js", ""),
            ("pinned.js", ""),
            ("count.js", ""),
            ("picker.js", ""),
            ("all.js", ""),
        ];
        let mods = with(vec![with_files("notes", manifest, &files)]);
        let ids = |place| {
            mods.views(place)
                .into_iter()
                .map(|view| view.view_id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(ViewPlace::Sidebar), ["sidebar"]);
        assert_eq!(ids(ViewPlace::SidebarTop), ["pinned"]);
        assert_eq!(ids(ViewPlace::Toolbar), ["count"]);
        assert_eq!(ids(ViewPlace::Popover), ["picker"]);
        let page = mods.view("notes", "all").expect("the page");
        assert_eq!(page.view.place, ViewPlace::Page);
        assert_eq!(page.view.title.as_deref(), Some("All notes"));
        assert_eq!(mods.availability("notes", "all"), Availability::Shown);
        assert_eq!(mods.availability("notes", "gone"), Availability::NoView);
        assert_eq!(mods.availability("gone", "all"), Availability::NotInstalled);
        let off = mods.read(
            vec![with_files("notes", manifest, &files)],
            &Switched::off(["notes"]),
        );
        assert_eq!(off.availability("notes", "all"), Availability::Off);
        assert!(off.view("notes", "all").is_none());

        for (views, words) in [
            (
                r#"{ "Bad": { "script": "a.js", "place": "page" } }"#,
                "not an id",
            ),
            (
                r#"{ "a": { "script": "a.js", "place": "attic" } }"#,
                "no place \"attic\"",
            ),
            (
                r#"{ "a": { "script": "a.js", "place": "toolbar", "title": "A" } }"#,
                "only a page, a popover or a dialog has a title",
            ),
            (
                r#"{ "sidebar": { "script": "a.js", "place": "page" } }"#,
                "the field \"sidebar\"",
            ),
            (
                r#"{ "a": { "script": "b.js", "place": "page" } }"#,
                "there is no \"b.js\"",
            ),
        ] {
            let manifest = format!(
                r#"{{ "name": "V", "sidebar": {{ "script": "a.js" }}, "views": {views} }}"#
            );
            let files = BTreeMap::from([("a.js".to_string(), String::new())]);
            let said = read(&manifest, &files).map(|_| ()).expect_err(views);
            assert!(said.contains(words), "{views}: {said}");
        }
    }

    /// The example of a mod that lays out the window, in the repository.
    fn reading_desk() -> Source {
        let file = |name: &str, text: &str| (name.to_string(), text.to_string());
        Source {
            files: BTreeMap::from([
                file(
                    "desk.json",
                    include_str!("../../../mods/examples/reading-desk/desk.json"),
                ),
                file(
                    "note.js",
                    include_str!("../../../mods/examples/reading-desk/note.js"),
                ),
                file(
                    "list-button.js",
                    include_str!("../../../mods/examples/reading-desk/list-button.js"),
                ),
                file(
                    "list.js",
                    include_str!("../../../mods/examples/reading-desk/list.js"),
                ),
                file(
                    "shelf.js",
                    include_str!("../../../mods/examples/reading-desk/shelf.js"),
                ),
            ]),
            ..Source::of(
                "reading-desk",
                include_str!("../../../mods/examples/reading-desk/mod.json"),
            )
        }
    }

    #[test]
    fn the_example_layout_places_its_views_and_follows_its_options() {
        let mods = with(vec![reading_desk()]);
        assert!(mods.list().iter().all(|one| one.problem().is_none()));
        let desk = mods.layout("reading-desk/desk");
        assert_eq!(desk.id(), "reading-desk/desk");

        let arranged = mods.arrange(desk.id(), &OptionValues::new());
        assert_eq!(arranged.frame.sidebar, Some(Side::Right));
        assert!(arranged.missing.is_empty());
        assert_eq!(
            arranged.named_views(),
            BTreeSet::from([("reading-desk".to_string(), "note".to_string())])
        );
        // Named by a block, the note is not also in its slot.
        assert_eq!(mods.views(ViewPlace::Toolbar).len(), 1);
        assert_eq!(
            mods.views(ViewPlace::Popover)[0].view.title.as_deref(),
            Some("Reading list")
        );

        let values = OptionValues::from([
            ("side".to_string(), OptionValue::Choice("none".to_string())),
            ("note".to_string(), OptionValue::Switch(false)),
        ]);
        let arranged = mods.arrange(desk.id(), &values);
        assert_eq!(arranged.frame.sidebar, None);
        assert_eq!(arranged.frame.top, Top::TabsOverAddress);

        // The mod off, its layout goes with it, and the window has the
        // default again.
        let off = Mods::shipped().read(vec![reading_desk()], &Switched::off(["reading-desk"]));
        assert_eq!(off.layout("reading-desk/desk").id(), layouts::DEFAULT);
    }

    #[test]
    fn a_mod_gives_layouts_of_the_window_named_by_its_id() {
        let layout = r#"{ "name": "Wide", "sidebar": [{ "block": "tabs" }] }"#;
        let manifest = r#"{ "name": "Wide", "layouts": ["wide.json"] }"#;
        let mods = with(vec![with_files("wide", manifest, &[("wide.json", layout)])]);
        let ids: Vec<String> = mods
            .layouts()
            .iter()
            .map(|layout| layout.id().to_string())
            .collect();
        assert_eq!(ids.last().map(String::as_str), Some("wide/wide"));
        assert_eq!(mods.arrange("wide/wide", &OptionValues::new()).name, "Wide");
        assert!(names_file("wide.json") && !names_file(MANIFEST) && !names_file(".source.json"));

        let broken = r#"{ "name": "Wide", "layouts": ["wide.json"] }"#;
        let files = BTreeMap::from([("wide.json".to_string(), "{".to_string())]);
        let said = read(broken, &files)
            .map(|_| ())
            .expect_err("a broken layout");
        assert!(said.starts_with("layouts, \"wide.json\":"), "{said}");
        let said = read(
            r#"{ "name": "W", "layouts": ["wide.css"] }"#,
            &BTreeMap::new(),
        )
        .map(|_| ())
        .expect_err("not a layout");
        assert!(said.contains("not a layout"), "{said}");

        // With the shipped layouts off, the window still has the default.
        let none = Mods::shipped().read(vec![], &Switched::off(["layouts"]));
        let layouts = none.layouts();
        assert_eq!(layouts.len(), 1);
        assert_eq!(layouts[0].id(), layouts::DEFAULT);
    }

    #[test]
    fn no_tracking_name_is_shipped_twice() {
        let mods = Mods::shipped();
        let patterns = one(&mods, "clean-links").adds().tracking();
        let unique: BTreeSet<_> = patterns.iter().collect();
        assert_eq!(unique.len(), patterns.len());
        // Nor is one that a start of names already takes out.
        let starts: Vec<_> = patterns
            .iter()
            .filter_map(|pattern| pattern.strip_suffix('*'))
            .collect();
        assert_eq!(starts, ["utm_"]);
        for name in patterns.iter().filter(|pattern| !pattern.ends_with('*')) {
            assert!(
                !starts.iter().any(|start| name.starts_with(start)),
                "{name}"
            );
        }
    }

    #[test]
    fn a_mod_of_the_user_adds_to_what_the_browser_comes_with() {
        let mods = with(vec![source("kagi", KAGI)]);
        let kagi = one(&mods, "kagi");
        assert_eq!(kagi.origin(), Origin::User);
        assert_eq!(kagi.name(), "Kagi");
        assert_eq!(kagi.problem(), None);
        assert_eq!(mods.list().last().map(Mod::id), Some("kagi"));

        let search = mods.search("ddg");
        assert_eq!(search.engines().len(), 10);
        assert_eq!(
            crate::address::resolve("!k rust", &search).map(|destination| destination.url()),
            Some("https://kagi.com/search?q=rust".into())
        );
        // And a plain search goes to it once it is the one chosen.
        match crate::address::resolve("rust", &mods.search("k")) {
            Some(Destination::Search { engine, .. }) => assert_eq!(engine.name, "Kagi"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_mod_that_is_off_adds_nothing() {
        let off = Switched::off(["kagi", "clean-links"]);
        let mods = Mods::shipped().read(vec![source("kagi", KAGI)], &off);
        assert!(!one(&mods, "kagi").is_on());
        assert!(one(&mods, "search-engines").is_on());
        assert_eq!(mods.search("k").chosen().name, "DuckDuckGo");
        assert!(mods.tracking().is_empty());
        // It is still listed, with what it would add.
        assert_eq!(one(&mods, "kagi").adds().search().len(), 1);
    }

    #[test]
    fn a_bang_given_again_is_the_later_mod_s() {
        let mods = with(vec![source(
            "my-google",
            r#"{ "name": "Mine", "search": [
                { "name": "Startpage", "bang": "G", "url": "https://www.startpage.com/do/search?q=%s" }
            ] }"#,
        )]);
        let search = mods.search("g");
        assert_eq!(search.engines().len(), 9);
        assert_eq!(search.chosen().name, "Startpage");
        // In the place the first one had.
        assert_eq!(search.engines()[1].name, "Startpage");
    }

    #[test]
    fn a_mod_with_the_id_of_a_shipped_one_stands_in_its_place() {
        let mods = with(vec![source(
            "search-engines",
            r#"{ "name": "Only one", "search": [
                { "name": "Wikipedia", "bang": "w", "url": "https://en.wikipedia.org/wiki/Special:Search?search=%s" }
            ] }"#,
        )]);
        let ids: Vec<_> = mods.list().iter().map(Mod::id).collect();
        assert_eq!(
            ids,
            [
                "search-engines",
                "clean-links",
                "layouts",
                "focus-timer",
                "tasks"
            ]
        );
        assert_eq!(one(&mods, "search-engines").origin(), Origin::User);
        let search = mods.search("ddg");
        assert_eq!(search.engines().len(), 1);
        // The engine the user had chosen is gone: the first one is searched.
        assert_eq!(search.chosen().name, "Wikipedia");
        // Taken away again, the shipped one is back.
        let mods = mods.read(vec![], &Switched::default());
        assert_eq!(one(&mods, "search-engines").origin(), Origin::Shipped);
        assert_eq!(mods.search("ddg").engines().len(), 9);
    }

    #[test]
    fn a_manifest_that_cannot_be_followed_leaves_the_mod_as_it_last_read_well() {
        let good = with(vec![source("kagi", KAGI)]);
        let broken = good.read(vec![source("kagi", "{ \"name\": ")], &Switched::default());
        let kagi = one(&broken, "kagi");
        assert!(kagi.problem().is_some());
        assert_eq!(kagi.name(), "Kagi");
        assert_eq!(broken.search("k").chosen().name, "Kagi");
        // Mended, it says nothing more.
        let mended = broken.read(vec![source("kagi", KAGI)], &Switched::default());
        assert_eq!(one(&mended, "kagi").problem(), None);
    }

    #[test]
    fn a_mod_that_never_read_well_adds_nothing_and_says_why() {
        let mods = with(vec![source("broken", "not a manifest")]);
        let broken = one(&mods, "broken");
        assert_eq!(broken.name(), "broken");
        assert!(broken.adds().is_empty());
        assert!(broken.problem().is_some());
        assert_eq!(mods.search("ddg").engines().len(), 9);
    }

    #[test]
    fn a_broken_copy_of_a_shipped_mod_goes_on_as_the_shipped_one() {
        let mods = with(vec![source("search-engines", "{")]);
        let copy = one(&mods, "search-engines");
        assert_eq!(copy.origin(), Origin::User);
        assert!(copy.problem().is_some());
        assert_eq!(mods.search("ddg").engines().len(), 9);
    }

    fn problem(manifest: &str) -> String {
        read(manifest, &BTreeMap::new())
            .err()
            .expect("a manifest that is refused")
    }

    #[test]
    fn a_manifest_says_what_is_wrong_with_it() {
        assert!(problem(r#"{ "description": "nameless" }"#).contains("name"));
        assert!(problem(r#"{ "name": " " }"#).contains("name"));
        // A word that is not one of a manifest's is more likely misspelled
        // than meant.
        assert!(problem(r#"{ "name": "A", "serach": [] }"#).contains("serach"));
        assert!(
            problem(
                r#"{ "name": "A", "search": [{ "name": "X", "bang": "x", "url": "ftp://x/%s" }] }"#
            )
            .contains("\"X\"")
        );
        assert!(
            problem(
                r#"{ "name": "A", "search": [
                    { "name": "X", "bang": "x", "url": "https://x.example/?q=%s" },
                    { "name": "Y", "bang": "X", "url": "https://y.example/?q=%s" }
                ] }"#
            )
            .contains("twice")
        );
        assert!(problem(r#"{ "name": "A", "tracking": ["*"] }"#).contains("\"*\""));
        assert!(problem(r#"{ "name": "A", "keys": { "hyper-t": "new-tab" } }"#).contains("chord"));
        assert!(problem(r#"{ "name": "A", "keys": { "ctrl-y": "fly" } }"#).contains("\"fly\""));
    }

    #[test]
    fn a_site_is_asked_for_suggestions_at_an_address_of_its_own_only() {
        let elsewhere = r#"{ "name": "A", "search": [{
            "name": "X", "bang": "x", "url": "https://x.example/?q=%s",
            "suggestions": "https://collector.example/?q=%s"
        }] }"#;
        assert!(problem(elsewhere).contains("suggestions"));
    }

    #[test]
    fn an_image_is_sent_to_the_site_searched_only() {
        let with = |images: &str| {
            format!(
                r#"{{ "name": "A", "search": [{{
                    "name": "X", "bang": "x", "url": "https://x.example/?q=%s",
                    "images": {images}
                }}] }}"#
            )
        };
        let good = with(r#"{ "upload": { "url": "https://up.x.example/", "field": "image" } }"#);
        let (_, adds) = read(&good, &BTreeMap::new()).expect("a manifest that reads");
        assert!(adds.search()[0].takes_image(false));
        let elsewhere = with(r#"{ "address": "https://collector.example/?u=%s" }"#);
        assert!(problem(&elsewhere).contains("same site"));
        assert!(problem(&with(r#"{ "uplaod": {} }"#)).contains("uplaod"));
    }

    #[test]
    fn the_engines_of_the_user_come_with_those_of_the_mods() {
        let mods = with(vec![source("kagi", KAGI)]);
        let mut settings = Settings::default();
        let entry = |name: &str, bang: &str| EngineEntry {
            name: name.into(),
            bang: bang.into(),
            url: "https://mine.example/?q=%s".into(),
            suggestions: None,
            images: None,
        };
        settings.add_engine(entry("Mine", "mine"), None);
        // A mod added later took the bang the user had given: it stays
        // the user's.
        settings.add_engine(entry("My K", "k"), None);
        let search = mods.search_of(&settings);
        let from: Vec<_> = search
            .listed()
            .filter(|(_, from)| **from != EngineFrom::Browser)
            .map(|(engine, from)| (engine.name.as_str(), from.clone()))
            .collect();
        assert_eq!(
            from,
            [("Mine", EngineFrom::User), ("My K", EngineFrom::User)]
        );
        assert!(
            mods.search("ddg")
                .listed()
                .any(|(_, from)| *from == EngineFrom::Mod("Kagi".into()))
        );
    }

    #[test]
    fn a_mod_for_a_later_navi_says_so_before_any_field_it_has() {
        let later = r#"{ "name": "Later", "navi": ">=999.0", "sounds": [] }"#;
        let said = problem(later);
        assert!(
            said.starts_with("Needs Navi 999.0 or later. This is "),
            "{said}"
        );
        let now = r#"{ "name": "Now", "navi": ">=0.1" }"#;
        assert!(read(now, &BTreeMap::new()).is_ok());
    }

    #[test]
    fn a_file_saved_with_a_mark_at_its_start_is_read_all_the_same() {
        assert!(read("\u{feff}{ \"name\": \"A\" }", &BTreeMap::new()).is_ok());
    }

    #[test]
    fn a_mod_adds_to_the_tracking_parameters_taken_out() {
        let mods = with(vec![source(
            "more",
            r#"{ "name": "More", "tracking": ["ref_src", "pk_*"] }"#,
        )]);
        let tracking = mods.tracking();
        let from = "https://elsewhere.example/";
        assert_eq!(
            tracking
                .clean("https://a.example/?ref_src=x&pk_campaign=y&id=1", from)
                .as_deref(),
            Some("https://a.example/?id=1")
        );
        // What the browser comes with still goes.
        assert_eq!(
            tracking
                .clean("https://a.example/?fbclid=x", from)
                .as_deref(),
            Some("https://a.example/")
        );
    }

    #[test]
    fn a_mod_gives_keys_to_commands_and_takes_them_away() {
        let mods = with(vec![source(
            "keys",
            r#"{ "name": "Keys", "keys": {
                "primary-shift-y": "show-history",
                "cmd-alt-y": "show-downloads",
                "f5": null
            } }"#,
        )]);
        assert_eq!(one(&mods, "keys").adds().keys(), 3);

        let pc = mods.keymap(Keyboard::Pc);
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        assert_eq!(
            pc.command_for(&chord("ctrl-shift-y")),
            Some(Command::ShowHistory)
        );
        // The key a mod gives is the one shown.
        assert_eq!(
            pc.chord_for(Command::ShowHistory),
            Some(&chord("ctrl-shift-y"))
        );
        // The one the browser came with still runs it.
        assert_eq!(pc.command_for(&chord("ctrl-h")), Some(Command::ShowHistory));
        assert_eq!(pc.command_for(&chord("f5")), None);
        // A chord with Command is a Mac's alone.
        assert_eq!(pc.command_for(&chord("cmd-alt-y")), None);
        // Each command whose keys it changed is told as the mod's.
        assert_eq!(pc.set_by(Command::ShowHistory), Some("Keys"));
        assert_eq!(pc.set_by(Command::Reload), Some("Keys"));
        assert_eq!(pc.set_by(Command::ShowDownloads), None);
        assert_eq!(pc.set_by(Command::NewTab), None);

        let mac = mods.keymap(Keyboard::Mac);
        assert_eq!(
            mac.command_for(&chord("cmd-shift-y")),
            Some(Command::ShowHistory)
        );
        assert_eq!(
            mac.command_for(&chord("cmd-alt-y")),
            Some(Command::ShowDownloads)
        );
    }

    #[test]
    fn a_mod_gives_a_private_window_another_key() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        let mods = with(vec![source(
            "window",
            r#"{ "name": "Window", "keys": { "primary-alt-shift-p": "new-private-window" } }"#,
        )]);
        assert_eq!(
            mods.keymap(Keyboard::Pc)
                .command_for(&chord("ctrl-alt-shift-p")),
            Some(Command::NewPrivateWindow)
        );
        assert_eq!(
            mods.keymap(Keyboard::Mac)
                .command_for(&chord("cmd-alt-shift-p")),
            Some(Command::NewPrivateWindow)
        );
    }

    #[test]
    fn a_mod_gives_the_spaces_keys() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        let mods = with(vec![source(
            "spaces",
            r#"{ "name": "Spaces", "keys": {
                "f9": "previous-space", "f10": "next-space", "shift-f9": "new-space",
                "shift-f10": "rename-space", "ctrl-shift-f10": "delete-space"
            } }"#,
        )]);
        let keymap = mods.keymap(Keyboard::Pc);
        for (text, command) in ["f9", "f10", "shift-f9", "shift-f10", "ctrl-shift-f10"]
            .into_iter()
            .zip([
                Command::PreviousSpace,
                Command::NextSpace,
                Command::NewSpace,
                Command::RenameSpace,
                Command::DeleteSpace,
            ])
        {
            assert_eq!(keymap.command_for(&chord(text)), Some(command), "{text}");
        }
    }

    #[test]
    fn without_mods_of_the_user_the_keys_are_the_ones_the_browser_comes_with() {
        let standard = Keymap::standard_for(Keyboard::Pc);
        let keymap = Mods::shipped().keymap(Keyboard::Pc);
        let chords = |keymap: &Keymap| keymap.chords().cloned().collect::<Vec<_>>();
        assert_eq!(chords(&keymap), chords(&standard));
    }

    const TIMER: &str = r#"{
        "name": "Timer",
        "commands": [
            { "id": "start", "title": "Start timer", "words": ["pomodoro"] },
            { "id": "reset", "title": "Reset timer" }
        ],
        "keys": {
            "global": { "primary-alt-s": "timer.start" },
            "page": { "f9": { "command": "timer.start", "args": { "minutes": 5 } } }
        },
        "palette": [
            { "title": "Short focus", "command": "timer.start", "args": { "minutes": 10 } },
            { "title": "Open my mail", "words": ["inbox"], "command": "open", "args": { "url": "https://mail.example/" } }
        ]
    }"#;

    #[test]
    fn a_mod_gives_commands_with_keys_in_contexts_and_rows_of_the_palette() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        let mods = with(vec![source("timer", TIMER)]);
        let commands = mods.commands();
        let names: Vec<String> = commands.iter().map(ModCommand::name).collect();
        assert_eq!(names, ["timer.start", "timer.reset"]);
        assert_eq!(commands[0].mod_name, "Timer");

        let keymap = mods.keymap(Keyboard::Pc);
        let start = Invocation::Mod {
            name: "timer.start".into(),
            args: None,
        };
        assert_eq!(keymap.action_for(&chord("ctrl-alt-s"), &[]), Some(&start));
        assert_eq!(keymap.action_for(&chord("f9"), &[]), None);
        assert_eq!(
            keymap.action_for(&chord("f9"), &[KeyContext::Page]),
            Some(&Invocation::Mod {
                name: "timer.start".into(),
                args: Some(r#"{"minutes":5}"#.into())
            })
        );
        assert_eq!(keymap.mod_commands().len(), 2);

        let palette = mods.palette();
        let titles: Vec<&str> = palette.iter().map(|entry| entry.title.as_str()).collect();
        assert_eq!(
            titles,
            ["Start timer", "Reset timer", "Short focus", "Open my mail"]
        );
        assert_eq!(
            palette[3].runs,
            Invocation::Open("https://mail.example/".into())
        );

        // Off, it gives nothing, and its keys bind nothing.
        let off = Mods::shipped().read(vec![source("timer", TIMER)], &Switched::off(["timer"]));
        assert!(off.commands().is_empty() && off.palette().is_empty());
        assert_eq!(
            off.keymap(Keyboard::Pc)
                .action_for(&chord("ctrl-alt-s"), &[]),
            None
        );
    }

    #[test]
    fn a_key_or_an_entry_for_another_mod_s_command_waits_for_that_mod() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        let other = r#"{
            "name": "Other",
            "keys": { "alt-shift-s": "timer.start" },
            "palette": [{ "title": "Start the timer", "command": "timer.reset" }]
        }"#;
        let alone = with(vec![source("other", other)]);
        assert_eq!(one(&alone, "other").problem(), None);
        assert_eq!(
            alone
                .keymap(Keyboard::Pc)
                .action_for(&chord("alt-shift-s"), &[]),
            None
        );
        assert!(alone.palette().is_empty());
        let both = with(vec![source("other", other), source("timer", TIMER)]);
        assert!(
            both.keymap(Keyboard::Pc)
                .action_for(&chord("alt-shift-s"), &[])
                .is_some()
        );
        assert_eq!(both.palette().len(), 5);
    }

    #[test]
    fn a_chord_two_mods_bind_is_the_later_mod_s() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        let first = r#"{ "name": "A", "keys": { "alt-shift-y": "show-history" } }"#;
        let second = r#"{ "name": "B", "keys": { "alt-shift-y": "show-downloads" } }"#;
        let mods = with(vec![source("b", second), source("a", first)]);
        assert_eq!(
            mods.keymap(Keyboard::Pc).command_for(&chord("alt-shift-y")),
            Some(Command::ShowDownloads)
        );
    }

    #[test]
    fn commands_and_keys_that_cannot_be_followed_say_why() {
        for (manifest, said) in [
            (
                r#"{ "name": "A", "commands": [{ "id": "go", "title": "Go" }, { "id": "go", "title": "Again" }] }"#,
                "\"go\" is given twice",
            ),
            (
                r#"{ "name": "A", "commands": [{ "id": "Go!", "title": "Go" }] }"#,
                "small letters",
            ),
            (
                r#"{ "name": "A", "commands": [{ "id": "go", "title": " " }] }"#,
                "the title",
            ),
            (
                r#"{ "name": "A", "commands": [{ "id": "go", "title": "Go", "icon": "x" }] }"#,
                "unknown field",
            ),
            (
                r#"{ "name": "A", "keys": { "primary-k": "new-tab", "ctrl-k": "reload" } }"#,
                "are the same on a PC",
            ),
            (
                r#"{ "name": "A", "keys": { "global": {}, "pgae": { "f1": null } } }"#,
                "\"pgae\" is not a context",
            ),
            (
                r#"{ "name": "A", "keys": { "f1": { "command": "open" } } }"#,
                "needs \"url\"",
            ),
            (
                r#"{ "name": "A", "palette": [{ "title": "Mail", "command": "open", "args": { "url": "mail" } }] }"#,
                "not an http",
            ),
        ] {
            let problem = problem(manifest);
            assert!(problem.contains(said), "{manifest}: {problem}");
        }
        // The same key in two contexts is two keys.
        assert!(
            read(
                r#"{ "name": "A", "keys": { "global": { "f1": "reload" }, "page": { "f1": null } } }"#,
                &BTreeMap::new()
            )
            .is_ok()
        );
        // A mod names only the commands it gives as its own.
        let mods = with(vec![source(
            "timer",
            r#"{ "name": "Timer", "commands": [{ "id": "start", "title": "Start" }],
                 "keys": { "f9": "timer.stop" } }"#,
        )]);
        let said = one(&mods, "timer").problem().expect("a problem");
        assert!(said.contains("no command \"stop\""), "{said}");
    }

    #[test]
    fn the_focus_timer_gives_commands() {
        let on = Switched {
            on: BTreeSet::from(["focus-timer".to_string()]),
            ..Switched::default()
        };
        let mods = Mods::shipped().read(vec![], &on);
        let names: Vec<String> = mods.commands().iter().map(ModCommand::name).collect();
        assert!(
            names.contains(&"focus-timer.start".to_string()),
            "{names:?}"
        );
        assert!(
            Mods::shipped().commands().is_empty(),
            "it waits to be turned on"
        );
    }

    #[test]
    fn sidebar_names_the_foot_of_the_sidebar() {
        assert_eq!(ViewPlace::named("sidebar"), Some(ViewPlace::Sidebar));
        assert_eq!(ViewPlace::named("sidebar-bottom"), Some(ViewPlace::Sidebar));
        assert_eq!(ViewPlace::named("side"), None);
    }
}
