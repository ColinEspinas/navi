//! What the text typed in the command bar means: an address to load, or a search.

use crate::image_search::ImageSearch;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Where typed text leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// The text is an address; this is the full URL to load.
    Address(String),
    /// The text is a search, run on `engine`.
    Search {
        query: String,
        engine: Arc<SearchEngine>,
    },
}

impl Destination {
    pub fn url(&self) -> String {
        match self {
            Destination::Address(url) => url.clone(),
            Destination::Search { query, engine } => engine.url_for(query),
        }
    }
}

/// A site that can be searched from the command bar.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchEngine {
    pub name: String,
    /// Typed as `!bang` anywhere in the text to search this site. In lower
    /// case.
    pub bang: String,
    /// The search URL, with `%s` where the query goes.
    template: String,
    /// Where the site is asked what it suggests for a query, with `%s` where
    /// the query goes. Only for a site that answers there as OpenSearch has
    /// suggestions written, and at an address of its own: what is typed
    /// goes to no other site than the one searched.
    suggestions: Option<String>,
    /// How the site is searched with an image, for one that can be. The
    /// image goes to that site and to no other, as what is typed does.
    images: Option<ImageSearch>,
}

/// An engine as a manifest and the settings write it: what
/// [`SearchEngine::of`] reads, and refuses when it cannot be followed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineEntry {
    pub name: String,
    pub bang: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggestions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub images: Option<ImageSearch>,
}

/// Who gives an engine: what the settings say beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EngineFrom {
    /// The browser came with it.
    Browser,
    /// A mod the user added, of this name.
    Mod(String),
    /// The user added it in the settings.
    User,
}

/// What a problem with an engine the user is adding is about: the field it
/// is said under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnginePart {
    Name,
    Bang,
    Url,
    Suggestions,
    Images,
}

impl EngineEntry {
    /// The entry the user means by what they typed: without the `!` of a
    /// bang nor the blanks around, and with the `https://` nobody types.
    /// Refused with what is wrong, in words for them, and the field it is
    /// wrong in. `search` has the engines there are, whose bangs are taken,
    /// but for the one of `editing`, the engine being changed.
    pub fn typed(
        self,
        search: &Search,
        editing: Option<&str>,
    ) -> Result<EngineEntry, (EnginePart, String)> {
        use EnginePart::{Bang, Images, Name, Suggestions, Url};
        let refuse = |part, said: &str| Err((part, said.to_string()));
        let address = |typed: &str| match typed.trim() {
            typed if typed.is_empty() || typed.contains("://") => typed.to_string(),
            typed => format!("https://{typed}"),
        };
        let given = |typed: Option<String>| {
            typed
                .map(|typed| address(&typed))
                .filter(|typed| !typed.is_empty())
        };
        let entry = EngineEntry {
            name: self.name.trim().to_string(),
            bang: self.bang.trim().trim_start_matches('!').to_lowercase(),
            url: address(&self.url),
            suggestions: given(self.suggestions),
            images: self.images.and_then(|images| {
                let images = ImageSearch {
                    address: given(images.address),
                    ..images
                };
                (images != ImageSearch::default()).then_some(images)
            }),
        };
        if entry.name.is_empty() {
            return refuse(Name, "Give it a name.");
        }
        if entry.bang.is_empty() {
            return refuse(Bang, "Give it a bang.");
        }
        let alone = |url: &str, images| {
            SearchEngine::of(&EngineEntry {
                url: url.to_string(),
                suggestions: None,
                images,
                ..entry.clone()
            })
        };
        // Each field is tried with the others known to be right.
        const RIGHT: &str = "https://a.example/%s";
        let named = |name: &str, bang: &str| SearchEngine::new(name, bang, RIGHT, None);
        if named(&entry.name, "x").is_err() {
            return refuse(Name, "This name is too long.");
        }
        if named("x", &entry.bang).is_err() {
            return refuse(Bang, "Use letters and digits, without spaces.");
        }
        if let Some(taken) = search
            .with_bang(&entry.bang)
            .filter(|engine| editing.is_none_or(|editing| engine.bang != editing))
        {
            return Err((Bang, format!("{} has !{}.", taken.name, taken.bang)));
        }
        let placed = |url: &str| url.matches("%s").count() == 1;
        if !placed(&entry.url) {
            return refuse(Url, "Put %s where the words go.");
        }
        if alone(&entry.url, None).is_err()
            || url::Url::parse(&entry.url.replace("%s", "x")).is_err()
        {
            return refuse(Url, "This is not a web address.");
        }
        if let Some(suggestions) = &entry.suggestions {
            if !placed(suggestions) {
                return refuse(Suggestions, "Put %s where the words go.");
            }
            if !suggestions.starts_with("https://") {
                return refuse(Suggestions, "It must start with https://.");
            }
            if site_of(suggestions) != site_of(&entry.url) {
                return refuse(Suggestions, "It must be on the same site as the search.");
            }
            if let Err(problem) = SearchEngine::new("x", "x", &entry.url, Some(suggestions)) {
                log::debug!("suggestions refused: {problem}");
                return refuse(Suggestions, "This is not a web address.");
            }
        }
        if let Some(images) = &entry.images {
            if images.address.as_deref().is_some_and(|url| !placed(url)) {
                return refuse(Images, "Put %s where the image address goes.");
            }
            if let Err(problem) = alone(&entry.url, Some(images.clone())) {
                log::debug!("image search refused: {problem}");
                return refuse(
                    Images,
                    "It must be an https:// address on the same site as the search.",
                );
            }
        }
        Ok(entry)
    }
}

