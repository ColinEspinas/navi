//! The files the user keeps from pages: those being received, and those
//! that were, in this run of the browser and in the ones before.
//!
//! [`Downloads`] is the list the user is shown, newest first. It is told what
//! happens to each download and says what to show of it: how far it has
//! come, and one line that tells its size, the time left or how it ended.
//! It also chooses where a new file goes, so that no download takes the
//! place of a file that is already there.
//!
//! The list is kept in the profile. [`Downloads::snapshot`] is what is
//! written of it, and [`Downloads::restore`] makes of that the list of the
//! next run, where a download the browser closed on is one that did not
//! finish. What it had received may be kept beside it, in a file of its own,
//! to go on from. Only so many downloads are remembered, and the user can
//! have any that ended forgotten.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// How many downloads are remembered. Past that, the oldest that have ended
/// are forgotten.
const DOWNLOADS_KEPT: usize = 100;

/// Names a download in [`Downloads`]. Whoever tells of the downloads
/// chooses the ids, counts them from the start and never reuses one while
/// the browser runs. The downloads that come back from an earlier run are
/// named by the list itself, from the other end of the numbers.
pub type DownloadId = u32;

/// Where the ids of the files the browser saves itself start: far past the
/// engine's, which count from the start, and short of the earlier runs',
/// which count back from the end.
const SAVED_IDS: DownloadId = 1 << 31;

/// Where a download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DownloadState {
    Receiving,
    /// The user paused it. What arrived is kept, to go on from.
    Paused,
    /// The transfer broke before the end. What arrived is kept, to go on
    /// from.
    Interrupted,
    /// The whole file is in its place.
    Saved,
    /// The user stopped it. No file is left.
    Cancelled,
    /// It broke before the end. No file is left.
    Failed,
    /// The browser closed, or stopped, while it was under way.
    Unfinished,
}

impl DownloadState {
    /// It has not ended: it is being received, or waits to go on.
    pub fn is_under_way(self) -> bool {
        matches!(
            self,
            DownloadState::Receiving | DownloadState::Paused | DownloadState::Interrupted
        )
    }
}

/// A file a page gave to keep.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    id: DownloadId,
    path: PathBuf,
    received: u64,
    /// The size of the whole file, when it is known.
    size: Option<u64>,
    per_second: u64,
    state: DownloadState,
    /// Its file was not where it was saved, when last looked for.
    gone: bool,
    /// Where it was fetched from, to fetch it again: never known of a
    /// private tab's download.
    url: Option<String>,
    /// The file that holds what arrived of it, apart from where it goes,
    /// to go on from: of one the browser closed on, and of one that goes
    /// on from such a file.
    partial: Option<PathBuf>,
    /// When it began, in seconds since the Unix epoch: unknown of those
    /// kept by a version that did not say.
    began: Option<u64>,
}

impl Download {
    pub fn id(&self) -> DownloadId {
        self.id
    }

    /// Where the file is, or was to be.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where it was fetched from, when that is known: never of a private
    /// tab's download.
    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }

    /// Where to fetch it again from, from the start: of a download that
    /// ended without its file and cannot go on from what arrived, when
    /// where it came from is known.
    pub fn again(&self) -> Option<&str> {
        match self.state {
            DownloadState::Cancelled | DownloadState::Failed => self.url.as_deref(),
            DownloadState::Unfinished if self.partial.is_none() => self.url.as_deref(),
            _ => None,
        }
    }

    /// Whether it can be paused: it is being received.
    pub fn can_pause(&self) -> bool {
        self.state == DownloadState::Receiving
    }

    /// Whether it can go on from what arrived: it was paused or broke, or
    /// the browser closed on it and kept what had arrived.
    pub fn can_resume(&self) -> bool {
        match self.state {
            DownloadState::Paused | DownloadState::Interrupted => true,
            DownloadState::Unfinished => self.partial.is_some() && self.url.is_some(),
            _ => false,
        }
    }

    /// The file that holds what arrived of it, apart from where it goes:
    /// it goes on from there, and not in the engine that began it.
    pub fn partial(&self) -> Option<&Path> {
        self.partial.as_deref()
    }

    /// The file's name, without its directory.
    pub fn name(&self) -> String {
        self.path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn state(&self) -> DownloadState {
        self.state
    }

    /// The size of the whole file, when it is known.
    pub fn size(&self) -> Option<u64> {
        self.size
    }

    /// How much of the file has arrived, from 0 to 1, while it is under
    /// way. `None` once it has ended, and while its size is not known.
    pub fn progress(&self) -> Option<f32> {
        let size = self.size.filter(|&size| size > 0)?;
        self.state
            .is_under_way()
            .then(|| (self.received as f64 / size as f64).min(1.) as f32)
    }

    /// Whether its file is there to be opened or shown: it was saved, and
    /// was in its place when [`Downloads::look`] last looked for it.
    pub fn has_file(&self) -> bool {
        self.state == DownloadState::Saved && !self.gone
    }

    /// One line on where the download is: `1.2 MB of 4.0 MB · 12 s left`
    /// while it is received, then its size or how it ended.
    pub fn status(&self) -> String {
        match self.state {
            DownloadState::Saved if self.gone => "Moved or deleted".to_string(),
            DownloadState::Saved => format!("{} · Done", size_said(self.received)),
            DownloadState::Cancelled => "Cancelled".to_string(),
            DownloadState::Failed => "Failed".to_string(),
            DownloadState::Unfinished if self.partial.is_some() => {
                format!("Stopped · {}", self.so_far())
            }
            DownloadState::Unfinished => "Stopped".to_string(),
            DownloadState::Paused => format!("Paused · {}", self.so_far()),
            DownloadState::Interrupted => format!("Interrupted · {}", self.so_far()),
            DownloadState::Receiving => {
                let Some(size) = self.size.filter(|&size| size >= self.received) else {
                    return size_said(self.received);
                };
                let so_far = format!("{} of {}", size_said(self.received), size_said(size));
                match (size - self.received).checked_div(self.per_second) {
                    Some(seconds) => format!("{so_far} · {} left", time_said(seconds)),
                    // Nothing arrives: there is no saying how long it takes.
                    None => so_far,
                }
            }
        }
    }

    /// What arrived, and of how much when that is known: `1.2 MB of 4.0 MB`.
    fn so_far(&self) -> String {
        match self.size.filter(|&size| size >= self.received) {
            Some(size) => format!("{} of {}", size_said(self.received), size_said(size)),
            None => size_said(self.received),
        }
    }
}

