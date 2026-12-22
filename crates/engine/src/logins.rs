//! Hearing the login forms of pages, and filling them.
//!
//! # The channel, and why a page cannot use it to speak for another
//!
//! A script, `logins.js`, runs in every document of the web, in every frame,
//! as the engine's renderer makes the document's context: before any script
//! of the page. The renderer gives it a function of its own that sends a
//! message to the browser process, and the script keeps that function in a
//! closure that no script of the page can reach. It listens to what the
//! user does in the document's login fields, and to nothing a script made
//! up: an event a script dispatches is not trusted, and is not heard.
//!
//! The message is CEF's process message, which Chromium carries from the
//! frame that sent it to the browser process. The browser hears it with the
//! frame it came from, as the browser process knows that frame: its origin is
//! read there, from the address the browser committed for it, and never
//! from the message. So a page that found a way to send one anyway (or a
//! renderer taken over by a page) could only speak of its own origin, and
//! the user is asked before anything it says is kept.
//!
//! Filling goes the other way: the browser sends a message to the one frame
//! the user is in, which it names; the renderer has the script fill the
//! fields, if the document there is still of the origin the login was
//! chosen for. Nothing is filled that the user did not choose.
//!
//! This file reads what comes and builds what goes. Nothing in it touches
//! CEF.

use serde::Deserialize;
use std::time::{Duration, Instant};

/// The script run in each document: `logins.js`, given `login_fields.js` as its `tellApart`.
pub const SCRIPT: &str = concat!(
    "((tellApart) => ",
    include_str!("logins.js"),
    ")(",
    include_str!("login_fields.js"),
    ")"
);

/// The name the script is known by in the developer tools of a page.
pub const SCRIPT_NAME: &str = "navi-internal://logins.js";

/// The name of the messages the renderer sends: a kind, then what it says
/// as JSON.
pub const REPORT: &str = "navi-logins-report";

/// The name of the message that has a frame fill its login: the name, the
/// password, the origin they were chosen for, then what is filled: empty
/// for a login, `code` for a one-time code, given as the password, in the
/// field of codes the user was in, `strong` for a new password.
pub const FILL: &str = "navi-logins-fill";

/// The longest report read, in bytes.
const REPORT_LIMIT: usize = 8 * 1024;
/// The longest name or password read.
const LONGEST: usize = 1024;

/// A rectangle as a document places it, in its own CSS pixels, from the top
/// left corner of its frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Place {
    /// Whether every side of it is a number a page could be: a page may
    /// say anything.
    fn is_sound(&self) -> bool {
        let sane = |value: f64| value.is_finite() && value.abs() < 1e6;
        sane(self.x) && sane(self.y) && sane(self.width) && sane(self.height)
    }
}

/// What a field of a login is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    Username,
    Password,
    /// A field for a one-time code.
    Code,
}

/// What a frame tells.
#[derive(Debug, PartialEq)]
pub enum Report {
    /// The user went into a field of a login, at this place in the frame.
    Focus { role: Role, place: Place },
    /// The user went into a frame inside this one, whose content starts at
    /// this place.
    Frame(Place),
    /// The field the user was in moved, or they left it.
    Leave,
    /// The user went into a field for a new password, which asks this of it.
    Fresh { asks: Asks, place: Place },
    /// The user is in a field that has the strong password the browser made,
    /// as they changed it since.
    Strong {
        username: String,
        password: String,
        place: Place,
    },
    /// The user gave their name in the first of two steps.
    Name(String),
    /// The user sent a form with a password.
    Submit(Sent),
    /// What became of the form sent, in the document it was sent from.
    Settled { taken: bool },
    /// What a document asks, once it is there.
    Forms(Forms),
}

/// What a field for a new password asks of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Asks {
    /// The name typed in the form by then.
    pub username: String,
    /// Its `passwordrules`, as the page has them.
    pub rules: String,
    /// The rules its `pattern` was found to come to, in the same format.
    pub pattern: String,
    /// The lengths it takes; below 1 when it says none.
    pub min: i64,
    pub max: i64,
}

