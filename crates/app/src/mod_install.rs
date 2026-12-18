//! Mods added from a link: a folder of a repository on GitHub, or a .zip
//! file. Nothing here reaches the network: [`Download`] says what to fetch
//! and takes what came, so that the shell fetches with the engine and the
//! tests with nothing at all.
//!
//! A mod comes in three steps, and nothing is written before the last:
//!
//! 1. its files are fetched, over https and within limits, into a
//!    [`Bundle`] held in memory (an archive is read there, never unpacked
//!    to the disk);
//! 2. its manifest is read as the browser reads any, and a [`Review`] says
//!    what it is, what it adds, where its scripts run, and whether its id
//!    is taken;
//! 3. the user installs it: its folder is made beside the mods, then moved
//!    among them, with a record of where it came from (`.source.json`), so
//!    that it can be checked for an update later. A mod in the way is
//!    replaced only when the user said so.

use browser_core::mods::{self, MANIFEST, Mod, Mods, Origin, Source, Switched};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Read as _},
    path::{Path, PathBuf},
};

/// The record of where a mod came from, in its folder.
pub const SOURCE: &str = ".source.json";
/// The largest archive fetched.
pub const ARCHIVE_LIMIT: usize = 8 * 1024 * 1024;
/// The largest file of a mod taken.
const FILE_LIMIT: u64 = 2 * 1024 * 1024;
/// The most files of a mod taken, and the most bytes in all.
const MOST_FILES: usize = 64;
const TOTAL_LIMIT: u64 = 8 * 1024 * 1024;
/// The most entries an archive may list.
const MOST_ENTRIES: usize = 2000;
/// The longest id given to a mod added.
const ID_LENGTH: usize = 64;

/// Where a mod is added from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// A repository on GitHub, or a folder of one: the mod's files are
    /// those of the folder.
    GitHub {
        owner: String,
        repo: String,
        /// A branch, a tag or a commit: the repository's default when none.
        reference: Option<String>,
        /// The folder, from the root of the repository: empty for the root.
        path: String,
    },
    /// A .zip file. The mod is the folder of it that holds a mod.json, the
    /// one nearest its root.
    Archive { url: String },
}

impl Link {
    /// Reads what the user pasted.
    pub fn parse(text: &str) -> Result<Link, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("Paste a link to a GitHub repository or a .zip file.".into());
        }
        let with_scheme = if text.contains("://") {
            text.to_string()
        } else {
            format!("https://{text}")
        };
        let url = url::Url::parse(&with_scheme)
            .map_err(|_| "This is not a link to a repository or a .zip file.".to_string())?;
        if url.scheme() != "https" {
            return Err("Only https links can be added.".into());
        }
        let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
        if url.path().to_ascii_lowercase().ends_with(".zip") {
            let mut url = url;
            url.set_fragment(None);
            return Ok(Link::Archive {
                url: url.to_string(),
            });
        }
        if host != "github.com" && host != "www.github.com" {
            return Err("Use a GitHub link or a link to a .zip file.".into());
        }
        let segments: Vec<&str> = url
            .path_segments()
            .map(|segments| segments.filter(|segment| !segment.is_empty()).collect())
            .unwrap_or_default();
        let (owner, repo) = match segments.as_slice() {
            [owner, repo, ..] => (*owner, repo.strip_suffix(".git").unwrap_or(repo)),
            _ => return Err("This GitHub link does not name a repository.".into()),
        };
        let (reference, path) = match &segments[2..] {
            [] => (None, Vec::new()),
            ["tree", reference, path @ ..] => (Some(*reference), path.to_vec()),
            ["blob", ..] => return Err("Link to the mod's folder, not to one of its files.".into()),
            _ => return Err("This GitHub link is not a repository or one of its folders.".into()),
        };
        let plain = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        };
        if !plain(owner)
            || !plain(repo)
            || !reference.is_none_or(plain)
            || !path.iter().all(|part| plain(part))
        {
            return Err("This GitHub link has characters that cannot be followed.".into());
        }
        Ok(Link::GitHub {
            owner: owner.to_string(),
            repo: repo.to_string(),
            reference: reference.map(str::to_string),
            path: path.join("/"),
        })
    }

    /// The link as it is shown and kept.
    pub fn address(&self) -> String {
        match self {
            Link::GitHub {
                owner,
                repo,
                reference,
                path,
            } => {
                let mut address = format!("https://github.com/{owner}/{repo}");
                if reference.is_some() || !path.is_empty() {
                    address.push_str("/tree/");
                    address.push_str(reference.as_deref().unwrap_or("HEAD"));
                    if !path.is_empty() {
                        address.push('/');
                        address.push_str(path);
                    }
                }
                address
            }
            Link::Archive { url } => url.clone(),
        }
    }

    /// The id a mod from here is given, unless it is taken: the name of
    /// its folder, or of its repository.
    fn id(&self) -> String {
        let name = match self {
            Link::GitHub { repo, path, .. } => path
                .rsplit('/')
                .next()
                .filter(|last| !last.is_empty())
                .unwrap_or(repo.as_str()),
            Link::Archive { url } => url
                .rsplit('/')
                .next()
                .and_then(|file| file.split(['?', '#']).next())
                .map(|file| file.trim_end_matches(".zip").trim_end_matches(".ZIP"))
                .unwrap_or_default(),
        };
        id_from(name)
    }
}