/// A number of bytes as people read one: `850 KB`, `1.2 MB`.
fn size_said(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut amount = bytes as f64 / 1024.;
    let mut unit = 0;
    // What would be written as 1024 of a unit is one of the next: the
    // amount is compared as it will be rounded.
    while amount >= if unit == 0 { 1023.5 } else { 1023.95 } && unit + 1 < UNITS.len() {
        amount /= 1024.;
        unit += 1;
    }
    // Kilobytes are counted whole, as file managers count them.
    if unit == 0 {
        format!("{amount:.0} {}", UNITS[unit])
    } else {
        format!("{amount:.1} {}", UNITS[unit])
    }
}

/// A time left as people say one: in the largest unit that fits.
fn time_said(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{} s", seconds.max(1)),
        60..3600 => format!("{} min", seconds.div_ceil(60)),
        _ => format!("{} h", seconds.div_ceil(3600)),
    }
}

/// What is kept of the downloads between runs: [`Downloads::snapshot`]
/// gives it, and [`Downloads::restore`] takes it back.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct DownloadsSnapshot {
    /// Newest first.
    downloads: Vec<Kept>,
}

/// What is kept of one download.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Kept {
    path: PathBuf,
    /// The size of the file, in bytes: of one saved, and of one that did
    /// not end when the server said it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    state: DownloadState,
    /// Where it came from, of one that ended without its file only: what
    /// it is needed for, to fetch it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The file that holds what arrived of one that did not end, to go on
    /// from, and how much it held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    partial: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    received: Option<u64>,
    /// When it began, in seconds since the Unix epoch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    began: Option<u64>,
}

/// The downloads the user made, newest first: those of this run, and those
/// kept from the runs before.
#[derive(Clone, Debug, Default)]
pub struct Downloads {
    list: Vec<Download>,
}

impl Downloads {
    pub fn new() -> Self {
        Self::default()
    }

    /// Brings back the list an earlier run left. A download that was under
    /// way then did not finish: the browser closed on it, and nothing more
    /// arrives, unless it goes on from what was kept of it.
    pub fn restore(snapshot: DownloadsSnapshot) -> Self {
        let list = snapshot
            .downloads
            .into_iter()
            // Named from the far end of the ids, where no teller comes.
            .zip((0..=DownloadId::MAX).rev())
            .map(|(kept, id)| {
                let state = match kept.state {
                    under_way if under_way.is_under_way() => DownloadState::Unfinished,
                    ended => ended,
                };
                let saved = state == DownloadState::Saved;
                Download {
                    id,
                    path: kept.path,
                    received: if saved {
                        kept.size.unwrap_or(0)
                    } else {
                        kept.received.unwrap_or(0)
                    },
                    size: (!saved).then_some(kept.size).flatten(),
                    per_second: 0,
                    state,
                    gone: false,
                    url: kept.url,
                    partial: (state == DownloadState::Unfinished)
                        .then_some(kept.partial)
                        .flatten(),
                    began: kept.began,
                }
            })
            .collect();
        let mut downloads = Self { list };
        downloads.forget_oldest();
        downloads
    }

    /// What to write of the list, to find it again at the next start.
    pub fn snapshot(&self) -> DownloadsSnapshot {
        DownloadsSnapshot {
            downloads: self
                .list
                .iter()
                // A path that cannot be written as text is left out: it
                // would keep the whole list from being written.
                .filter(|download| download.path.to_str().is_some())
                .map(|download| {
                    let saved = download.state == DownloadState::Saved;
                    let goes_on = download.partial.is_some()
                        && (download.state.is_under_way()
                            || download.state == DownloadState::Unfinished);
                    Kept {
                        path: download.path.clone(),
                        size: if saved {
                            Some(download.received)
                        } else {
                            download.size.filter(|_| goes_on)
                        },
                        state: download.state,
                        url: (!saved).then(|| download.url.clone()).flatten(),
                        partial: download.partial.clone().filter(|_| goes_on),
                        received: goes_on.then_some(download.received),
                        began: download.began,
                    }
                })
                .collect(),
        }
    }

    /// Where a file a page calls `suggested` goes in `directory`: under
    /// that name if it is free, otherwise under the same name with a number.
    /// `exists` says whether there is a file at a path. A name being
    /// received is taken too, though its file may not be there yet.
    pub fn place(
        &self,
        directory: &Path,
        suggested: &str,
        exists: impl Fn(&Path) -> bool,
    ) -> PathBuf {
        let name = file_name(suggested);
        let (stem, extension) = match name.rfind('.') {
            // A name that starts with its only dot has no extension.
            Some(dot) if dot > 0 => name.split_at(dot),
            _ => (name.as_str(), ""),
        };
        let taken = |path: &Path| {
            exists(path)
                || self
                    .list
                    .iter()
                    .any(|other| other.state.is_under_way() && other.path == path)
        };
        let first = directory.join(&name);
        if !taken(&first) {
            return first;
        }
        (1u32..)
            .map(|number| directory.join(format!("{stem} ({number}){extension}")))
            .find(|path| !taken(path))
            .unwrap_or(first)
    }

    /// A download starts: its file goes at `path`.
    pub fn begin(&mut self, id: DownloadId, path: PathBuf) {
        self.list.retain(|download| download.id != id);
        self.list.insert(
            0,
            Download {
                id,
                path,
                received: 0,
                size: None,
                per_second: 0,
                state: DownloadState::Receiving,
                gone: false,
                url: None,
                partial: None,
                began: None,
            },
        );
        self.forget_oldest();
    }

    /// Says when a download began, in seconds since the Unix epoch: the
    /// list is cleared by the time downloads began.
    pub fn began_at(&mut self, id: DownloadId, at: u64) {
        if let Some(download) = self.list.iter_mut().find(|download| download.id == id) {
            download.began = Some(at);
        }
    }

    /// Says where a download being received is fetched from, so that it
    /// can be fetched again if it does not finish.
    pub fn fetched_from(&mut self, id: DownloadId, url: String) {
        if let Some(download) = self.under_way_mut(id) {
            download.url = Some(url);
        }
    }

