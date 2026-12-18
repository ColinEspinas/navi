//! The icons of sites, as their pages reported them, by site: kept in
//! memory while the browser runs, and in the profile so that the next run
//! shows them before any page loads (a pinned tab asleep, a favorite, a web
//! panel, a tile of the new-tab page).
//!
//! An icon is kept by site ([`address::site_of`]: the host without `www.`),
//! as every reader asks for it. On disk each is a PNG of its own in
//! `<profile>/icons`, made at most [`SIDE`] pixels on a side, named after
//! its site; at most [`STORED`] are kept, those used least recently going
//! first, a file's modification time saying when it was last written or
//! read.
//!
//! The disk is reached from a thread of its own, never from the main one.
//! An icon asked for that is not in memory is looked for on disk the first
//! time it is asked for, and shown once it is read; one reported by a page
//! is written a moment later, with those that came with it. Only the icons
//! of web pages are written, and never one of a private tab.

use browser_core::address;
use fndn::ActiveTheme as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{
    AnyElement, App, Image, ImageFormat, IntoElement as _, ObjectFit, Styled as _,
    StyledImage as _, img, px,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, hash_map::Entry},
    fmt::Write as _,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc},
    thread::JoinHandle,
    time::{Duration, Instant, SystemTime},
};

/// How many icons are kept in memory before those of the sites not open
/// are let go.
const KEPT: usize = 256;
/// How many icons the profile keeps at most.
pub const STORED: usize = 2_000;
/// The largest side of an icon kept on disk, in pixels.
pub const SIDE: u32 = 64;
/// How long the icons reported wait to be written, for those that come
/// with them to be written at once.
const WRITE_AFTER: Duration = Duration::from_secs(2);
/// How many icons wait to be written at most before they are.
const WAITING_AT_MOST: usize = 64;

/// An icon read from disk: its site, and its PNG.
pub type Found = (String, Vec<u8>);

/// The icons of sites the browser shows. Cloned, it reads from the same
/// disk: an icon asked of a copy is looked for, and arrives in the
/// browser's.
#[derive(Clone, Default)]
pub struct SiteIcons {
    shown: HashMap<String, Arc<Image>>,
    /// The profile's icons, when there is a profile.
    disk: Option<Rc<Disk>>,
}

/// What reaches the profile's icons.
struct Disk {
    jobs: mpsc::Sender<Job>,
    /// The sites looked for on disk in this run.
    asked: RefCell<HashSet<String>>,
    /// The sites whose icon is on disk, as written or read in this run.
    stored: RefCell<HashSet<String>>,
    worker: RefCell<Option<JoinHandle<()>>>,
}

/// What the thread of the disk is asked to do.
enum Job {
    Read(String),
    Write(String, Vec<u8>),
    Forget(Vec<String>),
    ForgetAll,
    /// Writes what waits, then says so.
    Flush(mpsc::Sender<()>),
}

impl SiteIcons {
    /// The icons kept in `folder`, which is made when the first is written.
    /// The icons read from it arrive through what is given back, to be
    /// taken in with [`Self::found`].
    pub fn open(folder: PathBuf) -> (Self, UnboundedReceiver<Found>) {
        let (jobs, received) = mpsc::channel();
        let (found, arrived) = unbounded();
        let worker = std::thread::Builder::new()
            .name("site icons".into())
            .spawn(move || work(&Folder::new(folder), &received, &found))
            .inspect_err(|error| log::warn!("the icons of sites are not kept: {error}"))
            .ok();
        let disk = worker.map(|worker| {
            Rc::new(Disk {
                jobs,
                asked: RefCell::default(),
                stored: RefCell::default(),
                worker: RefCell::new(Some(worker)),
            })
        });
        let icons = Self {
            shown: HashMap::new(),
            disk,
        };
        (icons, arrived)
    }

    /// The icon of `site`, if it is known. One not in memory is looked for
    /// on disk, the first time it is asked for in a run, and arrives later.
    pub fn get(&self, site: &str) -> Option<&Arc<Image>> {
        let icon = self.shown.get(site);
        // Asked at every frame for every tab with no icon: what was asked
        // before costs a lookup, and nothing is made for it.
        if icon.is_none()
            && let Some(disk) = &self.disk
            && !disk.asked.borrow().contains(site)
            && file_name(site).is_some()
            && disk.asked.borrow_mut().insert(site.to_string())
        {
            disk.send(Job::Read(site.to_string()));
        }
        icon
    }

