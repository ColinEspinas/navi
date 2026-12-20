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

/// The script run in each document.
pub const SCRIPT: &str = include_str!("logins.js");

/// The name the script is known by in the developer tools of a page.
pub const SCRIPT_NAME: &str = "navi-internal://logins.js";

/// The name of the messages the renderer sends: a kind, then what it says
/// as JSON.
pub const REPORT: &str = "navi-logins-report";

/// The name of the message that has a frame fill its login: the name, the
/// password, the origin they were chosen for, then what is filled: empty
/// for a login, `code` for a one-time code, given as the password, in the
/// field of codes the user was in.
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
    /// The user signed in with this name and password.
    Submit { username: String, password: String },
}

#[derive(Deserialize)]
struct Focused {
    field: Role,
    #[serde(flatten)]
    place: Place,
}

#[derive(Deserialize)]
struct Submitted {
    username: String,
    password: String,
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
        "submit" => {
            let submitted: Submitted = serde_json::from_str(what).ok()?;
            if submitted.password.is_empty()
                || submitted.password.len() > LONGEST
                || submitted.username.len() > LONGEST
            {
                return None;
            }
            Report::Submit {
                username: submitted.username.trim().to_string(),
                password: submitted.password,
            }
        }
        _ => return None,
    };
    match &report {
        Report::Focus { place, .. } | Report::Frame(place) if !place.is_sound() => None,
        _ => Some(report),
    }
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
            read("submit", r#"{"username":" ada ","password":" pw "}"#),
            Some(Report::Submit {
                username: "ada".into(),
                password: " pw ".into()
            })
        );
    }

    #[test]
    fn what_is_not_a_report_is_not_read() {
        assert_eq!(read("submit", r#"{"username":"ada","password":""}"#), None);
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
        let long = format!(r#"{{"username":"ada","password":"{}"}}"#, "x".repeat(2000));
        assert_eq!(read("submit", &long), None);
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
