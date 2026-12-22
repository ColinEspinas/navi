//! Putting a version of the browser that was fetched in the place of the
//! one that is installed.
//!
//! A version comes as an archive. [`Updates::unpack`] checks it against the
//! digest its release names, unpacks it beside the profile and notes it as
//! ready. Nothing of the installed browser is touched then: the browser
//! that runs goes on running what it started with.
//!
//! [`Updates::install`] makes the exchange, and is for the start of the
//! browser, before anything of it is in use, and for the one start that
//! holds the profile's [`Lock`]: no browser runs from the files exchanged.
//! Each part of the installed version is set aside and the new one put in
//! its place; if one cannot be, all are put back as they were, and the
//! version is noted as failed so that it is not fetched again for nothing.
//! What was set aside is removed by the start after.
//!
//! How a browser is laid out on disk differs by system, and is all this
//! module knows of systems: see [`Layout`].

use crate::release::{self, Digest, Version};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

/// Set for the browser that is started by one about to quit, to take its
/// place: it waits for the other to be gone.
pub const AFTER_QUIT: &str = "NAVI_AFTER_QUIT";

/// Set by whoever installed the browser to keep it from updating itself:
/// a package manager that updates it its own way.
pub const NO_UPDATE: &str = "NAVI_NO_UPDATE";

/// How long a browser started to take the place of another waits for it.
pub const QUIT_WAIT: Duration = Duration::from_secs(30);

const READY: &str = "ready.json";
const FAILED: &str = "failed.json";
const LOCK: &str = "running.lock";
/// Where the installed version is set aside while another takes its place:
/// a folder named so, with a number after it, new for each update.
const PREVIOUS: &str = ".navi-previous";

/// How the browser is laid out where it is installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A folder with the program and what it loads beside it, as on
    /// Windows. The folder stays; what is in it is exchanged.
    Folder,
    /// An application bundle, as on macOS: one folder, exchanged whole.
    Bundle,
}

impl Layout {
    /// The layout on the system this program was built for, when updates
    /// are made for it.
    pub const HERE: Option<Layout> = if cfg!(target_os = "windows") {
        Some(Layout::Folder)
    } else if cfg!(target_os = "macos") {
        Some(Layout::Bundle)
    } else {
        None
    };

    /// The program, from the folder or from the bundle.
    fn program(self) -> &'static Path {
        Path::new(match self {
            Layout::Folder => "navi.exe",
            Layout::Bundle => "Contents/MacOS/Navi",
        })
    }

    /// Whether `folder` holds a version: for a folder, the program; for a
    /// bundle, one application with the program in it.
    fn holds_version(self, folder: &Path) -> bool {
        match self {
            Layout::Folder => folder.join(self.program()).is_file(),
            Layout::Bundle => bundle_in(folder).is_some(),
        }
    }
}

/// The one application bundle in `folder` that has the program in it.
fn bundle_in(folder: &Path) -> Option<PathBuf> {
    let mut bundles = fs::read_dir(folder).ok()?.flatten().filter_map(|entry| {
        let path = entry.path();
        let is_bundle = path.extension().is_some_and(|extension| extension == "app")
            && path.join(Layout::Bundle.program()).is_file();
        is_bundle.then_some(path)
    });
    let bundle = bundles.next()?;
    bundles.next().is_none().then_some(bundle)
}

/// Why the browser that runs cannot be updated where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotUpdatable {
    /// No updates are made for this system.
    NoReleases,
    /// It was built here and runs from where it was built.
    BuiltHere,
    /// It runs from the disk image it came in, or from where the system
    /// keeps an application it has not been moved out of.
    NotInstalled,
    /// It may not write where it is installed.
    ReadOnly,
    /// Whoever installed it updates it: see [`NO_UPDATE`].
    Managed,
    /// It runs on a profile made for trying things out, which does not
    /// change the program it runs.
    Trying,
}

impl NotUpdatable {
    /// What to tell the user.
    pub fn says(self) -> &'static str {
        match self {
            NotUpdatable::NoReleases => "Updates aren't available for this system yet.",
            NotUpdatable::BuiltHere => "This is a local build. Rebuild it to update.",
            NotUpdatable::NotInstalled => "Move Navi to the Applications folder to get updates.",
            NotUpdatable::ReadOnly => "Can't write to the install folder.",
            NotUpdatable::Managed => "Updates come from the tool that installed Navi.",
            NotUpdatable::Trying => "Updates are off in a test profile.",
        }
    }
}

/// The browser as it is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    layout: Layout,
    /// The folder of the program, or the bundle.
    place: PathBuf,
}

