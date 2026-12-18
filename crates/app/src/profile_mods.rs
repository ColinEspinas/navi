//! The mods of a profile: the folder the user's are in, and what is in
//! force now.
//!
//! [`browser_core::mods`] says what a manifest means; this reads the
//! manifests from the folder, `mods` in the profile, where each mod is a
//! folder of its own with a `mod.json`. The folder is read when the browser
//! starts and whenever the browser asks again: when a file of it is saved
//! (see [`crate::mods_watch`]), and when a window comes back to the front.
//!
//! A manifest that cannot be followed is told to its author where they
//! are looking: in a file `mod.error` beside it, gone once it is mended.
//! So is a view of the mod that stopped, until it starts again.
//!
//! The stores of the mods' views are kept here too, each a file of its
//! own in `mod-data` of the profile: see [`ModStores`].

use browser_core::{
    mods::{self, MANIFEST, Mods, Origin, Source, Switched, ViewPlace},
    site_additions::{SiteAdditions, SiteScript},
    tracking::Tracking,
};
use engine::{AddressCleaner, PageScript, Scripter, Styler};
use std::{
    collections::{BTreeMap, HashMap},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, RwLock},
};

/// The file a mod's problem is written in, beside its manifest.
const PROBLEM: &str = "mod.error";
/// The longest manifest that is read. One that is longer is no manifest.
const MANIFEST_LENGTH: u64 = 1024 * 1024;
/// The longest stylesheet or script of a mod that is read.
const FILE_LENGTH: u64 = 1024 * 1024;
/// The most stylesheets and scripts read from one mod's folder.
const FILES: usize = 64;

/// What changed as the folder of the mods was read again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reloaded {
    /// The CSS some site takes changed: the pages shown are to take it
    /// again.
    pub restyle: bool,
}

pub struct ProfileMods {
    folder: PathBuf,
    /// The browser is in safe mode: the user's folder is not read, and
    /// only the shipped mods are in force. See [`crate::safe_mode`].
    safe_mode: bool,
    mods: Mods,
    /// Why the views of mods stopped, while they are stopped.
    stopped_views: StoppedViews,
    /// What the engine's cleaner follows, on the threads it is asked on.
    tracking: Arc<RwLock<Tracking>>,
    /// What the engine's styler follows.
    styles: Arc<RwLock<SiteAdditions>>,
    /// What the engine's scripter follows.
    scripts: Arc<RwLock<SiteAdditions<SiteScript>>>,
}

impl ProfileMods {
    /// Reads the mods in `folder`, which need not exist, turned on and off
    /// as `switched` says. In `safe_mode`, the folder is left alone.
    pub fn open(folder: PathBuf, switched: &Switched, safe_mode: bool) -> Self {
        let mods = Mods::shipped().read(sources(&folder, safe_mode), switched);
        let stopped_views = BTreeMap::new();
        report(&folder, &mods, &stopped_views);
        let tracking = Arc::new(RwLock::new(mods.tracking()));
        let styles = Arc::new(RwLock::new(mods.site_styles()));
        let scripts = Arc::new(RwLock::new(mods.site_scripts()));
        Self {
            folder,
            safe_mode,
            mods,
            stopped_views,
            tracking,
            styles,
            scripts,
        }
    }

    /// Whether the user's mods are left out, the browser being in safe
    /// mode.
    pub fn is_safe_mode(&self) -> bool {
        self.safe_mode
    }

    /// The mods as they are now.
    pub fn mods(&self) -> &Mods {
        &self.mods
    }

    /// Reads the folder again. What changed, when anything did.
    pub fn reload(&mut self, switched: &Switched) -> Option<Reloaded> {
        let mods = self
            .mods
            .read(sources(&self.folder, self.safe_mode), switched);
        if mods == self.mods {
            return None;
        }
        report(&self.folder, &mods, &self.stopped_views);
        *self
            .tracking
            .write()
            .unwrap_or_else(PoisonError::into_inner) = mods.tracking();
        let styles = mods.site_styles();
        let restyle = {
            let mut held = self.styles.write().unwrap_or_else(PoisonError::into_inner);
            let changed = *held != styles;
            *held = styles;
            changed
        };
        *self.scripts.write().unwrap_or_else(PoisonError::into_inner) = mods.site_scripts();
        self.mods = mods;
        Some(Reloaded { restyle })
    }

    /// Why the views of mods stopped.
    pub fn stopped_views(&self) -> &StoppedViews {
        &self.stopped_views
    }