/// The longest name and the longest bang an engine has.
const ENGINE_NAME_LENGTH: usize = 40;
const BANG_LENGTH: usize = 20;

impl SearchEngine {
    /// An engine as a mod describes it. Refused, with the reason, when it
    /// could not be searched as described, or when it would be asked for
    /// suggestions anywhere else than at the site searched: what is typed
    /// goes to that site and to no other.
    pub fn new(
        name: &str,
        bang: &str,
        url: &str,
        suggestions: Option<&str>,
    ) -> Result<Self, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > ENGINE_NAME_LENGTH {
            return Err(format!(
                "its name must be 1 to {ENGINE_NAME_LENGTH} characters"
            ));
        }
        let bang = bang.trim().to_lowercase();
        let written = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.');
        if bang.is_empty() || bang.chars().count() > BANG_LENGTH || !bang.chars().all(written) {
            return Err(format!(
                "its bang must be 1 to {BANG_LENGTH} letters, digits, `-`, `_` or `.`"
            ));
        }
        let asked_at = |what: &str, url: &str, schemes: &[&str]| {
            if !schemes.iter().any(|scheme| url.starts_with(scheme)) {
                return Err(format!(
                    "its {what} must start with {}",
                    schemes.join(" or ")
                ));
            }
            if url.contains(char::is_whitespace) {
                return Err(format!("its {what} contains a space"));
            }
            if url.matches("%s").count() != 1 {
                return Err(format!(
                    "its {what} must contain %s once, where the query goes"
                ));
            }
            Ok(())
        };
        asked_at("url", url, &["https://", "http://"])?;
        if let Some(suggestions) = suggestions {
            asked_at("suggestions", suggestions, &["https://"])?;
            if site_of(suggestions) != site_of(url) {
                return Err("its suggestions must come from the same site as its url".into());
            }
        }
        Ok(Self {
            name: name.to_string(),
            bang,
            template: url.to_string(),
            suggestions: suggestions.map(str::to_string),
            images: None,
        })
    }

    /// An engine as `entry` has it, refused as [`SearchEngine::new`] does,
    /// or when an image would go anywhere else than to the site searched.
    pub fn of(entry: &EngineEntry) -> Result<Self, String> {
        let mut engine = Self::new(
            &entry.name,
            &entry.bang,
            &entry.url,
            entry.suggestions.as_deref(),
        )?;
        if let Some(images) = &entry.images {
            images.check(&entry.url)?;
            engine.images = Some(images.clone());
        }
        Ok(engine)
    }

    /// The address the site is searched at, with `%s` where the query goes.
    pub fn template(&self) -> &str {
        &self.template
    }

    /// How the site is searched with an image: `None` for one that cannot
    /// be.
    pub fn images(&self) -> Option<&ImageSearch> {
        self.images.as_ref()
    }

    /// Whether the site can be searched with an image: see
    /// [`ImageSearch::takes`].
    pub fn takes_image(&self, on_the_web: bool) -> bool {
        self.images
            .as_ref()
            .is_some_and(|images| images.takes(on_the_web))
    }

    /// Whether words can go with an image.
    pub fn takes_words_with_image(&self) -> bool {
        self.images
            .as_ref()
            .is_some_and(|images| images.words.is_some())
    }

    pub fn url_for(&self, query: &str) -> String {
        self.template.replace("%s", &encode_query(query))
    }

    /// Whether the site is known to suggest searches for what is typed.
    pub fn suggests(&self) -> bool {
        self.suggestions.is_some()
    }

    /// The address the site is asked at for what it suggests for `query`.
    /// `None` for a site that is not known to suggest anything.
    pub fn suggestions_url_for(&self, query: &str) -> Option<String> {
        self.suggestions
            .as_ref()
            .map(|template| template.replace("%s", &encode_query(query)))
    }
}

/// The sites that can be searched from the command bar, and the one a
/// search goes to when the text names none.
///
/// Bangs are resolved here, on the user's machine: the text is only ever
/// sent to the site it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    /// Never empty.
    engines: Vec<Arc<SearchEngine>>,
    chosen: Arc<SearchEngine>,
    /// Who gives each engine, in their order.
    from: Vec<EngineFrom>,
    /// The bang of the engine the user has images searched on, when they
    /// chose one.
    for_images: Option<String>,
}

impl Search {
    /// The engines mods give, a plain search going to the one whose bang
    /// is `chosen`: to the first of them when none has it. With no engine
    /// at all, the one the browser cannot be left without is searched.
    pub fn new(mut engines: Vec<Arc<SearchEngine>>, chosen: &str) -> Self {
        if engines.is_empty() {
            engines.push(Arc::new(SearchEngine {
                name: "DuckDuckGo".into(),
                bang: "ddg".into(),
                template: "https://duckduckgo.com/?q=%s".into(),
                suggestions: None,
                images: None,
            }));
        }
        let chosen = engines
            .iter()
            .find(|engine| engine.bang.eq_ignore_ascii_case(chosen))
            .unwrap_or(&engines[0])
            .clone();
        Self {
            from: vec![EngineFrom::Browser; engines.len()],
            engines,
            chosen,
            for_images: None,
        }
    }

    /// As [`Search::new`], with who gives each engine, and the engine the
    /// user has images searched on.
    pub fn given(
        engines: Vec<(Arc<SearchEngine>, EngineFrom)>,
        chosen: &str,
        for_images: Option<&str>,
    ) -> Self {
        let (engines, from): (Vec<_>, Vec<_>) = engines.into_iter().unzip();
        let mut search = Self::new(engines, chosen);
        if !from.is_empty() {
            search.from = from;
        }
        search.for_images = for_images.map(str::to_lowercase);
        search
    }

