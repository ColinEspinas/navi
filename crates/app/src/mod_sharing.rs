//! What the browser fetches for the mods the user adds from a link, checks
//! for an update, or finds in the gallery: one for every window, which the
//! Mods pages show.
//!
//! The steps themselves are [`mod_install`]'s and [`mod_gallery`]'s; this
//! fetches what they ask for with the engine and keeps where each stands.
//! Nothing is fetched but on the user's word: a link they added, a check
//! they asked for, the gallery they opened.

use crate::{
    mod_gallery::{self, Gallery, Listing},
    mod_install::{self, Bundle, Download, Failure, Link, Placement, Review, Step, Update},
};
use browser_core::mods::Mods;
use engine::{Engine, FetchError, FetchId};
use gpui::{Context, Image, ImageFormat};
use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::Instant,
};

/// The fetches made here are numbered in this range, which the others'
/// do not meet: the blocker's start at one, the updater's at 2^62, the
/// command bar's at 2^63.
const FIRST_FETCH: u64 = (1 << 62) + (1 << 41);
const LAST_FETCH: u64 = FIRST_FETCH + (1 << 40);

/// Where adding a mod from a link stands.
#[derive(Clone, Default)]
pub enum Adding {
    #[default]
    Idle,
    /// Its files are being fetched.
    Fetching,
    /// It could not be, for this reason.
    Failed(String),
    /// Its files came, and the user reads what it is.
    Reviewing(Box<Review>),
    /// The mod of this name was installed, or updated.
    Installed { name: String, updated: bool },
}

/// Where a check for an update of an installed mod stands.
pub enum Check {
    Checking,
    /// Its link gives what is installed.
    Current,
    /// Its link gives other files: of this version, when its manifest
    /// says another.
    Available {
        version: Option<String>,
        link: Link,
        bundle: Bundle,
    },
    Failed(String),
}

/// A mod's picture in the gallery.
pub enum Preview {
    Loading,
    Shown(Arc<Image>),
    /// Its repository has none, or none that can be shown.
    Missing,
}

/// What a fetch was for.
enum Purpose {
    Add,
    /// A check of the mod of this id.
    Check(String),
    Gallery,
    /// The picture of the mod of the gallery of this full name.
    Preview(String),
}

pub struct ModSharing {
    engine: Rc<Engine>,
    /// The user's mods.
    folder: PathBuf,
    last_fetch: u64,
    /// What each fetch under way is for, and its address.
    fetches: HashMap<FetchId, (Purpose, String)>,
    adding: Adding,
    /// The download of the mod being added.
    download: Option<Download>,
    checks: BTreeMap<String, Check>,
    /// The downloads of the checks under way, by the mod's id.
    check_downloads: BTreeMap<String, Download>,
    gallery: Gallery,
    previews: HashMap<String, Preview>,
}

impl ModSharing {
    pub fn new(engine: Rc<Engine>, folder: PathBuf) -> Self {
        Self {
            engine,
            folder,
            last_fetch: FIRST_FETCH,
            fetches: HashMap::new(),
            adding: Adding::Idle,
            download: None,
            checks: BTreeMap::new(),
            check_downloads: BTreeMap::new(),
            gallery: Gallery::default(),
            previews: HashMap::new(),
        }
    }

    /// Whether `fetch` is one made here.
    pub fn asked(fetch: FetchId) -> bool {
        (FIRST_FETCH..LAST_FETCH).contains(&fetch.0)
    }

    pub fn adding(&self) -> &Adding {
        &self.adding
    }

    /// Where the check for an update of the mod `id` stands, once asked.
    pub fn check(&self, id: &str) -> Option<&Check> {
        self.checks.get(id)
    }

    pub fn gallery(&self) -> &Gallery {
        &self.gallery
    }

    pub fn preview(&self, full_name: &str) -> Option<&Preview> {
        self.previews.get(full_name)
    }

