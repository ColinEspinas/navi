//! Keeping the browser up to date while it runs: asking for the newest
//! release a few times a day, fetching its package and getting it ready.
//! What is ready is installed by the next start (see `updater::install`),
//! or at once when the user asks to restart.
//!
//! Everything is asked through the engine, as all the browser asks of the
//! network: the release's manifest and its signature from where releases
//! are published, then the package the manifest names. A manifest that is
//! not signed with the key built in here is not followed.

use engine::{Engine, FetchError, FetchId};
use gpui::{Context, EventEmitter, Task};
use std::{rc::Rc, time::Duration};
use updater::{Install, NotUpdatable, Platform, Release, Updates, Version};

/// Where the newest release is: its manifest and the signature of it are
/// files there.
const RELEASES: &str = "https://github.com/ColinEspinas/navi/releases/latest/download";
const MANIFEST: &str = "navi-release.json";
const SIGNATURE: &str = "navi-release.json.sig";

/// Names another place to find the newest release, for trying an update
/// out. What is found there is followed only when Navi signed it, as from
/// anywhere.
pub const UPDATE_FROM: &str = "NAVI_UPDATE_FROM";

/// Whether the releases are looked for where `UPDATE_FROM` says.
pub fn from_elsewhere() -> bool {
    std::env::var_os(UPDATE_FROM).is_some_and(|place| !place.is_empty())
}

/// The address of `file` of the newest release.
fn release_file(file: &str) -> String {
    let place = std::env::var(UPDATE_FROM)
        .ok()
        .filter(|place| !place.is_empty())
        .unwrap_or_else(|| RELEASES.to_string());
    format!("{}/{file}", place.trim_end_matches('/'))
}

/// The public half of the key releases are signed with. The private half is
/// the release pipeline's: a manifest signed with any other is refused.
const RELEASE_KEY: [u8; 32] = [
    0x31, 0xd5, 0xc7, 0x6f, 0xda, 0xb5, 0xec, 0x21, 0x54, 0x94, 0x39, 0xd5, 0xdc, 0x55, 0x31, 0x31,
    0x42, 0x49, 0x06, 0xd3, 0x3c, 0x89, 0x77, 0x69, 0xaf, 0x02, 0xf7, 0x0c, 0x1d, 0xe8, 0x3a, 0x8e,
];

/// How long after the browser starts it first asks: it has its pages to
/// load first.
const FIRST_CHECK: Duration = Duration::from_secs(30);
/// How often it asks again.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// The fetches made here are numbered from this one, apart from the
/// blocker's and the search suggestions'.
const FIRST_FETCH: u64 = 1 << 62;
const LAST_FETCH: u64 = FIRST_FETCH + (1 << 40);

/// Where updating is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The user turned it off.
    Off,
    /// This browser cannot update itself where it is.
    Unavailable(NotUpdatable),
    /// It has not asked yet since the browser started.
    NotChecked,
    Checking,
    UpToDate,
    /// The releases were not reached: it asks again later.
    Unreachable,
    /// What answered was not signed by Navi: nothing of it is followed.
    Untrusted,
    Fetching {
        version: Version,
        saved: u64,
        size: u64,
    },
    Unpacking(Version),
    /// A version is ready, and is installed when the browser starts again.
    Ready(Version),
    /// A version could not be got ready or installed.
    Failed {
        version: Version,
        reason: String,
    },
}

impl Status {
    /// What it says to the user.
    pub fn says(&self) -> String {
        match self {
            Status::Off => "Navi does not look for new versions.".into(),
            Status::Unavailable(why) => why.says().into(),
            Status::NotChecked => "Navi looks for a new version a little after it starts.".into(),
            Status::Checking => "Looking for a new version.".into(),
            Status::UpToDate => "This is the newest version.".into(),
            Status::Unreachable => {
                "The releases could not be reached. Navi tries again later.".into()
            }
            Status::Untrusted => "What answered is not signed by Navi, and was left alone.".into(),
            Status::Fetching {
                version,
                saved,
                size,
            } => {
                let done = (*saved).saturating_mul(100) / (*size).max(1);
                format!("Fetching Navi {version}: {}%.", done.min(100))
            }
            Status::Unpacking(version) => format!("Getting Navi {version} ready."),
            Status::Ready(version) => {
                format!("Navi {version} is ready. It is installed when Navi starts again.")
            }
            Status::Failed { version, .. } => format!("Navi {version} could not be installed."),
        }
    }

    /// What went wrong, when something did.
    pub fn problem(&self) -> Option<String> {
        match self {
            Status::Failed { reason, .. } => Some(reason.clone()),
            _ => None,
        }
    }