impl Install {
    /// The install this program runs from.
    pub fn here() -> Result<Self, NotUpdatable> {
        let layout = Layout::HERE.ok_or(NotUpdatable::NoReleases)?;
        if std::env::var_os(NO_UPDATE).is_some_and(|value| !value.is_empty() && value != "0") {
            return Err(NotUpdatable::Managed);
        }
        let program = std::env::current_exe().map_err(|_| NotUpdatable::NotInstalled)?;
        let install = Self::of(layout, &program)?;
        if !install.is_writable() {
            return Err(NotUpdatable::ReadOnly);
        }
        Ok(install)
    }

    /// The install whose program is at `program`.
    fn of(layout: Layout, program: &Path) -> Result<Self, NotUpdatable> {
        match layout {
            Layout::Folder => {
                let place = program.parent().ok_or(NotUpdatable::NotInstalled)?;
                // What cargo leaves beside what it builds.
                if place.join("deps").is_dir() || place.join(".fingerprint").is_dir() {
                    return Err(NotUpdatable::BuiltHere);
                }
                Ok(Self {
                    layout,
                    place: place.to_path_buf(),
                })
            }
            Layout::Bundle => {
                // Navi.app/Contents/MacOS/Navi
                let place = program
                    .ancestors()
                    .nth(3)
                    .filter(|bundle| {
                        bundle
                            .extension()
                            .is_some_and(|extension| extension == "app")
                    })
                    .ok_or(NotUpdatable::BuiltHere)?;
                let moved_out = !place.starts_with("/Volumes")
                    && !place
                        .components()
                        .any(|part| part.as_os_str() == "AppTranslocation");
                if !moved_out {
                    return Err(NotUpdatable::NotInstalled);
                }
                Ok(Self {
                    layout,
                    place: place.to_path_buf(),
                })
            }
        }
    }

    /// The folder in which parts are exchanged: the install's own, or the
    /// one the bundle is in.
    fn around(&self) -> &Path {
        match self.layout {
            Layout::Folder => &self.place,
            Layout::Bundle => self.place.parent().unwrap_or(&self.place),
        }
    }

    /// A folder to set the installed version aside in, that no update
    /// used: what an earlier one set aside may still be held by a program
    /// that is ending.
    fn previous(&self) -> PathBuf {
        let around = self.around();
        (0_u32..)
            .map(|number| around.join(format!("{PREVIOUS}-{number}")))
            .find(|folder| !folder.exists())
            .unwrap_or_else(|| around.join(PREVIOUS))
    }

    /// The folders earlier updates set the installed version aside in.
    fn set_aside(&self) -> Vec<PathBuf> {
        let Ok(entries) = fs::read_dir(self.around()) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(PREVIOUS))
            .map(|entry| entry.path())
            .collect()
    }

    fn is_writable(&self) -> bool {
        let probe = self.around().join(".navi-probe");
        let made = fs::create_dir(&probe).is_ok() || probe.is_dir();
        let _ = fs::remove_dir(&probe);
        made
    }

    /// Each part of the version unpacked in `version`, with the place it
    /// takes in the install.
    fn exchanges(&self, version: &Path) -> io::Result<Vec<(PathBuf, PathBuf)>> {
        match self.layout {
            Layout::Folder => fs::read_dir(version)?
                .map(|entry| {
                    let entry = entry?;
                    Ok((entry.path(), self.place.join(entry.file_name())))
                })
                .collect(),
            Layout::Bundle => {
                let bundle = bundle_in(version).ok_or_else(|| {
                    io::Error::new(io::ErrorKind::NotFound, "no application in the version")
                })?;
                Ok(vec![(bundle, self.place.clone())])
            }
        }
    }

    /// Removes what the last exchange set aside. The program that was set
    /// aside may still be ending: what cannot be removed now is removed by
    /// a later start.
    pub fn tidy(&self) {
        for previous in self.set_aside() {
            match fs::remove_dir_all(&previous) {
                Ok(()) => log::info!("removed the version set aside by an update"),
                Err(error) => log::debug!("the version set aside stays for now: {error}"),
            }
        }
    }

    /// Tells the system the install has changed, after an update put a new
    /// version in its place. On macOS, Launch Services keeps what it read of
    /// a bundle (its icon, its name, the links it opens) by the bundle's path,
    /// and a bundle exchanged under the same path by a rename is not read
    /// again: the Dock and the Finder would go on showing the version before,
    /// and its icon. Nothing to do for a folder.
    pub fn made_known(&self) {
        if self.layout != Layout::Bundle {
            return;
        }
        const LSREGISTER: &str = "/System/Library/Frameworks/CoreServices.framework/Frameworks/\
                                  LaunchServices.framework/Support/lsregister";
        match Command::new(LSREGISTER).arg("-f").arg(&self.place).status() {
            Ok(status) if status.success() => {}
            Ok(status) => log::warn!("the system was not told of the new version: {status}"),
            Err(error) => log::warn!("the system was not told of the new version: {error}"),
        }
    }

    /// Starts the installed browser with what this one was started with,
    /// to take its place: this one is to end at once. With `after_quit`,
    /// the browser started waits for this one to be gone.
    pub fn start(&self, after_quit: bool) -> io::Result<()> {
        let arguments: Vec<OsString> = std::env::args_os().skip(1).collect();
        let mut command = Command::new(self.place.join(self.layout.program()));
        command.args(arguments);
        if after_quit {
            command.env(AFTER_QUIT, "1");
        } else {
            command.env_remove(AFTER_QUIT);
        }
        command.spawn().map(|_| ())
    }
}