    /// So many `bytes` of a download have arrived, `of` its whole size when
    /// that is known, at so many `per_second`. One that was paused or
    /// broke is received again.
    pub fn receive(&mut self, id: DownloadId, bytes: u64, of: Option<u64>, per_second: u64) {
        if let Some(download) = self.under_way_mut(id) {
            download.state = DownloadState::Receiving;
            download.received = bytes;
            download.size = of;
            download.per_second = per_second;
        }
    }

    /// A download was paused: it waits, with what arrived.
    pub fn pause(&mut self, id: DownloadId) {
        if let Some(download) = self.under_way_mut(id) {
            download.state = DownloadState::Paused;
            download.per_second = 0;
        }
    }

    /// A download broke before the end: it waits to go on.
    pub fn interrupt(&mut self, id: DownloadId) {
        if let Some(download) = self.under_way_mut(id) {
            download.state = DownloadState::Interrupted;
            download.per_second = 0;
        }
    }

    /// What arrived of a download that has not ended is kept at
    /// `partial`, to go on from at the next start.
    pub fn keep_partial(&mut self, id: DownloadId, partial: PathBuf) {
        if let Some(download) = self.under_way_mut(id) {
            download.partial = Some(partial);
        }
    }

    /// A download the browser closed on goes on from what was kept of it:
    /// it is received again, from its file of what arrived. `false` when
    /// it cannot.
    pub fn go_on(&mut self, id: DownloadId) -> bool {
        let Some(download) = self.list.iter_mut().find(|download| download.id == id) else {
            return false;
        };
        let can = download.can_resume() && download.partial.is_some();
        if can {
            download.state = DownloadState::Receiving;
            download.per_second = 0;
        }
        can
    }

    /// The file of what arrived of a download the browser closed on is
    /// gone: it cannot go on, and can only be fetched again from the start.
    pub fn lose_partial(&mut self, id: DownloadId) {
        if let Some(download) = self
            .list
            .iter_mut()
            .find(|download| download.id == id && download.state == DownloadState::Unfinished)
        {
            download.partial = None;
        }
    }

    /// A download is over: it was `Saved`, `Cancelled` or it `Failed`.
    /// Answers the download as it ended, or `None` when it was not under
    /// way.
    pub fn end(&mut self, id: DownloadId, state: DownloadState) -> Option<&Download> {
        let download = self.under_way_mut(id)?;
        download.state = state;
        download.per_second = 0;
        if state == DownloadState::Saved {
            // The last report may have come before the last bytes.
            download.received = download.size.unwrap_or(download.received);
        }
        if !state.is_under_way() {
            download.partial = None;
        }
        Some(download)
    }

    /// A download that went on from its file of what arrived is whole,
    /// and that file was moved to `path`, where it is saved.
    pub fn saved_at(&mut self, id: DownloadId, path: PathBuf) -> Option<&Download> {
        self.under_way_mut(id)?.path = path;
        self.end(id, DownloadState::Saved)
    }

    /// Looks for the files of the saved downloads: `exists` says whether
    /// there is a file at a path. One that is not found is told as moved or
    /// deleted, until it is found again.
    pub fn look(&mut self, exists: impl Fn(&Path) -> bool) {
        for download in &mut self.list {
            download.gone = download.state == DownloadState::Saved && !exists(&download.path);
        }
    }

    /// The file of a saved download was given another name: it is at
    /// `path` now. `false` for a download that is not saved.
    pub fn renamed(&mut self, id: DownloadId, path: PathBuf) -> bool {
        match self
            .list
            .iter_mut()
            .find(|download| download.id == id && download.state == DownloadState::Saved)
        {
            Some(download) => {
                download.path = path;
                download.gone = false;
                true
            }
            None => false,
        }
    }

    /// Forgets one download that has ended. Its file stays. One that is
    /// under way is not forgotten: it is to be stopped first.
    pub fn forget(&mut self, id: DownloadId) {
        self.list
            .retain(|download| download.id != id || download.state.is_under_way());
    }

    /// Forgets the downloads that have ended and began since `since`, in
    /// seconds since the Unix epoch, or all those that have ended when it
    /// is `None`. One not known to have begun since is kept. Their files
    /// stay. Tells how many went.
    pub fn forget_since(&mut self, since: Option<u64>) -> usize {
        let before = self.list.len();
        self.list.retain(|download| {
            let within = match (since, download.began) {
                (None, _) => true,
                (Some(since), Some(began)) => began >= since,
                (Some(_), None) => false,
            };
            download.state.is_under_way() || !within
        });
        before - self.list.len()
    }

    /// Forgets the downloads that have ended. Their files stay.
    pub fn clear(&mut self) {
        self.list.retain(|download| download.state.is_under_way());
    }