/// What a form with a password does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    SignIn,
    SignUp,
    Change,
}

/// What the user sent in a form with a password.
#[derive(Clone, PartialEq, Eq, Deserialize)]
pub struct Sent {
    pub username: String,
    /// The new password, in a form that asks for one.
    pub password: String,
    /// The current one, in a form that changes it.
    pub current: String,
    pub kind: Kind,
}

/// The passwords are not for a log.
impl std::fmt::Debug for Sent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sent")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// What a document asks, once it is there.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Forms {
    /// How the server answered with it, as HTTP has it; 0 when not known.
    pub status: u16,
    /// Its forms with a password.
    pub kinds: Vec<Kind>,
    /// It shows an error beside them.
    pub refused: bool,
}

/// How long what was sent waits to be known taken or refused: a sign-in may
/// go through other sites, and the user may be asked for a code there.
const WAITS: Duration = Duration::from_secs(120);

/// What the user sent in a page and is not known to be taken yet. It
/// outlives the document it was sent from: the next one tells.
#[derive(Default)]
pub struct Outcome<At> {
    waiting: Option<(At, Sent, Instant)>,
}

impl<At> Outcome<At> {
    pub fn new() -> Self {
        Self { waiting: None }
    }

    /// The user sent `sent` from the frame `at`. What they sent before was
    /// not taken, or they would not be asked again.
    pub fn sent(&mut self, at: At, sent: Sent, now: Instant) {
        self.waiting = Some((at, sent, now));
    }

    /// Where what waits was sent from.
    pub fn from(&self) -> Option<&At> {
        self.waiting.as_ref().map(|(at, ..)| at)
    }

    /// The document it was sent from says what became of it. Gives what the
    /// site took.
    pub fn settled(&mut self, taken: bool, now: Instant) -> Option<(At, Sent)> {
        let (at, sent, since) = self.waiting.take()?;
        (taken && now.duration_since(since) < WAITS).then_some((at, sent))
    }

    /// Another document is there, of the origin it was sent from or not,
    /// and asks `forms`. As in Chrome, a site that answers with an error, or
    /// asks for the same again, did not take it.
    pub fn document(
        &mut self,
        forms: &Forms,
        same_origin: bool,
        now: Instant,
    ) -> Option<(At, Sent)> {
        let (_, sent, _) = self.waiting.as_ref()?;
        let again = same_origin && forms.kinds.contains(&sent.kind);
        let refused = match sent.kind {
            Kind::SignIn | Kind::SignUp => again,
            // A form to change a password is often shown again, emptied,
            // once it did.
            Kind::Change => again && forms.refused,
        };
        self.settled(!refused && forms.status < 400, now)
    }
}

#[derive(Deserialize)]
struct Focused {
    field: Role,
    #[serde(flatten)]
    place: Place,
}

#[derive(Deserialize)]
struct Asked {
    #[serde(flatten)]
    asks: Asks,
    #[serde(flatten)]
    place: Place,
}

#[derive(Deserialize)]
struct Held {
    username: String,
    password: String,
    #[serde(flatten)]
    place: Place,
}

#[derive(Deserialize)]
struct Named {
    username: String,
}

#[derive(Deserialize)]
struct Settled {
    taken: bool,
}

