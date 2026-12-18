//! The options a mod declares: what the user can change of it without
//! touching its files.
//!
//! A manifest declares them under `options`, each with a key, a kind and a
//! label: a switch, a number, a choice among a few values, or a short text.
//! They are written as a layout's options are (`description`, and choices
//! of a `value` and a `label`), with numbers and texts besides.
//! The Mods page shows a control for each under the mod, and keeps what the
//! user chose in the settings. A mod's views read the values as
//! `cx.options()`, its site scripts as `navi.options`.
//!
//! An option is read as strictly as the rest of the manifest: a kind that
//! is not one of these, a field another kind has, a default that does not
//! fit, refuses the whole file. What the user chose and no longer fits (a
//! choice the mod took away, a number now out of bounds) gives way to the
//! default.

use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::{Map, Value};
use std::fmt;

/// The most options a mod declares.
pub const MOST_OPTIONS: usize = 24;
/// The longest key of an option.
const KEY_LENGTH: usize = 40;
/// The longest label, of an option or of a choice, and the longest value.
const LABEL_LENGTH: usize = 40;
/// The longest line under a label.
const DESCRIPTION_LENGTH: usize = 120;
/// The longest unit of a number.
const UNIT_LENGTH: usize = 12;
/// The most choices of a choice, and the fewest.
const MOST_CHOICES: usize = 12;
const FEWEST_CHOICES: usize = 2;
/// The longest text an option of text holds.
pub const TEXT_LENGTH: usize = 200;

/// The options of a mod, in the order its manifest declares them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options(Vec<ModOption>);

/// One option.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModOption {
    /// What the views and the scripts know it by.
    pub key: String,
    /// What the user reads beside its control.
    pub label: String,
    /// A line under the label.
    pub description: Option<String>,
    pub kind: Kind,
    /// What it is until the user changes it.
    pub default: Value,
}

/// What an option holds, and how the user changes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// On or off.
    Switch,
    /// A number, within bounds when the manifest gives them, moved by
    /// `step` from the buttons and the arrow keys.
    Number {
        min: Option<f64>,
        max: Option<f64>,
        step: f64,
        /// What the number counts, shown after it: "min", "px".
        unit: Option<String>,
    },
    /// One of a few values, each shown by its label.
    Choice { choices: Vec<Choice> },
    /// A short line of text.
    Text { placeholder: Option<String> },
}

/// One of the values of a choice.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    /// What the views and the scripts read.
    pub value: String,
    /// What the user reads.
    pub label: String,
}

// The numbers of a manifest are JSON's, never NaN.
impl Eq for Kind {}

impl Options {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &ModOption> {
        self.0.iter()
    }

    /// The option of this key.
    pub fn get(&self, key: &str) -> Option<&ModOption> {
        self.0.iter().find(|option| option.key == key)
    }

    /// What each option is now: what the user chose, where it still fits,
    /// and the default for the rest. What they chose of an option the mod
    /// no longer has is left out.
    pub fn values(&self, chosen: Option<&Map<String, Value>>) -> Map<String, Value> {
        self.0
            .iter()
            .map(|option| {
                let value = chosen
                    .and_then(|chosen| chosen.get(&option.key))
                    .filter(|value| option.fits(value))
                    .unwrap_or(&option.default);
                (option.key.clone(), value.clone())
            })
            .collect()
    }
}

impl ModOption {
    /// Whether `value` is one this option can hold.
    pub fn fits(&self, value: &Value) -> bool {
        match &self.kind {
            Kind::Switch => value.is_boolean(),
            Kind::Number { min, max, .. } => value.as_f64().is_some_and(|number| {
                number.is_finite()
                    && min.is_none_or(|min| number >= min)
                    && max.is_none_or(|max| number <= max)
            }),
            Kind::Choice { choices } => value
                .as_str()
                .is_some_and(|chosen| choices.iter().any(|choice| choice.value == chosen)),
            Kind::Text { .. } => value
                .as_str()
                .is_some_and(|text| text.chars().count() <= TEXT_LENGTH),
        }
    }
}