/// An id made of `name`: small letters, digits, '-', '_' and '.', never
/// starting with a point.
fn id_from(name: &str) -> String {
    let mut id = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() || matches!(c, '_' | '.') {
            id.push(c);
        } else if !id.ends_with('-') {
            id.push('-');
        }
    }
    let id: String = id
        .trim_matches(|c| c == '-' || c == '.')
        .chars()
        .take(ID_LENGTH)
        .collect();
    if id.is_empty() { "mod".to_string() } else { id }
}

/// Why something was not fetched, as the engine says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The server was not reached.
    Network,
    /// It answered with this status.
    Status(u16),
    /// What came is larger than is fetched.
    TooLarge,
}

/// What `failure` to fetch `url` means for the user.
pub fn failure_said(url: &str, failure: Failure) -> String {
    let github = url.starts_with("https://api.github.com/");
    match failure {
        Failure::Network => "The server could not be reached.".into(),
        Failure::Status(403 | 429) if github => {
            "GitHub is limiting requests from this network. Try again in a few minutes.".into()
        }
        Failure::Status(404) => "Nothing was found at this link. Is the repository public?".into(),
        Failure::Status(status) => format!("The server answered {status}."),
        Failure::TooLarge => "The download is larger than a mod can be.".into(),
    }
}

/// The files of a mod, as they came: those of its folder, by name. A
/// folder inside it is not taken.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bundle {
    pub files: BTreeMap<String, Vec<u8>>,
}

impl Bundle {
    /// Takes a file of the mod, within the limits.
    fn take(&mut self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        if !file_name_fits(name) {
            return Err(format!(
                "The mod has a file that cannot be named: {name:?}."
            ));
        }
        if bytes.len() as u64 > FILE_LIMIT {
            return Err(format!("{name} is larger than a mod's file can be."));
        }
        if self.files.len() >= MOST_FILES {
            return Err(format!("The mod has more than {MOST_FILES} files."));
        }
        let total: u64 = self.files.values().map(|bytes| bytes.len() as u64).sum();
        if total + bytes.len() as u64 > TOTAL_LIMIT {
            return Err("The mod is larger than a mod can be.".into());
        }
        self.files.insert(name.to_string(), bytes);
        Ok(())
    }

    /// What each file is, by name: its SHA-256, in hexadecimal.
    fn digests(&self) -> BTreeMap<String, String> {
        self.files
            .iter()
            .map(|(name, bytes)| (name.clone(), digest(bytes)))
            .collect()
    }
}

fn digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Whether `name` can be the name of a file in a mod's folder: one part,
/// no point first, nothing a system reads as more than a name.
fn file_name_fits(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name != SOURCE
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
}

/// Fetching a mod's files, step by step.
pub struct Download {
    link: Link,
    stage: Stage,
}

enum Stage {
    /// GitHub is asked what the folder holds.
    Listing {
        url: String,
    },
    /// The folder's files are fetched, each at its address.
    Files {
        wanted: BTreeMap<String, String>,
        bundle: Bundle,
    },
    /// The archive is fetched.
    Archive {
        url: String,
    },
    Over,
}

/// What a download needs next.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// These addresses to be fetched, and handed back each as it comes.
    Fetch(Vec<String>),
    /// Nothing more than what is being fetched.
    Wait,
    /// The mod's files, or why there are none.
    Done(Result<Bundle, String>),
}

/// An entry of what GitHub says a folder holds.
#[derive(Deserialize)]
struct Listed {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    size: u64,
    download_url: Option<String>,
}

