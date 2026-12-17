//! What the text typed in the command bar means: an address to load, or a search.

/// Where typed text leads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// The text is an address; this is the full URL to load.
    Address(String),
    /// The text is a search, run on `engine`.
    Search {
        query: String,
        engine: &'static SearchEngine,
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
#[derive(Debug, PartialEq, Eq)]
pub struct SearchEngine {
    pub name: &'static str,
    /// Typed as `!bang` anywhere in the text to search this site.
    pub bang: &'static str,
    /// The search URL, with `%s` where the query goes.
    template: &'static str,
    /// Where the site is asked what it suggests for a query, with `%s` where
    /// the query goes. Only for a site that answers there as OpenSearch has
    /// suggestions written, and at an address of its own: what is typed
    /// goes to no other site than the one searched.
    suggestions: Option<&'static str>,
}

impl SearchEngine {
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
            .map(|template| template.replace("%s", &encode_query(query)))
    }
}

/// The engine a plain search goes to until the user chooses another.
pub const DEFAULT_SEARCH: &SearchEngine = &SEARCH_ENGINES[0];

/// Bangs are resolved here, on the user's machine: the text is only ever sent
/// to the site it names.
pub const SEARCH_ENGINES: &[SearchEngine] = &[
    SearchEngine {
        name: "DuckDuckGo",
        bang: "ddg",
        template: "https://duckduckgo.com/?q=%s",
        suggestions: Some("https://duckduckgo.com/ac/?q=%s&type=list"),
    },
    SearchEngine {
        name: "Google",
        bang: "g",
        template: "https://www.google.com/search?q=%s",
        // Asked as Firefox asks: the answer is the list alone, in UTF-8.
        suggestions: Some(
            "https://www.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&q=%s",
        ),
    },
    SearchEngine {
        name: "Wikipedia",
        bang: "w",
        template: "https://en.wikipedia.org/wiki/Special:Search?search=%s",
        // The titles of its pages: a search for one goes to the page.
        suggestions: Some(
            "https://en.wikipedia.org/w/api.php?action=opensearch&format=json&namespace=0&limit=10&search=%s",
        ),
    },
    SearchEngine {
        name: "GitHub",
        bang: "gh",
        template: "https://github.com/search?q=%s",
        suggestions: None,
    },
    SearchEngine {
        name: "YouTube",
        bang: "yt",
        template: "https://www.youtube.com/results?search_query=%s",
        // YouTube suggests from an address of Google's, not from its own.
        suggestions: None,
    },
    SearchEngine {
        name: "MDN",
        bang: "mdn",
        template: "https://developer.mozilla.org/search?q=%s",
        suggestions: None,
    },
    SearchEngine {
        name: "crates.io",
        bang: "crates",
        template: "https://crates.io/search?q=%s",
        suggestions: None,
    },
    SearchEngine {
        name: "npm",
        bang: "npm",
        template: "https://www.npmjs.com/search?q=%s",
        suggestions: None,
    },
];

/// The engine with this bang, whatever its case.
pub fn search_engine(bang: &str) -> Option<&'static SearchEngine> {
    SEARCH_ENGINES
        .iter()
        .find(|engine| engine.bang.eq_ignore_ascii_case(bang))
}

/// Reads typed text. A search without a bang goes to `search`. `None` when
/// there is nothing to act on.
pub fn resolve(input: &str, search: &'static SearchEngine) -> Option<Destination> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if let Some(search) = bang_search(input) {
        return Some(search);
    }
    if let Some(url) = as_address(input) {
        return Some(Destination::Address(url));
    }
    Some(Destination::Search {
        query: input.to_string(),
        engine: search,
    })
}

/// A `!bang` word names the site to search; the rest of the text is the query.
fn bang_search(input: &str) -> Option<Destination> {
    let (engine, bang_word) = input.split_whitespace().find_map(|word| {
        let engine = search_engine(word.strip_prefix('!')?)?;
        Some((engine, word))
    })?;
    let query = input
        .split_whitespace()
        .filter(|word| !std::ptr::eq(*word, bang_word))
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return None;
    }
    Some(Destination::Search { query, engine })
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
        let wikipedia = search_engine("W").expect("a known engine");
        assert_eq!(
            super::resolve("rust book", wikipedia),
            Some(Destination::Search {
                query: "rust book".into(),
                engine: wikipedia
            })
        );
        // A bang still wins over it.
        assert_eq!(
            super::resolve("!gh rust", wikipedia).map(|destination| destination.url()),
            Some("https://github.com/search?q=rust".into())
        );
    }

    fn resolve(input: &str) -> Option<Destination> {
        super::resolve(input, DEFAULT_SEARCH)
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

    fn search(input: &str) -> Option<(String, &'static str)> {
        match resolve(input)? {
            Destination::Search { query, engine } => Some((query, engine.name)),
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
            Some(("rust borrow checker".into(), "DuckDuckGo"))
        );
        assert_eq!(search("gpui"), Some(("gpui".into(), "DuckDuckGo")));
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
        assert_eq!(search("!w rust"), Some(("rust".into(), "Wikipedia")));
        assert_eq!(
            search("tokio select !gh"),
            Some(("tokio select".into(), "GitHub"))
        );
        assert_eq!(search("!G cats"), Some(("cats".into(), "Google")));
    }

    #[test]
    fn an_unknown_or_lone_bang_is_plain_text() {
        assert_eq!(
            search("!nope cats"),
            Some(("!nope cats".into(), "DuckDuckGo"))
        );
        assert_eq!(search("!w"), Some(("!w".into(), "DuckDuckGo")));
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
            search_engine(bang)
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
        let suggesting: Vec<_> = SEARCH_ENGINES
            .iter()
            .filter(|engine| engine.suggests())
            .map(|engine| engine.bang)
            .collect();
        assert_eq!(suggesting, ["ddg", "g", "w"]);
        // What is typed goes to the site searched and to no other.
        for engine in SEARCH_ENGINES {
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
}