/// A number as JSON writes it: a whole number without a point.
pub fn number(value: f64) -> Value {
    // Whole numbers JSON and JavaScript hold exactly.
    const EXACT: f64 = 9_007_199_254_740_992.;
    if value.fract() == 0. && value.abs() < EXACT {
        Value::from(value as i64)
    } else {
        serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
    }
}

/// The options as a manifest writes them, in its order.
#[derive(Default)]
pub(super) struct Declared(Vec<(String, Entry)>);

impl<'de> Deserialize<'de> for Declared {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct InOrder;

        impl<'de> Visitor<'de> for InOrder {
            type Value = Declared;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a map of options, by their keys")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Declared, A::Error> {
                let mut entries: Vec<(String, Entry)> = Vec::new();
                while let Some((key, entry)) = map.next_entry::<String, Entry>()? {
                    if entries.iter().any(|(had, _)| *had == key) {
                        return Err(serde::de::Error::custom(format!(
                            "the option {key:?} is declared twice"
                        )));
                    }
                    entries.push((key, entry));
                }
                Ok(Declared(entries))
            }
        }

        deserializer.deserialize_map(InOrder)
    }
}

/// An option as a manifest writes it: every field any kind has, each kind
/// refusing those of the others.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Entry {
    kind: String,
    label: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    default: Option<Value>,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(default)]
    step: Option<f64>,
    #[serde(default)]
    unit: Option<String>,
    #[serde(default)]
    choices: Option<Vec<Choice>>,
    #[serde(default)]
    placeholder: Option<String>,
}