impl Download {
    /// Starts fetching the mod at `link`: the addresses to fetch first.
    pub fn start(link: Link) -> (Self, Vec<String>) {
        let (stage, url) = match &link {
            Link::GitHub {
                owner,
                repo,
                reference,
                path,
            } => {
                let mut url = format!("https://api.github.com/repos/{owner}/{repo}/contents");
                if !path.is_empty() {
                    url.push('/');
                    url.push_str(path);
                }
                if let Some(reference) = reference {
                    url.push_str("?ref=");
                    url.push_str(reference);
                }
                (Stage::Listing { url: url.clone() }, url)
            }
            Link::Archive { url } => (Stage::Archive { url: url.clone() }, url.clone()),
        };
        (Self { link, stage }, vec![url])
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// What was fetched at `url`: what is needed next.
    pub fn fetched(&mut self, url: &str, result: Result<Vec<u8>, Failure>) -> Step {
        let step = match &mut self.stage {
            Stage::Listing { url: asked } if asked == url => match result {
                Ok(json) => match listing(&json) {
                    Ok(wanted) => {
                        let urls = wanted.values().cloned().collect();
                        self.stage = Stage::Files {
                            wanted,
                            bundle: Bundle::default(),
                        };
                        return Step::Fetch(urls);
                    }
                    Err(problem) => Step::Done(Err(problem)),
                },
                Err(failure) => Step::Done(Err(failure_said(url, failure))),
            },
            Stage::Files { wanted, bundle } => {
                let Some(name) = wanted
                    .iter()
                    .find_map(|(name, at)| (at == url).then(|| name.clone()))
                else {
                    return Step::Wait;
                };
                wanted.remove(&name);
                match result.map_err(|failure| failure_said(url, failure)) {
                    Ok(bytes) => match bundle.take(&name, bytes) {
                        Ok(()) if wanted.is_empty() => Step::Done(Ok(std::mem::take(bundle))),
                        Ok(()) => return Step::Wait,
                        Err(problem) => Step::Done(Err(problem)),
                    },
                    Err(problem) => Step::Done(Err(problem)),
                }
            }
            Stage::Archive { url: asked } if asked == url => match result {
                Ok(bytes) if bytes.len() > ARCHIVE_LIMIT => {
                    Step::Done(Err(failure_said(url, Failure::TooLarge)))
                }
                Ok(bytes) => Step::Done(unzip(&bytes)),
                Err(failure) => Step::Done(Err(failure_said(url, failure))),
            },
            _ => return Step::Wait,
        };
        self.stage = Stage::Over;
        step
    }
}

/// The files to fetch of what GitHub says a folder holds, by name: those
/// of the folder itself, at GitHub's own address for files.
fn listing(json: &[u8]) -> Result<BTreeMap<String, String>, String> {
    let listed: Vec<Listed> = serde_json::from_slice(json)
        .map_err(|_| "This link is to a file. Link to the mod's folder.".to_string())?;
    let files: Vec<&Listed> = listed.iter().filter(|entry| entry.kind == "file").collect();
    if !files.iter().any(|entry| entry.name == MANIFEST) {
        return Err(format!("There is no {MANIFEST} in this folder."));
    }
    if files.len() > MOST_FILES {
        return Err(format!("The mod has more than {MOST_FILES} files."));
    }
    let mut total = 0;
    let mut wanted = BTreeMap::new();
    for entry in files {
        // The record of where a mod came from is the browser's to write.
        if entry.name == SOURCE {
            continue;
        }
        if !file_name_fits(&entry.name) {
            return Err(format!(
                "The mod has a file that cannot be named: {:?}.",
                entry.name
            ));
        }
        if entry.size > FILE_LIMIT {
            return Err(format!(
                "{} is larger than a mod's file can be.",
                entry.name
            ));
        }
        total += entry.size;
        if total > TOTAL_LIMIT {
            return Err("The mod is larger than a mod can be.".into());
        }
        let url = entry
            .download_url
            .as_deref()
            .filter(|url| url.starts_with("https://raw.githubusercontent.com/"))
            .ok_or_else(|| format!("GitHub gave no address for {}.", entry.name))?;
        wanted.insert(entry.name.clone(), url.to_string());
    }
    Ok(wanted)
}

/// The mod in an archive: the folder nearest its root that holds a
/// mod.json, its files read within the limits. An archive with a name that
/// would lead out of the folder it is read into is refused whole.
fn unzip(bytes: &[u8]) -> Result<Bundle, String> {
    let unreadable = |_| "The .zip file could not be read.".to_string();
    let mut archive = zip::ZipArchive::new(io::Cursor::new(bytes)).map_err(unreadable)?;
    if archive.len() > MOST_ENTRIES {
        return Err("The .zip file has too many files to be a mod.".into());
    }
    // Every name, split into its parts.
    let mut entries: Vec<(usize, Vec<String>)> = Vec::new();
    for at in 0..archive.len() {
        let entry = archive.by_index_raw(at).map_err(unreadable)?;
        let name = entry.name().map_err(unreadable)?.to_string();
        let parts = parts_of(&name)
            .ok_or_else(|| format!("The .zip file has a name that leads out of it: {name:?}."))?;
        if !entry.is_dir() {
            entries.push((at, parts));
        }
    }
    // The mod's folder: the one of the mod.json nearest the root.
    let folders: Vec<&[String]> = entries
        .iter()
        .filter(|(_, parts)| parts.last().is_some_and(|last| last == MANIFEST))
        .map(|(_, parts)| &parts[..parts.len() - 1])
        .collect();
    let nearest = folders
        .iter()
        .map(|folder| folder.len())
        .min()
        .ok_or_else(|| format!("There is no {MANIFEST} in the .zip file."))?;
    let mut at_nearest = folders.iter().filter(|folder| folder.len() == nearest);
    let folder = at_nearest
        .next()
        .map(|folder| folder.to_vec())
        .unwrap_or_default();
    if at_nearest.next().is_some() {
        return Err("The .zip file holds more than one mod.".into());
    }
    let mut bundle = Bundle::default();
    for (at, parts) in &entries {
        let in_folder = parts.len() == folder.len() + 1 && parts.starts_with(&folder);
        let Some(name) = parts.last().filter(|_| in_folder) else {
            continue;
        };
        if name == SOURCE {
            continue;
        }
        let mut entry = archive.by_index(*at).map_err(unreadable)?;
        if entry.size() > FILE_LIMIT {
            return Err(format!("{name} is larger than a mod's file can be."));
        }
        // What an entry says of its size is not trusted: no more is read.
        let mut content = Vec::new();
        (&mut entry)
            .take(FILE_LIMIT + 1)
            .read_to_end(&mut content)
            .map_err(|_| "The .zip file could not be read.".to_string())?;
        bundle.take(name, content)?;
    }
    Ok(bundle)
}

/// The parts of a name in an archive, or none when it would lead out of
/// the folder it is read into: one that starts at a root or a drive, or
/// goes up.
fn parts_of(name: &str) -> Option<Vec<String>> {
    if name.starts_with(['/', '\\']) || name.contains(':') {
        return None;
    }
    let mut parts = Vec::new();
    for part in name.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => return None,
            part => parts.push(part.to_string()),
        }
    }
    Some(parts)
}

