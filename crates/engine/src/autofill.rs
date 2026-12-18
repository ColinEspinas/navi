//! Hearing the forms of pages that may ask for an address or a card, and
//! filling them.
//!
//! The channel is the one of the login forms (see [`crate::logins`]): a
//! script, `autofill.js`, runs in every document of the web, in every frame,
//! before any script of the page, and tells the browser through a function
//! of the engine's that no script of the page can reach. The browser hears
//! it as the word of the frame it came from, whose origin it reads itself.
//!
//! What the script tells of a form as the user goes into one of its fields
//! is how its fields are described, never what is in them: the browser
//! reads what each asks for. What is in them is told once the user sent the
//! form. Filling goes the other way, to the one frame the user is in, and
//! only once its document is still of the origin it was asked for.
//!
//! This file reads what comes and builds what goes. Nothing in it touches
//! CEF.

use crate::{FormField, FormFill, logins::Place};
use serde::{Deserialize, Serialize};

/// The script run in each document.
pub const SCRIPT: &str = include_str!("autofill.js");

/// The name the script is known by in the developer tools of a page.
pub const SCRIPT_NAME: &str = "navi-internal://autofill.js";

/// The name of the messages the renderer sends: a kind, then what it says
/// as JSON.
pub const REPORT: &str = "navi-autofill-report";

/// The name of the message that has a frame fill its form: what goes in
/// which field as JSON, then the origin it was chosen for.
pub const FILL: &str = "navi-autofill-fill";

/// The longest report read, in bytes: a form of many fields, described.
const REPORT_LIMIT: usize = 128 * 1024;
/// The most fields of a form read.
const MOST_FIELDS: usize = 150;
/// The longest text of a field read.
const LONGEST: usize = 200;

/// What a frame tells.
#[derive(Debug, PartialEq)]
pub enum Report {
    /// The user went into the field at `focused` among `fields`, the
    /// fields of its form, at this place in the frame.
    Focus {
        fields: Vec<FormField>,
        focused: usize,
        place: Place,
    },
    /// The field the user was in moved, or they left it or typed in it.
    Leave,
    /// The user sent a form whose fields held this.
    Submit(Vec<(FormField, String)>),
}

#[derive(Deserialize)]
struct Described {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    autocomplete: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    id: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    placeholder: String,
    #[serde(default)]
    max_length: Option<u32>,
    #[serde(default)]
    value: Option<String>,
}

impl Described {
    /// The field as the browser has it, every text cut to what is read.
    fn field(self) -> (FormField, Option<String>) {
        let cut = |text: String| text.chars().take(LONGEST).collect::<String>();
        (
            FormField {
                kind: cut(self.kind),
                autocomplete: cut(self.autocomplete),
                name: cut(self.name),
                id: cut(self.id),
                label: cut(self.label),
                placeholder: cut(self.placeholder),
                max_length: self.max_length,
            },
            self.value.map(cut),
        )
    }
}

#[derive(Deserialize)]
struct Focused {
    fields: Vec<Described>,
    focused: usize,
    #[serde(flatten)]
    place: Place,
}

#[derive(Deserialize)]
struct Submitted {
    fields: Vec<Described>,
}

/// Reads what a frame tells, or `None` when it is not something told.
pub fn read(kind: &str, what: &str) -> Option<Report> {
    if what.len() > REPORT_LIMIT {
        return None;
    }
    match kind {
        "focus" => {
            let focused: Focused = serde_json::from_str(what).ok()?;
            let sound = |value: f64| value.is_finite() && value.abs() < 1e6;
            let place = focused.place;
            if focused.fields.len() > MOST_FIELDS
                || focused.focused >= focused.fields.len()
                || ![place.x, place.y, place.width, place.height]
                    .into_iter()
                    .all(sound)
            {
                return None;
            }
            Some(Report::Focus {
                fields: focused
                    .fields
                    .into_iter()
                    .map(|field| field.field().0)
                    .collect(),
                focused: focused.focused,
                place,
            })
        }
        "leave" => Some(Report::Leave),
        "submit" => {
            let submitted: Submitted = serde_json::from_str(what).ok()?;
            if submitted.fields.len() > MOST_FIELDS {
                return None;
            }
            Some(Report::Submit(
                submitted
                    .fields
                    .into_iter()
                    .map(|field| {
                        let (field, value) = field.field();
                        (field, value.unwrap_or_default())
                    })
                    .collect(),
            ))
        }
        _ => None,
    }
}

