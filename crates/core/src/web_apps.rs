//! Installed apps: sites the user installed to open in a window of their
//! own, from the system's menu of programs, as Chrome and Edge install a
//! site's web app.
//!
//! What is kept here is the list, in the profile: each app's name, where it
//! starts, the part of the web it keeps to (its scope), and where its pages
//! keep what sites store. Its icon is a file of the profile, its shortcut the
//! system's; the shell makes both.
//!
//! What a site says of its app is read from its web app manifest
//! ([`Manifest::read`]): its name, where it starts, its scope and its icons,
//! of which [`best_icon`] picks the one to draw the app's icon from.

use crate::{StorageId, space};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use url::Url;

/// How large the app's icon is drawn: what the system shows of a program
/// at its largest.
pub const ICON_SIZE: u32 = 256;

/// The switch an app is started with, followed by its id: `--app <id>`, or
/// `--app=<id>`.
pub const SWITCH: &str = "--app";

/// An installed app: a name drawn at random as it is installed, which its
/// shortcut starts it by. Saved as sixteen hexadecimal digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AppId(u64);

impl AppId {
    /// A name no app had before, as far as chance goes.
    pub fn new() -> Self {
        Self(StorageId::new().as_u64())
    }

    pub fn from_u64(id: u64) -> Self {
        Self(id)
    }

    /// The name it is saved and started under.
    pub fn name(self) -> String {
        format!("{:016x}", self.0)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.trim();
        if name.len() != 16 || !name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u64::from_str_radix(name, 16).ok().map(Self)
    }
}

impl Default for AppId {
    fn default() -> Self {
        Self::new()
    }
}

impl Serialize for AppId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.name())
    }
}

impl<'de> Deserialize<'de> for AppId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        AppId::from_name(&name)
            .ok_or_else(|| serde::de::Error::custom(format!("{name:?} is not the id of an app")))
    }
}

/// One installed app.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct InstalledApp {
    pub id: AppId,
    /// What the user called it as they installed it.
    pub name: String,
    /// Where its window opens.
    pub start_url: String,
    /// The part of the web it keeps to: an address its pages' addresses
    /// start with.
    pub scope: String,
    /// Where its pages keep what sites store, when it is apart from the
    /// profile's: it has sign-ins of its own.
    #[serde(
        default,
        deserialize_with = "space::read_storage",
        skip_serializing_if = "Option::is_none"
    )]
    pub storage: Option<StorageId>,
    /// What the system starts it from, as the browser made it: its
    /// shortcut in the Start menu, its bundle on a Mac. `None` where it
    /// could not be made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
}

impl InstalledApp {
    pub fn site(&self) -> &str {
        crate::address::site_of(&self.start_url)
    }

    /// Whether `url` is in the part of the web the app keeps to.
    pub fn holds(&self, url: &str) -> bool {
        in_scope(&self.scope, url)
    }

    /// Whether a link the user follows to `url` in the app's window opens
    /// in the browser instead: see [`opens_in_browser`].
    pub fn hands_out(&self, url: &str) -> bool {
        opens_in_browser(&self.scope, url)
    }
}

/// The installed apps of the profile, the first installed first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct InstalledApps {
    apps: Vec<InstalledApp>,
}

impl InstalledApps {
    pub fn iter(&self) -> impl Iterator<Item = &InstalledApp> {
        self.apps.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    pub fn len(&self) -> usize {
        self.apps.len()
    }

    pub fn get(&self, id: AppId) -> Option<&InstalledApp> {
        self.apps.iter().find(|app| app.id == id)
    }

    /// Adds `app`, in place of one of the same id.
    pub fn add(&mut self, app: InstalledApp) {
        match self.apps.iter_mut().find(|known| known.id == app.id) {
            Some(known) => *known = app,
            None => self.apps.push(app),
        }
    }

    /// Takes the app away, and gives it back.
    pub fn remove(&mut self, id: AppId) -> Option<InstalledApp> {
        let at = self.apps.iter().position(|app| app.id == id)?;
        Some(self.apps.remove(at))
    }

    /// The storages the apps keep what sites store in, apart from the
    /// profile's.
    pub fn storages(&self) -> impl Iterator<Item = StorageId> + '_ {
        self.apps.iter().filter_map(|app| app.storage)
    }
}

