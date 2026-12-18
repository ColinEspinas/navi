//! What a view is lent by the browser it runs in: the [`Host`].
//!
//! The view reads the tabs and the spaces of its window, asks for commands
//! to run and addresses to open, keeps a small store of its own, tells the
//! user a few words, and asks the hosts its mod declares for what they
//! hold. It reaches nothing else: no other site, no programs, no files.

use serde::Serialize;

/// A tab of the window, as a view reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tab {
    /// Stays the tab's while the window is open.
    pub id: u64,
    pub title: String,
    pub address: String,
    pub pinned: bool,
    /// The tab the window shows.
    pub active: bool,
    /// Put to sleep: it has no page until it is shown again.
    pub asleep: bool,
    /// The id of the space it is in.
    pub space: u64,
}

/// A space of the window, as a view reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// The space whose tabs the window shows.
    pub shown: bool,
}

/// What a view's window lends it. The browser holds one for each view.
///
/// A view calls it while one of its own functions runs: what it asks to be
/// done (a command, an address) is best kept and done once the view has
/// returned, by the one that called the view.
pub trait Host {
    /// The tabs of the window, in their order, those of every space.
    fn tabs(&self) -> Vec<Tab>;

    /// The spaces of the window, in their order.
    fn spaces(&self) -> Vec<Space>;

    /// Runs the command of this name, as a mod's `keys` names commands.
    /// Says why not when there is no such command.
    fn run(&mut self, command: &str) -> Result<(), String>;

    /// Opens this address in a tab of its own. Says why not when it cannot
    /// be opened.
    fn open(&mut self, address: &str) -> Result<(), String>;

    /// What the view's store holds, as it was last written: a JSON object,
    /// or nothing yet.
    fn read_store(&self) -> Option<String>;

    /// Keeps what the view's store holds now, a JSON object.
    fn write_store(&mut self, json: String);

    /// What the view says of itself, for whoever reads the log.
    fn log(&self, message: &str);

    /// Whether fndn has an icon of this name.
    fn knows_icon(&self, name: &str) -> bool;

    /// The values of the options of the window's layout, by key: a JSON
    /// object of switches (`true` or `false`) and choices (the value
    /// chosen).
    fn layout_options(&self) -> String {
        "{}".to_string()
    }

    /// What each of the mod's options is now, as a JSON object: what the
    /// user chose, or the manifest's default. None for a mod without.
    fn options(&self) -> String {
        "{}".to_string()
    }

    /// Opens the view `view` of the same mod over the window, as the
    /// popover or the dialog its mod says it is. Says why not when it
    /// cannot be opened.
    fn open_overlay(&mut self, view: &str) -> Result<(), String> {
        Err(format!("there is no view {view:?} to open over the window"))
    }

    /// Closes the view of the mod that is open over the window, if any.
    fn close_overlay(&mut self) {}

    /// Tells the user `text` for a moment, as the browser tells its own
    /// notices, with a button for `action` when there is one: pressed, it
    /// is handed back with [`View::toast_action`](crate::View::toast_action).
    /// The view keeps its notices from coming too often itself.
    fn toast(&mut self, text: &str, action: Option<&str>);

    /// Sends `request`, numbered `id` among the view's: its answer is
    /// handed back with [`View::fetched`](crate::View::fetched). Says why
    /// not when it may not be sent: an address that is not one of the
    /// hosts its mod declares, for one.
    fn fetch(&mut self, id: u32, request: Request) -> Result<(), String>;
}

/// A request a view sends with `cx.fetch`, checked for its form: the
/// method is one of [`METHODS`], the headers are ones a view may give, and
/// only a request that may have a body has one. Its address is the host's
/// to check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

/// The methods a view's request may have.
pub const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];
/// The most headers a request has.
const MOST_HEADERS: usize = 32;
/// The longest body a request sends, in bytes.
pub const LONGEST_BODY: usize = 256 * 1024;