    /// Every engine with who gives it, in the order they are offered.
    pub fn listed(&self) -> impl Iterator<Item = (&Arc<SearchEngine>, &EngineFrom)> {
        self.engines.iter().zip(&self.from)
    }

    /// The engine an image is searched on: the one the user chose for
    /// images, or the one plain searches go to. `None` when that one does
    /// not take the image: which other to ask is for the user to say.
    pub fn for_images(&self, on_the_web: bool) -> Option<&Arc<SearchEngine>> {
        self.for_images
            .as_deref()
            .and_then(|bang| self.with_bang(bang))
            .filter(|engine| engine.images.is_some())
            .or(Some(&self.chosen))
            .filter(|engine| engine.takes_image(on_the_web))
    }

    /// The engine the user chose for images, if they chose one that there
    /// still is.
    pub fn chosen_for_images(&self) -> Option<&Arc<SearchEngine>> {
        self.with_bang(self.for_images.as_deref()?)
            .filter(|engine| engine.images.is_some())
    }

    /// The engines that take an image, the one images are searched on
    /// first.
    pub fn taking_image(&self, on_the_web: bool) -> Vec<Arc<SearchEngine>> {
        let first = self.for_images(on_the_web);
        first
            .into_iter()
            .chain(self.engines.iter().filter(|engine| Some(*engine) != first))
            .filter(|engine| engine.takes_image(on_the_web))
            .cloned()
            .collect()
    }

    /// Every engine, in the order they are offered.
    pub fn engines(&self) -> &[Arc<SearchEngine>] {
        &self.engines
    }

    /// The engine a search without a bang goes to.
    pub fn chosen(&self) -> &Arc<SearchEngine> {
        &self.chosen
    }

    /// The engine with this bang, whatever its case.
    pub fn with_bang(&self, bang: &str) -> Option<&Arc<SearchEngine>> {
        let bang = bang.to_lowercase();
        self.engines.iter().find(|engine| engine.bang == bang)
    }
}

/// Reads typed text. A search without a bang goes to the engine `search`
/// has chosen. `None` when there is nothing to act on.
pub fn resolve(input: &str, search: &Search) -> Option<Destination> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if let Some(named) = bang_search(input, search) {
        return Some(named);
    }
    if let Some(url) = as_address(input) {
        // Chrome's page of what the browser has a page of its own for is
        // that page: the engine would show nothing there.
        let url = crate::built_in::of_chrome(&url).unwrap_or(url);
        return Some(Destination::Address(url));
    }
    Some(Destination::Search {
        query: input.to_string(),
        engine: search.chosen().clone(),
    })
}

/// A `!bang` word names the site to search; the rest of the text is the query.
fn bang_search(input: &str, search: &Search) -> Option<Destination> {
    let (engine, query) = without_bang(input, search);
    let engine = engine.filter(|_| !query.is_empty())?;
    Some(Destination::Search { query, engine })
}

/// The site a `!bang` word in `input` names, if one does, and the words
/// around it.
pub fn without_bang(input: &str, search: &Search) -> (Option<Arc<SearchEngine>>, String) {
    let named = input.split_whitespace().find_map(|word| {
        let engine = search.with_bang(word.strip_prefix('!')?)?;
        Some((engine.clone(), word))
    });
    let words = input
        .split_whitespace()
        .filter(|word| {
            named
                .as_ref()
                .is_none_or(|(_, bang)| !std::ptr::eq(*word, *bang))
        })
        .collect::<Vec<_>>()
        .join(" ");
    (named.map(|(engine, _)| engine), words)
}

/// The engine that `typed` names with a bang at its start, once a space
/// says that the bang is whole, and what is typed after it: the command
/// bar then shows the engine in place of the bang.
pub fn leading_bang<'a>(typed: &'a str, search: &Search) -> Option<(Arc<SearchEngine>, &'a str)> {
    let (word, rest) = typed.trim_start().split_once(' ')?;
    let engine = search.with_bang(word.strip_prefix('!')?)?;
    Some((engine.clone(), rest))
}