/// Whether a page at `url` can be installed as an app: one of the web, not
/// one the browser draws itself.
pub fn can_be_app(url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
}

/// What a site says of its app, in its web app manifest, as a page that
/// names the manifest is installed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// The name the site gives the app, or the short one: `None` when it
    /// gives none.
    pub name: Option<String>,
    /// Where the app starts, within the origin of the page installed.
    pub start_url: String,
    pub scope: String,
    /// The icons it lists, their addresses whole.
    pub icons: Vec<Icon>,
}

/// An icon a site offers for its app or its pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Icon {
    pub url: String,
    /// Its largest side, in pixels: `None` when it is not said, `Some(u32::MAX)`
    /// for one drawn at any size.
    pub size: Option<u32>,
    /// It is drawn to be cut to any shape, with room around it, and not to
    /// be shown as it is.
    pub maskable_only: bool,
    /// It is a picture the engine may fail to read: neither PNG, SVG, ICO
    /// nor WebP, as its type says.
    pub unusual: bool,
}

/// The manifest as a site writes it: what of it is read.
#[derive(Deserialize, Default)]
#[serde(default)]
struct Written {
    name: Option<serde_json::Value>,
    short_name: Option<serde_json::Value>,
    start_url: Option<serde_json::Value>,
    scope: Option<serde_json::Value>,
    icons: Option<serde_json::Value>,
}

impl Manifest {
    /// Reads `text`, the manifest at `manifest_url`, for the page at
    /// `page_url`, as browsers read it: a start address of another origin
    /// than the page's is the page's own, a scope the start address is not
    /// in is the origin of the start address, and what is not of the right
    /// kind is left out. `None` when the text is no JSON object.
    pub fn read(text: &str, manifest_url: &str, page_url: &str) -> Option<Self> {
        let page = Url::parse(page_url).ok()?;
        let base = Url::parse(manifest_url).unwrap_or_else(|_| page.clone());
        let value: serde_json::Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
        let written: Written = match value {
            serde_json::Value::Object(_) => serde_json::from_value(value).ok()?,
            _ => return None,
        };
        let text_of = |value: &Option<serde_json::Value>| {
            value
                .as_ref()
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let name = text_of(&written.name).or_else(|| text_of(&written.short_name));
        let start = text_of(&written.start_url)
            .and_then(|start| base.join(&start).ok())
            .filter(|start| start.origin() == page.origin())
            .unwrap_or_else(|| without_fragment(&page));
        let start = without_fragment(&start);
        let scope = text_of(&written.scope)
            .and_then(|scope| base.join(&scope).ok())
            .map(|scope| {
                let mut scope = scope;
                scope.set_query(None);
                scope.set_fragment(None);
                scope
            })
            .filter(|scope| in_scope(scope.as_str(), start.as_str()))
            .map(|scope| scope.to_string())
            .unwrap_or_else(|| origin_scope(&start));
        let icons = match &written.icons {
            Some(serde_json::Value::Array(icons)) => icons
                .iter()
                .filter_map(|icon| read_icon(icon, &base))
                .collect(),
            _ => Vec::new(),
        };
        Some(Manifest {
            name,
            start_url: start.to_string(),
            scope,
            icons,
        })
    }

    /// What the app of a page without a manifest is: it starts on the page,
    /// and keeps to its origin.
    pub fn of_page(page_url: &str) -> Option<Self> {
        let page = Url::parse(page_url).ok()?;
        let start = without_fragment(&page);
        Some(Manifest {
            name: None,
            scope: origin_scope(&start),
            start_url: start.to_string(),
            icons: Vec::new(),
        })
    }
}

fn without_fragment(url: &Url) -> Url {
    let mut url = url.clone();
    url.set_fragment(None);
    url
}

/// The scope of an app that keeps to the origin of `start`.
fn origin_scope(start: &Url) -> String {
    format!("{}/", start.origin().ascii_serialization())
}

/// One icon of a manifest, or `None` when it names no picture.
fn read_icon(icon: &serde_json::Value, base: &Url) -> Option<Icon> {
    let field = |name: &str| icon.get(name).and_then(serde_json::Value::as_str);
    let url = base.join(field("src")?.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https" | "data") {
        return None;
    }
    let purposes: Vec<String> = field("purpose")
        .unwrap_or("any")
        .split_ascii_whitespace()
        .map(str::to_ascii_lowercase)
        .collect();
    // A purpose this reader does not know leaves the icon to no use.
    let known: Vec<&String> = purposes
        .iter()
        .filter(|purpose| matches!(purpose.as_str(), "any" | "maskable" | "monochrome"))
        .collect();
    if !purposes.is_empty() && known.is_empty() {
        return None;
    }
    let any = purposes.is_empty() || known.iter().any(|purpose| *purpose == "any");
    let maskable = known.iter().any(|purpose| *purpose == "maskable");
    // A monochrome icon alone is a silhouette: no app's face.
    if !any && !maskable {
        return None;
    }
    Some(Icon {
        url: url.to_string(),
        size: field("sizes").and_then(largest_size),
        maskable_only: !any,
        unusual: field("type").is_some_and(|kind| !is_usual_picture(kind)),
    })
}

/// The largest side of the sizes a page or a manifest gives an icon, as
/// `"16x16 32x32"` or `"any"`.
pub fn largest_size(sizes: &str) -> Option<u32> {
    sizes
        .split_ascii_whitespace()
        .filter_map(|size| {
            if size.eq_ignore_ascii_case("any") {
                return Some(u32::MAX);
            }
            let (width, height) = size
                .to_ascii_lowercase()
                .split_once('x')
                .map(|(w, h)| (w.parse::<u32>().ok(), h.parse::<u32>().ok()))?;
            Some(width?.max(height?))
        })
        .max()
}

fn is_usual_picture(kind: &str) -> bool {
    matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "image/png"
            | "image/svg+xml"
            | "image/webp"
            | "image/x-icon"
            | "image/vnd.microsoft.icon"
            | "image/jpeg"
            | "image/gif"
            | ""
    )
}

