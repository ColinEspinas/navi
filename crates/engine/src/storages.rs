//! The separate storages of pages: where the pages given
//! [`Storage::Separate`] keep what sites store, apart from the profile's and
//! from each other's, from one run to the next.
//!
//! Each is a request context of CEF's with a cache path of its own, in
//! the engine's folder of the profile: `space-<sixteen hex digits>`, next
//! to the engine's own profile, for CEF makes a profile on disk only for a
//! folder right in that one (any other path gets one kept in memory, as
//! private pages have). To Chromium it is a profile of its own, with its own cookies, site data,
//! cache, preferences and answers to permission prompts. It is made when a
//! page first needs it, and kept for the rest of the run.
//!
//! A storage is given what the engine's own profile has, so that a page
//! there is told and refused what one anywhere else is:
//!
//! * the preferences the engine sets, as they are now, once Chromium has
//!   made the profile (see [`crate::privacy::prepare_profile`]), and every
//!   change of them later;
//! * the languages sites are told, and session cookies kept between runs,
//!   as the engine's own profile is made with;
//! * the requests of its sites' workers asked about as everywhere.
//!
//! What a page is told and refused besides, by the blocker, the cleaner of
//! addresses, the hider and the styles of mods, is asked of the page's own
//! handlers, whichever its storage.
//!
//! A storage the application no longer wants is forgotten: its cookies and
//! cache are cleared at once, and its context let go a moment after the
//! last browser in it closed, from the pump: letting go of the last of it
//! has Chromium unload its profile, which it must not do while one of its
//! browsers is still being destroyed. Its folder is deleted then, once
//! Chromium let go of its files, or else as the browser next starts (see
//! [`sweep`]). It is renamed first, which Windows refuses while a file in
//! it is open: a profile Chromium still holds is never half deleted.
//!
//! [`Storage::Separate`]: crate::Storage::Separate

use cef::*;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How the folder of a separate storage starts, in the engine's folder.
const PREFIX: &str = "space-";

/// Whether CEF keeps the cookies of a session from one run to the next:
/// as the engine's own profile does, for tabs are restored between runs.
pub(crate) const PERSIST_SESSION_COOKIES: i32 = 1;

/// How often, and how far apart, the folder of a storage that was forgotten
/// is tried to be deleted while the browser runs.
const DELETE_TRIES: u32 = 20;
const DELETE_WAIT: Duration = Duration::from_millis(500);

/// How long after its last browser closed a storage forgotten is let go.
const RETIRE_AFTER: Duration = Duration::from_secs(2);

/// How the folder of a storage being deleted ends, renamed.
const DELETING: &str = "-deleting";

#[derive(Default)]
struct Storages {
    /// The engine's folder, where the separate storages are kept.
    root: Option<PathBuf>,
    /// The storages made in this run.
    contexts: HashMap<u64, Separate>,
    /// The storages the application forgot: never made again in this run.
    forgotten: HashSet<u64>,
    /// Those of them no page uses any more, to be let go.
    released: HashSet<u64>,
    /// The contexts of those, with when they are let go.
    retiring: Vec<(u64, Option<RequestContext>, Instant)>,
}

struct Separate {
    context: RequestContext,
    /// Chromium made its profile: preferences can be set in it.
    ready: bool,
    /// The origins whose permissions are to be forgotten once it is.
    forgetting: Vec<String>,
}

thread_local! {
    static STORAGES: RefCell<Storages> = RefCell::new(Storages::default());
}

/// Reads or changes the storages. `f` must not call into CEF.
fn storages<R>(f: impl FnOnce(&mut Storages) -> R) -> R {
    STORAGES.with_borrow_mut(f)
}

/// The folder of the storage `id` in the engine's folder `root`.
pub fn folder(root: &Path, id: u64) -> PathBuf {
    root.join(format!("{PREFIX}{id:016x}"))
}

/// The storage a folder of the engine's is, by its name.
fn id_of(name: &str) -> Option<u64> {
    let name = name.strip_prefix(PREFIX)?;
    if name.len() != 16 || !name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(name, 16).ok()
}

/// The storages that have a folder in `root`.
fn on_disk(root: &Path) -> Vec<u64> {
    folders(root)
        .iter()
        .filter_map(|name| id_of(name))
        .collect()
}

/// The names of the folders in `root`.
fn folders(root: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Whether `name` is that of the folder of a storage being deleted.
fn is_deleting(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|name| name.strip_suffix(DELETING))
        .is_some_and(|id| id_of(&format!("{PREFIX}{id}")).is_some())
}

/// Says where the separate storages are. Called once, as the engine starts.
pub(crate) fn configure(root: &Path) {
    storages(|storages| storages.root = Some(root.to_path_buf()));
}