    /// Keeps `png`, the icon the page at `url` reported, for its site, and
    /// has it written to disk, unless the page is `private`. Gives `None`
    /// when what is shown is the same, else the icons let go, as there
    /// were too many, of sites not in `open`: the toolkit is to forget
    /// their pictures.
    pub fn remember(
        &mut self,
        url: &str,
        png: Vec<u8>,
        private: bool,
        open: &HashSet<&str>,
    ) -> Option<Vec<Arc<Image>>> {
        // An icon is shown wherever its site is named: that of a site seen
        // in a private tab alone would tell of it.
        if private {
            return None;
        }
        let site = address::site_of(url);
        if site.is_empty() {
            return None;
        }
        // Each tab of a site reports its icon. The same picture is kept as
        // it is: replacing it would blink while the new one is decoded.
        let same = self
            .shown
            .get(site)
            .is_some_and(|known| known.bytes() == png);
        if let Some(disk) = &self.disk
            && is_web(url)
            && file_name(site).is_some()
            && (!same || !disk.stored.borrow().contains(site))
        {
            disk.stored.borrow_mut().insert(site.to_string());
            disk.send(Job::Write(site.to_string(), png.clone()));
        }
        if same {
            return None;
        }
        let icon = Arc::new(Image::from_bytes(ImageFormat::Png, png));
        let mut dropped: Vec<Arc<Image>> = self
            .shown
            .insert(site.to_string(), icon)
            .into_iter()
            .collect();
        if self.shown.len() > KEPT {
            // Keep those of the sites still open in a tab.
            let (kept, forgotten): (HashMap<_, _>, HashMap<_, _>) = std::mem::take(&mut self.shown)
                .into_iter()
                .partition(|(site, _)| open.contains(site.as_str()));
            self.shown = kept;
            if let Some(disk) = &self.disk {
                // Asked for again, they are read again.
                let mut asked = disk.asked.borrow_mut();
                for site in forgotten.keys() {
                    asked.remove(site);
                }
            }
            dropped.extend(forgotten.into_values());
        }
        Some(dropped)
    }

    /// Takes in icons read from disk. Tells whether one is shown that was
    /// not: a page may have reported its own meanwhile.
    pub fn found(&mut self, found: impl IntoIterator<Item = Found>) -> bool {
        let mut any = false;
        for (site, png) in found {
            if let Some(disk) = &self.disk {
                disk.stored.borrow_mut().insert(site.clone());
            }
            if let Entry::Vacant(vacant) = self.shown.entry(site) {
                vacant.insert(Arc::new(Image::from_bytes(ImageFormat::Png, png)));
                any = true;
            }
        }
        any
    }

    /// Deletes the icons of `sites` from disk. Those shown stay, until the
    /// browser quits.
    pub fn forget_sites<'a>(&self, sites: impl IntoIterator<Item = &'a str>) {
        let Some(disk) = &self.disk else {
            return;
        };
        let sites: Vec<String> = sites.into_iter().map(str::to_string).collect();
        if sites.is_empty() {
            return;
        }
        let mut stored = disk.stored.borrow_mut();
        for site in &sites {
            stored.remove(site);
        }
        disk.send(Job::Forget(sites));
    }

    /// Deletes every icon from disk. Those shown stay, until the browser
    /// quits.
    pub fn forget_all(&self) {
        if let Some(disk) = &self.disk {
            disk.stored.borrow_mut().clear();
            disk.send(Job::ForgetAll);
        }
    }

    /// Waits, `at_most`, for the disk to be done with what it was asked:
    /// the icons that wait are written. For the browser as it quits.
    pub fn wait(&self, at_most: Duration) {
        let Some(disk) = &self.disk else {
            return;
        };
        let (done, waited) = mpsc::channel();
        disk.send(Job::Flush(done));
        if waited.recv_timeout(at_most).is_err() {
            log::warn!("the icons of sites were not all written in time");
        }
    }
}