/// Holds the profile for the browser that runs on it.
///
/// Every browser that runs on a profile shares its lock for as long as it
/// runs. One that is to install a version takes it alone first: it gets it
/// only when no browser runs from the files it would exchange, and one that
/// starts meanwhile waits for it to be done before it shares the lock.
pub struct Lock {
    file: File,
}

impl Lock {
    fn open(profile: &Path) -> io::Result<File> {
        File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(profile.join(LOCK))
    }

    /// Takes the lock of the profile in `profile` alone, when no other
    /// browser holds it, waiting up to `wait` for one that is quitting.
    pub fn alone(profile: &Path, wait: Duration) -> Option<Self> {
        let file = Self::open(profile).ok()?;
        let since = Instant::now();
        loop {
            if file.try_lock().is_ok() {
                return Some(Self { file });
            }
            if since.elapsed() >= wait {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Shares the lock of the profile in `profile` with the other browsers
    /// that run on it, once the one installing a version, if any, is done.
    pub fn shared(profile: &Path) -> io::Result<Self> {
        let file = Self::open(profile)?;
        file.lock_shared()?;
        Ok(Self { file })
    }

    /// The lock taken alone, shared from now on.
    pub fn share(self) -> io::Result<Self> {
        self.file.unlock()?;
        self.file.lock_shared()?;
        Ok(self)
    }

    /// Whether this browser was started by one that was quitting, to take
    /// its place: it is to wait for it to be gone.
    pub fn after_quit() -> bool {
        std::env::var_os(AFTER_QUIT).is_some()
    }
}

/// What is written of a version: that it is ready, or why it failed.
#[derive(Serialize, Deserialize)]
struct Note {
    version: String,
    #[serde(default)]
    reason: String,
}

/// The versions fetched for a profile, in a folder of it.
#[derive(Clone, Debug)]
pub struct Updates {
    folder: PathBuf,
    layout: Option<Layout>,
}

impl Updates {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            layout: Layout::HERE,
        }
    }

    /// Where the archive of `version` is fetched to. The folder is there
    /// once this was asked.
    pub fn archive(&self, version: Version) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.folder)?;
        Ok(self.folder.join(format!("{version}.zip")))
    }

    fn unpacked(&self, version: Version) -> PathBuf {
        self.folder.join(version.to_string())
    }

    /// Checks the archive of `version` against `digest`, unpacks it and
    /// notes the version as ready. The archive is removed either way. This
    /// reads and writes the whole version: not for the thread that draws.
    pub fn unpack(&self, version: Version, digest: &Digest) -> Result<(), String> {
        let archive = self.folder.join(format!("{version}.zip"));
        let result = self.unpack_archive(&archive, version, digest);
        let _ = fs::remove_file(&archive);
        let _ = fs::remove_dir_all(self.folder.join("unpacking"));
        result
    }

    fn unpack_archive(
        &self,
        archive: &Path,
        version: Version,
        digest: &Digest,
    ) -> Result<(), String> {
        let layout = self.layout.ok_or("no updates are made for this system")?;
        let says = |what: &str, error: &dyn std::fmt::Display| format!("{what}: {error}");
        let found = File::open(archive)
            .and_then(release::digest_of)
            .map_err(|error| says("the package could not be read", &error))?;
        if found != *digest {
            return Err("the package is not the one its release names".into());
        }
        let unpacking = self.folder.join("unpacking");
        let _ = fs::remove_dir_all(&unpacking);
        fs::create_dir_all(&unpacking)
            .map_err(|error| says("no folder to unpack the package in", &error))?;
        extract(layout, archive, &unpacking)?;
        // The version is at the top of the archive, or in the one folder
        // that is.
        let held = if layout.holds_version(&unpacking) {
            unpacking.clone()
        } else {
            only_folder_in(&unpacking)
                .filter(|folder| layout.holds_version(folder))
                .ok_or("the package does not hold Navi")?
        };
        let place = self.unpacked(version);
        let _ = fs::remove_dir_all(&place);
        fs::rename(&held, &place).map_err(|error| says("the version could not be kept", &error))?;
        self.note(READY, version, "")
            .map_err(|error| says("the version could not be noted", &error))
    }

    fn note(&self, name: &str, version: Version, reason: &str) -> io::Result<()> {
        let note = Note {
            version: version.to_string(),
            reason: reason.to_string(),
        };
        // Written beside and moved in: a note is whole or is not there.
        let beside = self.folder.join(format!("{name}.new"));
        fs::write(&beside, serde_json::to_vec(&note)?)?;
        fs::rename(&beside, self.folder.join(name))
    }

    fn noted(&self, name: &str) -> Option<(Version, String)> {
        let note: Note = serde_json::from_slice(&fs::read(self.folder.join(name)).ok()?).ok()?;
        Some((Version::read(&note.version)?, note.reason))
    }

    /// The version that is unpacked and ready to be installed, when it is
    /// newer than `running`.
    pub fn ready(&self, running: Version) -> Option<Version> {
        let (version, _) = self.noted(READY)?;
        let whole = self
            .layout
            .is_some_and(|layout| layout.holds_version(&self.unpacked(version)));
        (version > running && whole).then_some(version)
    }

    /// The version that could not be installed, and why.
    pub fn failed(&self) -> Option<(Version, String)> {
        self.noted(FAILED)
    }

    /// Removes all that was fetched and is not ready to be installed over
    /// `running`: what a fetch that broke left, and the versions this one
    /// has caught up with.
    pub fn sweep(&self, running: Version) {
        let ready = self.ready(running);
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let kept = name == FAILED
                || ready.is_some_and(|version| name == READY || name == *version.to_string());
            if kept {
                continue;
            }
            let path = entry.path();
            let _ = if path.is_dir() {
                fs::remove_dir_all(&path)
            } else {
                fs::remove_file(&path)
            };
        }
    }

    /// Puts the version that is ready in the place of `install`, and gives
    /// its number: the browser to run is now the one installed, to be
    /// started with [`Install::start`]. `None` when no version is ready, or
    /// when the one that was could not be installed: then `install` is as
    /// it was, and the version is noted as failed.
    pub fn install(
        &self,
        install: &Install,
        running: Version,
        patience: Duration,
    ) -> Option<Version> {
        let version = self.ready(running)?;
        // A browser that has just quit lets go of its files a moment after
        // it lets go of the profile: the processes it started end after it.
        // An exchange that fails puts everything back, so it is tried again
        // while a file is held, for as long as `patience` allows.
        let until = Instant::now() + patience;
        // Listed once: each try is to bring every part of the version, and
        // fails when one is no longer there to bring.
        let exchanges = install.exchanges(&self.unpacked(version));
        let result = loop {
            let result = match &exchanges {
                Ok(exchanges) => exchange(exchanges, &install.previous()),
                Err(error) => Err(io::Error::new(error.kind(), error.to_string())),
            };
            match result {
                Err(error) if is_held(&error) && Instant::now() < until => {
                    log::debug!("a file of the installed version is still held: {error}");
                    thread::sleep(HELD_PAUSE);
                }
                result => break result,
            }
        };
        // Ready no more, whichever way it went.
        let _ = fs::remove_file(self.folder.join(READY));
        let _ = fs::remove_dir_all(self.unpacked(version));
        match result {
            Ok(()) => {
                let _ = fs::remove_file(self.folder.join(FAILED));
                log::info!("installed version {version}");
                Some(version)
            }
            Err(error) => {
                log::error!("version {version} could not be installed: {error}");
                let _ = self.note(FAILED, version, &error.to_string());
                None
            }
        }
    }
}