/// The icon to draw an app's from, among `icons`: of those at least
/// [`ICON_SIZE`] wide, or drawn at any size, the smallest, which is drawn
/// at that size with the least lost; else the largest there is, which is
/// drawn larger. An icon meant to show as it is goes before one cut to a
/// shape; one whose size is not said, after any whose size is.
pub fn best_icon(icons: &[Icon]) -> Option<&Icon> {
    let rank = |icon: &Icon| {
        let size = icon.size.unwrap_or(0);
        let large = size >= ICON_SIZE;
        // Large enough: smaller is better. Too small: larger is better.
        let fit = if large { u32::MAX - size } else { size };
        (
            !icon.unusual,
            !icon.maskable_only,
            large,
            icon.size.is_some(),
            fit,
        )
    };
    icons.iter().max_by_key(|icon| rank(icon))
}

/// Whether `url` is within `scope`: of the same origin, its path starting
/// with the scope's.
pub fn in_scope(scope: &str, url: &str) -> bool {
    let (Ok(scope), Ok(url)) = (Url::parse(scope), Url::parse(url)) else {
        return false;
    };
    scope.origin() == url.origin() && url.path().starts_with(scope.path())
}

/// Whether a link the user follows to `url`, from a window of the app that
/// keeps to `scope`, opens in the browser instead: one to another site of
/// the web. A page of the same site out of the scope, as where it signs the
/// user in, stays in the app's window.
pub fn opens_in_browser(scope: &str, url: &str) -> bool {
    let Ok(to) = Url::parse(url) else {
        return false;
    };
    if !matches!(to.scheme(), "http" | "https") || in_scope(scope, url) {
        return false;
    }
    let Ok(scope) = Url::parse(scope) else {
        return true;
    };
    !same_site(scope.host_str().unwrap_or(""), to.host_str().unwrap_or(""))
}