/// A site as it is drawn wherever it shows, `size` pixels on a side: its
/// icon, or, until one is known, the globe. The favorites, the tabs, the
/// web panels, the tiles of the new-tab page, the live folders and the
/// lists of pages all draw it so.
pub fn mark(icon: Option<Arc<Image>>, size: f32, cx: &App) -> AnyElement {
    match icon {
        Some(icon) => img(icon)
            .flex_none()
            .size(px(size))
            .rounded(px(3.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => fndn::Icon::new(fndn::IconName::Globe)
            .size(px(size))
            .color(cx.theme().colors().ink_3)
            .into_any_element(),
    }
}

impl Disk {
    fn send(&self, job: Job) {
        if self.jobs.send(job).is_err() {
            log::warn!("the icons of sites are no longer kept");
        }
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        // The thread ends once its jobs are gone, having written what waits.
        let (jobs, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.jobs, jobs));
        if let Some(worker) = self.worker.get_mut().take() {
            let _ = worker.join();
        }
    }
}

/// Whether `url` is a web page's: only theirs are written.
fn is_web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// The thread of the disk: does what it is asked, in the order asked,
/// writing the icons reported a moment after they come.
fn work(folder: &Folder, jobs: &mpsc::Receiver<Job>, found: &UnboundedSender<Found>) {
    let mut waiting: HashMap<String, Vec<u8>> = HashMap::new();
    let mut write_at: Option<Instant> = None;
    loop {
        let job = match write_at {
            None => jobs.recv().ok(),
            Some(at) => match jobs.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(job) => Some(job),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    folder.write_all(std::mem::take(&mut waiting));
                    write_at = None;
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => None,
            },
        };
        let Some(job) = job else {
            folder.write_all(waiting);
            return;
        };
        match job {
            Job::Read(site) => {
                let png = waiting.get(&site).cloned().or_else(|| folder.read(&site));
                if let Some(png) = png {
                    let _ = found.unbounded_send((site, png));
                }
            }
            Job::Write(site, png) => {
                waiting.insert(site, png);
                if waiting.len() >= WAITING_AT_MOST {
                    folder.write_all(std::mem::take(&mut waiting));
                    write_at = None;
                } else {
                    write_at.get_or_insert_with(|| Instant::now() + WRITE_AFTER);
                }
            }
            Job::Forget(sites) => {
                for site in &sites {
                    waiting.remove(site);
                    folder.remove(site);
                }
            }
            Job::ForgetAll => {
                waiting.clear();
                write_at = None;
                folder.remove_all();
            }
            Job::Flush(done) => {
                folder.write_all(std::mem::take(&mut waiting));
                write_at = None;
                let _ = done.send(());
            }
        }
    }
}

/// The folder of the icons kept, a PNG for each site.
struct Folder {
    path: PathBuf,
    /// How many icons it keeps at most.
    most: usize,
}

impl Folder {
    fn new(path: PathBuf) -> Self {
        Self { path, most: STORED }
    }

    fn file(&self, site: &str) -> Option<PathBuf> {
        file_name(site).map(|name| self.path.join(name))
    }

    /// The icon of `site`, marked as used now.
    fn read(&self, site: &str) -> Option<Vec<u8>> {
        let path = self.file(site)?;
        let png = std::fs::read(&path).ok()?;
        touch(&path);
        Some(png)
    }

    /// Writes the icons of `icons`, each made small, then lets the least
    /// used go when there are too many.
    fn write_all(&self, icons: HashMap<String, Vec<u8>>) {
        if icons.is_empty() {
            return;
        }
        if let Err(error) = std::fs::create_dir_all(&self.path) {
            log::warn!("{} could not be made: {error}", self.path.display());
            return;
        }
        let mut added = false;
        for (site, png) in icons {
            added |= self.write(&site, &png);
        }
        if added {
            self.prune();
        }
    }

    /// Writes the icon of `site`, made small. Tells whether the site had
    /// none.
    fn write(&self, site: &str, png: &[u8]) -> bool {
        let Some(path) = self.file(site) else {
            return false;
        };
        let Some(small) = made_small(png) else {
            log::warn!("the icon of a site could not be read: not kept");
            return false;
        };
        let known = std::fs::read(&path).ok();
        if known.as_deref() == Some(small.as_slice()) {
            touch(&path);
            return false;
        }
        // Written whole or not at all: a file cut short would be no picture.
        let partial = path.with_extension("part");
        let written =
            std::fs::write(&partial, &small).and_then(|()| std::fs::rename(&partial, &path));
        if let Err(error) = written {
            log::warn!("the icon of a site could not be written: {error}");
            let _ = std::fs::remove_file(&partial);
            return false;
        }
        known.is_none()
    }

    fn remove(&self, site: &str) {
        if let Some(path) = self.file(site)
            && let Err(error) = std::fs::remove_file(&path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("the icon of a site could not be deleted: {error}");
        }
    }

    fn remove_all(&self) {
        if let Err(error) = std::fs::remove_dir_all(&self.path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            log::warn!("{} could not be deleted: {error}", self.path.display());
        }
    }