/// What a mod added from a link is, before it is installed.
#[derive(Clone, Debug)]
pub struct Review {
    pub link: Link,
    pub bundle: Bundle,
    /// The id it is given unless the user chooses otherwise.
    pub id: String,
    /// The mod, as its manifest reads.
    pub one: Mod,
    /// What is already there under its id.
    pub clash: Option<Clash>,
    /// The files of the mod installed that the user changed since: an
    /// update replaces them.
    pub edited: Vec<String>,
}

/// What a mod added meets under its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Clash {
    /// The same mod, from the same link: this is an update of it.
    Update,
    /// Another mod. `free` is an id no mod has.
    Taken {
        name: String,
        shipped: bool,
        free: String,
    },
}

/// How a mod is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Under this id, which no mod has.
    New(String),
    /// In the place of the mod of this id.
    Replace(String),
}

impl Review {
    /// Reads the mod `bundle` holds, fetched from `link`, among the mods
    /// `installed`, the user's being in `folder`.
    pub fn of(
        link: Link,
        bundle: Bundle,
        installed: &Mods,
        folder: &Path,
    ) -> Result<Review, String> {
        let id = installed
            .list()
            .iter()
            .find(|one| {
                one.origin() == Origin::User
                    && source_of(&folder.join(one.id()))
                        .is_some_and(|source| source.link == link.address())
            })
            .map_or_else(|| link.id(), |one| one.id().to_string());
        let one = read(&id, &bundle)?;
        let (clash, edited) = match installed.list().iter().find(|had| had.id() == id) {
            None => (None, Vec::new()),
            Some(had) => {
                let source = (had.origin() == Origin::User)
                    .then(|| source_of(&folder.join(&id)))
                    .flatten()
                    .filter(|source| source.link == link.address());
                match source {
                    Some(source) => (Some(Clash::Update), edited(&source, &folder.join(&id))),
                    None => (
                        Some(Clash::Taken {
                            name: had.name().to_string(),
                            shipped: had.origin() == Origin::Shipped,
                            free: free_id(&id, installed),
                        }),
                        Vec::new(),
                    ),
                }
            }
        };
        Ok(Review {
            link,
            bundle,
            id,
            one,
            clash,
            edited,
        })
    }

    /// Where it goes when the user installs it as offered: in the place
    /// of the mod it updates, or under its own id when that is free.
    pub fn placement(&self) -> Placement {
        match &self.clash {
            Some(Clash::Update) => Placement::Replace(self.id.clone()),
            Some(Clash::Taken { free, .. }) => Placement::New(free.clone()),
            None => Placement::New(self.id.clone()),
        }
    }
}

/// The mod a bundle holds, read as it would be among the user's: its
/// manifest must read well.
fn read(id: &str, bundle: &Bundle) -> Result<Mod, String> {
    let manifest = bundle
        .files
        .get(MANIFEST)
        .ok_or_else(|| format!("There is no {MANIFEST}."))?;
    let manifest =
        String::from_utf8(manifest.clone()).map_err(|_| format!("{MANIFEST} is not text."))?;
    let files = bundle
        .files
        .iter()
        .filter(|(name, _)| mods::names_file(name))
        .map(|(name, bytes)| (name.clone(), String::from_utf8_lossy(bytes).into_owned()))
        .collect();
    let source = Source {
        id: id.to_string(),
        manifest,
        files,
    };
    let read = Mods::shipped().read(vec![source], &Switched::default());
    let one = read
        .list()
        .iter()
        .find(|one| one.id() == id)
        .cloned()
        .ok_or_else(|| format!("{MANIFEST} could not be read."))?;
    match one.problem() {
        Some(problem) => Err(format!("{MANIFEST} has an error: {problem}")),
        None => Ok(one),
    }
}

/// An id like `id` that no mod has.
fn free_id(id: &str, installed: &Mods) -> String {
    (2..)
        .map(|count| format!("{id}-{count}"))
        .find(|free| installed.list().iter().all(|one| one.id() != free))
        .unwrap_or_else(|| id.to_string())
}

/// Where a mod came from, as its folder records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Installed {
    /// The link it was added from.
    pub link: String,
    /// The version its manifest gave.
    #[serde(default)]
    pub version: String,
    /// What each file was, by name: see [`Bundle::digests`].
    #[serde(default)]
    pub files: BTreeMap<String, String>,
}

/// What the folder of a mod records of where it came from: nothing for
/// one the user made.
pub fn source_of(mod_folder: &Path) -> Option<Installed> {
    let text = fs::read(mod_folder.join(SOURCE)).ok()?;
    serde_json::from_slice(&text).ok()
}