/// Whether two hosts are of one site: the same domain under a public
/// suffix, as `mail.example.com` and `example.com`, or the same host where
/// there is no such domain, as `localhost` or an address by number.
fn same_site(one: &str, other: &str) -> bool {
    let domain = |host: &str| {
        let by_number = host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok();
        (!by_number)
            .then(|| psl::domain_str(host))
            .flatten()
            .filter(|domain| domain.contains('.'))
            .map(str::to_ascii_lowercase)
    };
    match (domain(one), domain(other)) {
        (Some(one), Some(other)) => one == other,
        _ => one.eq_ignore_ascii_case(other),
    }
}

/// The name an app is installed under, as the user sees it first: the
/// manifest's, else the page's title, else its site.
pub fn name_for(manifest: Option<&str>, title: &str, url: &str) -> String {
    let name = manifest
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| title.trim());
    let name = if name.is_empty() {
        crate::address::site_of(url)
    } else {
        name
    };
    // One line, and not more than a menu of programs shows.
    let name: String = name
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(80)
        .collect();
    name.trim().to_string()
}

/// What the file of an app's shortcut is called, without its extension:
/// its name, without what file names may not hold. Never empty, and never
/// one of the names Windows keeps for its devices.
pub fn shortcut_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|character| match character {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => ' ',
            character if character.is_control() => ' ',
            character => character,
        })
        .collect();
    let cleaned = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // Windows drops dots and spaces at the end of a name; a name starting
    // with a dot is hidden elsewhere.
    let cleaned: String = cleaned
        .trim_matches(|character: char| character == '.' || character.is_whitespace())
        .chars()
        .take(64)
        .collect();
    let cleaned = cleaned.trim_end_matches(['.', ' ']).to_string();
    let reserved = {
        let stem = cleaned
            .split('.')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_uppercase();
        matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit())
    };
    match cleaned.as_str() {
        "" => "App".to_string(),
        _ if reserved => format!("{cleaned} app"),
        _ => cleaned,
    }
}