    /// The view the mod `id` adds to `place` stopped, for `problem`, or
    /// runs again with none. Whether that is news.
    pub fn view_stopped(&mut self, id: &str, place: ViewPlace, problem: Option<String>) -> bool {
        let key = (id.to_string(), place);
        let changed = match problem {
            Some(problem) => self.stopped_views.insert(key, problem.clone()) != Some(problem),
            None => self.stopped_views.remove(&key).is_some(),
        };
        if changed {
            report(&self.folder, &self.mods, &self.stopped_views);
        }
        changed
    }

    /// What the engine asks for the address to go to in place of one that
    /// carries tracking parameters. It follows the mods as they change.
    pub fn cleaner(&self) -> AddressCleaner {
        let tracking = self.tracking.clone();
        Arc::new(move |address, from| {
            tracking
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .clean(address, from)
        })
    }

    /// What the engine asks for the CSS a document takes from the mods,
    /// for the sites they restyle. It follows the mods as they change: a
    /// page loaded afterwards has the change.
    pub fn styler(&self) -> Styler {
        let styles = self.styles.clone();
        Arc::new(move |document| {
            let css = styles
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .for_url(&document.url)
                .join("\n");
            (!css.is_empty()).then_some(css)
        })
    }

    /// What the engine asks for the scripts a page's document runs from
    /// the mods, for the sites they script. It follows the mods as they
    /// change: a page loaded afterwards has the change.
    pub fn scripter(&self) -> Scripter {
        let scripts = self.scripts.clone();
        Arc::new(move |document| {
            scripts
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .for_url(&document.url)
                .into_iter()
                .map(|script| PageScript {
                    name: script.name,
                    source: script.text,
                })
                .collect()
        })
    }

    /// The folder the user's mods are in, made if it was not there: it is
    /// asked for to be shown.
    pub fn folder(&self) -> io::Result<&Path> {
        fs::create_dir_all(&self.folder)?;
        Ok(&self.folder)
    }

    /// Puts a copy of the shipped mod `id` among the user's, where it
    /// stands in the shipped one's place and can be changed: its manifest
    /// and its scripts. A file that is there already is left as it is.
    /// Gives the folder of the copy.
    pub fn copy_shipped(&self, id: &str) -> io::Result<PathBuf> {
        let manifest = Mods::shipped_manifest(id)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such shipped mod"))?;
        let folder = self.folder.join(id);
        fs::create_dir_all(&folder)?;
        let files = Mods::shipped_files(id).iter().copied();
        for (name, text) in [(MANIFEST, manifest)].into_iter().chain(files) {
            let path = folder.join(name);
            if !path.exists() {
                fs::write(path, text)?;
            }
        }
        Ok(folder)
    }
}

/// What the mods' views keep: for each mod, a JSON object, which its
/// views read and write through `cx.store`. Each is a file of its own in
/// the folder, named after the mod, read the first time a view asks for
/// it and written each time a view changes it. A mod taken away leaves
/// its file, for when it comes back.
pub struct ModStores {
    folder: PathBuf,
    /// What each store holds, as read or written last: nothing for one
    /// with no file yet.
    held: HashMap<String, Option<String>>,
}

impl ModStores {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            held: HashMap::new(),
        }
    }

    /// What the store of the mod `id` holds.
    pub fn read(&mut self, id: &str) -> Option<String> {
        let folder = &self.folder;
        self.held
            .entry(id.to_string())
            .or_insert_with(|| {
                let path = store_path(folder, id);
                let read = fs::File::open(&path).and_then(|file| {
                    let mut text = String::new();
                    // One longer than a store holds was not written here.
                    io::Read::read_to_string(
                        &mut io::Read::take(file, mod_views::LARGEST_STORE as u64 + 1),
                        &mut text,
                    )?;
                    Ok(text)
                });
                match read {
                    Ok(text) if serde_json::from_str::<serde_json::Map<_, _>>(&text).is_ok() => {
                        Some(text)
                    }
                    Ok(_) => {
                        log::warn!("{} holds no store: left out", path.display());
                        None
                    }
                    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                    Err(error) => {
                        log::warn!("{} could not be read: {error}", path.display());
                        None
                    }
                }
            })
            .clone()
    }

    /// Keeps `json` as what the store of the mod `id` holds.
    pub fn write(&mut self, id: &str, json: String) {
        let path = store_path(&self.folder, id);
        if let Err(error) = browser_core::store::write_whole(&path, json.as_bytes()) {
            log::warn!("{} could not be written: {error:#}", path.display());
        }
        self.held.insert(id.to_string(), Some(json));
    }
}