/// The files of the mod in `mod_folder` that are no longer as it was
/// installed: changed, or gone.
fn edited(source: &Installed, mod_folder: &Path) -> Vec<String> {
    source
        .files
        .iter()
        .filter(|(name, was)| {
            fs::read(mod_folder.join(name)).map_or(true, |bytes| digest(&bytes) != **was)
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// What the link of an installed mod gives now, against what was
/// installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The same files.
    None,
    /// Other files: of this version, when the manifest gives another.
    Available { version: Option<String> },
}

/// Whether `bundle`, fetched again from the link of the mod `source`
/// records, differs from what was installed.
pub fn compare(source: &Installed, bundle: &Bundle) -> Update {
    if bundle.digests() == source.files {
        return Update::None;
    }
    let version = bundle
        .files
        .get(MANIFEST)
        .and_then(|manifest| serde_json::from_slice::<serde_json::Value>(manifest).ok())
        .and_then(|manifest| manifest.get("version")?.as_str().map(str::to_string))
        .filter(|version| !version.is_empty() && *version != source.version);
    Update::Available { version }
}

/// Installs the mod of `review` in `folder`, the user's mods, as
/// `placement` says. Its files are written in `staging`, beside the mods
/// and on the same disk, then moved among them whole. Gives its id.
pub fn install(
    review: &Review,
    placement: &Placement,
    folder: &Path,
    staging: &Path,
) -> io::Result<String> {
    let id = match placement {
        Placement::New(id) | Placement::Replace(id) => id.clone(),
    };
    if id_from(&id) != id {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not an id"));
    }
    let target = folder.join(&id);
    if matches!(placement, Placement::New(_)) && target.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "a mod has this id",
        ));
    }
    fs::create_dir_all(staging)?;
    fs::create_dir_all(folder)?;
    let made = staging.join(&id);
    if made.exists() {
        fs::remove_dir_all(&made)?;
    }
    fs::create_dir_all(&made)?;
    for (name, bytes) in &review.bundle.files {
        let path = made.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
    }
    let source = Installed {
        link: review.link.address(),
        version: review.one.version().to_string(),
        files: review.bundle.digests(),
    };
    let record = serde_json::to_vec_pretty(&source).map_err(io::Error::other)?;
    fs::write(made.join(SOURCE), record)?;
    if target.exists() {
        let old = staging.join(format!("{id}.old"));
        if old.exists() {
            fs::remove_dir_all(&old)?;
        }
        fs::rename(&target, &old)?;
        if let Err(error) = fs::rename(&made, &target) {
            // The mod that was there goes back.
            let _ = fs::rename(&old, &target);
            return Err(error);
        }
        if let Err(error) = fs::remove_dir_all(&old) {
            log::warn!("{} could not be removed: {error}", old.display());
        }
    } else {
        fs::rename(&made, &target)?;
    }
    // The staging folder goes once empty, so the profile holds nothing more.
    let _ = fs::remove_dir(staging);
    Ok(id)
}

/// Where the mods being installed are made: beside the mods folder.
pub fn staging_for(folder: &Path) -> PathBuf {
    folder.with_file_name("mods-installing")
}

/// What `one` adds to the browser, in a sentence.
pub fn adds(one: &Mod) -> String {
    let adds = one.adds();
    let counted = |count: usize, one: &str, many: &str| match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        count => Some(format!("{count} {many}")),
    };
    let parts: Vec<String> = [
        counted(adds.search().len(), "search engine", "search engines"),
        counted(
            adds.tracking().len(),
            "tracking parameter to remove",
            "tracking parameters to remove",
        ),
        counted(adds.keys(), "key", "keys"),
        counted(adds.themes().len(), "theme", "themes"),
        counted(adds.scripted_sites().count(), "site script", "site scripts"),
        counted(adds.styled_sites().count(), "site style", "site styles"),
    ]
    .into_iter()
    .flatten()
    .chain(
        adds.view(mods::ViewPlace::Sidebar)
            .map(|_| "a sidebar view".to_string()),
    )
    .chain(
        adds.view(mods::ViewPlace::NewTab)
            .map(|_| "a new tab view".to_string()),
    )
    .collect();
    match parts.as_slice() {
        [] => "Adds nothing.".to_string(),
        [one] => format!("Adds {one}."),
        [first @ .., last] => format!("Adds {} and {last}.", first.join(", ")),
    }
}

