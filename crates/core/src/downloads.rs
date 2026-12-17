//! The files the user keeps from pages: those being received, and those
//! that were, since the browser started.
//!
//! [`Downloads`] is the list the user is shown, newest first. It is told what
//! happens to each download and says what to show of it: how far it has
//! come, and one line that tells its size, the time left or how it ended.
//! It also chooses where a new file goes, so that no download takes the
//! place of a file that is already there.

use std::path::{Path, PathBuf};

/// Names a download in [`Downloads`]. Whoever tells of the downloads
/// chooses the ids and never reuses one.
pub type DownloadId = u32;

/// Where a download is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadState {
    Receiving,
    /// The whole file is in its place.
    Saved,
    /// The user stopped it. No file is left.
    Cancelled,
    /// It broke before the end. No file is left.
    Failed,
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
}

impl Download {
    pub fn id(&self) -> DownloadId {
        self.id
    }

    /// Where the file is, or was to be.
    pub fn path(&self) -> &Path {
        &self.path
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

    /// How much of the file has arrived, from 0 to 1, while it is being
    /// received. `None` once it has ended, and while its size is not known.
    pub fn progress(&self) -> Option<f32> {
        let size = self.size.filter(|&size| size > 0)?;
        (self.state == DownloadState::Receiving)
            .then(|| (self.received as f64 / size as f64).min(1.) as f32)
    }

    /// One line on where the download is: `1.2 MB of 4.0 MB · 12 s left`
    /// while it is received, then its size or how it ended.
    pub fn status(&self) -> String {
        match self.state {
            DownloadState::Saved => format!("{} · Done", size_said(self.received)),
            DownloadState::Cancelled => "Cancelled".to_string(),
            DownloadState::Failed => "Failed".to_string(),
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

/// The downloads since the browser started, newest first.
#[derive(Clone, Debug, Default)]
pub struct Downloads {
    list: Vec<Download>,
}

impl Downloads {
    pub fn new() -> Self {
        Self::default()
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
                    .any(|other| other.state == DownloadState::Receiving && other.path == path)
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
            },
        );
    }

    /// So many `bytes` of a download have arrived, `of` its whole size when
    /// that is known, at so many `per_second`.
    pub fn receive(&mut self, id: DownloadId, bytes: u64, of: Option<u64>, per_second: u64) {
        if let Some(download) = self.receiving_mut(id) {
            download.received = bytes;
            download.size = of;
            download.per_second = per_second;
        }
    }

    /// A download is over: it was `Saved`, `Cancelled` or it `Failed`.
    /// Answers the download as it ended, or `None` when it was not being
    /// received.
    pub fn end(&mut self, id: DownloadId, state: DownloadState) -> Option<&Download> {
        let download = self.receiving_mut(id)?;
        download.state = state;
        if state == DownloadState::Saved {
            // The last report may have come before the last bytes.
            download.received = download.size.unwrap_or(download.received);
        }
        Some(download)
    }

    /// Forgets the downloads that have ended. Their files stay.
    pub fn clear(&mut self) {
        self.list
            .retain(|download| download.state == DownloadState::Receiving);
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Whether any download has ended: whether there is something to clear.
    pub fn any_ended(&self) -> bool {
        self.list
            .iter()
            .any(|download| download.state != DownloadState::Receiving)
    }

    /// The downloads, newest first.
    pub fn iter(&self) -> impl Iterator<Item = &Download> {
        self.list.iter()
    }

    /// The downloads that have not ended.
    pub fn receiving(&self) -> impl Iterator<Item = &Download> {
        self.list
            .iter()
            .filter(|download| download.state == DownloadState::Receiving)
    }

    /// How far the downloads being received have come together, from 0 to
    /// 1: what has arrived of all they have to bring. `None` when nothing
    /// is being received. Those of unknown size count for nothing: with
    /// only them, the answer is 0.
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

    fn receiving_mut(&mut self, id: DownloadId) -> Option<&mut Download> {
        self.list
            .iter_mut()
            .find(|download| download.id == id && download.state == DownloadState::Receiving)
    }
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
}