/// Reads what a frame tells, or `None` when it is not something told.
pub fn read(kind: &str, what: &str) -> Option<Report> {
    if what.len() > REPORT_LIMIT {
        return None;
    }
    let report = match kind {
        "focus" => {
            let focused: Focused = serde_json::from_str(what).ok()?;
            Report::Focus {
                role: focused.field,
                place: focused.place,
            }
        }
        "frame" => Report::Frame(serde_json::from_str(what).ok()?),
        "leave" => Report::Leave,
        "fresh" => {
            let asked: Asked = serde_json::from_str(what).ok()?;
            Report::Fresh {
                asks: asked.asks,
                place: asked.place,
            }
        }
        "strong" => {
            let held: Held = serde_json::from_str(what).ok()?;
            if !fits(&held.username, &held.password) {
                return None;
            }
            Report::Strong {
                username: held.username.trim().to_string(),
                password: held.password,
                place: held.place,
            }
        }
        "name" => {
            let named: Named = serde_json::from_str(what).ok()?;
            let name = named.username.trim();
            if name.is_empty() || name.len() > LONGEST {
                return None;
            }
            Report::Name(name.to_string())
        }
        "submit" => {
            let mut sent: Sent = serde_json::from_str(what).ok()?;
            if !fits(&sent.username, &sent.password) || sent.current.len() > LONGEST {
                return None;
            }
            sent.username = sent.username.trim().to_string();
            Report::Submit(sent)
        }
        "settled" => {
            let settled: Settled = serde_json::from_str(what).ok()?;
            Report::Settled {
                taken: settled.taken,
            }
        }
        "forms" => Report::Forms(serde_json::from_str(what).ok()?),
        _ => return None,
    };
    match &report {
        Report::Focus { place, .. }
        | Report::Fresh { place, .. }
        | Report::Strong { place, .. }
        | Report::Frame(place)
            if !place.is_sound() =>
        {
            None
        }
        _ => Some(report),
    }
}

/// Whether a name and a password are ones a user could have: there is a
/// password, and neither is longer than any site takes.
fn fits(username: &str, password: &str) -> bool {
    !password.is_empty() && password.len() <= LONGEST && username.len() <= LONGEST
}