/// The file the store of the mod `id` is kept in.
fn store_path(folder: &Path, id: &str) -> PathBuf {
    folder.join(format!("{id}.json"))
}

/// The files of the mod in `folder` that its manifest may name, by name.
/// One too long to be what it says is left out, and the manifest that
/// names it then says it is not there.
fn files_in(folder: &Path, id: &str) -> BTreeMap<String, String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return BTreeMap::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if !mods::names_file(&name) {
                return None;
            }
            let length = entry.metadata().ok().filter(|meta| meta.is_file())?.len();
            if length > FILE_LENGTH {
                log::warn!("{name} of mod {id} is too long to be read: left out");
                return None;
            }
            let text = fs::read(entry.path()).ok()?;
            Some((name, String::from_utf8_lossy(&text).into_owned()))
        })
        .take(FILES)
        .collect()
}

/// The manifests the browser reads: those in `folder`, none in safe mode.
fn sources(folder: &Path, safe_mode: bool) -> Vec<Source> {
    if safe_mode {
        Vec::new()
    } else {
        sources_in(folder)
    }
}

/// The manifests in `folder`: one for each folder in it that has one.
pub fn sources_in(folder: &Path) -> Vec<Source> {
    let Ok(entries) = fs::read_dir(folder) else {
        // No folder yet: no mod of the user's.
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let id = entry.file_name().into_string().ok()?;
            source_in(&entry.path(), id)
        })
        .collect()
}

/// The mod whose folder is `folder`, with the id `id`: nothing when the
/// folder has no manifest that can be read.
pub fn source_in(folder: &Path, id: String) -> Option<Source> {
    let path = folder.join(MANIFEST);
    let length = fs::metadata(&path).ok()?.len();
    if length > MANIFEST_LENGTH {
        log::warn!("the manifest of mod {id} is too long to be one: left out");
        return None;
    }
    match fs::read(&path) {
        // Text that is not UTF-8 is read as far as it can be: the mod then
        // says what is wrong with it.
        Ok(bytes) => Some(Source {
            files: files_in(folder, &id),
            id,
            manifest: String::from_utf8_lossy(&bytes).into_owned(),
        }),
        Err(error) => {
            log::warn!("the manifest of mod {id} could not be read: {error}");
            None
        }
    }
}

/// Why the views of mods stopped, by the mod's id and where the view is,
/// while they are stopped.
pub type StoppedViews = BTreeMap<(String, ViewPlace), String>;

