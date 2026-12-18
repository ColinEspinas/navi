//! The profile: everything the browser keeps for its user between two runs,
//! in one directory of their machine.

use anyhow::{Context as _, Result};
use browser_core::{
    Downloads, History, Permissions, Session, Settings, TabIds,
    downloads::DownloadsSnapshot,
    session::{SessionSnapshot, WindowPlacement},
    site_settings::SiteSettings,
    store,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// The directory the browser keeps its data in, among those of the user's
/// other applications.
const DATA_DIRECTORY: &str = "Navi";

/// The directory the browser kept its data in on Windows before the
/// product had a name. A profile found there is moved to [`DATA_DIRECTORY`].
const FORMER_DATA_DIRECTORY: &str = "Browser";

/// The folder of the profile in the data directory.
const PROFILE: &str = "profile";

/// The windows saved as the browser was left, the one in front first, each
/// with where it was, and those closed in the runs before, the last closed
/// last.
pub type SavedWindows = (
    Vec<(Session, Option<WindowPlacement>)>,
    Vec<browser_core::closed_window::ClosedWindow>,
);
/// The file the notes are kept in.
const NOTES: &str = "notes.json";
/// The engine's log of the run before, beside that of this one.
const LAST_ENGINE_LOG: &str = "engine.last.log";
/// The version of the browser that last ran on the profile, for the next
/// to tell whether it was updated.
const LAST_VERSION: &str = "last-version.json";

/// Names another directory to use as the profile, for trying things out
/// without touching one's own tabs and history.
const PROFILE_VARIABLE: &str = "BROWSER_PROFILE";

pub struct Profile {
    directory: PathBuf,
    /// The profile is one named for trying things out, not the user's own.
    for_trying: bool,
    /// The profile was made by this start: the window in front opens on the
    /// welcome, once.
    welcome_due: AtomicBool,
    /// The profile was made by this start.
    made_now: bool,
    /// The version that runs was noted as the profile's last, this run.
    version_noted: AtomicBool,
    /// What each file was last written with, by its name: see `save`.
    written: Mutex<HashMap<String, Written>>,
}

impl Profile {
    /// Opens the user's profile, creating it the first time.
    pub fn open() -> Result<Self> {
        let named = std::env::var_os(PROFILE_VARIABLE);
        let for_trying = named.is_some();
        let directory = match named {
            // Written as the system writes its own paths, whatever was typed.
            Some(directory) => {
                let directory = PathBuf::from(directory);
                std::path::absolute(&directory).unwrap_or(directory)
            }
            None => {
                let data = dirs::data_local_dir()
                    .context("the system names no directory for application data")?;
                if cfg!(windows) {
                    moved_from_former(&data)
                } else {
                    data.join(DATA_DIRECTORY).join(PROFILE)
                }
            }
        };
        Self::at(directory, for_trying)
    }

    /// Opens the profile in `directory`, creating it when it is not there.
    /// It is new unless the browser kept a session or settings there.
    fn at(directory: PathBuf, for_trying: bool) -> Result<Self> {
        let new = !is_profile(&directory);
        std::fs::create_dir_all(&directory)
            .with_context(|| format!("creating the profile in {}", directory.display()))?;
        Ok(Self {
            directory,
            for_trying,
            welcome_due: AtomicBool::new(new),
            made_now: new,
            version_noted: AtomicBool::new(false),
            written: Mutex::default(),
        })
    }

    /// Whether the welcome is to be shown: `true` once, on a profile this
    /// start made, and `false` from then on and on any profile that was
    /// there before.
    pub fn take_welcome(&self) -> bool {
        self.welcome_due.swap(false, Ordering::Relaxed)
    }

    /// Whether to tell the user the browser was updated to `running`, the
    /// version that runs: `true` once in a run, when the profile last ran
    /// an older version or one that kept none, never on a profile this
    /// start made (see [`browser_core::whats_new::tells_update`]). The
    /// first call notes `running` as the version the profile last ran.
    pub fn take_update(&self, running: &str) -> bool {
        /// What the file keeps.
        #[derive(serde::Serialize, serde::Deserialize)]
        struct LastVersion {
            version: String,
        }
        if self.version_noted.swap(true, Ordering::Relaxed) {
            return false;
        }
        let last = self
            .load::<LastVersion>(LAST_VERSION)
            .map(|last| last.version);
        if last.as_deref() != Some(running) {
            self.save(
                LAST_VERSION,
                &LastVersion {
                    version: running.to_string(),
                },
            );
        }
        browser_core::whats_new::tells_update(last.as_deref(), running, self.made_now)
    }

    /// Where the web engine keeps what belongs to it: cookies, cache, site data.
    pub fn engine_directory(&self) -> PathBuf {
        self.directory.join("engine")
    }

    /// Sets aside what the engine logged in the last run, in place of what
    /// was set aside before, for the engine starts its log afresh. To be
    /// called only while no browser runs on the profile.
    pub fn keep_last_engine_log(&self) {
        let engine = self.engine_directory();
        let last = engine.join(engine::LOG);
        if !last.exists() {
            return;
        }
        if let Err(error) = std::fs::rename(&last, engine.join(LAST_ENGINE_LOG)) {
            log::warn!("the engine's last log could not be kept: {error}");
        }
    }

    /// Where the filter lists the blocker follows are kept.
    pub fn blocker_directory(&self) -> PathBuf {
        self.directory.join("blocker")
    }

    /// Where the user's mods are, each in a folder of its own. It is there
    /// once the user has one.
    pub fn mods_directory(&self) -> PathBuf {
        self.directory.join("mods")
    }

    /// Where the icons of sites are kept, for the next run to show them
    /// before their pages load: see [`crate::site_icons`].
    pub fn icons_directory(&self) -> PathBuf {
        self.directory.join("icons")
    }

    /// Where what the mods' views keep is, a file for each mod. It is
    /// there once a view has kept something.
    pub fn mod_data_directory(&self) -> PathBuf {
        self.directory.join("mod-data")
    }

    /// Whether it is a profile named for trying things out, not the
    /// user's own.
    pub fn is_for_trying(&self) -> bool {
        self.for_trying
    }

    /// The folder of the profile.
    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// Where the versions of the browser fetched to update it are kept
    /// until they are installed.
    pub fn updates_directory(&self) -> PathBuf {
        self.directory.join("updates")
    }

    /// Where the files kept from pages go: the user's Downloads folder. A
    /// profile for trying things out keeps them to itself, and so does one
    /// on a system that names no such folder.
    pub fn downloads_directory(&self) -> PathBuf {
        dirs::download_dir()
            .filter(|_| !self.for_trying)
            .unwrap_or_else(|| self.directory.join("downloads"))
    }

    /// The tabs of the window in front to start with: all of them as they
    /// were left, or, for a user who does not have their tabs brought back,
    /// the pinned ones alone. Its tabs are named from `ids`, as those of
    /// the other windows are.
    pub fn load_session(&self, restore_tabs: bool, ids: TabIds) -> Session {
        match self.load::<SessionSnapshot>("session.json") {
            Some(snapshot) if restore_tabs => Session::restore_from(snapshot, ids),
            Some(snapshot) => Session::restore_pinned_from(snapshot, ids),
            None => Session::drawing_from(ids),
        }
    }

    /// The windows to start with, the one that was in front first, each
    /// with where it was on the screen: with all their tabs as they were
    /// left, or, for a user who does not have their tabs brought back,
    /// each with the pinned tabs and the favorites alone, on the space it
    /// showed. One window with none saved. Beside them, the windows closed
    /// in the runs before, the last closed last.
    pub fn load_windows(&self, restore_tabs: bool, ids: TabIds) -> SavedWindows {
        match self.load::<SessionSnapshot>("session.json") {
            Some(mut snapshot) => {
                let closed = std::mem::take(&mut snapshot.closed_windows);
                (snapshot.windows(&ids, restore_tabs), closed)
            }
            None => (vec![(Session::drawing_from(ids), None)], Vec::new()),
        }
    }

    /// The storages the separate spaces of the saved session keep what
    /// sites store in: the only ones the engine is to keep on disk. `None`
    /// when the session cannot be read: nothing is known not to be kept.
    pub fn kept_storages(&self) -> Option<Vec<u64>> {
        // Read here without setting an unreadable file aside: the session
        // is loaded, and that done, with the window. The installed apps
        // with sign-ins of their own keep theirs too.
        let session = store::load::<SessionSnapshot>(&self.directory.join("session.json")).ok()?;
        let apps =
            store::load::<browser_core::web_apps::InstalledApps>(&self.directory.join("apps.json"))
                .ok()?;
        Some(
            session
                .iter()
                .flat_map(|snapshot| &snapshot.spaces)
                .filter_map(|space| space.storage)
                .chain(apps.iter().flat_map(|apps| apps.storages()))
                .map(|storage| storage.as_u64())
                .collect(),
        )
    }

    /// Saves the session: every window, with where each was, and the
    /// windows closed while the browser ran.
    pub fn save_session_snapshot(&self, snapshot: &SessionSnapshot) {
        self.save("session.json", snapshot);
    }

    /// Where the window in front was when the session was last saved, for
    /// it to open there again: `None` when that is not known.
    pub fn window_placement(&self) -> Option<WindowPlacement> {
        /// The part of the session that says it, the rest skipped.
        #[derive(serde::Deserialize)]
        struct Placed {
            #[serde(default)]
            window: Option<WindowPlacement>,
        }
        store::load::<Placed>(&self.directory.join("session.json"))
            .ok()
            .flatten()
            .and_then(|placed| placed.window)
    }

    pub fn load_history(&self) -> History {
        self.load("history.json").unwrap_or_default()
    }

    pub fn save_history(&self, history: &History) {
        self.save("history.json", history);
    }

    /// The tabs kept since they were closed, or none.
    pub fn load_archive(&self) -> browser_core::archive::Archive {
        self.load("archive.json").unwrap_or_default()
    }

    pub fn save_archive(&self, archive: &browser_core::archive::Archive) {
        self.save("archive.json", archive);
    }

    /// The tabs the user saved under a name, or none.
    pub fn load_saved_sessions(&self) -> browser_core::saved_sessions::SavedSessions {
        self.load("sessions.json").unwrap_or_default()
    }

    pub fn save_saved_sessions(&self, sessions: &browser_core::saved_sessions::SavedSessions) {
        self.save("sessions.json", sessions);
    }

    /// What the user decided about what sites may do, or nothing.
    pub fn load_permissions(&self) -> Permissions {
        self.load("permissions.json").unwrap_or_default()
    }

    pub fn save_permissions(&self, permissions: &Permissions) {
        self.save("permissions.json", permissions);
    }

    /// What the user chose for sites beyond their permissions, or nothing.
    pub fn load_site_settings(&self) -> SiteSettings {
        self.load("site-settings.json").unwrap_or_default()
    }

    pub fn save_site_settings(&self, sites: &SiteSettings) {
        self.save("site-settings.json", sites);
    }

    /// The downloads as they were left, or none. One the browser closed on
    /// comes back as one that did not finish.
    pub fn load_downloads(&self) -> Downloads {
        self.load::<DownloadsSnapshot>("downloads.json")
            .map(Downloads::restore)
            .unwrap_or_default()
    }

    pub fn save_downloads(&self, downloads: &Downloads) {
        self.save("downloads.json", &downloads.snapshot());
    }

    /// The sites installed as apps, or none.
    pub fn load_apps(&self) -> browser_core::web_apps::InstalledApps {
        self.load("apps.json").unwrap_or_default()
    }

    pub fn save_apps(&self, apps: &browser_core::web_apps::InstalledApps) {
        self.save("apps.json", apps);
    }

    /// Where the icons of the installed apps are kept, a folder for each.
    pub fn apps_directory(&self) -> PathBuf {
        self.directory.join("apps")
    }

    /// The user's notes, none if there is no file yet. A file that cannot
    /// be read is set aside under a name of its own, as
    /// `notes.json.damaged-2`, so that one set aside before is not written
    /// over: they are the user's writing. `None` if it could not be, and
    /// is still where the notes are written.
    pub fn load_notes(&self) -> Option<browser_core::notes::Notes> {
        let path = self.notes_path();
        match store::load(&path) {
            Ok(notes) => Some(notes.unwrap_or_default()),
            Err(error) => {
                log::error!("{NOTES} could not be read: {error:#}");
                set_apart(&path).then(browser_core::notes::Notes::default)
            }
        }
    }

    /// Where the notes are kept: see [`crate::notes`].
    pub fn notes_path(&self) -> PathBuf {
        self.directory.join(NOTES)
    }

    pub fn load_settings(&self) -> Settings {
        self.load("settings.json").unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &Settings) {
        self.save("settings.json", settings);
    }

    /// Reads one of the profile's files. A file that cannot be read is set
    /// aside rather than overwritten, and the browser goes on without it.
    fn load<T: serde::de::DeserializeOwned>(&self, name: &str) -> Option<T> {
        let path = self.directory.join(name);
        match store::load(&path) {
            Ok(value) => value,
            Err(error) => {
                log::error!("{name} could not be read and was set aside: {error:#}");
                set_aside(&path);
                None
            }
        }
    }

    /// Writes one of the profile's files. Failing to is reported and not
    /// fatal: the browser keeps working with what it has in memory.
    ///
    /// A file is not written again with what it holds: the session is saved
    /// after most of what the user does, often with nothing kept changed.
    /// A file changed or removed since it was written is written again.
    fn save<T: serde::Serialize>(&self, name: &str, value: &T) {
        let began = std::time::Instant::now();
        let path = self.directory.join(name);
        let text = match serde_json::to_string_pretty(value) {
            Ok(text) => text,
            Err(error) => {
                log::error!("{name} could not be saved: {error:#}");
                return;
            }
        };
        let holds = Written::of(&text);
        let mut written = self
            .written
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if written
            .get(name)
            .is_some_and(|written| written.is_on_disk(&holds, &path))
        {
            return;
        }
        if let Err(error) = store::write_whole(&path, text.as_bytes()) {
            log::error!("{name} could not be saved: {error:#}");
            written.remove(name);
            return;
        }
        written.insert(name.to_string(), holds.at(&path));
        // How often and how much is written: see docs/performance.md.
        log::debug!(
            "{name} saved: {} bytes in {:.2} ms",
            text.len(),
            began.elapsed().as_secs_f64() * 1000.
        );
    }
}

/// What a file of the profile was last written with, and how it was left.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Written {
    /// A digest of what was written.
    digest: u64,
    /// When the file was last changed, and how long it was, once written.
    /// `None` until it was.
    left: Option<(std::time::SystemTime, u64)>,
}