    /// The files of what arrived that forgetting `id`, or all that ended,
    /// leaves to no download: nothing goes on from them any more.
    pub fn partials_forgotten(&self, id: Option<DownloadId>) -> Vec<PathBuf> {
        self.list
            .iter()
            .filter(|download| !download.state.is_under_way())
            .filter(|download| id.is_none_or(|id| download.id == id))
            .filter_map(|download| download.partial.clone())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether any download has ended: whether there is something to clear.
    pub fn any_ended(&self) -> bool {
        self.ended() > 0
    }

    /// How many downloads have ended, and are remembered.
    pub fn ended(&self) -> usize {
        self.list
            .iter()
            .filter(|download| !download.state.is_under_way())
            .count()
    }

    /// The downloads, newest first.
    pub fn iter(&self) -> impl Iterator<Item = &Download> {
        self.list.iter()
    }

    /// The downloads that have not ended: being received, or waiting to go
    /// on.
    pub fn receiving(&self) -> impl Iterator<Item = &Download> {
        self.list
            .iter()
            .filter(|download| download.state.is_under_way())
    }

    /// How far the downloads under way have come together, from 0 to 1:
    /// what has arrived of all they have to bring. `None` when none is
    /// under way. Those of unknown size count for nothing: with only them,
    /// the answer is 0.
    pub fn progress(&self) -> Option<f32> {
        let mut receiving = self.receiving().peekable();
        receiving.peek()?;
        let (received, size) = receiving
            .filter_map(|download| Some((download.received, download.size?)))
            .fold((0u64, 0u64), |(received, size), (more, of)| {
                (received + more.min(of), size + of)
            });
        Some(if size == 0 {
            0.
        } else {
            (received as f64 / size as f64) as f32
        })
    }

    /// Lists a file the browser wrote itself, at `path`, `size` bytes, as
    /// a download saved whole: a capture of a page. It is named from ids
    /// no engine download reaches.
    pub fn add_saved(&mut self, path: PathBuf, size: u64) -> DownloadId {
        let id = (SAVED_IDS..=DownloadId::MAX)
            .find(|id| self.list.iter().all(|download| download.id != *id))
            .unwrap_or(SAVED_IDS);
        self.begin(id, path);
        self.receive(id, size, Some(size), 0);
        self.end(id, DownloadState::Saved);
        id
    }

    fn under_way_mut(&mut self, id: DownloadId) -> Option<&mut Download> {
        self.list
            .iter_mut()
            .find(|download| download.id == id && download.state.is_under_way())
    }

    /// Keeps the list within what is remembered: the oldest downloads that
    /// have ended leave it. One that is under way never does.
    fn forget_oldest(&mut self) {
        let over = self.list.len().saturating_sub(DOWNLOADS_KEPT);
        let mut ended_kept = self.ended().saturating_sub(over);
        self.list.retain(|download| {
            if download.state.is_under_way() {
                return true;
            }
            let kept = ended_kept > 0;
            ended_kept = ended_kept.saturating_sub(1);
            kept
        });
    }
}

/// Where what arrived of a download going to `path` is kept between runs,
/// beside it: under its name with `.part` after it, or with a number too
/// when that is taken. `exists` says whether there is a file at a path.
pub fn partial_place(path: &Path, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "download".to_string());
    let at = |suffix: String| path.with_file_name(format!("{name}{suffix}.part"));
    let first = at(String::new());
    if !exists(&first) {
        return first;
    }
    (1u32..)
        .map(|number| at(format!(".{number}")))
        .find(|place| !exists(place))
        .unwrap_or(first)
}

