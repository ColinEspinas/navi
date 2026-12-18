//! Watches the folder of the user's mods, so that a mod file saved in
//! another program is followed within a moment, without the user coming
//! back to the browser first.
//!
//! The system tells of every change in the folder. Those that cannot
//! change a mod are left out: what the browser writes there itself
//! (`mod.error`, the guides for authors) and the files a manifest cannot
//! name. An editor that saves writes, renames and touches a file several
//! times in a row: what comes in a burst is told once, after
//! [`QUIET`] without another change.

use crate::author_guides;
use browser_core::mods::{self, MANIFEST};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher as _};
use std::{
    path::{Component, Path},
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    time::Duration,
};

/// How long the folder stays unchanged before a burst of changes is told.
pub const QUIET: Duration = Duration::from_millis(150);

/// The files the browser writes in the folder of the mods for their
/// authors, and the one it leaves to them: none of them is a mod.
pub const GUIDES: [&str; 3] = [
    author_guides::AGENTS,
    author_guides::LOCAL,
    author_guides::DECLARATIONS,
];

/// Watches a folder of mods for as long as it is held.
pub struct ModsWatch {
    _watcher: RecommendedWatcher,
}

/// Starts watching `folder`, which must be there, and calls `changed`, on a
/// thread of its own, once after each burst of changes to its mods. `None`
/// when the system cannot watch it: the folder is then read only when the
/// user comes back to the browser.
pub fn watch(folder: &Path, changed: impl Fn() + Send + 'static) -> Option<ModsWatch> {
    let (told, heard) = mpsc::channel::<()>();
    // The system may give the paths of the folder written another way.
    let folders = [
        folder.to_path_buf(),
        folder
            .canonicalize()
            .unwrap_or_else(|_| folder.to_path_buf()),
    ];
    let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                log::warn!("the folder of the mods could not be watched: {error}");
                return;
            }
        };
        // Reading a file is no change, and the browser reads them all.
        if matches!(event.kind, EventKind::Access(_)) {
            return;
        }
        if event
            .paths
            .iter()
            .any(|path| folders.iter().any(|folder| matters(folder, path)))
        {
            let _ = told.send(());
        }
    });
    let mut watcher = match watcher {
        Ok(watcher) => watcher,
        Err(error) => {
            log::warn!("the folder of the mods cannot be watched: {error}");
            return None;
        }
    };
    if let Err(error) = watcher.watch(folder, RecursiveMode::Recursive) {
        log::warn!("{} cannot be watched: {error}", folder.display());
        return None;
    }
    let started = std::thread::Builder::new()
        .name("mods-watch".into())
        .spawn(move || {
            // Ends once the watcher is let go: nothing is told any more.
            while heard.recv().is_ok() {
                settle(&heard, QUIET);
                changed();
            }
        });
    if let Err(error) = started {
        log::warn!("the folder of the mods cannot be watched: {error}");
        return None;
    }
    Some(ModsWatch { _watcher: watcher })
}

/// Waits until nothing more has been told for `quiet`: the rest of the
/// burst a change came in.
fn settle(heard: &Receiver<()>, quiet: Duration) {
    loop {
        match heard.recv_timeout(quiet) {
            Ok(()) => continue,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Whether a change to `path` can change the mods in `folder`: a mod's
/// folder came, went or was renamed, or a manifest, a stylesheet or a
/// script of one changed. What the browser writes there itself, and what
/// no manifest reads, does not.
fn matters(folder: &Path, path: &Path) -> bool {
    let Ok(inside) = path.strip_prefix(folder) else {
        return false;
    };
    let names: Vec<&str> = inside
        .components()
        .filter_map(|component| match component {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .collect();
    match names.as_slice() {
        // A folder of the mods, or a file beside them, which is no mod.
        [name] => !GUIDES.contains(name),
        // Only these files of a mod's folder are read.
        [_, file] => *file == MANIFEST || mods::names_file(file),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        sync::{Arc, Mutex},
        time::Instant,
    };

    #[test]
    fn only_what_a_mod_is_made_of_matters() {
        let folder = Path::new("/profile/mods");
        let at = |path: &str| matters(folder, &folder.join(path));
        assert!(at("kagi"));
        assert!(at("kagi/mod.json"));
        assert!(at("kagi/github.css"));
        assert!(at("kagi/view.js"));
        // What the browser writes, and what no manifest reads.
        assert!(!at("kagi/mod.error"));
        assert!(!at("AGENTS.md"));
        assert!(!at("navi.d.ts"));
        assert!(!at("AGENTS.local.md"));
        assert!(!at("kagi/notes.txt"));
        assert!(!at("kagi/.mod.json.swp"));
        assert!(!at("kagi/assets/icon.css"));
        // Nor what is elsewhere in the profile.
        assert!(!matters(folder, Path::new("/profile/mod-data/kagi.json")));
        assert!(!matters(folder, folder));
    }

    #[test]
    fn a_burst_of_changes_is_waited_out() {
        let (told, heard) = mpsc::channel();
        // The changes come far closer together than the quiet, so that a
        // busy machine, which sleeps longer than asked, does not end the
        // burst early.
        let quiet = Duration::from_millis(250);
        let telling = std::thread::spawn(move || {
            for _ in 0..4 {
                told.send(()).expect("heard");
                std::thread::sleep(Duration::from_millis(5));
            }
            // Kept open: the end of the burst is the quiet, not a channel
            // closing.
            std::thread::sleep(Duration::from_millis(1500));
            drop(told);
        });
        heard.recv().expect("the first change");
        let start = Instant::now();
        settle(&heard, quiet);
        let waited = start.elapsed();
        // The changes after the first, then the quiet: well before the
        // channel closes.
        assert!(waited >= quiet, "{waited:?}");
        assert!(waited < Duration::from_millis(1500), "{waited:?}");
        // Nothing of the burst is left to be told again.
        assert!(heard.try_recv().is_err());
        telling.join().expect("the burst told");
    }

    /// Waits up to `limit` for `count` to reach `at_least`.
    fn wait_for(count: &Arc<Mutex<usize>>, at_least: usize, limit: Duration) -> usize {
        let start = Instant::now();
        loop {
            let now = *count.lock().expect("a count");
            if now >= at_least || start.elapsed() > limit {
                return now;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_manifest_saved_is_told_once_and_a_problem_written_is_not() {
        let folder = tempfile::tempdir().expect("a folder");
        let count = Arc::new(Mutex::new(0));
        let counted = count.clone();
        let _watch = watch(folder.path(), move || {
            *counted.lock().expect("a count") += 1;
        })
        .expect("the folder is watched");

        // A mod comes, its folder and its manifest at once.
        let kagi = folder.path().join("kagi");
        fs::create_dir(&kagi).expect("a folder");
        fs::write(kagi.join(MANIFEST), "{}").expect("a manifest");
        fs::write(kagi.join(MANIFEST), r#"{ "name": "Kagi" }"#).expect("a manifest");
        assert_eq!(wait_for(&count, 1, Duration::from_secs(5)), 1);
        // The burst was told once.
        std::thread::sleep(QUIET * 3);
        assert_eq!(*count.lock().expect("a count"), 1);

        // What the browser writes beside it is not told.
        fs::write(kagi.join("mod.error"), "a problem").expect("a problem");
        fs::write(folder.path().join("AGENTS.md"), "a guide").expect("a guide");
        std::thread::sleep(QUIET * 4);
        assert_eq!(*count.lock().expect("a count"), 1);

        fs::write(kagi.join("site.css"), "body {}").expect("a stylesheet");
        assert_eq!(wait_for(&count, 2, Duration::from_secs(5)), 2);
    }
}