/// Reads the options a manifest declares. The first that cannot be
/// followed refuses them all, with words that name it.
pub(super) fn read(declared: Declared) -> Result<Options, String> {
    if declared.0.len() > MOST_OPTIONS {
        return Err(format!("a mod has at most {MOST_OPTIONS} options"));
    }
    declared
        .0
        .into_iter()
        .map(|(key, entry)| {
            option(&key, entry).map_err(|problem| format!("option {key:?}: {problem}"))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Options)
}

fn option(key: &str, entry: Entry) -> Result<ModOption, String> {
    let well_named = key.chars().count() <= KEY_LENGTH
        && key
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_alphabetic())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
    if !well_named {
        return Err(format!(
            "a key starts with a letter and holds letters, digits, '-' and '_', up to {KEY_LENGTH}"
        ));
    }
    let label = words("label", &entry.label, LABEL_LENGTH)?;
    let description = entry
        .description
        .as_deref()
        .map(|description| words("description", description, DESCRIPTION_LENGTH))
        .transpose()?;
    let Entry {
        kind,
        default,
        min,
        max,
        step,
        unit,
        choices,
        placeholder,
        ..
    } = entry;
    // Each kind takes its own fields and refuses the others'.
    let given = [
        ("min", min.is_some()),
        ("max", max.is_some()),
        ("step", step.is_some()),
        ("unit", unit.is_some()),
        ("choices", choices.is_some()),
        ("placeholder", placeholder.is_some()),
    ];
    let only = |takes: &[&str]| -> Result<(), String> {
        match given
            .iter()
            .find(|(field, present)| *present && !takes.contains(field))
        {
            Some((field, _)) => Err(format!("a {kind} takes no {field:?}")),
            None => Ok(()),
        }
    };
    let (kind, default) = match kind.as_str() {
        "switch" => {
            only(&[])?;
            (Kind::Switch, default.unwrap_or(Value::Bool(false)))
        }
        "number" => {
            only(&["min", "max", "step", "unit"])?;
            if let (Some(min), Some(max)) = (min, max)
                && min > max
            {
                return Err("its min is more than its max".into());
            }
            let step = step.unwrap_or(1.);
            if step.partial_cmp(&0.) != Some(std::cmp::Ordering::Greater) {
                return Err("its step is not more than 0".into());
            }
            let unit = unit
                .as_deref()
                .map(|unit| words("unit", unit, UNIT_LENGTH))
                .transpose()?;
            let default = default
                .unwrap_or_else(|| number(min.unwrap_or(0.).max(0.).min(max.unwrap_or(f64::MAX))));
            (
                Kind::Number {
                    min,
                    max,
                    step,
                    unit,
                },
                default,
            )
        }
        "choice" => {
            only(&["choices"])?;
            let choices = choices.unwrap_or_default();
            if !(FEWEST_CHOICES..=MOST_CHOICES).contains(&choices.len()) {
                return Err(format!(
                    "a choice has {FEWEST_CHOICES} to {MOST_CHOICES} choices"
                ));
            }
            let choices = choices
                .into_iter()
                .map(|choice| {
                    Ok(Choice {
                        value: words("value of a choice", &choice.value, LABEL_LENGTH)?,
                        label: words("label of a choice", &choice.label, LABEL_LENGTH)?,
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            for (at, choice) in choices.iter().enumerate() {
                if choices[..at].iter().any(|had| had.value == choice.value) {
                    return Err(format!("the value {:?} is given twice", choice.value));
                }
            }
            let default = default.unwrap_or_else(|| Value::String(choices[0].value.clone()));
            (Kind::Choice { choices }, default)
        }
        "text" => {
            only(&["placeholder"])?;
            let placeholder = placeholder
                .as_deref()
                .map(|placeholder| words("placeholder", placeholder, LABEL_LENGTH))
                .transpose()?;
            (
                Kind::Text { placeholder },
                default.unwrap_or_else(|| Value::String(String::new())),
            )
        }
        other => {
            return Err(format!(
                "there is no kind {other:?}: \"switch\", \"number\", \"choice\" or \"text\""
            ));
        }
    };
    let option = ModOption {
        key: key.to_string(),
        label,
        description,
        kind,
        default,
    };
    if !option.fits(&option.default) {
        return Err(format!("its default {} does not fit it", option.default));
    }
    Ok(option)
}

/// Words of a manifest: trimmed, not empty, and not too long.
fn words(field: &str, text: &str, longest: usize) -> Result<String, String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > longest {
        return Err(format!("its {field} is 1 to {longest} characters"));
    }
    Ok(text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_json(json: &str) -> Result<Options, String> {
        let declared: Declared = serde_json::from_str(json).map_err(|error| error.to_string())?;
        read(declared)
    }

    const TIMER: &str = r#"{
        "warnAt": { "kind": "number", "label": "Warn after", "min": 1, "max": 120, "default": 25, "unit": "min" },
        "sounds": { "kind": "switch", "label": "Play sounds", "default": true },
        "style": { "kind": "choice", "label": "Style", "default": "ring", "choices": [
            { "value": "ring", "label": "Ring" }, { "value": "bar", "label": "Bar" }
        ] },
        "title": { "kind": "text", "label": "Title", "placeholder": "Focus" }
    }"#;

    #[test]
    fn options_are_read_in_the_order_they_are_written() {
        let options = read_json(TIMER).expect("options");
        let keys: Vec<&str> = options.iter().map(|option| option.key.as_str()).collect();
        assert_eq!(keys, ["warnAt", "sounds", "style", "title"]);
        let warn = options.get("warnAt").expect("warnAt");
        assert_eq!(
            warn.kind,
            Kind::Number {
                min: Some(1.),
                max: Some(120.),
                step: 1.,
                unit: Some("min".into())
            }
        );
        assert_eq!(
            options.values(None),
            serde_json::json!({ "warnAt": 25, "sounds": true, "style": "ring", "title": "" })
                .as_object()
                .cloned()
                .expect("an object")
        );
    }

    #[test]
    fn a_default_left_out_is_the_kind_s_own() {
        let options = read_json(
            r#"{
                "on": { "kind": "switch", "label": "On" },
                "size": { "kind": "number", "label": "Size", "min": 4, "max": 9 },
                "look": { "kind": "choice", "label": "Look", "choices": [
                    { "value": "a", "label": "A" }, { "value": "b", "label": "B" }
                ] }
            }"#,
        )
        .expect("options");
        let values = options.values(None);
        assert_eq!(values["on"], false);
        assert_eq!(values["size"], 4);
        assert_eq!(values["look"], "a");
    }

    #[test]
    fn what_the_user_chose_counts_where_it_still_fits() {
        let options = read_json(TIMER).expect("options");
        let chosen = serde_json::json!({
            "warnAt": 500, "sounds": false, "style": "gone", "title": "Deep work", "old": 1
        });
        let values = options.values(chosen.as_object());
        assert_eq!(values["warnAt"], 25);
        assert_eq!(values["sounds"], false);
        assert_eq!(values["style"], "ring");
        assert_eq!(values["title"], "Deep work");
        assert!(!values.contains_key("old"));
    }

    #[test]
    fn an_option_that_cannot_be_followed_says_why() {
        for (json, said) in [
            (
                r#"{ "a": { "kind": "slider", "label": "A" } }"#,
                "no kind \"slider\"",
            ),
            (
                r#"{ "a": { "kind": "switch", "label": "A", "min": 1 } }"#,
                "takes no \"min\"",
            ),
            (
                r#"{ "a": { "kind": "number", "label": "A", "choices": [] } }"#,
                "takes no \"choices\"",
            ),
            (
                r#"{ "a": { "kind": "number", "label": "A", "min": 5, "max": 1 } }"#,
                "min is more",
            ),
            (
                r#"{ "a": { "kind": "number", "label": "A", "step": 0 } }"#,
                "step",
            ),
            (
                r#"{ "a": { "kind": "number", "label": "A", "max": 3, "default": 4 } }"#,
                "does not fit",
            ),
            (
                r#"{ "a": { "kind": "switch", "label": "A", "default": "yes" } }"#,
                "does not fit",
            ),
            (
                r#"{ "a": { "kind": "choice", "label": "A", "choices": [{ "value": "x", "label": "X" }] } }"#,
                "2 to 12",
            ),
            (
                r#"{ "a": { "kind": "choice", "label": "A", "choices": [{ "value": "x", "label": "X" }, { "value": "x", "label": "Y" }] } }"#,
                "twice",
            ),
            (
                r#"{ "a": { "kind": "choice", "label": "A", "choices": [{ "value": "x", "label": "X" }, { "value": "y", "label": "Y" }], "default": "z" } }"#,
                "does not fit",
            ),
            (
                r#"{ "a": { "kind": "choice", "label": "A", "choices": ["X", "Y"] } }"#,
                "invalid type",
            ),
            (
                r#"{ "a": { "kind": "switch", "label": "A", "hint": "old word" } }"#,
                "hint",
            ),
            (
                r#"{ "a": { "kind": "switch", "label": " " } }"#,
                "label is 1 to",
            ),
            (r#"{ "a": { "kind": "switch" } }"#, "label"),
            (
                r#"{ "a": { "kind": "switch", "label": "A", "lable": "B" } }"#,
                "lable",
            ),
            (
                r#"{ "9a": { "kind": "switch", "label": "A" } }"#,
                "starts with a letter",
            ),
            (
                r#"{ "a b": { "kind": "switch", "label": "A" } }"#,
                "starts with a letter",
            ),
        ] {
            let problem = read_json(json).map(|_| ()).expect_err(json);
            assert!(problem.contains(said), "{json}: {problem}");
        }
        let many: String = (0..=MOST_OPTIONS)
            .map(|at| format!(r#""o{at}": {{ "kind": "switch", "label": "O" }}"#))
            .collect::<Vec<_>>()
            .join(",");
        let problem = read_json(&format!("{{{many}}}"))
            .map(|_| ())
            .expect_err("too many");
        assert!(problem.contains("at most"), "{problem}");
    }

    #[test]
    fn a_number_is_written_whole_when_it_is() {
        assert_eq!(number(25.), Value::from(25));
        assert_eq!(number(0.5), serde_json::json!(0.5));
    }

    #[test]
    fn a_text_holds_a_short_line() {
        let options = read_json(r#"{ "t": { "kind": "text", "label": "T" } }"#).expect("options");
        let text = options.get("t").expect("t");
        assert!(text.fits(&Value::from("short")));
        assert!(!text.fits(&Value::from("x".repeat(TEXT_LENGTH + 1))));
        assert!(!text.fits(&Value::from(3)));
    }
}