/// Deletes the folders in `root` of the storages not `kept`: those the
/// application forgot in an earlier run while Chromium held their files,
/// or left behind with what named them. On a thread of its own; to be
/// called as the browser starts, before a page is opened in a storage that
/// is not kept.
pub fn sweep(root: &Path, kept: &[u64]) {
    let doomed: Vec<PathBuf> = folders(root)
        .into_iter()
        .filter(|name| is_deleting(name) || id_of(name).is_some_and(|id| !kept.contains(&id)))
        .map(|name| root.join(name))
        .collect();
    if doomed.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for folder in doomed {
            match std::fs::remove_dir_all(&folder) {
                Ok(()) => log::info!("{} was deleted: no space keeps it", folder.display()),
                Err(error) => log::warn!("{} could not be deleted: {error}", folder.display()),
            }
        }
    });
}

/// The context of the storage `id`, made the first time it is asked for.
/// `None` for one the application forgot, or that CEF could not make.
pub(crate) fn context(id: u64) -> Option<RequestContext> {
    let (known, root) = storages(|storages| {
        if storages.forgotten.contains(&id) {
            return (Some(None), None);
        }
        match storages.contexts.get(&id) {
            Some(separate) => (Some(Some(separate.context.clone())), None),
            None => (None, storages.root.clone()),
        }
    });
    if let Some(known) = known {
        return known;
    }
    let path = folder(&root?, id);
    if let Err(error) = std::fs::create_dir_all(&path) {
        log::warn!("{} could not be made: {error}", path.display());
    }
    let settings = RequestContextSettings {
        cache_path: CefString::from(path.to_string_lossy().as_ref()),
        persist_session_cookies: PERSIST_SESSION_COOKIES,
        accept_language_list: CefString::from(crate::languages::told_now()),
        ..Default::default()
    };
    let mut handler = crate::backend::worker_requests(Some(id));
    let context = request_context_create_context(Some(&settings), Some(&mut handler))?;
    log::debug!("the storage {id:016x} is made, in {}", path.display());
    storages(|storages| {
        storages.contexts.insert(
            id,
            Separate {
                context: context.clone(),
                ready: false,
                forgetting: Vec::new(),
            },
        )
    });
    Some(context)
}

/// Chromium made the profile of the storage `id`: it is given what the
/// engine sets in a profile and the rules the user set for sites, and has the permissions forgotten that were
/// asked to be while it was being made. On the main thread.
pub(crate) fn initialized(id: u64, context: &RequestContext) {
    crate::privacy::prepare_profile(context);
    crate::backend::give_site_rules(context);
    let forgetting = storages(|storages| {
        let separate = storages.contexts.get_mut(&id)?;
        separate.ready = true;
        Some(std::mem::take(&mut separate.forgetting))
    });
    if let Some(origins) = forgetting.filter(|origins| !origins.is_empty()) {
        crate::backend::forget_permissions_in(context, &origins);
    }
}

/// The contexts of the separate storages whose profile Chromium has made.
pub(crate) fn ready_contexts() -> Vec<RequestContext> {
    storages(|storages| {
        storages
            .contexts
            .values()
            .filter(|separate| separate.ready)
            .map(|separate| separate.context.clone())
            .collect()
    })
}

/// Has every separate storage forget what it kept about permissions for
/// `origins`: those made, now or once Chromium has made them, and those on
/// disk not made yet in this run, which are made for it.
pub(crate) fn forget_permissions(origins: &[String]) {
    let on_disk = storages(|storages| storages.root.clone())
        .map(|root| on_disk(&root))
        .unwrap_or_default();
    for id in on_disk {
        // Made, or not: it is made now, and asked once it is ready.
        let _ = context(id);
    }
    let ready: Vec<RequestContext> = storages(|storages| {
        storages
            .contexts
            .values_mut()
            .filter_map(|separate| {
                if separate.ready {
                    Some(separate.context.clone())
                } else {
                    separate.forgetting.extend(origins.iter().cloned());
                    None
                }
            })
            .collect()
    });
    for context in ready {
        crate::backend::forget_permissions_in(&context, origins);
    }
}

/// Forgets the storage `id`: what sites stored there is deleted, and no
/// page is opened in it again in this run. See [`release`].
pub(crate) fn forget(id: u64) {
    let context = storages(|storages| {
        storages.forgotten.insert(id);
        storages
            .contexts
            .get(&id)
            .map(|separate| separate.context.clone())
    });
    // At once, though pages may still be in it: they are on their way out.
    if let Some(context) = context {
        if let Some(cookies) = context.cookie_manager(None) {
            cookies.delete_cookies(None, None, None);
        }
        // CEF 158 calls the callback whether given one or not: without one,
        // it calls through nothing and the browser crashes.
        context.clear_http_cache(Some(&mut Cleared::new()));
    }
}