    /// Whether the user may ask for a look now.
    pub fn may_check(&self) -> bool {
        matches!(
            self,
            Status::NotChecked
                | Status::UpToDate
                | Status::Unreachable
                | Status::Untrusted
                | Status::Failed { .. }
        )
    }
}

/// A version was got ready while the browser runs.
pub struct Readied(pub Version);

/// The manifest and its signature, asked for together.
struct Asked {
    manifest: FetchId,
    signature: FetchId,
    manifest_came: Option<Result<Vec<u8>, FetchError>>,
    signature_came: Option<Result<Vec<u8>, FetchError>>,
}

pub struct Updating {
    engine: Rc<Engine>,
    updates: Updates,
    install: Result<Install, NotUpdatable>,
    status: Status,
    asked: Option<Asked>,
    /// The package on its way, by the fetch that brings it.
    package: Option<(FetchId, Version, updater::Package)>,
    last_fetch: u64,
    unpacking: Option<Task<()>>,
    _schedule: Task<()>,
}

impl EventEmitter<Readied> for Updating {}

impl Updating {
    /// Starts asking for releases on a schedule, unless `on` is false: the
    /// versions are kept in `updates`, and installed over `install`.
    pub fn new(
        engine: Rc<Engine>,
        updates: Updates,
        install: Result<Install, NotUpdatable>,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let schedule = cx.spawn(async move |updating, cx| {
            cx.background_executor().timer(FIRST_CHECK).await;
            loop {
                // Fails only when the browser is closing.
                if updating
                    .update(cx, |updating, cx| updating.check(cx))
                    .is_err()
                {
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        });
        let mut updating = Self {
            engine,
            updates,
            install,
            status: Status::Off,
            asked: None,
            package: None,
            last_fetch: FIRST_FETCH,
            unpacking: None,
            _schedule: schedule,
        };
        updating.status = updating.resting(on);
        updating
    }

    /// Where updating is when nothing is under way.
    fn resting(&self, on: bool) -> Status {
        let running = Version::current();
        if let Err(why) = &self.install {
            return Status::Unavailable(*why);
        }
        if let Some(version) = self.updates.ready(running) {
            return Status::Ready(version);
        }
        if !on {
            return Status::Off;
        }
        match self.updates.failed() {
            Some((version, reason)) if version > running => Status::Failed { version, reason },
            _ => Status::NotChecked,
        }
    }

    pub fn status(&self) -> &Status {
        &self.status
    }

    /// Whether `fetch` was made here.
    pub fn asked(fetch: FetchId) -> bool {
        (FIRST_FETCH..LAST_FETCH).contains(&fetch.0)
    }

    fn next_fetch(&mut self) -> FetchId {
        self.last_fetch += 1;
        FetchId(self.last_fetch)
    }

    /// Turns updating on or off. Turned on, it looks at once.
    pub fn set_on(&mut self, on: bool, cx: &mut Context<Self>) {
        let busy = self.asked.is_some() || self.package.is_some() || self.unpacking.is_some();
        if !busy {
            self.status = self.resting(on);
        }
        if on {
            self.check(cx);
        }
        cx.notify();
    }

    /// Asks for the newest release, unless updating is off, already under
    /// way, or has a version ready.
    pub fn check(&mut self, cx: &mut Context<Self>) {
        if !self.status.may_check() {
            return;
        }
        let (manifest, signature) = (self.next_fetch(), self.next_fetch());
        log::info!("looking for a new version");
        self.engine.fetch(manifest, &release_file(MANIFEST));
        self.engine.fetch(signature, &release_file(SIGNATURE));
        self.asked = Some(Asked {
            manifest,
            signature,
            manifest_came: None,
            signature_came: None,
        });
        self.status = Status::Checking;
        cx.notify();
    }

    /// Takes in a fetch made here that ended.
    pub fn fetched(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
        cx: &mut Context<Self>,
    ) {
        let Some(asked) = &mut self.asked else {
            return;
        };
        if fetch == asked.manifest {
            asked.manifest_came = Some(result);
        } else if fetch == asked.signature {
            asked.signature_came = Some(result);
        } else {
            return;
        }
        let (Some(manifest), Some(signature)) = (&asked.manifest_came, &asked.signature_came)
        else {
            return;
        };
        self.status = match (manifest, signature) {
            (Ok(manifest), Ok(signature)) => match Release::read(manifest, signature, &RELEASE_KEY)
            {
                Ok(release) => self.follow(release),
                Err(refused) => {
                    log::warn!("the newest release was not followed: {refused}");
                    Status::Untrusted
                }
            },
            (Err(error), _) | (_, Err(error)) => {
                log::info!("the releases were not reached: {error}");
                Status::Unreachable
            }
        };
        self.asked = None;
        cx.notify();
    }

    /// What follows from the newest release: a package to fetch, or
    /// nothing to do.
    fn follow(&mut self, release: Release) -> Status {
        let running = Version::current();
        let version = release.version;
        if version <= running {
            return Status::UpToDate;
        }
        if self.updates.ready(running) == Some(version) {
            return Status::Ready(version);
        }
        if let Some((failed, reason)) = self.updates.failed()
            && failed == version
        {
            return Status::Failed { version, reason };
        }
        let Some(package) = Platform::here().and_then(|platform| release.package_for(platform))
        else {
            log::info!("Navi {version} has nothing for this system");
            return Status::UpToDate;
        };
        let file = match self.updates.archive(version) {
            Ok(file) => file,
            Err(error) => {
                return Status::Failed {
                    version,
                    reason: format!("no room to keep it: {error}"),
                };
            }
        };
        let fetch = self.next_fetch();
        log::info!("fetching Navi {version} from {}", package.url);
        self.engine
            .fetch_into(fetch, &package.url, &file, package.size);
        let size = package.size;
        self.package = Some((fetch, version, package.clone()));
        Status::Fetching {
            version,
            saved: 0,
            size,
        }
    }

    /// Takes in how far the package is.
    pub fn saving(&mut self, fetch: FetchId, saved: u64, cx: &mut Context<Self>) {
        if let Status::Fetching { saved: so_far, .. } = &mut self.status
            && self.package.as_ref().is_some_and(|(id, ..)| *id == fetch)
        {
            *so_far = saved;
            cx.notify();
        }
    }

    /// Takes in the package, whole or not, and gets a whole one ready away
    /// from the thread that draws.
    pub fn saved(
        &mut self,
        fetch: FetchId,
        result: Result<u64, FetchError>,
        cx: &mut Context<Self>,
    ) {
        let Some((_, version, package)) = self.package.take_if(|(id, ..)| *id == fetch) else {
            return;
        };
        match result {
            Ok(size) if size == package.size => {}
            Ok(size) => {
                log::warn!(
                    "the package of Navi {version} came with {size} bytes, not {}",
                    package.size
                );
                self.status = Status::Unreachable;
                self.updates.sweep(Version::current());
                return cx.notify();
            }
            Err(error) => {
                log::info!("the package of Navi {version} did not come: {error}");
                self.status = Status::Unreachable;
                return cx.notify();
            }
        }
        self.status = Status::Unpacking(version);
        let updates = self.updates.clone();
        let unpacked = cx
            .background_executor()
            .spawn(async move { updates.unpack(version, &package.digest) });
        self.unpacking = Some(cx.spawn(async move |updating, cx| {
            let result = unpacked.await;
            // Fails only when the browser is closing.
            let _ = updating.update(cx, |updating, cx| {
                updating.unpacking = None;
                updating.status = match result {
                    Ok(()) => {
                        log::info!("Navi {version} is ready");
                        cx.emit(Readied(version));
                        Status::Ready(version)
                    }
                    Err(reason) => {
                        log::warn!("Navi {version} could not be got ready: {reason}");
                        Status::Failed { version, reason }
                    }
                };
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Starts the installed browser to take the place of this one, which is
    /// quitting, when a version is ready for it to install. Whether one was.
    pub fn start_after_quit(&self) -> bool {
        let (Ok(install), Status::Ready(_)) = (&self.install, &self.status) else {
            return false;
        };
        match install.start(true) {
            Ok(()) => true,
            Err(error) => {
                log::error!("the browser could not be started again: {error}");
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_fetches_are_apart_from_the_others() {
        assert!(Updating::asked(FetchId(FIRST_FETCH + 1)));
        assert!(!Updating::asked(FetchId(1)));
        assert!(!Updating::asked(FetchId(1 << 63)));
    }

    #[test]
    fn what_it_says_of_a_package_on_its_way() {
        let fetching = Status::Fetching {
            version: Version::new(0, 2, 0),
            saved: 50,
            size: 200,
        };
        assert_eq!(fetching.says(), "Fetching Navi 0.2.0: 25%.");
        assert!(!fetching.may_check());
        assert!(Status::UpToDate.may_check());
        assert!(!Status::Ready(Version::new(0, 2, 0)).may_check());
        assert!(!Status::Off.may_check());
    }
}
