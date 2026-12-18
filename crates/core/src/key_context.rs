//! Where a key applies: anywhere, or only while the keys are in a page, a
//! peek is open or the command bar is.
//!
//! A file of keys (a mod's `keys`, the user's in the settings) is written
//! flat, every chord global, or in sections named by context:
//!
//! ```json
//! { "global": { "primary-shift-y": "show-history" }, "page": { "f1": null } }
//! ```
//!
//! When a key is pressed, the contexts that hold are looked at from the
//! most specific to the least: the first that names the chord says what it
//! runs, `null` for nothing there.

use serde_json::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyContext {
    /// Anywhere in the window.
    Global,
    /// A page has the keys: the active tab's, a tab of a split, or a peek.
    Page,
    /// A peek is open over the tab in view, wherever the keys are.
    Peek,
    /// The command bar is open: it has the keys.
    CommandBar,
}

impl KeyContext {
    pub const ALL: [KeyContext; 4] = [
        KeyContext::Global,
        KeyContext::Page,
        KeyContext::Peek,
        KeyContext::CommandBar,
    ];

    /// The contexts from the most specific to the least: the order they are
    /// looked at in.
    pub const BY_SPECIFICITY: [KeyContext; 4] = [
        KeyContext::CommandBar,
        KeyContext::Peek,
        KeyContext::Page,
        KeyContext::Global,
    ];

    /// What a file calls it.
    pub fn name(self) -> &'static str {
        match self {
            KeyContext::Global => "global",
            KeyContext::Page => "page",
            KeyContext::Peek => "peek",
            KeyContext::CommandBar => "command-bar",
        }
    }

    pub fn named(name: &str) -> Option<KeyContext> {
        Self::ALL.into_iter().find(|context| context.name() == name)
    }
}

/// The keys of one context: each chord, as a file writes it, and what it
/// runs there.
pub type Section = (KeyContext, Map<String, Value>);

/// The keys of a file, by context. Written flat, they are all global;
/// written in sections, each section is named by its context.
///
/// They are in sections when one of the entries at the top is named by a
/// context and holds chords: an object that is not a command written with
/// its arguments, which names it in `"command"`. Then every entry at the
/// top has to be a section.
pub fn sections(keys: Map<String, Value>) -> Result<Vec<Section>, String> {
    let sectioned = keys.iter().any(|(name, value)| {
        KeyContext::named(name).is_some()
            && matches!(value, Value::Object(entries) if !entries.contains_key("command"))
    });
    if !sectioned {
        return Ok(vec![(KeyContext::Global, keys)]);
    }
    keys.into_iter()
        .map(|(name, value)| {
            let context = KeyContext::named(&name).ok_or_else(|| {
                format!(
                    "{name:?} is not a context: keys in sections are in \"global\", \"page\", \"peek\" or \"command-bar\""
                )
            })?;
            match value {
                Value::Object(entries) => Ok((context, entries)),
                _ => Err(format!("the keys of {name:?} are an object of chords")),
            }
        })
        .collect()
}

/// Writes keys back as [`sections`] reads them: flat when they are all
/// global, in sections otherwise.
pub fn written(mut by_context: Vec<Section>) -> Value {
    by_context.retain(|(_, entries)| !entries.is_empty());
    match by_context.as_slice() {
        [] => Value::Object(Map::new()),
        [(KeyContext::Global, _)] => Value::Object(by_context.remove(0).1),
        _ => Value::Object(
            by_context
                .into_iter()
                .map(|(context, entries)| (context.name().to_string(), Value::Object(entries)))
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(value: Value) -> Result<Vec<Section>, String> {
        match value {
            Value::Object(keys) => sections(keys),
            _ => unreachable!(),
        }
    }

    #[test]
    fn keys_written_flat_are_global() {
        let read = read(json!({ "ctrl-k": "new-tab", "f5": null })).expect("read");
        assert_eq!(read.len(), 1);
        assert_eq!(read[0].0, KeyContext::Global);
        assert_eq!(read[0].1.len(), 2);
        // A chord given a command with arguments is no section, even under
        // the name of a context.
        let read = crate::key_context::sections(
            json!({ "page": { "command": "open", "args": { "url": "https://a.example" } } })
                .as_object()
                .cloned()
                .expect("an object"),
        )
        .expect("read");
        assert_eq!(read[0].0, KeyContext::Global);
    }

    #[test]
    fn keys_in_sections_are_read_by_context() {
        let read = read(json!({
            "global": { "ctrl-k": "new-tab" },
            "page": { "f1": null },
            "command-bar": { "alt-1": "new-tab" }
        }))
        .expect("read");
        // In the order written, or in that of their names: the map JSON is
        // read into keeps one or the other, as the program is built.
        let mut contexts: Vec<KeyContext> = read.iter().map(|(context, _)| *context).collect();
        contexts.sort();
        assert_eq!(
            contexts,
            [KeyContext::Global, KeyContext::Page, KeyContext::CommandBar]
        );
        let problem = super::sections(
            json!({ "global": {}, "pgae": {} })
                .as_object()
                .cloned()
                .expect("object"),
        )
        .expect_err("a misspelled section");
        assert!(problem.contains("\"pgae\""), "{problem}");
    }

    #[test]
    fn keys_are_written_as_they_are_read() {
        let flat = json!({ "ctrl-k": "new-tab" });
        let read_flat = read(flat.clone()).expect("read");
        assert_eq!(written(read_flat), flat);
        let sectioned = json!({ "global": { "ctrl-k": "new-tab" }, "page": { "f1": null } });
        assert_eq!(written(read(sectioned.clone()).expect("read")), sectioned);
    }

    #[test]
    fn the_most_specific_context_comes_first() {
        assert_eq!(KeyContext::BY_SPECIFICITY.last(), Some(&KeyContext::Global));
        for context in KeyContext::ALL {
            assert_eq!(KeyContext::named(context.name()), Some(context));
        }
    }
}