    /// Lets the icons used least recently go, past the most kept.
    fn prune(&self) {
        let Ok(entries) = std::fs::read_dir(&self.path) else {
            return;
        };
        let mut icons: Vec<(SystemTime, PathBuf)> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "png"))
            .map(|entry| {
                let used = entry
                    .metadata()
                    .and_then(|meta| meta.modified())
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                (used, entry.path())
            })
            .collect();
        if icons.len() <= self.most {
            return;
        }
        icons.sort();
        let extra = icons.len() - self.most;
        for (_, path) in icons.into_iter().take(extra) {
            if let Err(error) = std::fs::remove_file(&path) {
                log::warn!("an icon could not be let go: {error}");
            }
        }
    }
}

/// Marks the file at `path` as used now.
fn touch(path: &Path) {
    let touched = std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|file| file.set_modified(SystemTime::now()));
    if let Err(error) = touched {
        log::debug!("the icon of a site could not be marked as used: {error}");
    }
}

/// The name of the file of `site`'s icon: the site, with any character
/// but a lowercase letter, a digit, `.`, `-` and `_` written `%` and its
/// code, so that no two sites share one, whatever the system's file names
/// make of case. `None` for no site, and for a name too long for a file.
fn file_name(site: &str) -> Option<String> {
    if site.is_empty() || site.len() > 100 {
        return None;
    }
    let mut name = String::with_capacity(site.len() + 4);
    for byte in site.bytes() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' => name.push(char::from(byte)),
            _ => {
                let _ = write!(name, "%{byte:02x}");
            }
        }
    }
    // `.` and `..` name folders.
    if name.bytes().all(|byte| byte == b'.') {
        return None;
    }
    name.push_str(".png");
    Some(name)
}