/// How long an install waits before it tries again a file that is held.
const HELD_PAUSE: Duration = Duration::from_millis(250);

/// Whether `error` says a file is held by a program, which may let go of
/// it: on Windows, a file a running program has open cannot be moved.
fn is_held(error: &io::Error) -> bool {
    // Windows' "sharing violation" and "lock violation".
    const SHARING: i32 = 32;
    const LOCK: i32 = 33;
    matches!(
        error.kind(),
        io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy
    ) || matches!(error.raw_os_error(), Some(SHARING | LOCK))
}

/// The one folder in `folder`, when nothing else is in it.
fn only_folder_in(folder: &Path) -> Option<PathBuf> {
    let mut entries = fs::read_dir(folder).ok()?.flatten();
    let only = entries.next()?.path();
    (entries.next().is_none() && only.is_dir()).then_some(only)
}

/// Unpacks `archive` into `into`.
fn extract(layout: Layout, archive: &Path, into: &Path) -> Result<(), String> {
    match layout {
        Layout::Folder => {
            let file = File::open(archive).map_err(|error| error.to_string())?;
            zip::ZipArchive::new(io::BufReader::new(file))
                .and_then(|mut archive| archive.extract(into))
                .map_err(|error| format!("the package could not be unpacked: {error}"))
        }
        // The system's own tool: a bundle has links and marks in it that
        // it knows how to put back.
        Layout::Bundle => {
            let status = Command::new("/usr/bin/ditto")
                .args(["-x", "-k"])
                .arg(archive)
                .arg(into)
                .status()
                .map_err(|error| format!("the package could not be unpacked: {error}"))?;
            if status.success() {
                Ok(())
            } else {
                Err(format!(
                    "the package could not be unpacked: ditto ended with {status}"
                ))
            }
        }
    }
}