/// The origin of the document at `url`, as the web writes origins
/// (`https://example.com`, `http://localhost:8080`), or `None` for a
/// document that is not of the web: logins are only ever heard from and
/// filled in those.
pub fn origin_of(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return None;
    }
    match url.origin() {
        origin @ url::Origin::Tuple(..) => Some(origin.ascii_serialization()),
        url::Origin::Opaque(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_the_user_went_into_is_read_with_its_place() {
        assert_eq!(
            read(
                "focus",
                r#"{"field":"password","x":10.5,"y":20,"width":200,"height":30}"#
            ),
            Some(Report::Focus {
                role: Role::Password,
                place: Place {
                    x: 10.5,
                    y: 20.,
                    width: 200.,
                    height: 30.
                }
            })
        );
    }

    #[test]
    fn a_sign_in_is_read_with_its_name_trimmed() {
        assert_eq!(
            read(
                "submit",
                r#"{"username":" ada ","password":" pw ","current":"","kind":"signin"}"#
            ),
            Some(Report::Submit(sent(Kind::SignIn)))
        );
        assert_eq!(read("name", r#"{"username":" "}"#), None);
        assert_eq!(
            read("name", r#"{"username":" ada "}"#),
            Some(Report::Name("ada".into()))
        );
    }

    fn sent(kind: Kind) -> Sent {
        Sent {
            username: "ada".into(),
            password: " pw ".into(),
            current: String::new(),
            kind,
        }
    }

    #[test]
    fn what_is_asked_of_a_new_password_is_read() {
        let read = read(
            "fresh",
            r#"{"username":"ada","rules":"minlength: 9;","pattern":"","min":-1,"max":12,
                "x":1,"y":2,"width":3,"height":4}"#,
        );
        let Some(Report::Fresh { asks, place }) = read else {
            panic!("{read:?}");
        };
        assert_eq!(
            (asks.rules.as_str(), asks.min, asks.max),
            ("minlength: 9;", -1, 12)
        );
        assert_eq!(place.width, 3.);
    }

    #[test]
    fn a_password_sent_is_not_written_in_a_log() {
        assert!(!format!("{:?}", sent(Kind::SignIn)).contains("pw"));
    }

    /// What is offered to be saved once `kind` was sent, and the next
    /// document, answered with `status`, asks for `kinds`.
    fn taken(kind: Kind, status: u16, kinds: &[Kind], refused: bool, same_origin: bool) -> bool {
        let now = Instant::now();
        let mut outcome = Outcome::new();
        outcome.sent((), sent(kind), now);
        let forms = Forms {
            status,
            kinds: kinds.to_vec(),
            refused,
        };
        let taken = outcome.document(&forms, same_origin, now).is_some();
        assert!(outcome.from().is_none(), "it is known by then");
        taken
    }

    #[test]
    fn a_password_is_taken_when_the_next_document_does_not_ask_for_it_again() {
        use Kind::*;
        assert!(taken(SignIn, 200, &[], false, true));
        assert!(taken(SignIn, 0, &[], false, true), "a status not known");
        assert!(!taken(SignIn, 200, &[SignIn], false, true));
        assert!(!taken(SignIn, 401, &[], false, true));
        assert!(!taken(SignIn, 500, &[], false, true));
        // Signed up, and asked to sign in with it.
        assert!(taken(SignUp, 200, &[SignIn], false, true));
        assert!(!taken(SignUp, 200, &[SignUp], true, true));
        // Sent on to another site, which has a form of its own.
        assert!(taken(SignIn, 200, &[SignIn], false, false));
        // The form to change it is there again, emptied, or with an error.
        assert!(taken(Change, 200, &[Change], false, true));
        assert!(!taken(Change, 200, &[Change], true, true));
    }

    #[test]
    fn what_the_document_itself_says_of_it_is_believed_for_a_while() {
        let now = Instant::now();
        let mut outcome = Outcome::new();
        assert!(outcome.settled(true, now).is_none(), "nothing was sent");
        outcome.sent(1, sent(Kind::SignIn), now);
        assert!(outcome.settled(false, now).is_none());
        assert!(
            outcome.settled(true, now).is_none(),
            "it was refused before"
        );
        outcome.sent(2, sent(Kind::SignIn), now);
        assert_eq!(outcome.settled(true, now).map(|(at, _)| at), Some(2));
        outcome.sent(3, sent(Kind::SignIn), now);
        assert!(outcome.settled(true, now + WAITS).is_none(), "too long ago");
    }

    #[test]
    fn what_is_not_a_report_is_not_read() {
        let submit = |password: &str| {
            let what = format!(
                r#"{{"username":"ada","password":"{password}","current":"","kind":"signin"}}"#
            );
            read("submit", &what)
        };
        assert!(submit("x").is_some());
        assert_eq!(submit(""), None);
        assert_eq!(
            read(
                "focus",
                r#"{"field":"other","x":0,"y":0,"width":1,"height":1}"#
            ),
            None
        );
        assert_eq!(
            read(
                "focus",
                r#"{"field":"code","x":1,"y":2,"width":3,"height":4}"#
            ),
            Some(Report::Focus {
                role: Role::Code,
                place: Place {
                    x: 1.,
                    y: 2.,
                    width: 3.,
                    height: 4.
                }
            })
        );
        assert_eq!(read("focus", "not json"), None);
        assert_eq!(read("shout", "{}"), None);
        assert_eq!(submit(&"x".repeat(2000)), None);
        assert_eq!(read("submit", &"x".repeat(REPORT_LIMIT + 1)), None);
    }

    #[test]
    fn a_place_no_page_could_have_is_not_read() {
        assert_eq!(
            read("frame", r#"{"x":1e300,"y":0,"width":1,"height":1}"#),
            None
        );
        assert!(read("frame", r#"{"x":1,"y":2,"width":3,"height":4}"#).is_some());
    }

    #[test]
    fn only_documents_of_the_web_have_an_origin() {
        assert_eq!(
            origin_of("https://Example.com:443/login?x=1").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of("http://127.0.0.1:8000/").as_deref(),
            Some("http://127.0.0.1:8000")
        );
        assert_eq!(origin_of("data:text/html,x"), None);
        assert_eq!(origin_of("file:///C:/x.html"), None);
        assert_eq!(origin_of("about:blank"), None);
    }

    #[test]
    fn the_script_is_a_function_of_what_reports() {
        assert!(SCRIPT.contains("(report) =>"));
    }
}
