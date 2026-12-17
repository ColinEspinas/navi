//! Keeping the user's data in files of their profile, between runs.

use anyhow::{Context as _, Result};
use serde::{Serialize, de::DeserializeOwned};
use std::{fs, io, path::Path};

/// Reads what was saved at `path`. `None` when nothing was saved yet.
pub fn load<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    let value = serde_json::from_str(&text)
        .with_context(|| format!("{} is not what this version saves", path.display()))?;
    Ok(Some(value))
}

/// Saves `value` at `path`. The file is replaced in one step: a crash while
/// saving leaves the previous file, never half of the new one.
pub fn save<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let text = serde_json::to_string_pretty(value)?;
    write_whole(path, text.as_bytes())
}

/// Writes `bytes` at `path`, replacing the file in one step, as
/// [`save`] does.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let directory = path
        .parent()
        .with_context(|| format!("{} has no directory", path.display()))?;
    fs::create_dir_all(directory).with_context(|| format!("creating {}", directory.display()))?;
    let unfinished = path.with_extension("tmp");
    fs::write(&unfinished, bytes).with_context(|| format!("writing {}", unfinished.display()))?;
    fs::rename(&unfinished, path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

/// The time it is, in seconds since 1970.
pub fn seconds_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Placement, Session, session::SessionSnapshot};

    #[test]
    fn what_is_saved_is_read_back() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("profile").join("session.json");
        let mut session = Session::new();
        session.open("https://example.com/", Placement::End, true);

        save(&path, &session.snapshot())?;
        let loaded: Option<SessionSnapshot> = load(&path)?;
        assert_eq!(loaded, Some(session.snapshot()));
        Ok(())
    }

    #[test]
    fn nothing_saved_yet_is_not_an_error() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let loaded: Option<SessionSnapshot> = load(&directory.path().join("session.json"))?;
        assert_eq!(loaded, None);
        Ok(())
    }

    #[test]
    fn a_damaged_file_is_reported() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("session.json");
        fs::write(&path, "{ not json")?;
        assert!(load::<SessionSnapshot>(&path).is_err());
        Ok(())
    }

    #[test]
    fn saving_again_replaces_the_file() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("session.json");
        save(&path, &SessionSnapshot::default())?;
        let mut session = Session::new();
        session.open("https://example.com/", Placement::End, true);
        save(&path, &session.snapshot())?;

        let loaded: Option<SessionSnapshot> = load(&path)?;
        assert_eq!(
            loaded.map(|snapshot| snapshot.spaces[0].tabs.len()),
            Some(1)
        );
        assert!(!path.with_extension("tmp").exists());
        Ok(())
    }
}