/// Puts each `new` part in its `place`, what was there being set aside in
/// `previous`. All of it happens or none: when a part cannot be put in its
/// place, those already there go back to the version they came from, for
/// another try to find it whole, and what was set aside is put back.
fn exchange(exchanges: &[(PathBuf, PathBuf)], previous: &Path) -> io::Result<()> {
    let _ = fs::remove_dir_all(previous);
    fs::create_dir_all(previous)?;
    // The places gone through, each with where what it had was set aside.
    let mut done: Vec<(&Path, Option<PathBuf>)> = Vec::new();
    let result = exchanges
        .iter()
        .enumerate()
        .try_for_each(|(index, (new, place))| {
            let aside = match place.symlink_metadata() {
                Ok(_) => {
                    let aside = previous.join(index.to_string());
                    fs::rename(place, &aside)?;
                    Some(aside)
                }
                Err(_) => None,
            };
            done.push((place, aside));
            bring(new, place)
        });
    if let Err(error) = &result {
        log::warn!("putting the installed version back: {error}");
        for (index, (place, aside)) in done.iter().enumerate().rev() {
            if place.symlink_metadata().is_ok() {
                let new = &exchanges[index].0;
                let returned = new.symlink_metadata().is_err() && fs::rename(place, new).is_ok();
                // A copy, or what came half way, is set aside too, to be
                // removed later.
                if !returned {
                    let _ = fs::rename(place, previous.join(format!("undone-{index}")));
                }
            }
            if let Some(aside) = aside {
                let _ = fs::rename(aside, place);
            }
        }
    }
    result
}

/// Moves `new` to `place`, where nothing is: at once when both are on one
/// volume, by copying otherwise.
fn bring(new: &Path, place: &Path) -> io::Result<()> {
    if fs::rename(new, place).is_ok() {
        return Ok(());
    }
    copy(new, place)
}

fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let kind = from.symlink_metadata()?.file_type();
    if kind.is_symlink() {
        return copy_link(from, to);
    }
    if !kind.is_dir() {
        return fs::copy(from, to).map(|_| ());
    }
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        copy(&entry.path(), &to.join(entry.file_name()))?;
    }
    Ok(())
}

#[cfg(unix)]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(from)?, to)
}