/// `png` made at most [`SIDE`] pixels on a side, as a PNG: as it is when
/// it is already. `None` when it is no picture.
fn made_small(png: &[u8]) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?;
    if picture.width() <= SIDE && picture.height() <= SIDE {
        return Some(png.to_vec());
    }
    let small = picture.resize(SIDE, SIDE, image::imageops::FilterType::Lanczos3);
    let mut written = std::io::Cursor::new(Vec::new());
    small.write_to(&mut written, image::ImageFormat::Png).ok()?;
    Some(written.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG of `side` pixels on a side, of one colour.
    fn png(side: u32, shade: u8) -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(side, side, image::Rgba([shade, 0, 0, 255]));
        let mut written = std::io::Cursor::new(Vec::new());
        picture
            .write_to(&mut written, image::ImageFormat::Png)
            .expect("a PNG");
        written.into_inner()
    }

    fn side_of(png: &[u8]) -> (u32, u32) {
        let picture = image::load_from_memory(png).expect("a picture");
        (picture.width(), picture.height())
    }

    fn files(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .map(|entry| {
                        entry
                            .expect("an entry")
                            .file_name()
                            .to_string_lossy()
                            .into_owned()
                    })
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    /// Opens the icons of `folder`, and gives what reads them back.
    fn opened(folder: &Path) -> (SiteIcons, UnboundedReceiver<Found>) {
        SiteIcons::open(folder.to_path_buf())
    }

    fn read_back(icons: &SiteIcons, found: &mut UnboundedReceiver<Found>) -> Vec<Found> {
        icons.wait(Duration::from_secs(5));
        let mut all = Vec::new();
        while let Ok(one) = found.try_recv() {
            all.push(one);
        }
        all
    }

    #[test]
    fn an_icon_written_is_read_back_in_the_next_run_made_small() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("icons");
        {
            let (mut icons, _) = opened(&path);
            let shown = icons.remember(
                "https://www.example.com/a",
                png(256, 9),
                false,
                &HashSet::new(),
            );
            assert!(shown.is_some());
            assert!(icons.get("example.com").is_some());
        }
        assert_eq!(files(&path), ["example.com.png"]);

        let (mut icons, mut found) = opened(&path);
        assert!(
            icons.get("example.com").is_none(),
            "it is read, not there yet"
        );
        let read = read_back(&icons, &mut found);
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].0, "example.com");
        assert_eq!(side_of(&read[0].1), (SIDE, SIDE));
        assert!(icons.found(read));
        assert!(icons.get("example.com").is_some());
    }

    #[test]
    fn an_icon_asked_for_is_looked_for_once_in_a_run() {
        let folder = tempfile::tempdir().expect("a folder");
        let (icons, mut found) = opened(folder.path());
        assert!(icons.get("nowhere.example").is_none());
        assert!(icons.get("nowhere.example").is_none());
        assert!(read_back(&icons, &mut found).is_empty());
        let disk = icons.disk.as_ref().expect("a disk");
        assert_eq!(disk.asked.borrow().len(), 1);
    }

    #[test]
    fn a_small_icon_is_kept_as_it_is() {
        let small = png(32, 3);
        assert_eq!(made_small(&small), Some(small));
        assert_eq!(made_small(b"not a picture"), None);
    }

    #[test]
    fn a_private_tab_never_writes_an_icon() {
        let folder = tempfile::tempdir().expect("a folder");
        let (mut icons, _) = opened(folder.path());
        let shown = icons.remember("https://secret.example/", png(16, 1), true, &HashSet::new());
        assert!(shown.is_none());
        assert!(icons.shown.is_empty(), "nor shows it");
        icons.wait(Duration::from_secs(5));
        assert!(files(folder.path()).is_empty());
    }

    #[test]
    fn only_the_icons_of_web_pages_are_written() {
        let folder = tempfile::tempdir().expect("a folder");
        let (mut icons, _) = opened(folder.path());
        icons.remember("navi://settings", png(16, 1), false, &HashSet::new());
        icons.remember("file:///C:/a.html", png(16, 1), false, &HashSet::new());
        icons.wait(Duration::from_secs(5));
        assert!(files(folder.path()).is_empty());
        assert!(icons.get("settings").is_some(), "though they are shown");
    }

    #[test]
    fn the_icons_used_least_recently_go_past_the_most_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut kept = Folder::new(folder.path().to_path_buf());
        kept.most = 3;
        let day = Duration::from_secs(86_400);
        let then = SystemTime::now() - 10 * day;
        for (at, site) in ["a.example", "b.example", "c.example"].iter().enumerate() {
            kept.write_all(HashMap::from([(site.to_string(), png(16, 1))]));
            // Written days apart, `a` first.
            std::fs::File::options()
                .write(true)
                .open(kept.file(site).expect("a file"))
                .expect("an icon")
                .set_modified(then + day * u32::try_from(at).expect("a few"))
                .expect("a time");
        }
        // `a`, read, is used again.
        assert!(kept.read("a.example").is_some());
        kept.write_all(HashMap::from([("d.example".to_string(), png(16, 2))]));
        assert_eq!(
            files(folder.path()),
            ["a.example.png", "c.example.png", "d.example.png"]
        );
    }

    #[test]
    fn forgetting_sites_deletes_their_icons_and_those_waiting() {
        let folder = tempfile::tempdir().expect("a folder");
        let (mut icons, _) = opened(folder.path());
        let open = HashSet::new();
        icons.remember("https://a.example/", png(16, 1), false, &open);
        icons.remember("https://b.example/", png(16, 2), false, &open);
        icons.wait(Duration::from_secs(5));
        // Reported, and not yet written.
        icons.remember("https://c.example/", png(16, 3), false, &open);
        icons.forget_sites(["a.example", "c.example"]);
        icons.wait(Duration::from_secs(5));
        assert_eq!(files(folder.path()), ["b.example.png"]);
        // Reported again, it is written again.
        icons.remember("https://a.example/x", png(16, 1), false, &open);
        icons.wait(Duration::from_secs(5));
        assert_eq!(files(folder.path()), ["a.example.png", "b.example.png"]);
    }

    #[test]
    fn forgetting_all_empties_the_folder() {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("icons");
        let (mut icons, _) = opened(&path);
        icons.remember("https://a.example/", png(16, 1), false, &HashSet::new());
        icons.wait(Duration::from_secs(5));
        icons.remember("https://b.example/", png(16, 2), false, &HashSet::new());
        icons.forget_all();
        icons.wait(Duration::from_secs(5));
        assert!(files(&path).is_empty());
    }

    #[test]
    fn every_site_has_a_file_of_its_own() {
        assert_eq!(file_name("example.com").as_deref(), Some("example.com.png"));
        assert_eq!(
            file_name("localhost:8080").as_deref(),
            Some("localhost%3a8080.png")
        );
        assert_ne!(file_name("Example.com"), file_name("example.com"));
        assert_eq!(file_name("a/../b").as_deref(), Some("a%2f..%2fb.png"));
        assert_eq!(file_name(""), None);
        assert_eq!(file_name(".."), None);
    }
}
