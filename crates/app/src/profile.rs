//! The profile: everything the browser keeps for its user between two runs,
//! in one directory of their machine.

use anyhow::{Context as _, Result};
use browser_core::{
    Downloads, History, Permissions, Session, Settings, downloads::DownloadsSnapshot,
    session::SessionSnapshot, store,
};
use std::path::{Path, PathBuf};

/// The directory the browser keeps its data in, among those of the user's
/// other applications. On Windows it is still the one from before the
/// product had a name: the profiles that exist are there.
const DATA_DIRECTORY: &str = if cfg!(windows) { "Browser" } else { "Navi" };

/// Names another directory to use as the profile, for trying things out
/// without touching one's own tabs and history.
const PROFILE_VARIABLE: &str = "BROWSER_PROFILE";

pub struct Profile {
    directory: PathBuf,
    /// The profile is one named for trying things out, not the user's own.
    for_trying: bool,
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
            None => dirs::data_local_dir()
                .context("the system names no directory for application data")?
                .join(DATA_DIRECTORY)
                .join("profile"),
        };
        std::fs::create_dir_all(&directory)
            .with_context(|| format!("creating the profile in {}", directory.display()))?;
        Ok(Self {
            directory,
            for_trying,
        })
    }

    /// Where the web engine keeps what belongs to it: cookies, cache, site data.
    pub fn engine_directory(&self) -> PathBuf {
        self.directory.join("engine")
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

    /// The tabs to start with: all of them as they were left, or, for a
    /// user who does not have their tabs brought back, the pinned ones alone.
    pub fn load_session(&self, restore_tabs: bool) -> Session {
        let restore = if restore_tabs {
            Session::restore
        } else {
            Session::restore_pinned
        };
        self.load::<SessionSnapshot>("session.json")
            .map(restore)
            .unwrap_or_default()
    }

    pub fn save_session(&self, session: &Session) {
        self.save("session.json", &session.snapshot());
    }

    pub fn load_history(&self) -> History {
        self.load("history.json").unwrap_or_default()
    }

    pub fn save_history(&self, history: &History) {
        self.save("history.json", history);
    }

    /// What the user decided about what sites may do, or nothing.
    pub fn load_permissions(&self) -> Permissions {
        self.load("permissions.json").unwrap_or_default()
    }

    pub fn save_permissions(&self, permissions: &Permissions) {
        self.save("permissions.json", permissions);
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
    fn save<T: serde::Serialize>(&self, name: &str, value: &T) {
        if let Err(error) = store::save(&self.directory.join(name), value) {
            log::error!("{name} could not be saved: {error:#}");
        }
    }
}

fn set_aside(path: &Path) {
    let mut aside = path.as_os_str().to_owned();
    aside.push(".damaged");
    if let Err(error) = std::fs::rename(path, &aside) {
        log::error!("{} could not be set aside: {error}", path.display());
    }
}
