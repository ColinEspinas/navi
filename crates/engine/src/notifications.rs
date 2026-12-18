//! The notifications pages show, as the system's own.
//!
//! On Windows, a script, `notifications.js`, runs in every document of the
//! web, in every frame, as [`crate::media`]'s does and through the same
//! renderer: it
//! puts a `Notification` of its own in the page's place, which reports what
//! the page shows to the browser with a process message, in place of the
//! window Chromium would draw. The page asks for the permission as before:
//! the script shows nothing that Chromium does not allow.
//!
//! The browser tells the application, which shows each as a notification
//! of the system's. The other way, a click on one is told to the frame that
//! showed it, whose script fires the page's `click`.
//!
//! This file reads what comes. Nothing in it touches CEF.

use serde::Deserialize;

/// The script run in each document.
pub const SCRIPT: &str = include_str!("notifications.js");

/// The name the script is known by in the developer tools of a page.
pub const SCRIPT_NAME: &str = "navi-internal://notifications.js";

/// The name of the messages the renderer sends: a notification shown or
/// closed, as JSON.
pub const REPORT: &str = "navi-notification-report";

/// The name of the message that tells a frame the user clicked one of its
/// notifications: its number, as text.
pub const CLICK: &str = "navi-notification-click";

/// The longest report read, in bytes.
const REPORT_LIMIT: usize = 8 * 1024;
/// The longest title read, in characters, and the longest text.
const LONGEST_TITLE: usize = 200;
const LONGEST_BODY: usize = 1000;

/// What a frame reports.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Report {
    /// It shows a notification, numbered in the frame.
    Shown {
        number: u64,
        title: String,
        body: String,
        /// A notification with the tag of another takes its place. Empty
        /// for none.
        tag: String,
    },
    /// It closed the one it showed with this number.
    Closed(u64),
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
enum Said {
    Show {
        id: u64,
        title: String,
        #[serde(default)]
        body: String,
        #[serde(default)]
        tag: String,
    },
    Close {
        id: u64,
    },
}

/// What `report` says, or `None` for what is not read: too long, or not
/// in the form the script writes.
pub fn read(report: &str) -> Option<Report> {
    if report.len() > REPORT_LIMIT {
        return None;
    }
    let cut = |text: String, longest: usize| -> String { text.chars().take(longest).collect() };
    Some(match serde_json::from_str(report).ok()? {
        Said::Show {
            id,
            title,
            body,
            tag,
        } => Report::Shown {
            number: id,
            title: cut(title, LONGEST_TITLE),
            body: cut(body, LONGEST_BODY),
            tag: cut(tag, LONGEST_TITLE),
        },
        Said::Close { id } => Report::Closed(id),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_script_writes_is_read() {
        assert_eq!(
            read(
                r#"{"kind":"show","id":3,"title":"Build finished","body":"All green","tag":"ci"}"#
            ),
            Some(Report::Shown {
                number: 3,
                title: "Build finished".to_string(),
                body: "All green".to_string(),
                tag: "ci".to_string(),
            })
        );
        assert_eq!(read(r#"{"kind":"close","id":3}"#), Some(Report::Closed(3)));
        // A body and a tag may be left out.
        assert_eq!(
            read(r#"{"kind":"show","id":1,"title":"Hi"}"#),
            Some(Report::Shown {
                number: 1,
                title: "Hi".to_string(),
                body: String::new(),
                tag: String::new(),
            })
        );
    }

    #[test]
    fn what_is_not_in_the_script_form_is_not_read() {
        assert_eq!(read("not JSON"), None);
        assert_eq!(read(r#"{"kind":"shout","id":1}"#), None);
        assert_eq!(read(r#"{"kind":"show","title":"no number"}"#), None);
        let long = format!(
            r#"{{"kind":"show","id":1,"title":"{}"}}"#,
            "x".repeat(REPORT_LIMIT)
        );
        assert_eq!(read(&long), None);
    }

    #[test]
    fn a_long_title_is_cut() {
        let report = format!(r#"{{"kind":"show","id":1,"title":"{}"}}"#, "é".repeat(500));
        let Some(Report::Shown { title, .. }) = read(&report) else {
            panic!("read");
        };
        assert_eq!(title.chars().count(), LONGEST_TITLE);
    }
}