    fn fetch(&mut self, purpose: Purpose, url: String) {
        self.last_fetch += 1;
        let fetch = FetchId(self.last_fetch);
        log::info!("fetching {url} for the mods");
        self.engine.fetch(fetch, &url);
        self.fetches.insert(fetch, (purpose, url));
    }

    /// Adds the mod at the link the user pasted: its files are fetched,
    /// then shown for review.
    pub fn add(&mut self, text: &str, cx: &mut Context<Self>) {
        match Link::parse(text) {
            Ok(link) => self.add_link(link, cx),
            Err(problem) => {
                self.adding = Adding::Failed(problem);
                cx.notify();
            }
        }
    }

    /// Adds the mod at `link`.
    pub fn add_link(&mut self, link: Link, cx: &mut Context<Self>) {
        // What was asked before is not heard any more.
        self.fetches
            .retain(|_, (purpose, _)| !matches!(purpose, Purpose::Add));
        let (download, urls) = Download::start(link);
        self.download = Some(download);
        for url in urls {
            self.fetch(Purpose::Add, url);
        }
        self.adding = Adding::Fetching;
        cx.notify();
    }

    /// The user turned away from the mod being added.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        self.fetches
            .retain(|_, (purpose, _)| !matches!(purpose, Purpose::Add));
        self.download = None;
        self.adding = Adding::Idle;
        cx.notify();
    }

    /// Installs the mod under review as `placement` says. Gives its id, or
    /// why it could not be installed.
    pub fn install(
        &mut self,
        placement: &Placement,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let Adding::Reviewing(review) = &self.adding else {
            return Err("There is no mod to install.".into());
        };
        let staging = mod_install::staging_for(&self.folder);
        match mod_install::install(review, placement, &self.folder, &staging) {
            Ok(id) => {
                log::info!("mod {id} installed from {}", review.link.address());
                self.adding = Adding::Installed {
                    name: review.one.name().to_string(),
                    updated: matches!(review.clash, Some(mod_install::Clash::Update)),
                };
                self.checks.remove(&id);
                cx.notify();
                Ok(id)
            }
            Err(error) => {
                log::error!("a mod could not be installed: {error}");
                let said = if error.kind() == std::io::ErrorKind::AlreadyExists {
                    "A mod with this id was added meanwhile. Add the link again.".to_string()
                } else {
                    format!("The mod could not be installed: {error}.")
                };
                self.adding = Adding::Failed(said.clone());
                cx.notify();
                Err(said)
            }
        }
    }

    /// Fetches again the link of the installed mod `id`, to compare.
    pub fn check_for_update(&mut self, id: &str, cx: &mut Context<Self>) {
        let source = mod_install::source_of(&self.folder.join(id));
        let Some(link) = source.and_then(|source| Link::parse(&source.link).ok()) else {
            self.checks.insert(
                id.to_string(),
                Check::Failed("Its link cannot be read.".into()),
            );
            cx.notify();
            return;
        };
        let (download, urls) = Download::start(link);
        self.check_downloads.insert(id.to_string(), download);
        for url in urls {
            self.fetch(Purpose::Check(id.to_string()), url);
        }
        self.checks.insert(id.to_string(), Check::Checking);
        cx.notify();
    }

    /// Shows the update found for the mod `id` for review, as a mod added.
    pub fn review_update(&mut self, id: &str, mods: &Mods, cx: &mut Context<Self>) {
        let Some(Check::Available { link, bundle, .. }) = self.checks.get(id) else {
            return;
        };
        self.adding = match Review::of(link.clone(), bundle.clone(), mods, &self.folder) {
            Ok(review) => Adding::Reviewing(Box::new(review)),
            Err(problem) => Adding::Failed(problem),
        };
        cx.notify();
    }

    /// The gallery is shown: GitHub is asked, unless it answered a moment
    /// ago, and the pictures of its mods are fetched.
    pub fn open_gallery(&mut self, again: bool, cx: &mut Context<Self>) {
        if again || self.gallery.wants_asking(Instant::now()) {
            self.gallery = Gallery::Loading;
            self.fetch(Purpose::Gallery, mod_gallery::SEARCH.to_string());
            cx.notify();
        }
        self.fetch_previews();
    }

    fn fetch_previews(&mut self) {
        let Gallery::Listed { mods, .. } = &self.gallery else {
            return;
        };
        let wanted: Vec<Listing> = mods
            .iter()
            .filter(|listing| !self.previews.contains_key(&listing.full_name))
            .cloned()
            .collect();
        for listing in wanted {
            self.previews
                .insert(listing.full_name.clone(), Preview::Loading);
            self.fetch(
                Purpose::Preview(listing.full_name.clone()),
                listing.preview(),
            );
        }
    }

    /// Takes in what the engine fetched. `mods` are the mods as they are
    /// now, for a mod that came to be reviewed among them.
    pub fn fetched(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
        mods: &Mods,
        cx: &mut Context<Self>,
    ) {
        let Some((purpose, url)) = self.fetches.remove(&fetch) else {
            return;
        };
        let result = result.map_err(|error| match error {
            FetchError::Status(status) => Failure::Status(status),
            FetchError::TooLarge => Failure::TooLarge,
            FetchError::Network | FetchError::Unwritten => Failure::Network,
        });
        match purpose {
            Purpose::Add => {
                let Some(download) = &mut self.download else {
                    return;
                };
                let step = download.fetched(&url, result);
                let link = download.link().clone();
                match step {
                    Step::Fetch(urls) => {
                        for url in urls {
                            self.fetch(Purpose::Add, url);
                        }
                    }
                    Step::Wait => {}
                    Step::Done(bundle) => {
                        self.download = None;
                        self.fetches
                            .retain(|_, (purpose, _)| !matches!(purpose, Purpose::Add));
                        self.adding = match bundle
                            .and_then(|bundle| Review::of(link, bundle, mods, &self.folder))
                        {
                            Ok(review) => Adding::Reviewing(Box::new(review)),
                            Err(problem) => Adding::Failed(problem),
                        };
                    }
                }
            }
            Purpose::Check(id) => {
                let Some(download) = self.check_downloads.get_mut(&id) else {
                    return;
                };
                let step = download.fetched(&url, result);
                let link = download.link().clone();
                match step {
                    Step::Fetch(urls) => {
                        for url in urls {
                            self.fetch(Purpose::Check(id.clone()), url);
                        }
                    }
                    Step::Wait => {}
                    Step::Done(bundle) => {
                        self.check_downloads.remove(&id);
                        let source = mod_install::source_of(&self.folder.join(&id));
                        let check = match (bundle, source) {
                            (Err(problem), _) => Check::Failed(problem),
                            (Ok(_), None) => Check::Failed("Its link cannot be read.".into()),
                            (Ok(bundle), Some(source)) => {
                                match mod_install::compare(&source, &bundle) {
                                    Update::None => Check::Current,
                                    Update::Available { version } => Check::Available {
                                        version,
                                        link,
                                        bundle,
                                    },
                                }
                            }
                        };
                        self.checks.insert(id, check);
                    }
                }
            }
            Purpose::Gallery => {
                self.gallery.answered(result, Instant::now());
                self.fetch_previews();
            }
            Purpose::Preview(full_name) => {
                let preview = match result {
                    Ok(png) if png.len() <= mod_gallery::PREVIEW_LIMIT && is_png(&png) => {
                        Preview::Shown(Arc::new(Image::from_bytes(ImageFormat::Png, png)))
                    }
                    _ => Preview::Missing,
                };
                self.previews.insert(full_name, preview);
            }
        }
        cx.notify();
    }
}

/// Whether `bytes` start as a PNG file does.
fn is_png(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
}