/// What is said of the views of `one` that stopped, a line each, as
/// "The sidebar view stopped: …". `files` names the script of each.
pub fn stopped_said(stopped: &StoppedViews, one: &mods::Mod, files: bool) -> Option<String> {
    let lines: Vec<String> = ViewPlace::ALL
        .into_iter()
        .filter_map(|place| {
            let problem = stopped.get(&(one.id().to_string(), place))?;
            let named = place.view_named();
            Some(match one.adds().view(place).filter(|_| files) {
                Some(view) => format!("The {named} ({}) stopped: {problem}", view.file),
                None => format!("The {named} stopped: {problem}"),
            })
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Writes beside each of the user's manifests what is wrong with it, or
/// why its view stopped, and takes that away from beside one that reads
/// well and runs.
fn report(folder: &Path, mods: &Mods, stopped_views: &StoppedViews) {
    for one in mods
        .list()
        .iter()
        .filter(|one| one.origin() == Origin::User)
    {
        let path = folder.join(one.id()).join(PROBLEM);
        let problem = match (one.problem(), stopped_said(stopped_views, one, true)) {
            (Some(problem), _) => Some(format!("{problem}\n")),
            (None, Some(stopped)) => Some(format!("{stopped}\n")),
            (None, None) => None,
        };
        match problem {
            Some(said) => {
                log::warn!("mod {}: {}", one.id(), said.trim_end());
                // Written again only when it says something new.
                if fs::read_to_string(&path).ok().as_deref() != Some(&said)
                    && let Err(error) = fs::write(&path, said)
                {
                    log::warn!("{} could not be written: {error}", path.display());
                }
            }
            None => {
                if path.exists()
                    && let Err(error) = fs::remove_file(&path)
                {
                    log::warn!("{} could not be removed: {error}", path.display());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KAGI: &str = r#"{
        "name": "Kagi",
        "search": [{ "name": "Kagi", "bang": "k", "url": "https://kagi.com/search?q=%s" }],
        "tracking": ["ref_src"]
    }"#;

    fn write(folder: &Path, id: &str, manifest: &str) {
        let mod_folder = folder.join(id);
        fs::create_dir_all(&mod_folder).expect("a folder to write in");
        fs::write(mod_folder.join(MANIFEST), manifest).expect("a manifest written");
    }

    fn none_off() -> Switched {
        Switched::default()
    }

    #[test]
    fn a_profile_without_the_folder_has_the_shipped_mods() {
        let profile = tempfile::tempdir().expect("a folder");
        let mods = ProfileMods::open(profile.path().join("mods"), &none_off(), false);
        assert_eq!(mods.mods(), &Mods::shipped());
        // Nothing was made by reading.
        assert!(!profile.path().join("mods").exists());
    }

    #[test]
    fn a_folder_with_a_manifest_is_a_mod_and_any_other_is_not() {
        let folder = tempfile::tempdir().expect("a folder");
        write(folder.path(), "kagi", KAGI);
        fs::create_dir_all(folder.path().join("notes")).expect("a folder");
        fs::write(folder.path().join("readme.txt"), "not a mod").expect("a file");

        let mods = ProfileMods::open(folder.path().to_path_buf(), &none_off(), false);
        let ids: Vec<_> = mods.mods().list().iter().map(|one| one.id()).collect();
        assert_eq!(
            ids,
            [
                "search-engines",
                "clean-links",
                "layouts",
                "focus-timer",
                "tasks",
                "kagi"
            ]
        );
        assert_eq!(mods.mods().search("k").chosen().name, "Kagi");
    }

    #[test]
    fn a_mod_edited_is_followed_when_the_folder_is_read_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut mods = ProfileMods::open(folder.path().to_path_buf(), &none_off(), false);
        let clean = mods.cleaner();
        let link = "https://a.example/?ref_src=x";
        assert_eq!(clean(link, ""), None);
        assert!(mods.reload(&none_off()).is_none());

        write(folder.path(), "kagi", KAGI);
        assert!(mods.reload(&none_off()).is_some());
        // The cleaner the engine was given follows.
        assert_eq!(clean(link, "").as_deref(), Some("https://a.example/"));

        // Turned off, it adds nothing more.
        let off = Switched::off(["kagi"]);
        assert!(mods.reload(&off).is_some());
        assert_eq!(clean(link, ""), None);
    }

    #[test]
    fn in_safe_mode_only_the_shipped_mods_are_in_force_and_nothing_is_written() {
        let folder = tempfile::tempdir().expect("a folder");
        write(folder.path(), "kagi", KAGI);
        write(folder.path(), "broken", "{");
        // A copy of a shipped mod that would take its engines away.
        write(folder.path(), "search-engines", r#"{ "name": "None" }"#);
        let mut mods = ProfileMods::open(folder.path().to_path_buf(), &none_off(), true);
        assert!(mods.is_safe_mode());
        assert_eq!(mods.mods(), &Mods::shipped());
        assert_eq!(mods.mods().search("ddg").engines().len(), 8);
        assert!(!folder.path().join("broken").join(PROBLEM).exists());
        // Read again, it stays so.
        write(folder.path(), "kagi", &KAGI.replace("Kagi", "Kagi search"));
        assert!(mods.reload(&none_off()).is_none());
    }

    #[test]
    fn a_stylesheet_changed_has_the_pages_shown_take_it_again() {
        let folder = tempfile::tempdir().expect("a folder");
        let manifest = r#"{ "name": "Calm", "styles": { "example.org": "calm.css" } }"#;
        write(folder.path(), "calm", manifest);
        let css = folder.path().join("calm").join("calm.css");
        fs::write(&css, "body { color: gray }").expect("a stylesheet");
        let mut mods = ProfileMods::open(folder.path().to_path_buf(), &none_off(), false);

        fs::write(&css, "body { color: black }").expect("a stylesheet");
        assert_eq!(mods.reload(&none_off()), Some(Reloaded { restyle: true }));
        // Another change than the styles leaves the pages as they are.
        write(folder.path(), "calm", &manifest.replace("Calm", "Calmer"));
        assert_eq!(mods.reload(&none_off()), Some(Reloaded { restyle: false }));
        // Turned off, its styles go.
        assert_eq!(
            mods.reload(&Switched::off(["calm"])),
            Some(Reloaded { restyle: true })
        );
    }

    #[test]
    fn what_is_wrong_with_a_manifest_is_written_beside_it_until_it_is_mended() {
        let folder = tempfile::tempdir().expect("a folder");
        write(folder.path(), "kagi", KAGI);
        let mut mods = ProfileMods::open(folder.path().to_path_buf(), &none_off(), false);
        let problem = folder.path().join("kagi").join(PROBLEM);
        assert!(!problem.exists());

        write(folder.path(), "kagi", r#"{ "name": "Kagi", "serach": [] }"#);
        assert!(mods.reload(&none_off()).is_some());
        let said = fs::read_to_string(&problem).expect("the problem written");
        assert!(said.contains("serach"), "{said}");
        // The mod goes on as it last read well.
        assert_eq!(mods.mods().search("k").chosen().name, "Kagi");

        write(folder.path(), "kagi", KAGI);
        assert!(mods.reload(&none_off()).is_some());
        assert!(!problem.exists());
    }

    #[test]
    fn a_shipped_mod_is_copied_to_be_changed() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut mods = ProfileMods::open(folder.path().join("mods"), &none_off(), false);
        let copy = mods.copy_shipped("search-engines").expect("a copy");
        assert_eq!(copy, folder.path().join("mods").join("search-engines"));
        assert!(mods.reload(&none_off()).is_some());
        let copied = &mods.mods().list()[0];
        assert_eq!(copied.id(), "search-engines");
        assert_eq!(copied.origin(), Origin::User);
        assert_eq!(copied.problem(), None);
        assert_eq!(mods.mods().search("ddg").engines().len(), 8);

        // Copied again, what the user changed stays.
        fs::write(copy.join(MANIFEST), r#"{ "name": "Mine" }"#).expect("a manifest written");
        mods.copy_shipped("search-engines").expect("a copy");
        assert!(mods.reload(&none_off()).is_some());
        assert_eq!(mods.mods().list()[0].name(), "Mine");

        assert!(mods.copy_shipped("kagi").is_err());
    }

    #[test]
    fn a_shipped_mod_is_copied_with_its_scripts() {
        let folder = tempfile::tempdir().expect("a folder");
        let on = Switched {
            on: ["focus-timer".to_string()].into(),
            off: Default::default(),
        };
        let mut mods = ProfileMods::open(folder.path().join("mods"), &on, false);
        let copy = mods.copy_shipped("focus-timer").expect("a copy");
        assert!(copy.join("focus-timer.js").exists());
        assert!(mods.reload(&on).is_some());
        let views = mods.mods().views(ViewPlace::Sidebar);
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].id, "focus-timer");
        assert_eq!(
            mods.mods()
                .list()
                .iter()
                .find(|one| one.id() == "focus-timer")
                .map(mods::Mod::origin),
            Some(Origin::User)
        );
    }

    #[test]
    fn why_a_view_stopped_is_written_beside_its_manifest_until_it_runs_again() {
        let folder = tempfile::tempdir().expect("a folder");
        write(folder.path(), "kagi", KAGI);
        let mut mods = ProfileMods::open(folder.path().to_path_buf(), &none_off(), false);
        let problem = folder.path().join("kagi").join(PROBLEM);

        let sidebar = ViewPlace::Sidebar;
        assert!(mods.view_stopped("kagi", sidebar, Some("line 3: Error: no".into())));
        assert!(!mods.view_stopped("kagi", sidebar, Some("line 3: Error: no".into())));
        let said = fs::read_to_string(&problem).expect("the problem written");
        assert_eq!(said, "The sidebar view stopped: line 3: Error: no\n");
        assert_eq!(mods.stopped_views().len(), 1);
        // Read again, the folder leaves it there.
        write(folder.path(), "kagi", &KAGI.replace("Kagi", "Kagi search"));
        assert!(mods.reload(&none_off()).is_some());
        assert!(problem.exists());

        // The new tab view running says nothing of the sidebar's.
        assert!(!mods.view_stopped("kagi", ViewPlace::NewTab, None));
        assert!(problem.exists());
        assert!(mods.view_stopped("kagi", sidebar, None));
        assert!(!problem.exists());
        assert!(mods.stopped_views().is_empty());
    }

    #[test]
    fn the_store_of_a_view_is_kept_in_a_file_of_its_own() {
        let folder = tempfile::tempdir().expect("a folder");
        let data = folder.path().join("mod-data");
        let mut stores = ModStores::new(data.clone());
        assert_eq!(stores.read("clock"), None);
        stores.write("clock", r#"{"seen":1}"#.into());
        assert_eq!(stores.read("clock").as_deref(), Some(r#"{"seen":1}"#));

        // Read by the next run of the browser.
        let mut next = ModStores::new(data.clone());
        assert_eq!(next.read("clock").as_deref(), Some(r#"{"seen":1}"#));

        // A file that holds no store is left out.
        fs::write(data.join("broken.json"), "[1, 2").expect("a file written");
        assert_eq!(ModStores::new(data).read("broken"), None);
    }
}