/// A name a file can have, from what a page calls it: without a directory,
/// and without what no file system takes.
fn file_name(suggested: &str) -> String {
    /// The longest name kept, in characters: file systems stop at 255 bytes.
    const LONGEST: usize = 120;
    let last = suggested.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last
        .chars()
        .filter(|character| !character.is_control() && !"<>:\"|?*".contains(*character))
        .collect();
    // Windows takes no name that ends with a dot or a space.
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() || name.chars().all(|character| character == '.') {
        return "download".to_string();
    }
    if name.chars().count() <= LONGEST {
        return name.to_string();
    }
    // Too long: the start of the name goes, its extension stays.
    let extension = match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= 12 => &name[dot..],
        _ => "",
    };
    let kept = LONGEST - extension.chars().count();
    let stem: String = name.chars().take(kept).collect();
    format!("{}{extension}", stem.trim_end_matches(['.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KB: u64 = 1024;
    const MB: u64 = 1024 * KB;

    fn directory() -> PathBuf {
        PathBuf::from("downloads")
    }

    fn receiving(id: DownloadId, name: &str) -> Downloads {
        let mut downloads = Downloads::new();
        downloads.begin(id, directory().join(name));
        downloads
    }

    fn status(downloads: &Downloads) -> String {
        downloads
            .iter()
            .next()
            .map(Download::status)
            .unwrap_or_default()
    }

    #[test]
    fn only_a_saved_download_is_renamed() {
        let mut downloads = receiving(1, "IMG_2381.pdf");
        assert!(!downloads.renamed(1, directory().join("Invoice.pdf")));
        downloads.end(1, DownloadState::Saved);
        assert!(downloads.renamed(1, directory().join("Invoice.pdf")));
        assert_eq!(
            downloads.iter().next().map(Download::name),
            Some("Invoice.pdf".into())
        );
        let kept = Downloads::restore(downloads.snapshot());
        assert_eq!(
            kept.iter().next().map(Download::name),
            Some("Invoice.pdf".into())
        );
    }

    #[test]
    fn a_file_the_browser_saves_is_listed_as_a_download_saved_whole() {
        let mut downloads = receiving(1, "report.pdf");
        let first = downloads.add_saved(directory().join("capture.png"), 2 * KB);
        let second = downloads.add_saved(directory().join("capture (1).png"), KB);
        assert_ne!(first, second);
        assert!(first > 1 && second > 1);
        let newest = downloads.iter().next().expect("listed");
        assert_eq!(newest.name(), "capture (1).png");
        assert!(newest.has_file());
        assert_eq!(newest.status(), "1 KB · Done");
        // The engine's download goes on as it was.
        assert_eq!(downloads.receiving().count(), 1);
        let kept = Downloads::restore(downloads.snapshot());
        assert_eq!(
            kept.iter().nth(1).map(Download::status),
            Some("2 KB · Done".into())
        );
    }

    #[test]
    fn a_file_goes_under_the_name_the_page_gives_it() {
        let downloads = Downloads::new();
        let place = downloads.place(&directory(), "report.pdf", |_| false);
        assert_eq!(place, directory().join("report.pdf"));
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number() {
        let downloads = Downloads::new();
        let there = [
            directory().join("report.pdf"),
            directory().join("report (1).pdf"),
        ];
        let place = downloads.place(&directory(), "report.pdf", |path| {
            there.iter().any(|t| t == path)
        });
        assert_eq!(place, directory().join("report (2).pdf"));
        // Without an extension the number ends the name.
        let place = downloads.place(&directory(), "notes", |path| path.ends_with("notes"));
        assert_eq!(place, directory().join("notes (1)"));
    }

    #[test]
    fn a_name_being_received_is_taken_before_its_file_is_there() {
        let downloads = receiving(1, "video.mp4");
        let place = downloads.place(&directory(), "video.mp4", |_| false);
        assert_eq!(place, directory().join("video (1).mp4"));
    }

    #[test]
    fn a_name_that_ended_is_free_again_when_its_file_is_gone() {
        let mut downloads = receiving(1, "video.mp4");
        downloads.end(1, DownloadState::Cancelled);
        let place = downloads.place(&directory(), "video.mp4", |_| false);
        assert_eq!(place, directory().join("video.mp4"));
    }

    #[test]
    fn a_name_never_leaves_the_directory() {
        let downloads = Downloads::new();
        let place = |suggested| downloads.place(&directory(), suggested, |_| false);
        assert_eq!(place("../../secret.txt"), directory().join("secret.txt"));
        assert_eq!(
            place("C:\\Windows\\system.ini"),
            directory().join("system.ini")
        );
        assert_eq!(
            place("what?<is>:this*.txt"),
            directory().join("whatisthis.txt")
        );
        assert_eq!(
            place("ends with a dot. "),
            directory().join("ends with a dot")
        );
        assert_eq!(place(""), directory().join("download"));
        assert_eq!(place(".."), directory().join("download"));
    }

    #[test]
    fn a_name_too_long_keeps_its_extension() {
        let downloads = Downloads::new();
        let long = format!("{}.tar.gz", "a".repeat(400));
        let place = downloads.place(&directory(), &long, |_| false);
        let name = place
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        assert_eq!(name.chars().count(), 120);
        assert!(name.ends_with(".gz"), "{name}");
    }

    #[test]
    fn what_is_received_is_said_with_the_time_left() {
        let mut downloads = receiving(1, "video.mp4");
        assert_eq!(status(&downloads), "0 B");
        downloads.receive(1, 3 * MB / 2, Some(4 * MB), MB / 2);
        assert_eq!(status(&downloads), "1.5 MB of 4.0 MB · 5 s left");
        assert_eq!(
            downloads.iter().next().and_then(Download::progress),
            Some(0.375)
        );
        // Nothing arrives: no time is promised.
        downloads.receive(1, 3 * MB / 2, Some(4 * MB), 0);
        assert_eq!(status(&downloads), "1.5 MB of 4.0 MB");
        // The server did not say how much there is.
        downloads.receive(1, 700 * KB, None, 100 * KB);
        assert_eq!(status(&downloads), "700 KB");
        assert_eq!(downloads.iter().next().and_then(Download::progress), None);
    }

    #[test]
    fn a_size_is_said_in_the_unit_that_keeps_it_short() {
        assert_eq!(size_said(0), "0 B");
        assert_eq!(size_said(1023), "1023 B");
        assert_eq!(size_said(KB), "1 KB");
        assert_eq!(size_said(1536), "2 KB");
        assert_eq!(size_said(700 * KB), "700 KB");
        // Just under a megabyte is a megabyte, not 1024 kilobytes.
        assert_eq!(size_said(MB - 1), "1.0 MB");
        assert_eq!(size_said(3 * MB / 2), "1.5 MB");
        assert_eq!(size_said(1024 * MB - 1), "1.0 GB");
        assert_eq!(size_said(5 * 1024 * MB / 2), "2.5 GB");
    }

    #[test]
    fn a_long_wait_is_said_in_minutes_and_hours() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.receive(1, 0, Some(900 * MB), MB);
        assert_eq!(status(&downloads), "0 B of 900.0 MB · 15 min left");
        downloads.receive(1, 0, Some(4096 * MB), MB / 2);
        assert_eq!(status(&downloads), "0 B of 4.0 GB · 3 h left");
    }

    #[test]
    fn how_a_download_ended_is_said() {
        let mut downloads = receiving(1, "video.mp4");
        downloads.receive(1, 3 * MB, Some(4 * MB), MB);
        let saved = downloads.end(1, DownloadState::Saved).map(Download::status);
        assert_eq!(saved.as_deref(), Some("4.0 MB · Done"));

        let mut downloads = receiving(2, "video.mp4");
        downloads.end(2, DownloadState::Cancelled);
        assert_eq!(status(&downloads), "Cancelled");
        let mut downloads = receiving(3, "video.mp4");
        downloads.end(3, DownloadState::Failed);
        assert_eq!(status(&downloads), "Failed");
    }

    #[test]
    fn a_download_that_ended_is_told_nothing_more() {
        let mut downloads = receiving(1, "video.mp4");
        downloads.end(1, DownloadState::Cancelled);
        downloads.receive(1, MB, Some(4 * MB), MB);
        assert!(downloads.end(1, DownloadState::Saved).is_none());
        assert_eq!(status(&downloads), "Cancelled");
        // Nor is one that was never begun.
        assert!(downloads.end(7, DownloadState::Saved).is_none());
    }

    #[test]
    fn the_newest_download_is_first() {
        let mut downloads = receiving(1, "first.txt");
        downloads.begin(2, directory().join("second.txt"));
        let names: Vec<String> = downloads.iter().map(Download::name).collect();
        assert_eq!(names, ["second.txt", "first.txt"]);
    }

    #[test]
    fn clearing_forgets_what_ended_and_keeps_what_is_received() {
        let mut downloads = receiving(1, "first.txt");
        downloads.begin(2, directory().join("second.txt"));
        assert!(!downloads.any_ended());
        downloads.end(1, DownloadState::Saved);
        assert!(downloads.any_ended());
        downloads.clear();
        let names: Vec<String> = downloads.iter().map(Download::name).collect();
        assert_eq!(names, ["second.txt"]);
        assert!(!downloads.any_ended());
    }

    #[test]
    fn clearing_a_span_forgets_the_downloads_that_began_in_it() {
        const NOW: u64 = 1_800_000_000;
        let mut downloads = Downloads::new();
        for (id, name, began) in [
            (1, "old.txt", Some(NOW - 7200)),
            (2, "recent.txt", Some(NOW - 60)),
            (3, "unknown.txt", None),
        ] {
            downloads.begin(id, directory().join(name));
            if let Some(began) = began {
                downloads.began_at(id, began);
            }
            downloads.end(id, DownloadState::Saved);
        }
        // When each began is kept from one start to the next.
        let mut downloads = restarted(&downloads);
        downloads.begin(4, directory().join("receiving.txt"));
        downloads.began_at(4, NOW);
        assert_eq!(downloads.forget_since(Some(NOW - 3600)), 1);
        let names: Vec<String> = downloads.iter().map(Download::name).collect();
        assert_eq!(names, ["receiving.txt", "unknown.txt", "old.txt"]);
        // The whole of the time forgets whatever ended, known or not.
        assert_eq!(downloads.forget_since(None), 2);
        let names: Vec<String> = downloads.iter().map(Download::name).collect();
        assert_eq!(names, ["receiving.txt"]);
    }

    #[test]
    fn the_downloads_being_received_come_along_together() {
        let mut downloads = Downloads::new();
        assert_eq!(downloads.progress(), None);
        downloads.begin(1, directory().join("one.bin"));
        downloads.begin(2, directory().join("two.bin"));
        // Their sizes are not known yet.
        assert_eq!(downloads.progress(), Some(0.));
        downloads.receive(1, MB, Some(2 * MB), MB);
        downloads.receive(2, MB, Some(6 * MB), MB);
        assert_eq!(downloads.progress(), Some(0.25));
        // What ended no longer counts.
        downloads.end(1, DownloadState::Saved);
        assert_eq!(downloads.progress(), Some(1. / 6.));
        downloads.end(2, DownloadState::Failed);
        assert_eq!(downloads.progress(), None);
    }

    /// The list as the next start of the browser finds it.
    fn restarted(downloads: &Downloads) -> Downloads {
        Downloads::restore(downloads.snapshot())
    }

    fn names(downloads: &Downloads) -> Vec<String> {
        downloads.iter().map(Download::name).collect()
    }

    fn statuses(downloads: &Downloads) -> Vec<String> {
        downloads.iter().map(Download::status).collect()
    }

    /// The id the list gave the download of that name.
    fn id_of(downloads: &Downloads, name: &str) -> DownloadId {
        downloads
            .iter()
            .find(|download| download.name() == name)
            .map(Download::id)
            .expect("a download of that name")
    }

    #[test]
    fn forgetting_a_download_keeps_the_others() {
        let mut downloads = receiving(1, "first.txt");
        downloads.begin(2, directory().join("second.txt"));
        downloads.end(1, DownloadState::Saved);
        downloads.end(2, DownloadState::Failed);
        downloads.forget(2);
        assert_eq!(names(&downloads), ["first.txt"]);
        // One that was never listed changes nothing.
        downloads.forget(7);
        assert_eq!(names(&downloads), ["first.txt"]);
        downloads.forget(1);
        assert!(downloads.is_empty());
    }

    #[test]
    fn a_download_being_received_is_not_forgotten() {
        let mut downloads = receiving(1, "video.mp4");
        downloads.forget(1);
        assert_eq!(names(&downloads), ["video.mp4"]);
        // It is still told what arrives.
        downloads.receive(1, MB, Some(4 * MB), MB);
        assert_eq!(status(&downloads), "1.0 MB of 4.0 MB · 3 s left");
    }

    #[test]
    fn the_downloads_that_ended_are_counted() {
        let mut downloads = receiving(1, "first.txt");
        downloads.begin(2, directory().join("second.txt"));
        assert_eq!(downloads.ended(), 0);
        downloads.end(1, DownloadState::Saved);
        assert_eq!(downloads.ended(), 1);
        downloads.end(2, DownloadState::Cancelled);
        assert_eq!(downloads.ended(), 2);
    }

    #[test]
    fn a_saved_file_that_is_gone_is_said_so() {
        let mut downloads = receiving(1, "video.mp4");
        downloads.receive(1, 4 * MB, Some(4 * MB), MB);
        downloads.end(1, DownloadState::Saved);
        let has_file = |downloads: &Downloads| downloads.iter().next().map(Download::has_file);
        assert_eq!(has_file(&downloads), Some(true));

        downloads.look(|_| false);
        assert_eq!(status(&downloads), "Moved or deleted");
        assert_eq!(has_file(&downloads), Some(false));
        // Put back, it is found again.
        downloads.look(|path| path == directory().join("video.mp4"));
        assert_eq!(status(&downloads), "4.0 MB · Done");
        assert_eq!(has_file(&downloads), Some(true));
    }

    #[test]
    fn only_a_saved_download_has_a_file() {
        let mut downloads = receiving(1, "video.mp4");
        let has_file = |downloads: &Downloads| downloads.iter().next().map(Download::has_file);
        // Not while it is received, though something may be on the disk.
        downloads.look(|_| true);
        assert_eq!(has_file(&downloads), Some(false));
        downloads.end(1, DownloadState::Failed);
        downloads.look(|_| true);
        assert_eq!(has_file(&downloads), Some(false));
        // Nor is one that did not arrive told as moved.
        downloads.look(|_| false);
        assert_eq!(status(&downloads), "Failed");
    }

    #[test]
    fn the_list_comes_back_at_the_next_start() {
        let mut downloads = receiving(1, "first.pdf");
        downloads.begin(2, directory().join("second.zip"));
        downloads.begin(3, directory().join("third.txt"));
        downloads.receive(1, 3 * MB, Some(4 * MB), MB);
        downloads.end(1, DownloadState::Saved);
        downloads.end(2, DownloadState::Cancelled);
        downloads.end(3, DownloadState::Failed);

        let downloads = restarted(&downloads);
        assert_eq!(names(&downloads), ["third.txt", "second.zip", "first.pdf"]);
        assert_eq!(
            statuses(&downloads),
            ["Failed", "Cancelled", "4.0 MB · Done"]
        );
        let paths: Vec<&Path> = downloads.iter().map(Download::path).collect();
        assert_eq!(paths[2], directory().join("first.pdf"));
        assert_eq!(downloads.ended(), 3);
        // And at the one after.
        assert_eq!(
            statuses(&restarted(&downloads)),
            ["Failed", "Cancelled", "4.0 MB · Done"]
        );
    }

    #[test]
    fn a_download_that_did_not_finish_can_be_fetched_again() {
        let again = |downloads: &Downloads| -> Vec<Option<String>> {
            downloads
                .iter()
                .map(|download| download.again().map(str::to_string))
                .collect()
        };
        let mut downloads = receiving(1, "big.iso");
        downloads.fetched_from(1, "https://example.org/big.iso".into());
        assert_eq!(again(&downloads), [None]);
        assert_eq!(
            again(&restarted(&downloads)),
            [Some("https://example.org/big.iso".to_string())]
        );
        // Saved, where it came from is not needed, and not kept.
        downloads.end(1, DownloadState::Saved);
        assert_eq!(again(&downloads), [None]);
        assert_eq!(downloads.snapshot().downloads[0].url, None);
        // One of a private tab says nothing of where it came from.
        let mut private = receiving(2, "secret.pdf");
        private.end(2, DownloadState::Failed);
        assert_eq!(again(&private), [None]);
    }

    #[test]
    fn a_download_the_browser_closed_on_comes_back_as_not_finished() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.receive(1, MB, Some(900 * MB), MB);

        let mut downloads = restarted(&downloads);
        let unfinished = downloads.iter().next().expect("the download kept");
        assert_eq!(unfinished.state(), DownloadState::Unfinished);
        assert_eq!(unfinished.status(), "Stopped");
        // Nothing arrives any more: no bar is drawn, nothing counts as
        // under way, and there is no file to show.
        assert_eq!(unfinished.progress(), None);
        assert!(!unfinished.has_file());
        assert_eq!(downloads.progress(), None);
        assert_eq!(downloads.receiving().count(), 0);
        assert!(downloads.any_ended());
        // Its name is free again.
        let place = downloads.place(&directory(), "disk.iso", |_| false);
        assert_eq!(place, directory().join("disk.iso"));
        // It stays so at the start after, and can be cleared as what ended.
        assert_eq!(statuses(&restarted(&downloads)), ["Stopped"]);
        downloads.clear();
        assert!(downloads.is_empty());
    }

    #[test]
    fn a_download_that_came_back_is_told_nothing_more() {
        let downloads = receiving(1, "disk.iso");
        let mut downloads = restarted(&downloads);
        // The engine counts its downloads from the start again.
        downloads.receive(1, MB, Some(4 * MB), MB);
        assert!(downloads.end(1, DownloadState::Saved).is_none());
        assert_eq!(statuses(&downloads), ["Stopped"]);
    }

    #[test]
    fn a_new_download_does_not_take_the_place_of_one_that_came_back() {
        let mut downloads = receiving(1, "old.txt");
        downloads.receive(1, 2 * KB, Some(2 * KB), KB);
        downloads.end(1, DownloadState::Saved);
        let mut downloads = restarted(&downloads);

        // Under the id the old one had in its run.
        downloads.begin(1, directory().join("new.txt"));
        assert_eq!(names(&downloads), ["new.txt", "old.txt"]);
        downloads.end(1, DownloadState::Cancelled);
        assert_eq!(statuses(&downloads), ["Cancelled", "2 KB · Done"]);

        // Each is forgotten by its own id.
        downloads.forget(id_of(&downloads, "old.txt"));
        assert_eq!(names(&downloads), ["new.txt"]);
    }

    #[test]
    fn what_was_forgotten_does_not_come_back() {
        let mut downloads = receiving(1, "first.txt");
        downloads.begin(2, directory().join("second.txt"));
        downloads.end(1, DownloadState::Saved);
        downloads.end(2, DownloadState::Saved);
        downloads.forget(1);
        assert_eq!(names(&restarted(&downloads)), ["second.txt"]);
        downloads.clear();
        assert!(restarted(&downloads).is_empty());
    }

    #[test]
    fn a_file_that_went_missing_is_looked_for_again_after_a_start() {
        let mut downloads = receiving(1, "video.mp4");
        downloads.receive(1, 4 * MB, Some(4 * MB), MB);
        downloads.end(1, DownloadState::Saved);
        downloads.look(|_| false);
        // That it was gone is not kept: it may be back.
        let mut downloads = restarted(&downloads);
        assert_eq!(status(&downloads), "4.0 MB · Done");
        downloads.look(|_| false);
        assert_eq!(status(&downloads), "Moved or deleted");
    }

    #[test]
    fn only_so_many_downloads_are_remembered() {
        let mut downloads = Downloads::new();
        // The oldest of all is still being received.
        downloads.begin(0, directory().join("slow.iso"));
        let kept = DownloadId::try_from(DOWNLOADS_KEPT).expect("a number of downloads");
        for id in 1..=kept + 5 {
            downloads.begin(id, directory().join(format!("{id}.txt")));
            downloads.end(id, DownloadState::Saved);
        }
        assert_eq!(downloads.iter().count(), DOWNLOADS_KEPT);
        let names = names(&downloads);
        // The newest are there, the oldest that ended are not.
        assert_eq!(names.first(), Some(&format!("{}.txt", kept + 5)));
        assert!(!names.contains(&"1.txt".to_string()));
        assert!(!names.contains(&"6.txt".to_string()));
        assert!(names.contains(&"7.txt".to_string()));
        // What is being received stays, however old.
        assert_eq!(names.last().map(String::as_str), Some("slow.iso"));
        assert_eq!(downloads.receiving().count(), 1);
    }

    #[test]
    fn a_list_kept_too_long_comes_back_shortened() {
        let kept = |name: &str| Kept {
            path: directory().join(name),
            size: Some(KB),
            state: DownloadState::Saved,
            url: None,
            partial: None,
            received: None,
            began: None,
        };
        let snapshot = DownloadsSnapshot {
            downloads: (0..DOWNLOADS_KEPT + 20)
                .map(|place| kept(&format!("{place}.txt")))
                .collect(),
        };
        let downloads = Downloads::restore(snapshot);
        assert_eq!(downloads.iter().count(), DOWNLOADS_KEPT);
        // The newest are first in what is kept, and stay.
        assert_eq!(names(&downloads).first().map(String::as_str), Some("0.txt"));
    }

    #[test]
    fn downloads_are_saved_with_their_path_their_size_and_how_they_ended() {
        let mut downloads = Downloads::new();
        downloads.begin(1, PathBuf::from("report.pdf"));
        downloads.begin(2, PathBuf::from("notes.txt"));
        downloads.begin(3, PathBuf::from("disk.iso"));
        downloads.receive(1, 3 * MB, Some(4 * MB), MB);
        downloads.end(1, DownloadState::Saved);
        downloads.end(2, DownloadState::Cancelled);
        downloads.receive(3, MB, Some(900 * MB), MB);

        let saved = serde_json::to_string(&downloads.snapshot()).expect("downloads that save");
        assert_eq!(
            saved,
            r#"{"downloads":[{"path":"disk.iso","state":"receiving"},{"path":"notes.txt","state":"cancelled"},{"path":"report.pdf","size":4194304,"state":"saved"}]}"#
        );
        let read: DownloadsSnapshot = serde_json::from_str(&saved).expect("downloads that load");
        assert_eq!(read, downloads.snapshot());
        assert_eq!(
            statuses(&Downloads::restore(read)),
            ["Stopped", "Cancelled", "4.0 MB · Done"]
        );
    }

    #[test]
    fn a_file_that_says_nothing_gives_an_empty_list() {
        let read: DownloadsSnapshot = serde_json::from_str("{}").expect("downloads that load");
        assert!(Downloads::restore(read).is_empty());
    }

    #[test]
    fn a_file_that_is_not_what_is_saved_is_refused() {
        // Whoever reads the profile sets such a file aside.
        for damaged in [
            r#"{"downloads":[{"path":"a.txt","state":"saved"}"#,
            r#"{"downloads":[{"path":"a.txt","state":"unheard-of"}]}"#,
            r#"{"downloads":[{"state":"saved"}]}"#,
        ] {
            assert!(serde_json::from_str::<DownloadsSnapshot>(damaged).is_err());
        }
    }

    #[test]
    fn a_paused_download_waits_with_what_arrived() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.receive(1, 3 * MB / 2, Some(4 * MB), MB);
        let first = |downloads: &Downloads| downloads.iter().next().cloned().expect("a download");
        assert!(first(&downloads).can_pause());
        assert!(!first(&downloads).can_resume());

        downloads.pause(1);
        assert_eq!(status(&downloads), "Paused · 1.5 MB of 4.0 MB");
        assert!(!first(&downloads).can_pause());
        assert!(first(&downloads).can_resume());
        // It is still under way: its bar stays, it counts, and its name is
        // taken.
        assert_eq!(first(&downloads).progress(), Some(0.375));
        assert_eq!(downloads.receiving().count(), 1);
        assert!(!downloads.any_ended());
        let place = downloads.place(&directory(), "disk.iso", |_| false);
        assert_eq!(place, directory().join("disk (1).iso"));
        // Nor is it forgotten.
        downloads.forget(1);
        assert_eq!(names(&downloads), ["disk.iso"]);

        // What arrives again has it received again.
        downloads.receive(1, 2 * MB, Some(4 * MB), MB);
        assert_eq!(first(&downloads).state(), DownloadState::Receiving);
        assert_eq!(status(&downloads), "2.0 MB of 4.0 MB · 2 s left");
    }

    #[test]
    fn a_download_that_broke_can_go_on_or_be_cancelled() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.receive(1, MB, Some(4 * MB), MB);
        downloads.interrupt(1);
        assert_eq!(status(&downloads), "Interrupted · 1.0 MB of 4.0 MB");
        assert!(downloads.iter().all(Download::can_resume));
        // Nothing to fetch again from the start: it goes on.
        assert!(downloads.iter().all(|download| download.again().is_none()));
        downloads.end(1, DownloadState::Cancelled);
        assert_eq!(status(&downloads), "Cancelled");
        assert!(!downloads.iter().any(Download::can_resume));
    }

    #[test]
    fn what_arrived_is_kept_beside_the_file_under_a_free_name() {
        let path = directory().join("disk.iso");
        assert_eq!(
            partial_place(&path, |_| false),
            directory().join("disk.iso.part")
        );
        let taken = directory().join("disk.iso.part");
        assert_eq!(
            partial_place(&path, |place| place == taken),
            directory().join("disk.iso.1.part")
        );
    }

    #[test]
    fn a_download_the_browser_closed_on_goes_on_from_what_was_kept() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.fetched_from(1, "https://example.org/disk.iso".into());
        downloads.receive(1, 8 * MB, Some(40 * MB), MB);
        downloads.keep_partial(1, directory().join("disk.iso.part"));

        let mut downloads = restarted(&downloads);
        let id = id_of(&downloads, "disk.iso");
        let stopped = downloads.iter().next().cloned().expect("the download kept");
        assert_eq!(stopped.state(), DownloadState::Unfinished);
        assert_eq!(stopped.status(), "Stopped · 8.0 MB of 40.0 MB");
        assert!(stopped.can_resume());
        assert_eq!(stopped.again(), None);
        assert_eq!(
            stopped.partial(),
            Some(directory().join("disk.iso.part").as_path())
        );
        // It stays so at the start after.
        assert_eq!(
            statuses(&restarted(&downloads)),
            ["Stopped · 8.0 MB of 40.0 MB"]
        );

        // It goes on, from its file of what arrived, and is received.
        assert!(downloads.go_on(id));
        downloads.receive(id, 10 * MB, Some(40 * MB), MB);
        assert_eq!(status(&downloads), "10.0 MB of 40.0 MB · 30 s left");
        // Paused, it keeps going on from that file.
        downloads.pause(id);
        assert!(
            downloads
                .iter()
                .all(|download| download.partial().is_some())
        );
        assert!(downloads.go_on(id));
        let saved = downloads
            .saved_at(id, directory().join("disk (1).iso"))
            .map(Download::status);
        assert_eq!(saved.as_deref(), Some("40.0 MB · Done"));
        assert_eq!(names(&downloads), ["disk (1).iso"]);
        assert!(
            downloads
                .iter()
                .all(|download| download.partial().is_none())
        );
    }

    #[test]
    fn a_download_closed_on_without_what_arrived_starts_again() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.fetched_from(1, "https://example.org/disk.iso".into());
        downloads.receive(1, 8 * MB, Some(40 * MB), MB);
        let mut downloads = restarted(&downloads);
        let id = id_of(&downloads, "disk.iso");
        assert_eq!(statuses(&downloads), ["Stopped"]);
        assert!(!downloads.iter().any(Download::can_resume));
        assert!(!downloads.go_on(id));
        assert_eq!(
            downloads.iter().next().and_then(Download::again),
            Some("https://example.org/disk.iso")
        );
    }

    #[test]
    fn forgetting_a_stopped_download_gives_up_what_arrived() {
        let mut downloads = receiving(1, "disk.iso");
        downloads.fetched_from(1, "https://example.org/disk.iso".into());
        downloads.keep_partial(1, directory().join("disk.iso.part"));
        downloads.begin(2, directory().join("other.bin"));
        downloads.keep_partial(2, directory().join("other.bin.part"));
        let downloads = restarted(&downloads);
        assert_eq!(
            downloads.partials_forgotten(None),
            [
                directory().join("other.bin.part"),
                directory().join("disk.iso.part")
            ]
        );
        let id = id_of(&downloads, "disk.iso");
        assert_eq!(
            downloads.partials_forgotten(Some(id)),
            [directory().join("disk.iso.part")]
        );
    }
}
