//! The commands mods give, and the entries they add to the command bar.
//!
//! A mod's manifest names its commands in `commands`: each is run as
//! `<mod>.<id>`, by a key, from the command bar or by a view, and the
//! mod's views that listen for commands run it. Its `palette` adds rows to
//! the command bar that run a command, the browser's or a mod's, with
//! arguments: "Open my mail" for `open` and its address.

use crate::invocation::Invocation;
use serde::Deserialize;
use serde_json::{Map, Value};

/// The longest a command's id is.
const ID_LENGTH: usize = 40;
/// The longest a title is, as a mod's name.
const TITLE_LENGTH: usize = 60;
/// How many words a command is also found by, and the longest of them.
const WORDS: usize = 12;
const WORD_LENGTH: usize = 30;
/// How many commands, and how many entries of the command bar, a mod adds.
const MOST: usize = 50;

/// A command a mod gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModCommand {
    /// The id of the mod.
    pub mod_id: String,
    /// What the mod calls itself.
    pub mod_name: String,
    /// Its id in the mod: `start`.
    pub id: String,
    /// What the command bar and the settings call it.
    pub title: String,
    /// Other words it is found by in the command bar.
    pub words: Vec<String>,
}

impl ModCommand {
    /// As files and keys name it: `focus-timer.start`.
    pub fn name(&self) -> String {
        format!("{}.{}", self.mod_id, self.id)
    }

    /// What runs it.
    pub fn invocation(&self) -> Invocation {
        Invocation::Mod {
            name: self.name(),
            args: None,
        }
    }
}

/// A row of the command bar a mod adds: one of its commands, or an entry
/// of its `palette`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteEntry {
    pub title: String,
    pub words: Vec<String>,
    /// What the mod that adds it calls itself.
    pub source: String,
    /// What it runs.
    pub runs: Invocation,
}

impl PaletteEntry {
    /// Whether every word typed starts a word of its title, of its other
    /// words or of its mod's name.
    pub fn answers(&self, query: &str) -> bool {
        let known: Vec<String> = self
            .title
            .split_whitespace()
            .chain(self.words.iter().flat_map(|word| word.split_whitespace()))
            .chain(self.source.split_whitespace())
            .map(str::to_lowercase)
            .collect();
        query
            .split_whitespace()
            .all(|typed| known.iter().any(|word| word.starts_with(typed)))
    }
}

/// Why `id` cannot be a command's id, if it cannot.
pub fn id_problem(id: &str) -> Option<&'static str> {
    if id.is_empty() || id.len() > ID_LENGTH {
        return Some("a command's id has from 1 to 40 characters");
    }
    let fits = id
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !fits || id.starts_with('-') {
        return Some("a command's id is written in small letters, digits and -, as \"start\"");
    }
    None
}

/// A command as a manifest writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CommandEntry {
    id: String,
    title: String,
    #[serde(default)]
    words: Vec<String>,
}

/// An entry of the command bar as a manifest writes it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PaletteWritten {
    title: String,
    #[serde(default)]
    words: Vec<String>,
    command: String,
    #[serde(default)]
    args: Option<Map<String, Value>>,
}

/// A command a manifest gives, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Declared {
    pub id: String,
    pub title: String,
    pub words: Vec<String>,
}

/// An entry of the command bar a manifest adds, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    pub title: String,
    pub words: Vec<String>,
    pub runs: Invocation,
}

/// Reads a manifest's `commands`.
pub(crate) fn read_commands(entries: Vec<CommandEntry>) -> Result<Vec<Declared>, String> {
    if entries.len() > MOST {
        return Err(format!("a mod gives at most {MOST} commands"));
    }
    let mut commands: Vec<Declared> = Vec::new();
    for entry in entries {
        if let Some(problem) = id_problem(&entry.id) {
            return Err(format!("the command {:?}: {problem}", entry.id));
        }
        if commands.iter().any(|had| had.id == entry.id) {
            return Err(format!("the command {:?} is given twice", entry.id));
        }
        let label = format!("the command {:?}", entry.id);
        commands.push(Declared {
            title: title(&label, &entry.title)?,
            words: words(&label, entry.words)?,
            id: entry.id,
        });
    }
    Ok(commands)
}

/// Reads a manifest's `palette`.
pub(crate) fn read_palette(entries: Vec<PaletteWritten>) -> Result<Vec<Listed>, String> {
    if entries.len() > MOST {
        return Err(format!("a mod adds at most {MOST} entries to the palette"));
    }
    entries
        .into_iter()
        .map(|entry| {
            let label = format!("the palette entry {:?}", entry.title);
            let runs = Invocation::with_args(&entry.command, entry.args.as_ref())
                .map_err(|problem| format!("{label}: {problem}"))?;
            Ok(Listed {
                title: title(&label, &entry.title)?,
                words: words(&label, entry.words)?,
                runs,
            })
        })
        .collect()
}

fn title(label: &str, title: &str) -> Result<String, String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > TITLE_LENGTH {
        return Err(format!(
            "{label}: the title has from 1 to {TITLE_LENGTH} characters"
        ));
    }
    Ok(title.to_string())
}

fn words(label: &str, words: Vec<String>) -> Result<Vec<String>, String> {
    if words.len() > WORDS {
        return Err(format!("{label}: it has at most {WORDS} words"));
    }
    words
        .into_iter()
        .map(|word| {
            let word = word.trim().to_string();
            if word.is_empty() || word.chars().count() > WORD_LENGTH {
                return Err(format!(
                    "{label}: a word has from 1 to {WORD_LENGTH} characters"
                ));
            }
            Ok(word)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_s_id_is_a_short_word() {
        assert_eq!(id_problem("start"), None);
        assert_eq!(id_problem("start-over-2"), None);
        for id in ["", "Start", "start over", "-start", "a.b", &"x".repeat(41)] {
            assert!(id_problem(id).is_some(), "{id:?}");
        }
    }

    #[test]
    fn an_entry_is_found_by_its_title_its_words_and_its_mod() {
        let entry = PaletteEntry {
            title: "Start focus timer".into(),
            words: vec!["pomodoro".into()],
            source: "Focus timer".into(),
            runs: Invocation::Mod {
                name: "focus-timer.start".into(),
                args: None,
            },
        };
        for query in ["", "start", "foc tim", "pomo", "timer pomo"] {
            assert!(entry.answers(query), "{query:?}");
        }
        assert!(!entry.answers("stop"));
    }
}
