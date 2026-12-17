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
    Command,
    address::{Search, SearchEngine},
    keymap::{Chord, Keyboard, Keymap},
    site_additions::{self, SiteAdditions, SiteScript},
    themes::{self, Theme},
    tracking::{self, Tracking},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// The name of the manifest in a mod's folder.
pub const MANIFEST: &str = "mod.json";

/// The mods the browser comes with, by id, as their manifests are written.
const SHIPPED: &[(&str, &str)] = &[
    (
        "search-engines",
        include_str!("../../../mods/search-engines/mod.json"),
    ),
    (
        "clean-links",
        include_str!("../../../mods/clean-links/mod.json"),
    ),
];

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
/// stylesheet or a script, by its extension.
pub fn names_file(name: &str) -> bool {
    [Addition::Styles, Addition::Scripts]
        .iter()
        .any(|addition| addition.names(name))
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
}

impl Mod {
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
}

/// What a mod adds to the browser.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contributions {
    search: Vec<Arc<SearchEngine>>,
    tracking: Vec<String>,
    keys: Vec<(String, Option<Command>)>,
    /// A site, and the CSS its pages take.
    styles: Vec<(String, Arc<str>)>,
    /// A site, and the script run in its pages, named by its file.
    scripts: Vec<(String, SiteScript)>,
    themes: Vec<Arc<Theme>>,
}

impl Contributions {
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

    pub fn is_empty(&self) -> bool {
        self.search.is_empty()
            && self.tracking.is_empty()
            && self.keys.is_empty()
            && self.styles.is_empty()
            && self.scripts.is_empty()
            && self.themes.is_empty()
    }
}

/// The mods the browser has, the shipped ones first, and what they add
/// together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mods {
    mods: Vec<Mod>,
}

