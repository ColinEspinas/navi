//! Downloads that go on from what arrived of them in an earlier run.
//!
//! The engine takes up a download it is running itself, paused or broken.
//! Once the browser quits, though, the engine forgets its downloads and
//! removes what they received: so, at quit, what arrived of each download
//! under way is kept beside it, in a file of its own (see
//! [`downloads::partial_place`]). At the next start such a download goes on
//! from that file: the browser asks the server for what comes after it, with
//! the user's cookies as the page's download had, and writes it there. A
//! server that sends the whole file instead has it written from the start.
//! Once whole, the file takes its place in the downloads folder.
//!
//! Such a download is paused by giving up its request, and goes on with a
//! new one: what arrived stays in its file either way.

use browser_core::downloads::{self, Download, DownloadId};
use engine::{Engine, FetchError, FetchId};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::Instant,
};

/// The fetches of the downloads that go on are numbered from here: apart
/// from those of the updates, the mods and the search suggestions.
const FIRST_FETCH: u64 = (1 << 62) + (1 << 43);
const LAST_FETCH: u64 = FIRST_FETCH + (1 << 40);

/// What became of a download that went on from its file of what arrived.
#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It is whole, in its file of what arrived.
    Whole,
    /// It was paused: it waits, with what arrived.
    Paused,
    /// The user stopped it: its file of what arrived is to go.
    Cancelled,
    /// The transfer broke: it waits to go on.
    Broke,
}

/// Why a download's request is given up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stopping {
    Pause,
    Cancel,
}

struct Going {
    download: DownloadId,
    /// The size of the whole file, when it is known.
    size: Option<u64>,
    /// When the file last held how many bytes, to tell how fast they come.
    last: (Instant, u64),
    per_second: u64,
    stopping: Option<Stopping>,
}

/// The downloads going on from their files of what arrived.
#[derive(Default)]
pub struct Resuming {
    going: HashMap<FetchId, Going>,
    last_fetch: u64,
}

impl Resuming {
    /// Whether `fetch` brings the rest of a download.
    pub fn asked(fetch: FetchId) -> bool {
        (FIRST_FETCH..LAST_FETCH).contains(&fetch.0)
    }

    /// Whether `download` is being fetched here.
    pub fn is_going(&self, download: DownloadId) -> bool {
        self.fetch_of(download).is_some()
    }

    fn fetch_of(&self, download: DownloadId) -> Option<FetchId> {
        self.going
            .iter()
            .find(|(_, going)| going.download == download)
            .map(|(fetch, _)| *fetch)
    }

    /// Has the engine fetch the rest of `download` into its file of what
    /// arrived, from as much as that file holds. `false` when it has no
    /// such file, or where it came from is not known.
    pub fn start(&mut self, engine: &Engine, download: &Download, size: Option<u64>) -> bool {
        let (Some(partial), Some(url)) = (download.partial(), download.url()) else {
            return false;
        };
        if self.is_going(download.id()) {
            return true;
        }
        let Ok(held) = std::fs::metadata(partial).map(|file| file.len()) else {
            log::warn!("{} is gone: the download cannot go on", partial.display());
            return false;
        };
        self.last_fetch = self.last_fetch.max(FIRST_FETCH) + 1;
        let fetch = FetchId(self.last_fetch);
        self.going.insert(
            fetch,
            Going {
                download: download.id(),
                size,
                last: (Instant::now(), held),
                per_second: 0,
                stopping: None,
            },
        );
        log::info!("a download goes on from {held} bytes");
        engine.continue_download(fetch, url, partial, held);
        true
    }

    /// Gives up the request of `download` to pause it. `false` when it is
    /// not fetched here.
    pub fn pause(&mut self, engine: &Engine, download: DownloadId) -> bool {
        self.stop(engine, download, Stopping::Pause)
    }

    /// Gives up the request of `download` to cancel it. `false` when it is
    /// not fetched here.
    pub fn cancel(&mut self, engine: &Engine, download: DownloadId) -> bool {
        self.stop(engine, download, Stopping::Cancel)
    }

    fn stop(&mut self, engine: &Engine, download: DownloadId, stopping: Stopping) -> bool {
        let Some(fetch) = self.fetch_of(download) else {
            return false;
        };
        if let Some(going) = self.going.get_mut(&fetch) {
            going.stopping = Some(stopping);
        }
        engine.cancel_fetch(fetch);
        true
    }

    /// The file of what arrived holds `bytes`: says of which download, how
    /// much of how much, and how fast it comes.
    pub fn saving(
        &mut self,
        fetch: FetchId,
        bytes: u64,
    ) -> Option<(DownloadId, u64, Option<u64>, u64)> {
        let going = self.going.get_mut(&fetch)?;
        let now = Instant::now();
        let (then, before) = going.last;
        let elapsed = now.duration_since(then).as_secs_f64();
        if elapsed >= 0.5 {
            let rate = bytes.saturating_sub(before) as f64 / elapsed;
            // Smoothed, as the engine's own figure is.
            going.per_second = if going.per_second == 0 {
                rate as u64
            } else {
                (0.7 * going.per_second as f64 + 0.3 * rate) as u64
            };
            going.last = (now, bytes);
        }
        let size = going.size.filter(|&size| size >= bytes);
        Some((going.download, bytes, size, going.per_second))
    }

