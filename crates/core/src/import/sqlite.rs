//! A database of another browser, read from a copy: the browser may have
//! it open, locked, and what it has not written into it yet is in the
//! journal beside it, which is copied with it.

use anyhow::{Context as _, Result};
use rusqlite::{Connection, OpenFlags};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// A copy of a database, opened, and gone with it.
pub(super) struct Copy {
    connection: Option<Connection>,
    dir: PathBuf,
}

impl Copy {
    /// Copies the database at `path`, with its journal, to a folder of its
    /// own among the system's temporary files, and opens the copy.
    pub(super) fn of(path: &Path) -> Result<Self> {
        static TAKEN: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "navi-import-{}-{}",
            std::process::id(),
            TAKEN.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir)?;
        let copy = Copy {
            connection: None,
            dir,
        };
        let name = path.file_name().context("a database has a name")?;
        let into = copy.dir.join(name);
        fs::copy(path, &into).with_context(|| format!("copying {}", path.display()))?;
        for journal in ["-wal", "-journal"] {
            let mut beside = path.as_os_str().to_owned();
            beside.push(journal);
            let beside = PathBuf::from(beside);
            if beside.is_file() {
                let mut to = into.as_os_str().to_owned();
                to.push(journal);
                // A journal that cannot be copied leaves the latest changes
                // out, not the rest.
                if let Err(error) = fs::copy(&beside, PathBuf::from(to)) {
                    log::warn!("could not copy {}: {error}", beside.display());
                }
            }
        }
        // Opened to write, for SQLite to take in the journal: it is the
        // copy's.
        let connection = Connection::open_with_flags(
            &into,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let mut copy = copy;
        copy.connection = Some(connection);
        Ok(copy)
    }

    pub(super) fn connection(&self) -> &Connection {
        self.connection
            .as_ref()
            .expect("a copy is opened as it is made")
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        // Closed first: Windows keeps an open file.
        drop(self.connection.take());
        let _ = fs::remove_dir_all(&self.dir);
    }
}