impl Mods {
    /// The mods the browser comes with, all of them on.
    pub fn shipped() -> Self {
        let mods = SHIPPED
            .iter()
            .map(|(id, manifest)| {
                let (about, adds) = read(manifest, &BTreeMap::new())
                    .unwrap_or_else(|problem| panic!("shipped mod {id}: {problem}"));
                Mod {
                    id: (*id).to_string(),
                    origin: Origin::Shipped,
                    name: about.name,
                    description: about.description,
                    version: about.version,
                    author: about.author,
                    adds,
                    problem: None,
                    on: true,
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
            .find_map(|(shipped, manifest)| (*shipped == id).then_some(*manifest))
    }

    /// The mods after the user's folder was read: the shipped ones, with
    /// `user`'s in place of those they share an id with and after the
    /// rest, by id. Those named in `off` add nothing.
    ///
    /// `self` is what was in force until now. A manifest that cannot be
    /// followed leaves its mod adding what the mod of that id added then,
    /// and has it say what is wrong.
    #[must_use]
    pub fn read(&self, mut user: Vec<Source>, off: &BTreeSet<String>) -> Self {
        let mut mods = Self::shipped().mods;
        user.sort_by(|a, b| a.id.cmp(&b.id));
        user.dedup_by(|later, earlier| later.id == earlier.id);
        for source in user {
            let read = match read(&source.manifest, &source.files) {
                Ok((about, adds)) => Mod {
                    id: source.id,
                    origin: Origin::User,
                    name: about.name,
                    description: about.description,
                    version: about.version,
                    author: about.author,
                    adds,
                    problem: None,
                    on: true,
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
                    },
                },
            };
            match mods.iter_mut().find(|shipped| shipped.id == read.id) {
                Some(shipped) => *shipped = read,
                None => mods.push(read),
            }
        }
        for one in &mut mods {
            one.on = !off.contains(&one.id);
        }
        Self { mods }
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
        let mut engines: Vec<Arc<SearchEngine>> = Vec::new();
        for engine in self.in_force().flat_map(|adds| &adds.search) {
            match engines.iter_mut().find(|had| had.bang == engine.bang) {
                Some(had) => *had = engine.clone(),
                None => engines.push(engine.clone()),
            }
        }
        Search::new(engines, chosen)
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
    /// mod's folder and its file.
    pub fn site_scripts(&self) -> SiteAdditions<SiteScript> {
        SiteAdditions::of(self.mods.iter().filter(|one| one.on).flat_map(|one| {
            one.adds.scripts.iter().map(|(site, script)| {
                let name = format!("{}/{}", one.id, script.name);
                (
                    site.clone(),
                    SiteScript {
                        name,
                        ..script.clone()
                    },
                )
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
    pub fn keymap(&self, keyboard: Keyboard) -> Keymap {
        let mut keymap = Keymap::standard_for(keyboard);
        for (chord, command) in self.in_force().flat_map(|adds| &adds.keys) {
            // Read once already, when the manifest was.
            let Ok(chord) = Chord::read_for(chord, keyboard) else {
                continue;
            };
            // No other keyboard than a Mac's has the key.
            if chord.cmd && keyboard != Keyboard::Mac {
                continue;
            }
            keymap.rebind(chord, *command);
        }
        keymap
    }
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
    #[serde(default)]
    description: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    search: Vec<SearchEntry>,
    #[serde(default)]
    tracking: Vec<String>,
    /// A chord, and the name of the command it runs: `null` for none.
    #[serde(default)]
    keys: BTreeMap<String, Option<String>>,
    /// A site, and the stylesheet of the mod's folder its pages take.
    #[serde(default)]
    styles: BTreeMap<String, String>,
    /// A site, and the script of the mod's folder run in its pages.
    #[serde(default)]
    scripts: BTreeMap<String, String>,
    /// A theme's name, and its colours.
    #[serde(default)]
    themes: BTreeMap<String, ThemeEntry>,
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchEntry {
    name: String,
    bang: String,
    url: String,
    #[serde(default)]
    suggestions: Option<String>,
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
        let engine = SearchEngine::new(
            &entry.name,
            &entry.bang,
            &entry.url,
            entry.suggestions.as_deref(),
        )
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

    let mut keys = Vec::new();
    for (chord, command) in manifest.keys {
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            Chord::read_for(&chord, keyboard).map_err(|error| error.to_string())?;
        }
        let command = match command {
            None => None,
            Some(name) => Some(
                command_named(&name)
                    .ok_or_else(|| format!("key {chord:?}: no command is named {name:?}"))?,
            ),
        };
        keys.push((chord, command));
    }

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
            styles,
            scripts,
            themes,
        },
    ))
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

/// The command a manifest names: as the commands are written everywhere a
/// file names one, in lower case with `-` between the words.
fn command_named(name: &str) -> Option<Command> {
    serde_json::from_value(serde_json::Value::String(name.to_string())).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::Destination;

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
            &BTreeSet::new(),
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

        let off = BTreeSet::from(["calmer".to_string()]);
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
            &BTreeSet::new(),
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
        Mods::shipped().read(sources, &BTreeSet::new())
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
        assert_eq!(ids, ["search-engines", "clean-links"]);
        assert!(mods.list().iter().all(|one| {
            one.origin() == Origin::Shipped && one.is_on() && one.problem().is_none()
        }));
        let search = mods.search("ddg");
        assert_eq!(search.chosen().name, "DuckDuckGo");
        assert_eq!(search.engines().len(), 8);
        assert!(!mods.tracking().is_empty());
    }

    #[test]
    fn a_shipped_mod_has_its_manifest_to_start_from() {
        for one in Mods::shipped().list() {
            let manifest = Mods::shipped_manifest(one.id()).expect("a shipped mod");
            assert!(read(manifest, &BTreeMap::new()).is_ok(), "{}", one.id());
        }
        assert_eq!(Mods::shipped_manifest("kagi"), None);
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
        assert_eq!(search.engines().len(), 9);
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
        let off = BTreeSet::from(["kagi".to_string(), "clean-links".to_string()]);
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
        assert_eq!(search.engines().len(), 8);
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
        assert_eq!(ids, ["search-engines", "clean-links"]);
        assert_eq!(one(&mods, "search-engines").origin(), Origin::User);
        let search = mods.search("ddg");
        assert_eq!(search.engines().len(), 1);
        // The engine the user had chosen is gone: the first one is searched.
        assert_eq!(search.chosen().name, "Wikipedia");
        // Taken away again, the shipped one is back.
        let mods = mods.read(vec![], &BTreeSet::new());
        assert_eq!(one(&mods, "search-engines").origin(), Origin::Shipped);
        assert_eq!(mods.search("ddg").engines().len(), 8);
    }

    #[test]
    fn a_manifest_that_cannot_be_followed_leaves_the_mod_as_it_last_read_well() {
        let good = with(vec![source("kagi", KAGI)]);
        let broken = good.read(vec![source("kagi", "{ \"name\": ")], &BTreeSet::new());
        let kagi = one(&broken, "kagi");
        assert!(kagi.problem().is_some());
        assert_eq!(kagi.name(), "Kagi");
        assert_eq!(broken.search("k").chosen().name, "Kagi");
        // Mended, it says nothing more.
        let mended = broken.read(vec![source("kagi", KAGI)], &BTreeSet::new());
        assert_eq!(one(&mended, "kagi").problem(), None);
    }

    #[test]
    fn a_mod_that_never_read_well_adds_nothing_and_says_why() {
        let mods = with(vec![source("broken", "not a manifest")]);
        let broken = one(&mods, "broken");
        assert_eq!(broken.name(), "broken");
        assert!(broken.adds().is_empty());
        assert!(broken.problem().is_some());
        assert_eq!(mods.search("ddg").engines().len(), 8);
    }

    #[test]
    fn a_broken_copy_of_a_shipped_mod_goes_on_as_the_shipped_one() {
        let mods = with(vec![source("search-engines", "{")]);
        let copy = one(&mods, "search-engines");
        assert_eq!(copy.origin(), Origin::User);
        assert!(copy.problem().is_some());
        assert_eq!(mods.search("ddg").engines().len(), 8);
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
    fn a_private_window_has_no_key_until_a_mod_gives_it_one() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            let standard = Keymap::standard_for(keyboard);
            assert_eq!(standard.chord_for(Command::NewPrivateWindow), None);
        }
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
    fn the_spaces_have_no_keys_until_a_mod_gives_them_some() {
        let chord = |text: &str| text.parse::<Chord>().expect("a chord");
        let commands = [
            Command::NextSpace,
            Command::PreviousSpace,
            Command::NewSpace,
            Command::RenameSpace,
            Command::DeleteSpace,
        ];
        for keyboard in [Keyboard::Pc, Keyboard::Mac] {
            let standard = Keymap::standard_for(keyboard);
            for command in commands {
                assert_eq!(standard.chord_for(command), None, "{command:?}");
            }
        }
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
}