#[derive(Serialize)]
struct Sent<'a> {
    index: usize,
    values: &'a [String],
}

/// What goes in which field, as the script reads it.
pub fn fills_json(fills: &[FormFill]) -> String {
    let sent: Vec<Sent> = fills
        .iter()
        .map(|fill| Sent {
            index: fill.index,
            values: &fill.values,
        })
        .collect();
    serde_json::to_string(&sent).unwrap_or_else(|_| "[]".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_field_the_user_went_into_is_read_with_its_form() {
        let report = read(
            "focus",
            r#"{"fields":[{"kind":"text","autocomplete":"given-name","name":"first","id":"",
                "label":"First name","placeholder":"","max_length":null},
                {"kind":"select","name":"country"}],
               "focused":1,"x":10,"y":20,"width":200,"height":30}"#,
        );
        let Some(Report::Focus {
            fields,
            focused,
            place,
        }) = report
        else {
            panic!("a focus is read: {report:?}");
        };
        assert_eq!(focused, 1);
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].autocomplete, "given-name");
        assert_eq!(fields[1].kind, "select");
        assert_eq!(place.width, 200.);
    }

    #[test]
    fn a_form_sent_is_read_with_its_values() {
        let report = read(
            "submit",
            r#"{"fields":[{"kind":"text","name":"city","value":"Paris"},{"kind":"text","name":"zip"}]}"#,
        );
        let Some(Report::Submit(fields)) = report else {
            panic!("a submit is read: {report:?}");
        };
        assert_eq!(fields[0].1, "Paris");
        assert_eq!(fields[1].1, "");
    }

    #[test]
    fn what_is_not_a_report_is_not_read() {
        assert_eq!(read("focus", "not json"), None);
        assert_eq!(
            read(
                "focus",
                r#"{"fields":[],"focused":0,"x":0,"y":0,"width":1,"height":1}"#
            ),
            None
        );
        assert_eq!(
            read(
                "focus",
                r#"{"fields":[{"kind":"text"}],"focused":0,"x":1e300,"y":0,"width":1,"height":1}"#
            ),
            None
        );
        assert_eq!(read("shout", "{}"), None);
        assert_eq!(read("submit", &"x".repeat(REPORT_LIMIT + 1)), None);
        let many = format!(
            r#"{{"fields":[{}]}}"#,
            vec![r#"{"kind":"text"}"#; MOST_FIELDS + 1].join(",")
        );
        assert_eq!(read("submit", &many), None);
    }

    #[test]
    fn a_long_text_is_cut() {
        let long = "x".repeat(500);
        let report = read(
            "submit",
            &format!(r#"{{"fields":[{{"kind":"text","label":"{long}","value":"{long}"}}]}}"#),
        );
        let Some(Report::Submit(fields)) = report else {
            panic!("a submit is read");
        };
        assert_eq!(fields[0].0.label.len(), LONGEST);
        assert_eq!(fields[0].1.len(), LONGEST);
    }

    #[test]
    fn fills_are_written_for_the_script() {
        let fills = [FormFill {
            index: 2,
            values: vec!["04".into(), "4".into()],
        }];
        assert_eq!(fills_json(&fills), r#"[{"index":2,"values":["04","4"]}]"#);
    }

    #[test]
    fn the_script_is_a_function_of_what_reports() {
        assert!(SCRIPT.contains("(report) =>"));
        assert!(SCRIPT.contains("fill(fills, origin)"));
    }
}
