//! The profile: everything the browser keeps for its user between two runs,
//! in one directory of their machine.

use anyhow::{Context as _, Result};
use browser_core::{History, Session, Settings, session::SessionSnapshot, store};
use std::path::{Path, PathBuf};

/// The product has no name yet: this is the directory it keeps its data in.
const DATA_DIRECTORY: &str = "Browser";

/// Names another directory to use as the profile, for trying things out
/// without touching one's own tabs and history.
const PROFILE_VARIABLE: &str = "BROWSER_PROFILE";

pub struct Profile {
    directory: PathBuf,
}

impl Profile {
    /// Opens the user's profile, creating it the first time.
    pub fn open() -> Result<Self> {
        let directory = match std::env::var_os(PROFILE_VARIABLE) {
            Some(directory) => PathBuf::from(directory),
            None => std::env::var_os("LOCALAPPDATA")
                .map(PathBuf::from)
                .context("no directory for application data: LOCALAPPDATA is not set")?
                .join(DATA_DIRECTORY)
                .join("profile"),
        };
        std::fs::create_dir_all(&directory)
            .with_context(|| format!("creating the profile in {}", directory.display()))?;
        Ok(Self { directory })
    }

    /// Where the web engine keeps what belongs to it: cookies, cache, site data.
    pub fn engine_directory(&self) -> PathBuf {
        self.directory.join("engine")
    }

    /// Where the filter lists the blocker follows are kept.
    pub fn blocker_directory(&self) -> PathBuf {
        self.directory.join("blocker")
    }

    /// The tabs as they were left, or none.
    pub fn load_session(&self) -> Session {
        self.load::<SessionSnapshot>("session.json")
            .map(Session::restore)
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