// Told that the cache of a storage forgotten is cleared: nothing to do.
wrap_completion_callback! {
    struct Cleared;

    impl CompletionCallback {
        fn on_complete(&self) {
            log::debug!("the cache of a storage forgotten is cleared");
        }
    }
}

/// Has the storages that were forgotten and that no page or browser uses
/// any more, as `in_use` says, let go in a moment (see [`retire_due`]).
/// May be called from CEF's callbacks.
pub(crate) fn release(in_use: impl Fn(u64) -> bool) {
    storages(|storages| {
        let released: Vec<u64> = storages
            .forgotten
            .iter()
            .filter(|id| !storages.released.contains(id) && !in_use(**id))
            .copied()
            .collect();
        let when = Instant::now() + RETIRE_AFTER;
        for id in released {
            storages.released.insert(id);
            let context = storages.contexts.remove(&id);
            let context = context.map(|separate| separate.context);
            storages.retiring.push((id, context, when));
        }
    });
}

/// Lets go of the storages released a moment ago, and deletes their
/// folders. From the pump, outside CEF's callbacks: letting go of the last
/// of a context has Chromium unload its profile.
pub(crate) fn retire_due() {
    let now = Instant::now();
    let (due, root) = storages(|storages| {
        if storages.retiring.is_empty() {
            return (Vec::new(), None);
        }
        let (due, waiting) = std::mem::take(&mut storages.retiring)
            .into_iter()
            .partition(|(_, _, when)| *when <= now);
        storages.retiring = waiting;
        (due, storages.root.clone())
    });
    let Some(root) = root else { return };
    for (id, context, _) in due {
        // The last of it the engine holds goes here.
        drop(context);
        log::debug!("the storage {id:016x} is let go");
        // A storage forgotten before it was made in this run has a folder
        // too, from an earlier run.
        let path = folder(&root, id);
        if path.exists() {
            std::thread::spawn(move || delete_folder(&path));
        }
    }
}

/// Deletes the folder of a storage that was let go, once Chromium let go
/// of its files: a moment after, or only as the browser quits, and then it
/// is deleted at the next start. Renamed first, so that it is deleted whole
/// or not at all.
fn delete_folder(path: &Path) {
    let mut deleting = path.as_os_str().to_owned();
    deleting.push(DELETING);
    let deleting = PathBuf::from(deleting);
    for _ in 0..DELETE_TRIES {
        if std::fs::rename(path, &deleting).is_ok() {
            match std::fs::remove_dir_all(&deleting) {
                Ok(()) => log::info!("{} was deleted", path.display()),
                // What is left goes at the next start.
                Err(error) => log::warn!("{} could not be deleted: {error}", path.display()),
            }
            return;
        }
        std::thread::sleep(DELETE_WAIT);
    }
    log::info!(
        "{} is held by the engine: it is deleted at the next start",
        path.display()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_storage_is_known_by_the_name_of_its_folder() {
        let root = Path::new("engine");
        let path = folder(root, 0x00ab_cdef_0123_4567);
        assert_eq!(path, root.join("space-00abcdef01234567"));
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        assert_eq!(name.as_deref().and_then(id_of), Some(0x00ab_cdef_0123_4567));
        assert_eq!(id_of("default"), None);
        assert_eq!(id_of("00abcdef01234567"), None);
        assert_eq!(id_of("space-00abcdef0123456"), None);
    }

    #[test]
    fn only_the_folders_of_storages_not_kept_are_swept() {
        let root = tempfile::tempdir().expect("a folder for the test");
        for id in [1, 2, 3] {
            std::fs::create_dir_all(folder(root.path(), id)).expect("a storage's folder");
        }
        // One whose deletion was cut short: swept too.
        let cut_short = root.path().join(format!("space-{:016x}{DELETING}", 4));
        std::fs::create_dir_all(&cut_short).expect("a storage's folder");
        // Not a storage's: left alone.
        let other = root.path().join("default");
        std::fs::create_dir_all(&other).expect("another folder");
        let odd = root.path().join("space-notes-deleting");
        std::fs::create_dir_all(&odd).expect("another folder");
        sweep(root.path(), &[2]);
        // The sweep runs on a thread of its own.
        for _ in 0..100 {
            if on_disk(root.path()) == [2] && !cut_short.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(on_disk(root.path()), [2]);
        assert!(!cut_short.exists());
        assert!(other.is_dir());
        assert!(odd.is_dir());
    }
}