impl Written {
    /// What `text` would be written as.
    fn of(text: &str) -> Self {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        text.hash(&mut hasher);
        Self {
            digest: hasher.finish(),
            left: None,
        }
    }

    /// The same, written to `path` just now.
    fn at(self, path: &Path) -> Self {
        Self {
            left: left(path),
            ..self
        }
    }

    /// Whether the file at `path` still holds what `holds` would write:
    /// it was written with it, and not changed since.
    fn is_on_disk(&self, holds: &Self, path: &Path) -> bool {
        self.digest == holds.digest && self.left.is_some() && self.left == left(path)
    }
}

/// When the file at `path` was last changed, and how long it is, if it is
/// there.
fn left(path: &Path) -> Option<(std::time::SystemTime, u64)> {
    let file = std::fs::metadata(path).ok()?;
    Some((file.modified().ok()?, file.len()))
}

/// The profile in `data`, the system's directory for application data,
/// once the one kept under the former name, if any, has been moved to the
/// present one. Only the profile is moved, and only when it is the
/// browser's: what else that generic name holds is left alone. A profile
/// that cannot be moved now, because a browser from before still runs on
/// it, is used where it is and moved at a later start.
fn moved_from_former(data: &Path) -> PathBuf {
    let present = data.join(DATA_DIRECTORY).join(PROFILE);
    let former_data = data.join(FORMER_DATA_DIRECTORY);
    let former = former_data.join(PROFILE);
    if present.exists() || !is_profile(&former) {
        return present;
    }
    let moved = std::fs::create_dir_all(data.join(DATA_DIRECTORY))
        .and_then(|()| std::fs::rename(&former, &present));
    match moved {
        Ok(()) => {
            log::info!("the profile was moved to {}", present.display());
            // The former directory goes if the profile was all it held.
            let _ = std::fs::remove_dir(&former_data);
            present
        }
        Err(error) => {
            log::warn!(
                "the profile could not be moved from {} yet: {error}",
                former.display()
            );
            former
        }
    }
}