#[cfg(not(unix))]
fn copy_link(from: &Path, to: &Path) -> io::Result<()> {
    // No version for these systems has links in it: what one leads to is
    // copied in its place.
    fs::copy(from, to).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const OLD: Version = Version::new(0, 1, 0);
    const NEW: Version = Version::new(0, 2, 0);

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().expect("a file is in a folder")).expect("folder");
        fs::write(path, content).expect("file");
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    /// An archive of a version for Windows, with its files in a folder at
    /// the top as the release has them, and its digest.
    fn archive_of(updates: &Updates, version: Version, files: &[(&str, &str)]) -> Digest {
        let path = updates.archive(version).expect("the folder is made");
        let mut archive = zip::ZipWriter::new(File::create(&path).expect("archive"));
        for (name, content) in files {
            archive
                .start_file(
                    format!("Navi/{name}"),
                    zip::write::SimpleFileOptions::default(),
                )
                .expect("entry");
            archive.write_all(content.as_bytes()).expect("content");
        }
        archive.finish().expect("archive ends");
        release::digest_of(File::open(&path).expect("archive")).expect("digest")
    }

    fn updates(folder: &Path) -> Updates {
        Updates {
            folder: folder.join("updates"),
            layout: Some(Layout::Folder),
        }
    }

    /// A folder install of the old version.
    fn installed(folder: &Path) -> Install {
        let place = folder.join("Navi");
        write(&place.join("navi.exe"), "old program");
        write(&place.join("libcef.dll"), "old engine");
        write(&place.join("locales/en.pak"), "old words");
        write(&place.join("gone-in-the-new.dll"), "old only");
        Install::of(Layout::Folder, &place.join("navi.exe")).expect("an install")
    }

    /// A program that is ending still has a file of the installed version
    /// open: the install waits for it to let go.
    #[cfg(windows)]
    #[test]
    fn an_install_waits_for_a_file_that_is_held_to_be_let_go() {
        use std::os::windows::fs::OpenOptionsExt as _;

        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        let digest = archive_of(&updates, NEW, &[("navi.exe", "new program")]);
        updates.unpack(NEW, &digest).expect("it unpacks");
        // Open and shared with nobody, as a running program has its own.
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(install.place.join("navi.exe"))
            .expect("held");
        let letting_go = thread::spawn(move || {
            thread::sleep(Duration::from_millis(600));
            drop(held);
        });
        assert_eq!(
            updates.install(&install, OLD, Duration::from_secs(10)),
            Some(NEW)
        );
        letting_go.join().expect("let go");
        assert_eq!(read(&install.place.join("navi.exe")), "new program");
    }

    /// On Windows the program is a launcher, `navi.exe`, and the browser a
    /// library it loads, `navi.dll`: both are in use while the browser that
    /// installs runs. A file in use as a program or a library may be
    /// renamed, and so set aside, though not removed.
    #[cfg(windows)]
    #[test]
    fn an_install_replaces_the_library_the_running_browser_loaded() {
        use std::os::windows::ffi::OsStrExt as _;

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn LoadLibraryW(name: *const u16) -> *mut std::ffi::c_void;
            fn FreeLibrary(library: *mut std::ffi::c_void) -> i32;
        }

        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        // Any library does: one of the system's, small and with no
        // effect when loaded.
        let system = std::env::var_os("SystemRoot").expect("a system folder");
        let library = install.place.join("navi.dll");
        fs::copy(
            Path::new(&system).join("System32").join("version.dll"),
            &library,
        )
        .expect("a library to load");
        let name: Vec<u16> = library.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the name ends with a NUL, and the library is the system's
        // own, which does nothing when it is loaded.
        let loaded = unsafe { LoadLibraryW(name.as_ptr()) };
        assert!(!loaded.is_null(), "the library is loaded");
        let digest = archive_of(
            &updates,
            NEW,
            &[("navi.exe", "new launcher"), ("navi.dll", "new browser")],
        );
        updates.unpack(NEW, &digest).expect("it unpacks");
        let installed = updates.install(&install, OLD, Duration::from_secs(5));
        // SAFETY: loaded above, and nothing of it is used.
        unsafe { FreeLibrary(loaded) };
        assert_eq!(installed, Some(NEW));
        assert_eq!(read(&install.place.join("navi.exe")), "new launcher");
        assert_eq!(read(&library), "new browser");
    }

    /// A version may have a part the installed one had not: it is brought
    /// in beside the others.
    #[test]
    fn an_install_brings_in_a_part_the_installed_version_had_not() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        assert!(!install.place.join("navi.dll").exists());
        let digest = archive_of(
            &updates,
            NEW,
            &[("navi.exe", "new launcher"), ("navi.dll", "new browser")],
        );
        updates.unpack(NEW, &digest).expect("it unpacks");
        assert_eq!(
            updates.install(&install, OLD, Duration::from_secs(5)),
            Some(NEW)
        );
        assert_eq!(read(&install.place.join("navi.dll")), "new browser");
    }

    #[test]
    fn a_version_is_unpacked_checked_and_put_in_the_place_of_the_one_installed() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        let digest = archive_of(
            &updates,
            NEW,
            &[
                ("navi.exe", "new program"),
                ("libcef.dll", "new engine"),
                ("locales/en.pak", "new words"),
                ("new.dll", "new only"),
            ],
        );
        assert_eq!(updates.ready(OLD), None);
        updates.unpack(NEW, &digest).expect("it unpacks");
        assert_eq!(updates.ready(OLD), Some(NEW));
        // The archive is gone, and nothing is installed yet.
        assert!(!updates.folder.join("0.2.0.zip").exists());
        assert_eq!(read(&install.place.join("navi.exe")), "old program");

        assert_eq!(updates.install(&install, OLD, Duration::ZERO), Some(NEW));
        assert_eq!(read(&install.place.join("navi.exe")), "new program");
        assert_eq!(read(&install.place.join("libcef.dll")), "new engine");
        assert_eq!(read(&install.place.join("locales/en.pak")), "new words");
        assert_eq!(read(&install.place.join("new.dll")), "new only");
        // What the new version does not have stays where it was.
        assert_eq!(read(&install.place.join("gone-in-the-new.dll")), "old only");
        // Nothing is ready any more, and what was set aside goes.
        assert_eq!(updates.ready(OLD), None);
        assert_eq!(updates.install(&install, OLD, Duration::ZERO), None);
        assert_eq!(install.set_aside().len(), 1);
        install.tidy();
        assert!(install.set_aside().is_empty());
    }

    #[test]
    fn a_package_that_is_not_the_one_named_is_not_unpacked() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let mut digest = archive_of(&updates, NEW, &[("navi.exe", "new program")]);
        digest[0] ^= 1;
        let refused = updates.unpack(NEW, &digest).expect_err("it is another");
        assert!(refused.contains("not the one"), "{refused}");
        assert_eq!(updates.ready(OLD), None);
        assert!(!updates.folder.join("0.2.0.zip").exists());
    }

    #[test]
    fn a_package_without_the_program_is_not_ready() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let digest = archive_of(&updates, NEW, &[("readme.txt", "nothing to run")]);
        assert!(updates.unpack(NEW, &digest).is_err());
        assert_eq!(updates.ready(OLD), None);
    }

    #[test]
    fn a_version_no_newer_than_the_one_running_is_not_ready_and_is_swept() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let digest = archive_of(&updates, NEW, &[("navi.exe", "new program")]);
        updates.unpack(NEW, &digest).expect("it unpacks");
        write(&updates.folder.join("0.3.0.zip"), "half fetched");

        updates.sweep(OLD);
        assert_eq!(updates.ready(OLD), Some(NEW));
        assert!(!updates.folder.join("0.3.0.zip").exists());

        assert_eq!(updates.ready(NEW), None);
        updates.sweep(NEW);
        assert!(!updates.unpacked(NEW).exists());
        assert!(!updates.folder.join(READY).exists());
    }

    #[test]
    fn an_exchange_that_cannot_end_leaves_the_install_as_it_was() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        let digest = archive_of(
            &updates,
            NEW,
            &[("libcef.dll", "new engine"), ("navi.exe", "new program")],
        );
        updates.unpack(NEW, &digest).expect("it unpacks");
        // One part of the version is gone before it is brought.
        let version = updates.unpacked(NEW);
        let mut exchanges = install.exchanges(&version).expect("its parts");
        exchanges.sort();
        fs::remove_file(version.join("navi.exe")).expect("removed");
        assert!(exchange(&exchanges, &install.previous()).is_err());
        assert_eq!(read(&install.place.join("navi.exe")), "old program");
        assert_eq!(read(&install.place.join("libcef.dll")), "old engine");
    }

    #[test]
    fn a_version_tried_again_after_a_file_was_held_comes_whole() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        let digest = archive_of(
            &updates,
            NEW,
            &[("libcef.dll", "new engine"), ("navi.exe", "new program")],
        );
        updates.unpack(NEW, &digest).expect("it unpacks");
        let version = updates.unpacked(NEW);
        let mut exchanges = install.exchanges(&version).expect("its parts");
        exchanges.sort();
        // The program cannot be set aside the first time: a folder that is
        // not there stands for a file that is held.
        let mut held = exchanges.clone();
        held[1].0 = folder.path().join("nowhere/navi.exe");
        assert!(exchange(&held, &install.previous()).is_err());
        assert_eq!(read(&install.place.join("libcef.dll")), "old engine");
        assert_eq!(read(&version.join("libcef.dll")), "new engine");

        exchange(&exchanges, &install.previous()).expect("nothing is held now");
        assert_eq!(read(&install.place.join("libcef.dll")), "new engine");
        assert_eq!(read(&install.place.join("navi.exe")), "new program");
    }

    #[cfg(windows)]
    #[test]
    fn a_program_held_for_a_moment_does_not_split_the_version() {
        use std::os::windows::fs::OpenOptionsExt as _;
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let install = installed(folder.path());
        let digest = archive_of(
            &updates,
            NEW,
            &[("libcef.dll", "new engine"), ("navi.exe", "new program")],
        );
        updates.unpack(NEW, &digest).expect("it unpacks");
        // Shared with no one, as the file of a program that runs.
        let held = File::options()
            .read(true)
            .share_mode(0)
            .open(install.place.join("navi.exe"))
            .expect("held");
        let letting_go = thread::spawn(move || {
            thread::sleep(HELD_PAUSE * 2);
            drop(held);
        });
        assert_eq!(
            updates.install(&install, OLD, Duration::from_secs(20)),
            Some(NEW)
        );
        letting_go.join().expect("let go");
        assert_eq!(read(&install.place.join("libcef.dll")), "new engine");
        assert_eq!(read(&install.place.join("navi.exe")), "new program");
    }

    #[test]
    fn a_version_that_could_not_be_installed_is_noted_with_the_reason() {
        let folder = tempfile::tempdir().expect("folder");
        let updates = updates(folder.path());
        let digest = archive_of(&updates, NEW, &[("navi.exe", "new program")]);
        updates.unpack(NEW, &digest).expect("it unpacks");
        // An install where a file stands in place of its folder: nothing
        // can be put in it.
        write(&folder.path().join("nowhere"), "a file");
        let nowhere = Install {
            layout: Layout::Folder,
            place: folder.path().join("nowhere"),
        };
        assert_eq!(updates.install(&nowhere, OLD, Duration::ZERO), None);
        let (version, reason) = updates.failed().expect("it is noted");
        assert_eq!(version, NEW);
        assert!(!reason.is_empty());
        assert_eq!(updates.ready(OLD), None);
    }

    #[test]
    fn a_bundle_is_exchanged_whole_under_the_name_it_was_given() {
        let folder = tempfile::tempdir().expect("folder");
        let applications = folder.path().join("Applications");
        let bundle = applications.join("My Navi.app");
        write(&bundle.join("Contents/MacOS/Navi"), "old program");
        write(&bundle.join("Contents/old-only"), "old");
        let install =
            Install::of(Layout::Bundle, &bundle.join("Contents/MacOS/Navi")).expect("an install");
        assert_eq!(install.place, bundle);

        let version = folder.path().join("version");
        write(&version.join("Navi.app/Contents/MacOS/Navi"), "new program");
        let exchanges = install.exchanges(&version).expect("its parts");
        exchange(&exchanges, &install.previous()).expect("exchanged");
        assert_eq!(read(&bundle.join("Contents/MacOS/Navi")), "new program");
        // The whole bundle went: nothing of the old one is left in it.
        assert!(!bundle.join("Contents/old-only").exists());
        assert_eq!(
            install.set_aside(),
            vec![applications.join(format!("{PREVIOUS}-0"))]
        );
    }

    #[test]
    fn a_browser_is_updated_only_where_it_is_installed() {
        let folder = tempfile::tempdir().expect("folder");
        let built = folder.path().join("target/debug");
        fs::create_dir_all(built.join("deps")).expect("folder");
        assert_eq!(
            Install::of(Layout::Folder, &built.join("navi.exe")),
            Err(NotUpdatable::BuiltHere)
        );
        assert_eq!(
            Install::of(Layout::Bundle, Path::new("/work/target/debug/navi")),
            Err(NotUpdatable::BuiltHere)
        );
        for not_moved in [
            "/Volumes/Navi/Navi.app/Contents/MacOS/Navi",
            "/private/var/folders/x/T/AppTranslocation/1234/d/Navi.app/Contents/MacOS/Navi",
        ] {
            assert_eq!(
                Install::of(Layout::Bundle, Path::new(not_moved)),
                Err(NotUpdatable::NotInstalled),
                "{not_moved}"
            );
        }
        assert!(
            Install::of(
                Layout::Bundle,
                Path::new("/Applications/Navi.app/Contents/MacOS/Navi")
            )
            .is_ok()
        );
    }

    #[test]
    fn a_profile_is_held_alone_only_when_no_browser_runs_on_it() {
        let folder = tempfile::tempdir().expect("folder");
        let running = Lock::shared(folder.path()).expect("nothing holds it alone");
        let also = Lock::shared(folder.path()).expect("it is shared");
        assert!(Lock::alone(folder.path(), Duration::from_millis(120)).is_none());
        drop((running, also));
        let alone = Lock::alone(folder.path(), Duration::ZERO).expect("nothing runs");
        assert!(Lock::alone(folder.path(), Duration::ZERO).is_none());
        let shared = alone.share().expect("it is shared now");
        assert!(Lock::shared(folder.path()).is_ok());
        drop(shared);
    }
}