    /// The fetch of a download is over: says which, and what became of it.
    pub fn saved(
        &mut self,
        fetch: FetchId,
        result: &Result<u64, FetchError>,
    ) -> Option<(DownloadId, Outcome)> {
        let going = self.going.remove(&fetch)?;
        let outcome = match (going.stopping, result) {
            (Some(Stopping::Cancel), _) => Outcome::Cancelled,
            (_, Ok(_)) => Outcome::Whole,
            (Some(Stopping::Pause), Err(_)) => Outcome::Paused,
            (None, Err(error)) => {
                log::warn!("a download that went on broke: {error:?}");
                Outcome::Broke
            }
        };
        Some((going.download, outcome))
    }
}

/// Keeps what arrived of a download under way at `path` beside it, under a
/// name of its own, before the engine removes it as it quits. The engine
/// still writes to `path`: a second name for the same file keeps it, and
/// all that arrives until the engine lets go of it. Answers that name, or
/// `None` where the file is not there or the system keeps no second name
/// for it, as some removable disks do not.
pub fn keep_partial(path: &Path) -> Option<PathBuf> {
    let partial = downloads::partial_place(path, Path::exists);
    match std::fs::hard_link(path, &partial) {
        Ok(()) => Some(partial),
        Err(error) => {
            log::warn!(
                "what arrived of {} could not be kept: {error}",
                path.display()
            );
            None
        }
    }
}

/// Moves a whole file from `partial`, where it arrived, to where it goes:
/// `path` if it is free, the same name with a number otherwise. Answers
/// where it is.
pub fn put_in_place(
    downloads: &browser_core::Downloads,
    partial: &Path,
    path: &Path,
) -> std::io::Result<PathBuf> {
    let directory = path.parent().unwrap_or(Path::new(""));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The download is still under way: its own name is free to it.
    let place = if path.exists() {
        downloads.place(directory, &name, Path::exists)
    } else {
        path.to_path_buf()
    };
    std::fs::rename(partial, &place)?;
    Ok(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_fetch_is_told_as_what_stopped_it() {
        let mut resuming = Resuming::default();
        let fetch = FetchId(FIRST_FETCH + 1);
        let going = |stopping| Going {
            download: 7,
            size: Some(100),
            last: (Instant::now(), 10),
            per_second: 0,
            stopping,
        };
        for (stopping, result, outcome) in [
            (None, Ok(100), Outcome::Whole),
            (None, Err(FetchError::Network), Outcome::Broke),
            (
                Some(Stopping::Pause),
                Err(FetchError::Network),
                Outcome::Paused,
            ),
            (
                Some(Stopping::Cancel),
                Err(FetchError::Network),
                Outcome::Cancelled,
            ),
            // Cancelled as it ended: it is cancelled all the same.
            (Some(Stopping::Cancel), Ok(100), Outcome::Cancelled),
        ] {
            resuming.going.insert(fetch, going(stopping));
            assert_eq!(resuming.saved(fetch, &result), Some((7, outcome)));
            assert!(!resuming.is_going(7));
        }
        assert_eq!(resuming.saved(fetch, &Ok(1)), None);
    }

    #[test]
    fn only_the_fetches_of_downloads_are_heard_here() {
        assert!(Resuming::asked(FetchId(FIRST_FETCH + 1)));
        assert!(!Resuming::asked(FetchId(1 << 62)));
        assert!(!Resuming::asked(FetchId(1 << 63)));
    }

    #[test]
    fn what_arrived_is_kept_under_a_second_name_and_put_in_place_once_whole() {
        let directory = std::env::temp_dir().join(format!("navi-resuming-{}", std::process::id()));
        std::fs::create_dir_all(&directory).expect("a directory");
        let path = directory.join("disk.iso");
        std::fs::write(&path, b"first part").expect("a file");
        let partial = keep_partial(&path).expect("a second name");
        assert_eq!(partial, directory.join("disk.iso.part"));
        // The engine removes its own name: the second one keeps it all.
        std::fs::remove_file(&path).expect("removed");
        assert_eq!(std::fs::read(&partial).expect("kept"), b"first part");

        // Whole, it goes where it was going; another file there stays.
        let downloads = browser_core::Downloads::new();
        assert_eq!(
            put_in_place(&downloads, &partial, &path).ok(),
            Some(path.clone())
        );
        std::fs::write(&partial, b"again").expect("a file");
        let placed = put_in_place(&downloads, &partial, &path).expect("placed");
        assert_eq!(placed, directory.join("disk (1).iso"));
        assert_eq!(std::fs::read(&path).expect("kept"), b"first part");
        let _ = std::fs::remove_dir_all(&directory);
    }
}