/// Whether `directory` is a profile of the browser: it holds the files
/// only the browser writes there.
fn is_profile(directory: &Path) -> bool {
    ["session.json", "settings.json"]
        .iter()
        .any(|file| directory.join(file).is_file())
}

fn set_aside(path: &Path) {
    let mut aside = path.as_os_str().to_owned();
    aside.push(".damaged");
    if let Err(error) = std::fs::rename(path, &aside) {
        log::error!("{} could not be set aside: {error}", path.display());
    }
}

/// Sets `path` aside as [`set_aside`] does, under the first name that
/// no file has yet, and tells whether it was.
fn set_apart(path: &Path) -> bool {
    let free = (1..=999).map(|n| {
        let mut aside = path.as_os_str().to_owned();
        aside.push(if n == 1 {
            ".damaged".to_string()
        } else {
            format!(".damaged-{n}")
        });
        PathBuf::from(aside)
    });
    match free.into_iter().find(|aside| !aside.exists()) {
        Some(aside) => match std::fs::rename(path, &aside) {
            Ok(()) => {
                log::error!("{} was set aside as {}", path.display(), aside.display());
                true
            }
            Err(error) => {
                log::error!("{} could not be set aside: {error}", path.display());
                false
            }
        },
        None => {
            log::error!("{} could not be set aside: no name is free", path.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("folder");
        fs::write(path, "{}").expect("file");
    }

    #[test]
    fn the_storages_kept_are_those_of_the_saved_spaces_and_none_are_known_from_a_damaged_file() {
        let folder = tempfile::tempdir().expect("folder");
        let profile = Profile {
            directory: folder.path().to_path_buf(),
            for_trying: true,
            welcome_due: AtomicBool::new(false),
            made_now: false,
            version_noted: AtomicBool::new(false),
            written: Mutex::default(),
        };
        // A new profile keeps none.
        assert_eq!(profile.kept_storages(), Some(Vec::new()));
        let mut session = Session::new();
        let home = session.shown_space_id();
        session.set_storage(home, Some(browser_core::StorageId::from_u64(42)));
        profile.save_session_snapshot(&session.snapshot());
        assert_eq!(profile.kept_storages(), Some(vec![42]));
        fs::write(folder.path().join("session.json"), "not a session").expect("file");
        assert_eq!(profile.kept_storages(), None);
        // Left where it is, for the session to be loaded from.
        assert!(folder.path().join("session.json").is_file());
    }

    #[test]
    fn the_window_closed_last_comes_back_at_the_next_start_as_the_settings_say() {
        use browser_core::{Placement, closed_window::ClosedWindow};
        let folder = tempfile::tempdir().expect("folder");
        let profile = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        let mut session = Session::new();
        let pinned = session.open("https://pinned.example/", Placement::End, true);
        session.pin(pinned);
        session.open("https://a.example/", Placement::End, true);
        let placement = WindowPlacement {
            display: None,
            x: 10.,
            y: 20.,
            width: 800.,
            height: 600.,
            maximized: false,
        };
        let closed = ClosedWindow::of(&session, Some(placement.clone()), 1_000).expect("kept");
        let shared = session.shared().expect("shared");
        let saved = SessionSnapshot::of_windows(&shared, &[], vec![closed]);
        profile.save_session_snapshot(&saved);
        // The next start, the browser having quit from the window left.
        let urls = |session: Session| -> Vec<String> {
            session
                .tabs()
                .iter()
                .map(|tab| tab.url().to_string())
                .collect()
        };
        assert_eq!(
            urls(profile.load_session(true, TabIds::new())),
            ["https://pinned.example/", "https://a.example/"]
        );
        assert_eq!(
            urls(profile.load_session(false, TabIds::new())),
            ["https://pinned.example/"]
        );
        assert_eq!(profile.window_placement(), Some(placement));
    }

    #[test]
    fn notes_that_cannot_be_read_are_set_aside_without_writing_over_others() {
        let folder = tempfile::tempdir().expect("folder");
        let profile = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        assert_eq!(profile.load_notes().map(|notes| notes.len()), Some(0));
        for damaged in ["first", "second"] {
            fs::write(profile.notes_path(), damaged).expect("file");
            assert_eq!(profile.load_notes().map(|notes| notes.len()), Some(0));
            assert!(!profile.notes_path().exists());
        }
        let aside = |name: &str| fs::read_to_string(folder.path().join(name)).expect("set aside");
        assert_eq!(aside("notes.json.damaged"), "first");
        assert_eq!(aside("notes.json.damaged-2"), "second");
    }

    #[test]
    fn a_file_is_written_again_only_when_what_it_holds_changed_or_it_was_touched() {
        let folder = tempfile::tempdir().expect("folder");
        let profile = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        let path = folder.path().join("settings.json");
        let mut settings = Settings::default();
        profile.save_settings(&settings);
        let first = left(&path).expect("written");

        // The same again: the file is left as it is.
        profile.save_settings(&settings);
        assert_eq!(left(&path), Some(first));

        // Something else: written.
        settings.restore_tabs = !settings.restore_tabs;
        profile.save_settings(&settings);
        assert_eq!(profile.load_settings().restore_tabs, settings.restore_tabs);

        // Changed by someone else, or removed: written again, as it was.
        fs::write(&path, "{}").expect("file");
        profile.save_settings(&settings);
        assert_eq!(profile.load_settings().restore_tabs, settings.restore_tabs);
        fs::remove_file(&path).expect("removed");
        profile.save_settings(&settings);
        assert_eq!(profile.load_settings().restore_tabs, settings.restore_tabs);
    }

    #[test]
    fn a_profile_with_nothing_kept_is_welcomed_once() {
        let folder = tempfile::tempdir().expect("folder");
        let profile = Profile::at(folder.path().join("profile"), true).expect("profile");
        assert!(profile.directory().is_dir());
        assert!(profile.take_welcome());
        // A second window of the same run is not welcomed again.
        assert!(!profile.take_welcome());
        // An empty folder named for it, as a test copy's, is new too.
        let empty = tempfile::tempdir().expect("folder");
        let profile = Profile::at(empty.path().to_path_buf(), true).expect("profile");
        assert!(profile.take_welcome());
    }

    #[test]
    fn an_update_is_told_once_and_never_on_a_new_profile() {
        let folder = tempfile::tempdir().expect("folder");
        // A new profile is welcomed, not told of an update.
        let new = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        assert!(!new.take_update("0.1.0"));
        write(&folder.path().join("settings.json"));
        // The same version again: nothing.
        let again = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        assert!(!again.take_update("0.1.0"));
        // A later one: told once in the run, and not at the next start.
        let updated = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        assert!(updated.take_update("0.2.0"));
        assert!(!updated.take_update("0.2.0"));
        let after = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        assert!(!after.take_update("0.2.0"));
        // A profile kept by a browser that noted no version was updated.
        fs::remove_file(folder.path().join(LAST_VERSION)).expect("removed");
        let older = Profile::at(folder.path().to_path_buf(), true).expect("profile");
        assert!(older.take_update("0.2.0"));
    }

    #[test]
    fn a_profile_with_a_session_or_settings_is_never_welcomed() {
        for kept in ["session.json", "settings.json"] {
            let folder = tempfile::tempdir().expect("folder");
            write(&folder.path().join(kept));
            let profile = Profile::at(folder.path().to_path_buf(), false).expect("profile");
            assert!(!profile.take_welcome(), "{kept}");
        }
    }

    #[test]
    fn what_the_engine_or_the_mods_left_does_not_make_a_profile_known() {
        // A start that ended before anything of the browser's was saved
        // left the engine's folder and the guides for mod authors: the
        // next start welcomes the user, who saw nothing yet.
        let folder = tempfile::tempdir().expect("folder");
        write(&folder.path().join("engine/engine.log"));
        write(&folder.path().join("mods/README.md"));
        let profile = Profile::at(folder.path().to_path_buf(), false).expect("profile");
        assert!(profile.take_welcome());
    }

    #[test]
    fn the_engine_log_of_the_last_run_is_kept_in_place_of_the_one_before() {
        let folder = tempfile::tempdir().expect("folder");
        let profile = Profile {
            directory: folder.path().to_path_buf(),
            for_trying: true,
            welcome_due: AtomicBool::new(false),
            made_now: false,
            version_noted: AtomicBool::new(false),
            written: Mutex::default(),
        };
        let engine = profile.engine_directory();
        fs::create_dir_all(&engine).expect("folder");
        fs::write(engine.join(LAST_ENGINE_LOG), "the run before last").expect("file");
        fs::write(engine.join(engine::LOG), "the last run").expect("file");
        profile.keep_last_engine_log();
        assert!(!engine.join(engine::LOG).exists());
        assert_eq!(
            fs::read_to_string(engine.join(LAST_ENGINE_LOG)).expect("kept"),
            "the last run"
        );
        // A run with nothing logged leaves the last log as it is.
        profile.keep_last_engine_log();
        assert!(engine.join(LAST_ENGINE_LOG).is_file());
    }

    #[test]
    fn a_profile_under_the_former_name_is_moved_and_the_former_folder_goes() {
        let data = tempfile::tempdir().expect("folder");
        write(&data.path().join("Browser/profile/session.json"));
        write(&data.path().join("Browser/profile/engine/Cookies"));
        let profile = moved_from_former(data.path());
        assert_eq!(profile, data.path().join("Navi/profile"));
        assert!(profile.join("session.json").is_file());
        assert!(profile.join("engine/Cookies").is_file());
        assert!(!data.path().join("Browser").exists());
    }

    #[test]
    fn what_is_not_the_browser_profile_is_left_where_it_is() {
        let data = tempfile::tempdir().expect("folder");
        // Another program's folder of the same generic name.
        write(&data.path().join("Browser/profile/something-else.db"));
        write(&data.path().join("Browser/other/file"));
        assert_eq!(
            moved_from_former(data.path()),
            data.path().join("Navi/profile")
        );
        assert!(
            data.path()
                .join("Browser/profile/something-else.db")
                .is_file()
        );

        // What else the former folder holds stays, the profile moves.
        let data = tempfile::tempdir().expect("folder");
        write(&data.path().join("Browser/profile/settings.json"));
        write(&data.path().join("Browser/other/file"));
        moved_from_former(data.path());
        assert!(data.path().join("Navi/profile/settings.json").is_file());
        assert!(data.path().join("Browser/other/file").is_file());
    }

    #[test]
    fn a_profile_under_the_present_name_wins() {
        let data = tempfile::tempdir().expect("folder");
        write(&data.path().join("Navi/profile/session.json"));
        write(&data.path().join("Browser/profile/session.json"));
        assert_eq!(
            moved_from_former(data.path()),
            data.path().join("Navi/profile")
        );
        assert!(data.path().join("Browser/profile/session.json").is_file());
    }
}