impl Request {
    /// The request, when a view may send it as it is.
    pub(crate) fn checked(
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Option<String>,
    ) -> Result<Self, String> {
        if !METHODS.contains(&method.as_str()) {
            return Err(format!(
                "the method is one of {}, not {method:?}",
                METHODS.join(", ")
            ));
        }
        if headers.len() > MOST_HEADERS {
            return Err(format!("a request has at most {MOST_HEADERS} headers"));
        }
        for (name, value) in &headers {
            if let Some(problem) = header_problem(name, value) {
                return Err(format!("the header {name:?} {problem}"));
            }
        }
        if let Some(body) = &body {
            if matches!(method.as_str(), "GET" | "HEAD") {
                return Err(format!("a {method} request has no body"));
            }
            if body.len() > LONGEST_BODY {
                return Err(format!(
                    "the body is longer than {} KiB",
                    LONGEST_BODY / 1024
                ));
            }
        }
        Ok(Self {
            method,
            url,
            headers,
            body,
        })
    }
}

/// What is wrong with a header a view gives, if anything. The browser says
/// who it is, how long the body is and how the connection goes: a view
/// gives none of that, nor cookies.
fn header_problem(name: &str, value: &str) -> Option<&'static str> {
    let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
    if name.is_empty() || !name.chars().all(token) {
        return Some("is not a header's name");
    }
    if value.contains(['\r', '\n', '\0']) {
        return Some("has a line break in its value");
    }
    let lower = name.to_ascii_lowercase();
    let kept = [
        "host",
        "cookie",
        "cookie2",
        "connection",
        "content-length",
        "transfer-encoding",
        "upgrade",
        "keep-alive",
        "te",
        "trailer",
        "expect",
        "origin",
        "referer",
        "via",
        "dnt",
    ];
    if kept.contains(&lower.as_str()) || lower.starts_with("proxy-") || lower.starts_with("sec-") {
        return Some("is the browser's to give");
    }
    None
}

/// What answered a view's request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Response {
    pub status: u16,
    /// By their names, in lower case.
    pub headers: std::collections::BTreeMap<String, String>,
    /// The content, read as text.
    pub body: String,
}

#[cfg(test)]
mod tests {
    use super::Request;

    fn request(
        method: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Request, String> {
        Request::checked(
            method.into(),
            "https://api.example.com/".into(),
            headers
                .iter()
                .map(|(name, value)| (name.to_string(), value.to_string()))
                .collect(),
            body.map(Into::into),
        )
    }

    #[test]
    fn a_request_has_a_method_of_the_web_and_a_body_only_where_one_goes() {
        assert!(request("POST", &[("Content-Type", "application/json")], Some("{}")).is_ok());
        assert!(
            request("FLY", &[], None)
                .expect_err("refused")
                .contains("method")
        );
        assert!(
            request("GET", &[], Some("x"))
                .expect_err("refused")
                .contains("no body")
        );
        let long = "x".repeat(super::LONGEST_BODY + 1);
        assert!(
            request("PUT", &[], Some(&long))
                .expect_err("refused")
                .contains("KiB")
        );
    }

    #[test]
    fn a_view_gives_no_cookie_nor_what_the_browser_says_of_itself() {
        for name in [
            "Cookie",
            "host",
            "Proxy-Authorization",
            "Sec-Fetch-Site",
            "Origin",
        ] {
            assert!(
                request("GET", &[(name, "x")], None)
                    .expect_err("refused")
                    .contains("browser's"),
                "{name}"
            );
        }
        assert!(request("GET", &[("Authorization", "Bearer t")], None).is_ok());
        assert!(
            request("GET", &[("X-Key", "a\r\nCookie: b")], None)
                .expect_err("refused")
                .contains("line break")
        );
        assert!(
            request("GET", &[("Bad Name", "x")], None)
                .expect_err("refused")
                .contains("name")
        );
    }
}