/// What a start of the program asks for: the app to open, if it was
/// started with [`SWITCH`], and the addresses and paths it was given, the
/// switches of the engine left out.
pub fn read_launch(arguments: &[String]) -> (Option<AppId>, Vec<String>) {
    let mut app = None;
    let mut rest = Vec::new();
    let mut arguments = arguments.iter();
    while let Some(argument) = arguments.next() {
        if argument == SWITCH {
            // The id follows, unless another switch does.
            match arguments.next() {
                Some(id) if !id.starts_with("--") => app = app.or(AppId::from_name(id)),
                Some(_) | None => {}
            }
        } else if let Some(id) = argument
            .strip_prefix(SWITCH)
            .and_then(|id| id.strip_prefix('='))
        {
            app = app.or(AppId::from_name(id));
        } else if !argument.starts_with("--") {
            rest.push(argument.clone());
        }
    }
    (app, rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = "https://chat.example.com/rooms/42?tab=1#top";
    const MANIFEST: &str = "https://chat.example.com/static/app.webmanifest";

    fn icon(url: &str, size: Option<u32>) -> Icon {
        Icon {
            url: url.into(),
            size,
            maskable_only: false,
            unusual: false,
        }
    }

    #[test]
    fn a_manifest_gives_the_name_start_scope_and_icons_of_its_app() {
        let text = r#"{
            "name": "  Example Chat ",
            "short_name": "Chat",
            "start_url": "/rooms/?source=app",
            "scope": "/rooms/",
            "icons": [
                { "src": "icons/192.png", "sizes": "192x192", "type": "image/png" },
                { "src": "/icons/512.png", "sizes": "512x512", "purpose": "any maskable" },
                { "src": "/icons/mask.png", "sizes": "1024x1024", "purpose": "maskable" },
                { "src": "/icons/mono.png", "sizes": "512x512", "purpose": "monochrome" },
                { "sizes": "64x64" }
            ]
        }"#;
        let manifest = Manifest::read(text, MANIFEST, PAGE).expect("a manifest");
        assert_eq!(manifest.name.as_deref(), Some("Example Chat"));
        assert_eq!(
            manifest.start_url,
            "https://chat.example.com/rooms/?source=app"
        );
        assert_eq!(manifest.scope, "https://chat.example.com/rooms/");
        let urls: Vec<&str> = manifest
            .icons
            .iter()
            .map(|icon| icon.url.as_str())
            .collect();
        assert_eq!(
            urls,
            [
                "https://chat.example.com/static/icons/192.png",
                "https://chat.example.com/icons/512.png",
                "https://chat.example.com/icons/mask.png",
            ]
        );
        assert!(manifest.icons[2].maskable_only);
        assert_eq!(
            best_icon(&manifest.icons).map(|icon| icon.url.as_str()),
            Some("https://chat.example.com/icons/512.png")
        );
    }

    #[test]
    fn the_short_name_stands_in_and_what_is_missing_comes_from_the_page() {
        let manifest =
            Manifest::read(r#"{ "short_name": "Chat" }"#, MANIFEST, PAGE).expect("a manifest");
        assert_eq!(manifest.name.as_deref(), Some("Chat"));
        assert_eq!(
            manifest.start_url,
            "https://chat.example.com/rooms/42?tab=1"
        );
        assert_eq!(manifest.scope, "https://chat.example.com/");
        assert!(manifest.icons.is_empty());
    }

    #[test]
    fn a_start_of_another_origin_or_a_scope_it_is_not_in_is_not_taken() {
        let text = r#"{ "start_url": "https://evil.example/", "scope": "/admin/" }"#;
        let manifest = Manifest::read(text, MANIFEST, PAGE).expect("a manifest");
        assert_eq!(
            manifest.start_url,
            "https://chat.example.com/rooms/42?tab=1"
        );
        assert_eq!(manifest.scope, "https://chat.example.com/");
        // Not an object, or not JSON: no manifest.
        assert_eq!(Manifest::read("[1, 2]", MANIFEST, PAGE), None);
        assert_eq!(Manifest::read("<html>", MANIFEST, PAGE), None);
        // Fields of the wrong kind are left out.
        let manifest =
            Manifest::read(r#"{ "name": 3, "icons": {} }"#, MANIFEST, PAGE).expect("a manifest");
        assert_eq!(manifest.name, None);
    }

    #[test]
    fn the_icon_is_the_smallest_large_enough_else_the_largest() {
        let icons = [
            icon("a", Some(48)),
            icon("b", Some(1024)),
            icon("c", Some(256)),
            icon("d", Some(512)),
        ];
        assert_eq!(best_icon(&icons).map(|icon| icon.url.as_str()), Some("c"));
        let small = [icon("a", Some(48)), icon("b", Some(192)), icon("c", None)];
        assert_eq!(best_icon(&small).map(|icon| icon.url.as_str()), Some("b"));
        // One drawn at any size is large enough, and as good as any.
        let any = [icon("a", Some(192)), icon("svg", Some(u32::MAX))];
        assert_eq!(best_icon(&any).map(|icon| icon.url.as_str()), Some("svg"));
        // A picture shown as it is beats one cut to a shape.
        let mut masked = icon("mask", Some(512));
        masked.maskable_only = true;
        let shapes = [masked, icon("plain", Some(192))];
        assert_eq!(
            best_icon(&shapes).map(|icon| icon.url.as_str()),
            Some("plain")
        );
        assert_eq!(best_icon(&[]), None);
    }

    #[test]
    fn sizes_are_read_as_pages_write_them() {
        assert_eq!(largest_size("16x16 32x32"), Some(32));
        assert_eq!(largest_size("192X192"), Some(192));
        assert_eq!(largest_size("any"), Some(u32::MAX));
        assert_eq!(largest_size("big"), None);
        assert_eq!(largest_size(""), None);
    }

    #[test]
    fn the_scope_holds_its_origin_and_path_only() {
        let scope = "https://chat.example.com/rooms/";
        assert!(in_scope(scope, "https://chat.example.com/rooms/42"));
        assert!(in_scope(scope, "https://chat.example.com/rooms/?a=1"));
        assert!(!in_scope(scope, "https://chat.example.com/settings"));
        assert!(!in_scope(scope, "http://chat.example.com/rooms/42"));
        assert!(!in_scope(scope, "https://chat.example.com:8443/rooms/"));
        assert!(!in_scope(scope, "not an address"));
    }

    #[test]
    fn links_to_other_sites_open_in_the_browser_and_the_site_s_own_stay() {
        let scope = "https://chat.example.com/rooms/";
        assert!(!opens_in_browser(scope, "https://chat.example.com/rooms/1"));
        // The same site out of the scope: where it signs in, for one.
        assert!(!opens_in_browser(scope, "https://login.example.com/"));
        assert!(opens_in_browser(scope, "https://news.example.org/"));
        // Not the web's: the engine has its own way with it.
        assert!(!opens_in_browser(scope, "mailto:someone@example.org"));
        // A local site is its host and nothing more.
        let local = "http://127.0.0.1:8080/";
        assert!(!opens_in_browser(local, "http://127.0.0.1:9090/"));
        assert!(opens_in_browser(local, "https://example.com/"));
    }

    #[test]
    fn the_name_is_the_manifest_s_else_the_title_else_the_site() {
        assert_eq!(name_for(Some(" Chat "), "Title", PAGE), "Chat");
        assert_eq!(name_for(Some(""), " A  page\n", PAGE), "A page");
        assert_eq!(name_for(None, "", PAGE), "chat.example.com");
    }

    #[test]
    fn a_shortcut_is_named_as_files_may_be() {
        assert_eq!(shortcut_name("Example Chat"), "Example Chat");
        assert_eq!(shortcut_name("Mail: Inbox / Work?"), "Mail Inbox Work");
        assert_eq!(shortcut_name("  ...  "), "App");
        assert_eq!(shortcut_name("Notes."), "Notes");
        assert_eq!(shortcut_name("con"), "con app");
        assert_eq!(shortcut_name("COM1"), "COM1 app");
        assert_eq!(shortcut_name("Company"), "Company");
        assert_eq!(shortcut_name(&"x".repeat(100)).len(), 64);
    }

    #[test]
    fn a_start_names_the_app_it_opens() {
        let args = |text: &[&str]| text.iter().map(ToString::to_string).collect::<Vec<_>>();
        let id = AppId::from_u64(0x0123_4567_89ab_cdef);
        assert_eq!(
            read_launch(&args(&["--app", "0123456789abcdef"])),
            (Some(id), vec![])
        );
        assert_eq!(
            read_launch(&args(&["--app=0123456789abcdef", "https://a.example/"])),
            (Some(id), args(&["https://a.example/"]))
        );
        assert_eq!(
            read_launch(&args(&["--safe-mode", "https://a.example/"])),
            (None, args(&["https://a.example/"]))
        );
        // An id that is none opens nothing, and is no address either.
        assert_eq!(read_launch(&args(&["--app", "nope"])), (None, vec![]));
        assert_eq!(read_launch(&args(&["--app", "--other"])), (None, vec![]));
    }

    #[test]
    fn the_list_is_read_back_as_it_was_written() {
        let mut apps = InstalledApps::default();
        let id = AppId::new();
        apps.add(InstalledApp {
            id,
            name: "Chat".into(),
            start_url: "https://chat.example.com/".into(),
            scope: "https://chat.example.com/".into(),
            storage: Some(StorageId::from_u64(7)),
            shortcut: Some(r"C:\Programs\Chat.lnk".into()),
        });
        let written = serde_json::to_string(&apps).expect("written");
        let read: InstalledApps = serde_json::from_str(&written).expect("read");
        assert_eq!(read, apps);
        assert_eq!(
            read.storages().collect::<Vec<_>>(),
            [StorageId::from_u64(7)]
        );
        assert!(apps.remove(id).is_some());
        assert!(apps.remove(id).is_none());
        assert!(can_be_app("https://chat.example.com/"));
        assert!(!can_be_app("about:settings"));
        assert!(!can_be_app("file:///C:/notes.html"));
    }
}