/// What the browser was started with, read as the address to open: the URL
/// of a page or of a file, or the full path of a file. `None` for anything
/// else. Another program chose these words, not the user: nothing is
/// searched for, and nothing runs as a script.
pub fn of_launch(argument: &str) -> Option<String> {
    let argument = argument.trim();
    let lower = argument.to_ascii_lowercase();
    if ["http://", "https://", "file://"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
    {
        return (!argument.contains(char::is_whitespace)).then(|| argument.to_string());
    }
    // A full path, as Windows writes it (`C:\…`, `C:/…`) or as the others
    // do (`/…`).
    let bytes = argument.as_bytes();
    let from_drive = bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let from_root = bytes.len() > 1 && bytes[0] == b'/' && bytes[1] != b'/';
    if !from_drive && !from_root {
        return None;
    }
    let mut url = String::from(if from_drive { "file:///" } else { "file://" });
    for byte in argument.bytes() {
        match byte {
            b'\\' if from_drive => url.push('/'),
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' => url.push(byte as char),
            b'-' | b'_' | b'.' | b'~' | b'/' | b':' | b'(' | b')' | b',' | b'+' | b'@' => {
                url.push(byte as char);
            }
            _ => url.push_str(&format!("%{byte:02X}")),
        }
    }
    Some(url)
}

/// Schemes that are addresses without `//` after the colon. `javascript:` is
/// not among them: what is typed or pasted after it would run in the page in
/// view, with all that page may do, which is how people are tricked into
/// handing over their accounts.
const OPAQUE_SCHEMES: &[&str] = &["about", "data", "view-source", "blob"];

/// Addresses Chromium keeps for those who debug it, that end the whole
/// browser when gone to. A tab that went to one would be opened again at
/// the next start, and end that one too. The ones that only end a page are
/// left: its tab says that it stopped working.
const ENDS_THE_BROWSER: &[&str] = &[
    "quit",
    "restart",
    "inducebrowsercrashforrealz",
    "inducebrowserdcheckforrealz",
    "inducebrowserheapcorruption",
];

fn ends_the_browser(input: &str) -> bool {
    let lower = input.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("chrome://")
        .or_else(|| lower.strip_prefix("about:"))
    else {
        return false;
    };
    let name = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    ENDS_THE_BROWSER.contains(&name)
}

fn as_address(input: &str) -> Option<String> {
    if input.contains(char::is_whitespace) || ends_the_browser(input) {
        return None;
    }
    if let Some((scheme, rest)) = input.split_once(':') {
        let is_scheme = !scheme.is_empty()
            && scheme.starts_with(|first: char| first.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        if is_scheme && rest.starts_with("//") {
            return Some(input.to_string());
        }
        if OPAQUE_SCHEMES.contains(&scheme.to_ascii_lowercase().as_str()) && !rest.is_empty() {
            return Some(input.to_string());
        }
    }

    let authority = input.split(['/', '?', '#']).next().unwrap_or(input);
    let host = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => host,
        Some(_) if !authority.starts_with('[') => return None,
        _ => authority,
    };
    match host_kind(host)? {
        HostKind::Local => Some(format!("http://{input}")),
        HostKind::Public => Some(format!("https://{input}")),
    }
}

enum HostKind {
    /// This machine or a bare IP address: plain HTTP is the expected default.
    Local,
    Public,
}

fn host_kind(host: &str) -> Option<HostKind> {
    if host.eq_ignore_ascii_case("localhost") || host.ends_with(".localhost") {
        return Some(HostKind::Local);
    }
    if host.starts_with('[') && host.ends_with(']') && host.contains(':') {
        return Some(HostKind::Local);
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2 || labels.iter().any(|label| label.is_empty()) {
        return None;
    }
    let is_label = |label: &&str| {
        label
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    };
    if !labels.iter().all(is_label) {
        return None;
    }
    if labels.len() == 4 && labels.iter().all(|label| label.parse::<u8>().is_ok()) {
        return Some(HostKind::Local);
    }
    // A name's last label is a top-level domain: letters, at least two.
    // This is what keeps "3.14" and "file.j" searches.
    let top_level = labels.last()?;
    let is_top_level = top_level.chars().count() >= 2 && top_level.chars().all(char::is_alphabetic)
        || top_level.starts_with("xn--");
    is_top_level.then_some(HostKind::Public)
}

fn encode_query(query: &str) -> String {
    let mut encoded = String::with_capacity(query.len());
    for byte in query.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char);
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

/// The part of a URL that says whose page it is: the host without `www.`.
/// For a URL without a host (`about:blank`), the URL itself.
pub fn site_of(url: &str) -> &str {
    let Some((_, rest)) = url.split_once("://") else {
        return url;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    host.strip_prefix("www.").unwrap_or(host)
}

/// The address of the first page of the site a web page is on, at the host
/// as the page's own address has it: a site that only answers with its
/// `www.`, or without encryption, is gone to as it was. `None` for what is
/// not a page of the web.
pub fn home_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !matches!(scheme, "https" | "http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    (!host.is_empty()).then(|| format!("{scheme}://{host}/"))
}

/// What says whose page a URL is, to show in a field: its site, or for a
/// file, which has none, the file's name; for anything else without a
/// host (`about:blank`), the URL itself.
pub fn site_shown(url: &str) -> &str {
    match site_of(url) {
        "" => {
            let path = url.split(['?', '#']).next().unwrap_or(url);
            match path.rsplit('/').next() {
                Some(name) if !name.is_empty() && url.starts_with("file:") => name,
                _ => url,
            }
        }
        site => site,
    }
}

/// Schemes never handed to the system: they reach into the system itself,
/// or into a program that was not made to be given links by any page.
/// Chromium refuses most of them too.
const NEVER_HANDED_OVER: &[&str] = &[
    "afp",
    "disk",
    "disks",
    "hcp",
    "ie.http",
    "mk",
    "ms-cxh",
    "ms-cxh-full",
    "ms-help",
    "ms-msdt",
    "ms-officecmd",
    "nntp",
    "res",
    "search",
    "search-ms",
    "shell",
    "vbscript",
    "vnd.ms.radio",
];

/// Schemes of what the browser shows or runs itself: never another
/// program's.
const THE_BROWSERS_OWN: &[&str] = &[
    "http",
    "https",
    "file",
    "about",
    "data",
    "blob",
    "javascript",
    "view-source",
    "chrome",
];

/// The longest app link handed to the system.
const APP_LINK_LENGTH: usize = 2048;

/// The scheme of an app link that may be handed to the system, once the
/// user agreed: `mailto` for `mailto:someone@example.org`. `None` for an
/// address that is never handed over: one the browser shows itself, one
/// whose scheme reaches into the system, and one that is not plainly an
/// address. A single letter before the colon is a drive, not a scheme.
pub fn app_link_scheme(url: &str) -> Option<&str> {
    let (scheme, _) = url.split_once(':')?;
    let mut letters = scheme.chars();
    let plain = scheme.len() >= 2
        && letters
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && letters.all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter));
    let whole = url.len() <= APP_LINK_LENGTH
        && !url
            .chars()
            .any(|letter| letter.is_control() || letter.is_whitespace());
    let refused = NEVER_HANDED_OVER
        .iter()
        .chain(THE_BROWSERS_OWN)
        .any(|refused| scheme.eq_ignore_ascii_case(refused));
    (plain && whole && !refused).then_some(scheme)
}

/// What the address of a page's source starts with: the address of the page
/// comes after it.
const SOURCE: &str = "view-source:";

/// How the addresses of the pages whose source can be shown start: pages of
/// the web, and files.
const HAVE_A_SOURCE: &[&str] = &["http://", "https://", "file://"];

/// The address that shows the source of the page at `url`. `None` when
/// there is none to show: for a built-in page and anything else that is
/// neither a page of the web nor a file, for an address that shows a source
/// already, and for no address at all.
pub fn source_of(url: &str) -> Option<String> {
    HAVE_A_SOURCE
        .iter()
        .any(|start| {
            url.len() > start.len()
                && url
                    .get(..start.len())
                    .is_some_and(|scheme| scheme.eq_ignore_ascii_case(start))
        })
        .then(|| format!("{SOURCE}{url}"))
}

/// A URL as shown to the user: without the scheme of a web page, without
/// `www.` and without a trailing slash.
pub fn display(url: &str) -> &str {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    rest.strip_suffix('/').unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_home_of_a_page_is_its_site_as_it_was_gone_to() {
        let home = |url| home_of(url);
        assert_eq!(
            home("https://www.example.org/a/b?c#d").as_deref(),
            Some("https://www.example.org/")
        );
        assert_eq!(
            home("http://me:secret@nas.local:8080?x").as_deref(),
            Some("http://nas.local:8080/")
        );
        assert_eq!(home("about:blank"), None);
        assert_eq!(home("file:///C:/notes.html"), None);
    }

    #[test]
    fn a_file_is_shown_by_its_name_where_a_site_would_be() {
        assert_eq!(site_shown("https://www.example.org/a?b"), "example.org");
        assert_eq!(
            site_shown("file:///C:/Users/me/notes.html#top"),
            "notes.html"
        );
        // A folder has no name of its own at its end: all of it shows.
        assert_eq!(site_shown("file:///C:/Users/"), "file:///C:/Users/");
        assert_eq!(site_shown("about:blank"), "about:blank");
    }

    #[test]
    fn an_app_link_is_handed_over_by_its_scheme() {
        assert_eq!(
            app_link_scheme("mailto:someone@example.org"),
            Some("mailto")
        );
        assert_eq!(app_link_scheme("tel:+33123456789"), Some("tel"));
        assert_eq!(
            app_link_scheme("zoommtg://zoom.us/join?confno=1&pwd=a%20b"),
            Some("zoommtg")
        );
        assert_eq!(app_link_scheme("web+thing:what"), Some("web+thing"));
        // The scheme alone opens the program with nothing to show.
        assert_eq!(app_link_scheme("calculator:"), Some("calculator"));
    }

    #[test]
    fn what_the_browser_shows_itself_is_not_handed_over() {
        for url in [
            "https://example.org",
            "FILE:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "data:text/html,hello",
            "about:blank",
        ] {
            assert_eq!(app_link_scheme(url), None, "{url}");
        }
    }

    #[test]
    fn a_scheme_that_reaches_into_the_system_is_not_handed_over() {
        for url in [
            "ms-msdt:/id",
            "search-ms:query=x&crumb=location:host",
            "SHELL:startup",
            "vbscript:msgbox(1)",
        ] {
            assert_eq!(app_link_scheme(url), None, "{url}");
        }
    }

    #[test]
    fn what_is_not_plainly_an_address_is_not_handed_over() {
        for url in [
            "",
            "no scheme here",
            "C:\\Windows\\notepad.exe",
            "c:/Windows/notepad.exe",
            ":nothing",
            "1abc:what",
            "bad scheme:what",
            "mailto:someone@example.org\nsecond-line",
            "mailto:some one@example.org",
        ] {
            assert_eq!(app_link_scheme(url), None, "{url:?}");
        }
        let long = format!("mailto:{}", "a".repeat(APP_LINK_LENGTH));
        assert_eq!(app_link_scheme(&long), None);
    }

    #[test]
    fn a_plain_search_goes_to_the_engine_given() {
        let wikipedia = shipped("W");
        assert_eq!(
            super::resolve("rust book", &wikipedia),
            Some(Destination::Search {
                query: "rust book".into(),
                engine: wikipedia.chosen().clone()
            })
        );
        assert_eq!(wikipedia.chosen().name, "Wikipedia");
        // A bang still wins over it.
        assert_eq!(
            super::resolve("!gh rust", &wikipedia).map(|destination| destination.url()),
            Some("https://github.com/search?q=rust".into())
        );
    }

    /// The engines the browser comes with, a plain search going to the one
    /// with this bang.
    fn shipped(chosen: &str) -> Search {
        crate::mods::Mods::shipped().search(chosen)
    }

    fn resolve(input: &str) -> Option<Destination> {
        super::resolve(input, &shipped("ddg"))
    }

    #[test]
    fn a_search_goes_to_the_first_engine_when_the_one_chosen_is_gone() {
        assert_eq!(shipped("nope").chosen().name, "DuckDuckGo");
        // And to one the browser cannot be left without when no mod gives
        // any.
        let none = Search::new(Vec::new(), "g");
        assert_eq!(none.engines().len(), 1);
        assert_eq!(
            super::resolve("rust", &none).map(|destination| destination.url()),
            Some("https://duckduckgo.com/?q=rust".into())
        );
    }

    #[test]
    fn an_engine_that_could_not_be_searched_as_described_is_refused() {
        let new = |bang, url, suggestions| SearchEngine::new("Site", bang, url, suggestions);
        assert!(new("s", "https://site.example/?q=%s", None).is_ok());
        assert_eq!(
            new(" S ", "https://site.example/?q=%s", None).map(|engine| engine.bang),
            Ok("s".into())
        );
        assert!(new("", "https://site.example/?q=%s", None).is_err());
        assert!(new("two words", "https://site.example/?q=%s", None).is_err());
        assert!(new("!s", "https://site.example/?q=%s", None).is_err());
        assert!(new("s", "https://site.example/", None).is_err());
        assert!(new("s", "https://site.example/?q=%s&again=%s", None).is_err());
        assert!(new("s", "javascript:alert(%s)", None).is_err());
        assert!(new("s", "https://site.example/?q=%s more", None).is_err());
        assert!(SearchEngine::new("", "s", "https://site.example/?q=%s", None).is_err());
        // Suggestions: asked safely, and at the site searched.
        let url = "https://site.example/?q=%s";
        assert!(new("s", url, Some("https://www.site.example/suggest?q=%s")).is_ok());
        assert!(new("s", url, Some("http://site.example/suggest?q=%s")).is_err());
        assert!(new("s", url, Some("https://other.example/suggest?q=%s")).is_err());
        assert!(new("s", url, Some("https://site.example/suggest")).is_err());
    }

    #[test]
    fn a_script_is_searched_for_and_not_run() {
        for typed in ["javascript:alert(1)", "JavaScript:fetch(`/account`)"] {
            assert!(
                matches!(resolve(typed), Some(Destination::Search { .. })),
                "{typed}"
            );
        }
    }

    #[test]
    fn a_chrome_page_the_browser_has_its_own_of_is_that_page() {
        assert_eq!(
            resolve("chrome://settings/privacy"),
            Some(Destination::Address("about:settings/privacy".into()))
        );
        assert_eq!(
            resolve("chrome://downloads"),
            Some(Destination::Address("about:downloads".into()))
        );
        assert_eq!(
            resolve("about:settings/shortcuts"),
            Some(Destination::Address("about:settings/shortcuts".into()))
        );
    }

    #[test]
    fn an_address_that_ends_the_browser_is_searched_for() {
        for typed in [
            "chrome://quit",
            "chrome://restart/",
            "Chrome://InduceBrowserCrashForRealz",
            "about:quit",
        ] {
            assert!(
                matches!(resolve(typed), Some(Destination::Search { .. })),
                "{typed}"
            );
        }
        // Those that end a page only, and the pages Chromium tells about
        // itself in, are still gone to.
        for typed in [
            "chrome://crash",
            "chrome://gpu",
            "chrome://version",
            "about:blank",
        ] {
            assert_eq!(
                resolve(typed),
                Some(Destination::Address(typed.into())),
                "{typed}"
            );
        }
    }

    #[test]
    fn a_launch_opens_pages_and_files_and_nothing_else() {
        let of = super::of_launch;
        assert_eq!(
            of("https://example.org/a?b=c"),
            Some("https://example.org/a?b=c".into())
        );
        assert_eq!(
            of(" HTTP://example.org "),
            Some("HTTP://example.org".into())
        );
        assert_eq!(
            of("file:///C:/a/b.html"),
            Some("file:///C:/a/b.html".into())
        );
        assert_eq!(
            of("C:\\Users\\someone\\My page #1.html"),
            Some("file:///C:/Users/someone/My%20page%20%231.html".into())
        );
        assert_eq!(
            of("D:/été.html"),
            Some("file:///D:/%C3%A9t%C3%A9.html".into())
        );
        assert_eq!(
            of("/home/someone/a b.html"),
            Some("file:///home/someone/a%20b.html".into())
        );
        // Not typed by the user: neither searched for nor run.
        assert_eq!(of("javascript:alert(1)"), None);
        assert_eq!(of("data:text/html,<p>"), None);
        assert_eq!(of("example.org"), None);
        assert_eq!(of("some words"), None);
        assert_eq!(of("https://"), None);
        assert_eq!(of("https://example.org/a b"), None);
        assert_eq!(of("//host/share"), None);
        assert_eq!(of(""), None);
    }

    fn address(input: &str) -> Option<String> {
        match resolve(input)? {
            Destination::Address(url) => Some(url),
            Destination::Search { .. } => None,
        }
    }

    fn search(input: &str) -> Option<(String, String)> {
        match resolve(input)? {
            Destination::Search { query, engine } => Some((query, engine.name.clone())),
            Destination::Address(_) => None,
        }
    }

    #[test]
    fn nothing_typed_leads_nowhere() {
        assert_eq!(resolve(""), None);
        assert_eq!(resolve("   "), None);
    }

    #[test]
    fn a_domain_is_loaded_over_https() {
        assert_eq!(
            address("example.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            address(" example.com/a?b=c#d ").as_deref(),
            Some("https://example.com/a?b=c#d")
        );
        assert_eq!(
            address("sub.example.co.uk:8443/x").as_deref(),
            Some("https://sub.example.co.uk:8443/x")
        );
    }

    #[test]
    fn a_full_url_is_kept_as_typed() {
        for url in [
            "http://example.com",
            "https://example.com/path",
            "file:///C:/notes.html",
            "about:blank",
            "view-source:https://example.com",
            "chrome://version",
        ] {
            assert_eq!(address(url).as_deref(), Some(url));
        }
    }

    #[test]
    fn this_machine_and_ip_addresses_are_loaded_over_http() {
        assert_eq!(address("localhost").as_deref(), Some("http://localhost"));
        assert_eq!(
            address("localhost:3000/app").as_deref(),
            Some("http://localhost:3000/app")
        );
        assert_eq!(
            address("192.168.1.10:8080").as_deref(),
            Some("http://192.168.1.10:8080")
        );
        assert_eq!(address("[::1]:8080").as_deref(), Some("http://[::1]:8080"));
        assert_eq!(
            address("app.localhost").as_deref(),
            Some("http://app.localhost")
        );
    }

    #[test]
    fn words_are_searched() {
        assert_eq!(
            search("rust borrow checker"),
            Some(("rust borrow checker".into(), "DuckDuckGo".into()))
        );
        assert_eq!(search("gpui"), Some(("gpui".into(), "DuckDuckGo".into())));
    }

    #[test]
    fn text_with_a_dot_that_is_not_a_domain_is_searched() {
        assert!(search("3.14").is_some());
        assert!(search("what is node.js").is_some());
        assert!(search("file.j").is_some());
        assert!(search("a..b").is_some());
        assert!(search("note: buy milk").is_some());
    }

    #[test]
    fn a_bang_searches_the_site_it_names() {
        assert_eq!(search("!w rust"), Some(("rust".into(), "Wikipedia".into())));
        assert_eq!(
            search("tokio select !gh"),
            Some(("tokio select".into(), "GitHub".into()))
        );
        assert_eq!(search("!G cats"), Some(("cats".into(), "Google".into())));
    }

    #[test]
    fn an_unknown_or_lone_bang_is_plain_text() {
        assert_eq!(
            search("!nope cats"),
            Some(("!nope cats".into(), "DuckDuckGo".into()))
        );
        assert_eq!(search("!w"), Some(("!w".into(), "DuckDuckGo".into())));
    }

    #[test]
    fn a_search_url_carries_the_query_encoded() {
        let destination = resolve("c++ & rust/go").expect("text was typed");
        assert_eq!(
            destination.url(),
            "https://duckduckgo.com/?q=c%2B%2B+%26+rust%2Fgo"
        );
        let unicode = resolve("café").expect("text was typed");
        assert_eq!(unicode.url(), "https://duckduckgo.com/?q=caf%C3%A9");
    }

    #[test]
    fn a_site_that_suggests_is_asked_at_an_address_of_its_own() {
        let asked = |bang: &str, query: &str| {
            shipped("ddg")
                .with_bang(bang)
                .expect("a known engine")
                .suggestions_url_for(query)
        };
        assert_eq!(
            asked("ddg", "c++ & rust/go").as_deref(),
            Some("https://duckduckgo.com/ac/?q=c%2B%2B+%26+rust%2Fgo&type=list")
        );
        assert_eq!(
            asked("g", "café").as_deref(),
            Some(
                "https://www.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&q=caf%C3%A9"
            )
        );
        assert_eq!(
            asked("w", "rust book").as_deref(),
            Some(
                "https://en.wikipedia.org/w/api.php?action=opensearch&format=json&namespace=0&limit=10&search=rust+book"
            )
        );
        for bang in ["gh", "yt", "mdn", "crates", "npm"] {
            assert_eq!(asked(bang, "rust"), None, "{bang}");
        }
        let search = shipped("ddg");
        let suggesting: Vec<_> = search
            .engines()
            .iter()
            .filter(|engine| engine.suggests())
            .map(|engine| engine.bang.as_str())
            .collect();
        assert_eq!(suggesting, ["ddg", "g", "b", "w"]);
        // What is typed goes to the site searched and to no other.
        for engine in search.engines() {
            if let Some(asked) = engine.suggestions_url_for("rust") {
                assert_eq!(
                    site_of(&asked),
                    site_of(&engine.url_for("rust")),
                    "{}",
                    engine.name
                );
            }
        }
    }

    #[test]
    fn a_site_is_the_host_without_www() {
        assert_eq!(site_of("https://www.example.com/a/b"), "example.com");
        assert_eq!(site_of("http://localhost:3000/"), "localhost:3000");
        assert_eq!(site_of("https://user@example.com/"), "example.com");
        assert_eq!(site_of("about:blank"), "about:blank");
    }

    #[test]
    fn the_source_of_a_page_or_of_a_file_has_an_address() {
        assert_eq!(
            source_of("https://example.org/a?b=c#d").as_deref(),
            Some("view-source:https://example.org/a?b=c#d")
        );
        assert_eq!(
            source_of("http://localhost:3000/").as_deref(),
            Some("view-source:http://localhost:3000/")
        );
        assert_eq!(
            source_of("file:///C:/notes.html").as_deref(),
            Some("view-source:file:///C:/notes.html")
        );
        // The address is kept as it is written.
        assert_eq!(
            source_of("HTTPS://Example.org/").as_deref(),
            Some("view-source:HTTPS://Example.org/")
        );
    }

    #[test]
    fn nothing_else_has_a_source_to_show() {
        for url in [
            // The browser's own pages.
            "about:newtab",
            "about:settings",
            "about:history",
            // A source has no source of its own.
            "view-source:https://example.org/",
            "View-Source:https://example.org/",
            "about:blank",
            "data:text/html,<p>hello",
            "blob:https://example.org/1b2c",
            "chrome://version",
            "devtools://devtools/bundled/devtools_app.html",
            "javascript:alert(1)",
            "mailto:someone@example.org",
            // Not an address yet.
            "example.org",
            "https://",
            "http",
            "é",
            "",
        ] {
            assert_eq!(source_of(url), None, "{url:?}");
        }
    }

    #[test]
    fn the_address_of_a_source_is_one_to_go_to_and_to_come_back_to() {
        let source = source_of("https://www.example.com/a/").expect("a page of the web");
        // Typed or restored, it is an address and no search.
        assert_eq!(address(&source), Some(source.clone()));
        // It is shown whole: nothing of it says nothing.
        assert_eq!(display(&source), "view-source:https://www.example.com/a");
        // It is of the site its page is of.
        assert_eq!(site_of(&source), "example.com");
        // No other program is asked for it.
        assert_eq!(app_link_scheme(&source), None);
    }

    #[test]
    fn a_displayed_url_drops_what_says_nothing() {
        assert_eq!(display("https://www.example.com/"), "example.com");
        assert_eq!(display("https://example.com/a/b?c"), "example.com/a/b?c");
        assert_eq!(display("file:///C:/notes.html"), "file:///C:/notes.html");
    }

    #[test]
    fn a_bang_at_the_start_names_its_engine_once_a_space_follows() {
        let search = crate::mods::Mods::shipped().search("ddg");
        let led =
            |typed| leading_bang(typed, &search).map(|(engine, rest)| (engine.name.clone(), rest));
        assert_eq!(led("!gh gpui"), Some(("GitHub".into(), "gpui")));
        assert_eq!(led("!GH "), Some(("GitHub".into(), "")));
        // It may still become another one, or is none.
        assert_eq!(led("!g"), None);
        assert_eq!(led("!nothing here"), None);
        assert_eq!(led("gpui !gh "), None);
    }

    #[test]
    fn images_are_searched_where_the_user_said_or_where_the_engine_takes_them() {
        let mods = crate::mods::Mods::shipped();
        let mut settings = crate::Settings::default();
        // DuckDuckGo takes none: nothing is chosen in its place.
        let search = mods.search_of(&settings);
        assert_eq!(search.for_images(true), None);
        let names = |search: &Search| -> Vec<String> {
            let taking = search.taking_image(false);
            taking.iter().map(|engine| engine.name.clone()).collect()
        };
        assert_eq!(names(&search), ["Google", "Bing"]);
        let bing = search.with_bang("b").expect("Bing").clone();
        settings.set_image_search_engine(Some(&bing));
        let search = mods.search_of(&settings);
        assert_eq!(search.for_images(false), Some(&bing));
        assert_eq!(search.chosen().name, "DuckDuckGo");
        assert_eq!(names(&search), ["Bing", "Google"]);
        // And with none chosen, an engine that takes them has its own.
        let google = search.with_bang("g").expect("Google").clone();
        settings.set_image_search_engine(None);
        settings.set_search_engine(&google);
        assert_eq!(mods.search_of(&settings).for_images(false), Some(&google));
    }

    #[test]
    fn an_engine_typed_is_read_as_it_is_meant() {
        let search = crate::mods::Mods::shipped().search("ddg");
        let typed = EngineEntry {
            name: " Wikipedia FR ".into(),
            bang: "!WF".into(),
            url: "fr.wikipedia.org/w/?search=%s".into(),
            suggestions: Some("  ".into()),
            images: Some(ImageSearch {
                address: Some(String::new()),
                ..ImageSearch::default()
            }),
        };
        let entry = typed.typed(&search, None).expect("an engine");
        assert_eq!(entry.name, "Wikipedia FR");
        assert_eq!(entry.bang, "wf");
        assert_eq!(entry.url, "https://fr.wikipedia.org/w/?search=%s");
        assert_eq!((&entry.suggestions, &entry.images), (&None, &None));
        assert!(SearchEngine::of(&entry).is_ok());
    }

    #[test]
    fn what_is_wrong_with_an_engine_is_said_under_its_field() {
        let search = crate::mods::Mods::shipped().search("ddg");
        let good = EngineEntry {
            name: "Site".into(),
            bang: "s".into(),
            url: "https://site.example/?q=%s".into(),
            suggestions: None,
            images: None,
        };
        let wrong = |change: &dyn Fn(&mut EngineEntry)| {
            let mut entry = good.clone();
            change(&mut entry);
            entry.typed(&search, None).expect_err("refused")
        };
        assert_eq!(wrong(&|entry| entry.name.clear()).0, EnginePart::Name);
        assert_eq!(wrong(&|entry| entry.bang.clear()).0, EnginePart::Bang);
        assert_eq!(
            wrong(&|entry| entry.bang = "a b".into()).0,
            EnginePart::Bang
        );
        assert_eq!(
            wrong(&|entry| entry.bang = "G".into()),
            (EnginePart::Bang, "Google has !g.".to_string())
        );
        assert_eq!(
            wrong(&|entry| entry.url = "https://site.example".into()),
            (EnginePart::Url, "Put %s where the words go.".to_string())
        );
        assert_eq!(
            wrong(&|entry| entry.url = "ftp://site.example/%s".into()).0,
            EnginePart::Url
        );
        assert_eq!(
            wrong(&|entry| entry.suggestions = Some("https://other.example/%s".into())).0,
            EnginePart::Suggestions
        );
        assert_eq!(
            wrong(&|entry| {
                entry.images = Some(ImageSearch {
                    address: Some("https://other.example/%s".into()),
                    ..ImageSearch::default()
                });
            })
            .0,
            EnginePart::Images
        );
        // An engine being changed keeps its own bang.
        let mut google = good.clone();
        google.bang = "g".into();
        assert!(google.typed(&search, Some("g")).is_ok());
    }
}