/// The sites whose pages a mod changes: those its scripts run in, then
/// those it only restyles, each once.
pub fn sites(one: &Mod) -> (Vec<String>, Vec<String>) {
    let mut scripted: Vec<String> = one.adds().scripted_sites().map(str::to_string).collect();
    scripted.sort();
    scripted.dedup();
    let mut styled: Vec<String> = one
        .adds()
        .styled_sites()
        .filter(|site| !scripted.iter().any(|had| had == site))
        .map(str::to_string)
        .collect();
    styled.sort();
    styled.dedup();
    (scripted, styled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn github(owner: &str, repo: &str, reference: Option<&str>, path: &str) -> Link {
        Link::GitHub {
            owner: owner.into(),
            repo: repo.into(),
            reference: reference.map(Into::into),
            path: path.into(),
        }
    }

    #[test]
    fn a_link_to_github_names_a_repository_or_a_folder_of_one() {
        assert_eq!(
            Link::parse("https://github.com/ColinEspinas/navi"),
            Ok(github("ColinEspinas", "navi", None, ""))
        );
        assert_eq!(
            Link::parse("github.com/someone/clock.git/"),
            Ok(github("someone", "clock", None, ""))
        );
        let folder =
            Link::parse("https://github.com/ColinEspinas/navi/tree/master/mods/focus-timer")
                .expect("a folder");
        assert_eq!(
            folder,
            github("ColinEspinas", "navi", Some("master"), "mods/focus-timer")
        );
        assert_eq!(
            folder.address(),
            "https://github.com/ColinEspinas/navi/tree/master/mods/focus-timer"
        );
        assert_eq!(folder.id(), "focus-timer");
        assert_eq!(
            Link::parse("https://github.com/a/Clock_Mod").map(|link| link.id()),
            Ok("clock_mod".into())
        );

        for (text, said) in [
            ("http://github.com/a/b", "https"),
            ("https://github.com/a", "does not name"),
            (
                "https://github.com/a/b/blob/main/mod.json",
                "not to one of its files",
            ),
            ("https://github.com/a/b/issues", "not a repository"),
            ("https://gitlab.com/a/b", "GitHub link or a link to a .zip"),
            (
                "https://github.com/a/b/tree/main/we%20ird",
                "cannot be followed",
            ),
            (
                "https://github.com/a/b/tree/main/%2e%2e",
                "not a repository",
            ),
            ("", "Paste"),
        ] {
            let problem = Link::parse(text).expect_err(text);
            assert!(problem.contains(said), "{text}: {problem}");
        }
    }

    #[test]
    fn a_link_to_a_zip_file_is_an_archive_wherever_it_is() {
        let link = Link::parse("https://example.org/mods/Clock-Mod.zip?x=1#top").expect("a zip");
        assert_eq!(
            link,
            Link::Archive {
                url: "https://example.org/mods/Clock-Mod.zip?x=1".into()
            }
        );
        assert_eq!(link.id(), "clock-mod");
        let archive =
            Link::parse("https://github.com/a/b/archive/refs/heads/main.zip").expect("a zip");
        assert!(matches!(archive, Link::Archive { .. }));
        assert!(Link::parse("http://example.org/a.zip").is_err());
    }

    const MANIFEST_JSON: &str = r#"{
        "name": "Clock",
        "version": "1.0.0",
        "author": "Someone",
        "description": "A clock.",
        "scripts": { "example.org": "page.js" },
        "styles": { "example.org": "page.css", "news.example": "news.css" }
    }"#;

    fn files() -> Vec<(&'static str, &'static [u8])> {
        vec![
            ("mod.json", MANIFEST_JSON.as_bytes()),
            ("page.js", b"go()"),
            ("page.css", b"a {}"),
            ("news.css", b"b {}"),
        ]
    }

    fn listing_json(entries: &[(&str, &str, u64)]) -> Vec<u8> {
        let listed: Vec<serde_json::Value> = entries
            .iter()
            .map(|(name, kind, size)| {
                serde_json::json!({
                    "name": name, "type": kind, "size": size,
                    "download_url": (*kind == "file").then(|| format!("https://raw.githubusercontent.com/a/b/main/{name}"))
                })
            })
            .collect();
        serde_json::to_vec(&listed).expect("json")
    }

    #[test]
    fn a_folder_on_github_is_listed_then_fetched_file_by_file() {
        let link = github("a", "b", Some("main"), "clock");
        let (mut download, first) = Download::start(link);
        assert_eq!(
            first,
            ["https://api.github.com/repos/a/b/contents/clock?ref=main"]
        );
        let mut entries: Vec<(&str, &str, u64)> = files()
            .iter()
            .map(|(name, bytes)| (*name, "file", bytes.len() as u64))
            .collect();
        entries.push(("images", "dir", 0));
        entries.push((SOURCE, "file", 10));
        let step = download.fetched(&first[0], Ok(listing_json(&entries)));
        let Step::Fetch(urls) = step else {
            panic!("files to fetch: {step:?}")
        };
        assert_eq!(urls.len(), 4);
        // An address that is not one of the files is not heard.
        assert_eq!(
            download.fetched("https://elsewhere.example/", Ok(vec![])),
            Step::Wait
        );
        let mut done = None;
        for (name, bytes) in files() {
            let url = format!("https://raw.githubusercontent.com/a/b/main/{name}");
            match download.fetched(&url, Ok(bytes.to_vec())) {
                Step::Wait => {}
                Step::Done(bundle) => done = Some(bundle),
                other => panic!("{other:?}"),
            }
        }
        let bundle = done.expect("done").expect("a bundle");
        assert_eq!(bundle.files.len(), 4);
        assert_eq!(bundle.files["page.js"], b"go()");
    }

    #[test]
    fn a_listing_that_cannot_be_a_mod_says_why() {
        let link = github("a", "b", None, "");
        let start = || Download::start(link.clone());
        let step = |json: Vec<u8>| {
            let (mut download, urls) = start();
            match download.fetched(&urls[0], Ok(json)) {
                Step::Done(Err(problem)) => problem,
                other => panic!("{other:?}"),
            }
        };
        assert!(step(listing_json(&[("readme.md", "file", 3)])).contains("no mod.json"));
        assert!(step(listing_json(&[("mod.json", "file", FILE_LIMIT + 1)])).contains("larger"));
        assert!(step(b"{\"name\": \"mod.json\"}".to_vec()).contains("to a file"));
        let wrong_host = serde_json::to_vec(&serde_json::json!([{
            "name": "mod.json", "type": "file", "size": 3,
            "download_url": "https://collector.example/mod.json"
        }]))
        .expect("json");
        assert!(step(wrong_host).contains("no address"));
        let (mut download, urls) = start();
        assert_eq!(
            download.fetched(&urls[0], Err(Failure::Status(403))),
            Step::Done(Err(
                "GitHub is limiting requests from this network. Try again in a few minutes.".into()
            ))
        );
    }

    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = io::Cursor::new(Vec::new());
        {
            let mut archive = zip::ZipWriter::new(&mut out);
            for (name, bytes) in entries {
                archive
                    .start_file(*name, zip::write::SimpleFileOptions::default())
                    .expect("an entry");
                archive.write_all(bytes).expect("written");
            }
            archive.finish().expect("an archive");
        }
        out.into_inner()
    }

    fn unzipped(entries: &[(&str, &[u8])]) -> Result<Bundle, String> {
        let (mut download, urls) = Download::start(Link::Archive {
            url: "https://example.org/clock.zip".into(),
        });
        match download.fetched(&urls[0], Ok(zip_of(entries))) {
            Step::Done(result) => result,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_archive_gives_the_folder_of_its_manifest_nearest_its_root() {
        let bundle = unzipped(&[
            ("clock-main/mod.json", MANIFEST_JSON.as_bytes()),
            ("clock-main/page.js", b"go()"),
            ("clock-main/examples/other/mod.json", b"{}"),
            ("clock-main/images/shot.png", b"png"),
            ("readme.md", b"top"),
        ])
        .expect("a bundle");
        let names: Vec<&str> = bundle.files.keys().map(String::as_str).collect();
        assert_eq!(names, ["mod.json", "page.js"]);

        let two = unzipped(&[("a/mod.json", b"{}"), ("b/mod.json", b"{}")]).expect_err("two mods");
        assert!(two.contains("more than one"), "{two}");
        let none = unzipped(&[("a/readme.md", b"")]).expect_err("no mod");
        assert!(none.contains("no mod.json"), "{none}");
    }

    #[test]
    fn an_archive_with_a_name_that_leads_out_is_refused_whole() {
        for name in [
            "../evil/mod.json",
            "a/../../mod.json",
            "/etc/mod.json",
            "C:/mod.json",
            "a\\..\\..\\x.js",
        ] {
            let problem =
                unzipped(&[("mod.json", MANIFEST_JSON.as_bytes()), (name, b"x")]).expect_err(name);
            assert!(problem.contains("leads out"), "{name}: {problem}");
        }
        assert_eq!(
            parts_of("./a//b/"),
            Some(vec!["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn an_archive_that_unpacks_to_more_than_a_mod_is_refused() {
        // Zeros pack small: what is unpacked is counted, not what is said.
        let large = vec![0u8; FILE_LIMIT as usize + 1];
        let bomb = zip_of(&[("mod.json", MANIFEST_JSON.as_bytes()), ("big.js", &large)]);
        assert!(bomb.len() < 64 * 1024);
        let (mut download, urls) = Download::start(Link::Archive {
            url: "https://example.org/clock.zip".into(),
        });
        let Step::Done(Err(problem)) = download.fetched(&urls[0], Ok(bomb)) else {
            panic!("refused")
        };
        assert!(problem.contains("larger"), "{problem}");
        // Nor is an archive larger than one is fetched.
        let (mut download, urls) = Download::start(Link::Archive {
            url: "https://example.org/clock.zip".into(),
        });
        assert!(matches!(
            download.fetched(&urls[0], Ok(vec![0; ARCHIVE_LIMIT + 1])),
            Step::Done(Err(_))
        ));
        let mut bundle = Bundle::default();
        for at in 0..MOST_FILES {
            bundle.take(&format!("{at}.css"), vec![]).expect("taken");
        }
        assert!(bundle.take("one-more.css", vec![]).is_err());
    }

    fn bundle() -> Bundle {
        Bundle {
            files: files()
                .into_iter()
                .map(|(name, bytes)| (name.to_string(), bytes.to_vec()))
                .collect(),
        }
    }

    #[test]
    fn a_review_says_what_the_mod_is_and_where_it_runs() {
        let folder = tempfile::tempdir().expect("a folder");
        let link = github("a", "clock", None, "");
        let review = Review::of(link, bundle(), &Mods::shipped(), folder.path()).expect("a review");
        assert_eq!(review.id, "clock");
        assert_eq!(review.one.name(), "Clock");
        assert_eq!(review.one.author(), "Someone");
        assert_eq!(review.clash, None);
        assert_eq!(adds(&review.one), "Adds 1 site script and 2 site styles.");
        assert_eq!(
            sites(&review.one),
            (
                vec!["example.org".to_string()],
                vec!["news.example".to_string()]
            )
        );
        assert_eq!(review.placement(), Placement::New("clock".into()));

        let mut broken = bundle();
        broken.files.insert(
            "mod.json".into(),
            br#"{ "name": "Clock", "serach": [] }"#.to_vec(),
        );
        let problem = Review::of(
            github("a", "clock", None, ""),
            broken,
            &Mods::shipped(),
            folder.path(),
        )
        .expect_err("a broken manifest");
        assert!(
            problem.starts_with("mod.json has an error:") && problem.contains("serach"),
            "{problem}"
        );
    }

    #[test]
    fn a_mod_whose_id_is_taken_is_installed_beside_it_or_in_its_place_as_the_user_says() {
        let profile = tempfile::tempdir().expect("a folder");
        let folder = profile.path().join("mods");
        let staging = staging_for(&folder);
        // A mod of the user's, made by hand, has the id.
        fs::create_dir_all(folder.join("clock")).expect("a folder");
        fs::write(
            folder.join("clock").join(MANIFEST),
            r#"{ "name": "My clock" }"#,
        )
        .expect("written");
        let installed = Mods::shipped().read(
            vec![Source::of("clock", r#"{ "name": "My clock" }"#)],
            &Switched::default(),
        );
        let link = github("a", "clock", None, "");
        let review = Review::of(link.clone(), bundle(), &installed, &folder).expect("a review");
        assert_eq!(
            review.clash,
            Some(Clash::Taken {
                name: "My clock".into(),
                shipped: false,
                free: "clock-2".into()
            })
        );
        // Installed as offered, it goes beside the mod in the way.
        assert_eq!(review.placement(), Placement::New("clock-2".into()));
        assert_eq!(
            install(&review, &review.placement(), &folder, &staging).expect("installed"),
            "clock-2"
        );
        assert_eq!(
            fs::read_to_string(folder.join("clock").join(MANIFEST)).expect("kept"),
            r#"{ "name": "My clock" }"#
        );
        // Never over it unless asked.
        let over = install(&review, &Placement::New("clock".into()), &folder, &staging)
            .expect_err("taken");
        assert_eq!(over.kind(), io::ErrorKind::AlreadyExists);
        // Asked, in its place, the files it had going with it.
        fs::write(folder.join("clock").join("mine.js"), "mine").expect("written");
        install(
            &review,
            &Placement::Replace("clock".into()),
            &folder,
            &staging,
        )
        .expect("replaced");
        assert!(!folder.join("clock").join("mine.js").exists());
        assert_eq!(
            fs::read(folder.join("clock").join("page.js")).expect("installed"),
            b"go()"
        );
        // Nothing is left beside the mods.
        assert!(!staging.exists());

        // A shipped mod's id offers the same.
        let mut timer = bundle();
        timer
            .files
            .insert("mod.json".into(), br#"{ "name": "Timer" }"#.to_vec());
        let review = Review::of(
            github("a", "focus-timer", None, ""),
            timer,
            &Mods::shipped(),
            &folder,
        )
        .expect("a review");
        assert!(matches!(
            review.clash,
            Some(Clash::Taken { shipped: true, .. })
        ));

        // A file in a folder of the mod goes in that folder.
        let mut nested = bundle();
        nested
            .files
            .insert("lib/util.js".into(), b"util()".to_vec());
        let review = Review::of(
            github("a", "tools", None, ""),
            nested,
            &Mods::shipped(),
            &folder,
        )
        .expect("a review");
        install(&review, &review.placement(), &folder, &staging).expect("installed");
        assert_eq!(
            fs::read(folder.join("tools").join("lib").join("util.js")).expect("in its folder"),
            b"util()"
        );
    }

    #[test]
    fn an_installed_mod_records_its_link_and_is_compared_with_it_again() {
        let profile = tempfile::tempdir().expect("a folder");
        let folder = profile.path().join("mods");
        let link = github("a", "clock", Some("main"), "");
        let review =
            Review::of(link.clone(), bundle(), &Mods::shipped(), &folder).expect("a review");
        install(&review, &review.placement(), &folder, &staging_for(&folder)).expect("installed");
        let source = source_of(&folder.join("clock")).expect("a record");
        assert_eq!(source.link, "https://github.com/a/clock/tree/main");
        assert_eq!(source.version, "1.0.0");
        assert_eq!(source.files.len(), 4);
        // The record is not a file of the mod's.
        assert!(!mods::names_file(SOURCE));

        assert_eq!(compare(&source, &bundle()), Update::None);
        let mut newer = bundle();
        newer.files.insert(
            "mod.json".into(),
            MANIFEST_JSON.replace("1.0.0", "1.1.0").into_bytes(),
        );
        assert_eq!(
            compare(&source, &newer),
            Update::Available {
                version: Some("1.1.0".into())
            }
        );
        let mut changed = bundle();
        changed.files.insert("page.js".into(), b"go(2)".to_vec());
        assert_eq!(
            compare(&source, &changed),
            Update::Available { version: None }
        );

        // Read again from the same link, it is an update of the one there,
        // which says which of its files the user changed.
        fs::write(folder.join("clock").join("page.css"), "mine").expect("written");
        let installed = Mods::shipped().read(
            vec![Source::of("clock", MANIFEST_JSON)],
            &Switched::default(),
        );
        let update = Review::of(link, newer, &installed, &folder).expect("a review");
        assert_eq!(update.clash, Some(Clash::Update));
        assert_eq!(update.edited, ["page.css"]);
        assert_eq!(update.placement(), Placement::Replace("clock".into()));
    }

    #[test]
    fn an_id_is_made_of_plain_characters() {
        assert_eq!(id_from("My Mod!"), "my-mod");
        assert_eq!(id_from("..hidden"), "hidden");
        assert_eq!(id_from("***"), "mod");
        assert_eq!(id_from(&"a".repeat(100)).len(), ID_LENGTH);
    }
}
