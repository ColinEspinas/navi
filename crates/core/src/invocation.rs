//! What a key, a row of the command bar or a mod's view runs: one of the
//! browser's commands, one given its arguments, or a command of a mod.
//!
//! Files name them as the commands are named, `"new-tab"`, and a mod's
//! command as `"<mod>.<command>"`, `"focus-timer.start"`. A command that
//! takes arguments is written with them:
//!
//! ```json
//! { "command": "open", "args": { "url": "https://example.com" } }
//! ```
//!
//! The browser's commands that take arguments are `open`, `select-tab` and
//! `show-space`. A mod's command takes any object, which its views are
//! given as it is.

use crate::{Command, address, mod_commands::ModCommand};
use serde_json::{Map, Value, json};

/// The longest the arguments of a mod's command are, written as JSON.
pub const MOD_ARGS_LENGTH: usize = 4 * 1024;
/// The furthest place a tab or a space is gone to by.
const POSITIONS: std::ops::RangeInclusive<u64> = 1..=99;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Invocation {
    /// One of the browser's commands. `select-tab` is the one of them
    /// given an argument: the place of the tab.
    Command(Command),
    /// Opens an address of the web in a new tab.
    Open(String),
    /// Shows the space at this place, counted from 1.
    ShowSpace(u8),
    /// A command a mod gives, which its views run.
    Mod {
        /// As files name it: `focus-timer.start`.
        name: String,
        /// What it is given, a JSON object, when anything.
        args: Option<String>,
    },
}

impl From<Command> for Invocation {
    fn from(command: Command) -> Self {
        Invocation::Command(command)
    }
}

impl Invocation {
    /// Reads what a file writes: a name, or an object with the command
    /// and its arguments.
    pub fn read(written: &Value) -> Result<Self, String> {
        match written {
            Value::String(name) => Self::named(name),
            Value::Object(fields) => {
                if let Some(other) = fields
                    .keys()
                    .find(|key| !["command", "args"].contains(&key.as_str()))
                {
                    return Err(format!(
                        "a command is written {{\"command\": …, \"args\": {{…}}}}, with no {other:?}"
                    ));
                }
                let name = fields
                    .get("command")
                    .and_then(Value::as_str)
                    .ok_or("a command written as an object names it in \"command\"")?;
                let args = match fields.get("args") {
                    None | Some(Value::Null) => None,
                    Some(Value::Object(args)) => Some(args),
                    Some(_) => return Err(format!("the args of {name:?} are an object")),
                };
                Self::with_args(name, args)
            }
            _ => Err("a command is a name, or {\"command\": …, \"args\": {…}}".into()),
        }
    }

    /// The command named, without arguments.
    pub fn named(name: &str) -> Result<Self, String> {
        Self::with_args(name, None)
    }

    /// The command named, given `args`.
    pub fn with_args(name: &str, args: Option<&Map<String, Value>>) -> Result<Self, String> {
        let given = args.filter(|args| !args.is_empty());
        if name.contains('.') {
            return Self::of_mod(name, given);
        }
        let mut args = Args {
            command: name,
            given: given.cloned(),
        };
        let invocation = match name {
            "open" => Invocation::Open(args.url("url")?),
            "select-tab" => Invocation::Command(Command::SelectTab(args.position("position")?)),
            "show-space" => Invocation::ShowSpace(args.position("position")?),
            _ => match Command::named(name) {
                Some(command) => Invocation::Command(command),
                None => return Err(format!("no command is named {name:?}")),
            },
        };
        args.done()?;
        Ok(invocation)
    }

    fn of_mod(name: &str, args: Option<&Map<String, Value>>) -> Result<Self, String> {
        let (mod_id, command) = name.rsplit_once('.').unwrap_or_default();
        if mod_id.is_empty() {
            return Err(format!(
                "{name:?} is not a mod's command: they are named \"<mod>.<command>\""
            ));
        }
        if let Some(problem) = crate::mod_commands::id_problem(command) {
            return Err(format!("{name:?} is not a mod's command: {problem}"));
        }
        let args = args.map(|args| Value::Object(args.clone()).to_string());
        if args
            .as_ref()
            .is_some_and(|args| args.len() > MOD_ARGS_LENGTH)
        {
            return Err(format!(
                "the args of {name:?} are longer than {} KiB",
                MOD_ARGS_LENGTH / 1024
            ));
        }
        Ok(Invocation::Mod {
            name: name.to_string(),
            args,
        })
    }

    /// As a file writes it: what [`Invocation::read`] reads back.
    pub fn written(&self) -> Value {
        match self {
            Invocation::Command(Command::SelectTab(position)) => {
                json!({ "command": "select-tab", "args": { "position": position } })
            }
            Invocation::Command(command) => Value::String(command.name()),
            Invocation::Open(url) => json!({ "command": "open", "args": { "url": url } }),
            Invocation::ShowSpace(position) => {
                json!({ "command": "show-space", "args": { "position": position } })
            }
            Invocation::Mod { name, args: None } => Value::String(name.clone()),
            Invocation::Mod {
                name,
                args: Some(args),
            } => {
                let args: Value = serde_json::from_str(args).unwrap_or_default();
                json!({ "command": name, "args": args })
            }
        }
    }

    /// The mod whose command it is, and the command's id in it.
    pub fn of_a_mod(&self) -> Option<(&str, &str)> {
        match self {
            Invocation::Mod { name, .. } => name.rsplit_once('.'),
            _ => None,
        }
    }

    /// What the user is shown of it, `known` naming the mods' commands.
    pub fn label(&self, known: &[ModCommand]) -> String {
        match self {
            Invocation::Command(Command::SelectTab(position)) => format!("Go to tab {position}"),
            Invocation::Command(command) => command.label().to_string(),
            Invocation::Open(url) => format!("Open {}", address::display(url)),
            Invocation::ShowSpace(position) => format!("Go to space {position}"),
            Invocation::Mod { name, .. } => known
                .iter()
                .find(|command| command.name() == *name)
                .map_or_else(|| name.clone(), |command| command.title.clone()),
        }
    }
}

/// The arguments a command of the browser's was given, taken one by one.
struct Args<'a> {
    command: &'a str,
    given: Option<Map<String, Value>>,
}

impl Args<'_> {
    fn take(&mut self, name: &str) -> Result<Value, String> {
        self.given
            .as_mut()
            .and_then(|given| given.remove(name))
            .ok_or_else(|| {
                format!(
                    "{} needs {name:?}: write {{\"command\": {:?}, \"args\": {{{name:?}: …}}}}",
                    self.command, self.command
                )
            })
    }

    /// An address of the web.
    fn url(&mut self, name: &str) -> Result<String, String> {
        let command = self.command;
        let value = self.take(name)?;
        let text = value
            .as_str()
            .map(str::trim)
            .ok_or_else(|| format!("{command}: {name:?} is an address"))?;
        let url = url::Url::parse(text)
            .ok()
            .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
            .ok_or_else(|| format!("{command}: {text:?} is not an http or https address"))?;
        Ok(url.to_string())
    }

    /// A place, counted from 1.
    fn position(&mut self, name: &str) -> Result<u8, String> {
        let command = self.command;
        let value = self.take(name)?;
        value
            .as_u64()
            .filter(|position| POSITIONS.contains(position))
            .and_then(|position| u8::try_from(position).ok())
            .ok_or_else(|| {
                format!(
                    "{command}: {name:?} is a whole number from {} to {}",
                    POSITIONS.start(),
                    POSITIONS.end()
                )
            })
    }

    /// Says so when it was given more than it takes.
    fn done(self) -> Result<(), String> {
        match self.given.and_then(|given| given.keys().next().cloned()) {
            Some(other) => Err(format!("{} takes no {other:?}", self.command)),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(written: Value) -> Result<Invocation, String> {
        Invocation::read(&written)
    }

    #[test]
    fn a_command_is_read_by_its_name() {
        assert_eq!(
            read(json!("new-tab")),
            Ok(Invocation::Command(Command::NewTab))
        );
        assert_eq!(
            read(json!({ "command": "new-tab" })),
            Ok(Invocation::Command(Command::NewTab))
        );
        let problem = read(json!("fly")).expect_err("no such command");
        assert!(problem.contains("\"fly\""), "{problem}");
    }

    #[test]
    fn commands_that_take_arguments_are_given_them() {
        assert_eq!(
            read(json!({ "command": "open", "args": { "url": "https://mail.example/inbox" } })),
            Ok(Invocation::Open("https://mail.example/inbox".into()))
        );
        assert_eq!(
            read(json!({ "command": "select-tab", "args": { "position": 12 } })),
            Ok(Invocation::Command(Command::SelectTab(12)))
        );
        assert_eq!(
            read(json!({ "command": "show-space", "args": { "position": 2 } })),
            Ok(Invocation::ShowSpace(2))
        );
        for (written, problem) in [
            (json!("open"), "needs \"url\""),
            (
                json!({ "command": "open", "args": { "url": "file:///etc" } }),
                "not an http",
            ),
            (
                json!({ "command": "open", "args": { "url": "https://a.example", "in": "tab" } }),
                "takes no \"in\"",
            ),
            (
                json!({ "command": "show-space", "args": { "position": 0 } }),
                "from 1 to 99",
            ),
            (
                json!({ "command": "select-tab", "args": { "position": "2" } }),
                "whole number",
            ),
            (
                json!({ "command": "reload", "args": { "hard": true } }),
                "takes no \"hard\"",
            ),
            (json!({ "command": "open", "args": [1] }), "are an object"),
            (json!({ "command": "open", "with": {} }), "no \"with\""),
            (json!(3), "a name"),
        ] {
            let said = read(written.clone()).expect_err(&written.to_string());
            assert!(said.contains(problem), "{written}: {said}");
        }
    }

    #[test]
    fn a_mod_s_command_is_named_after_the_mod() {
        assert_eq!(
            read(json!("focus-timer.start")),
            Ok(Invocation::Mod {
                name: "focus-timer.start".into(),
                args: None
            })
        );
        let with_args = read(json!({ "command": "focus-timer.start", "args": { "minutes": 50 } }))
            .expect("read");
        assert_eq!(with_args.of_a_mod(), Some(("focus-timer", "start")));
        assert_eq!(
            with_args,
            Invocation::Mod {
                name: "focus-timer.start".into(),
                args: Some(r#"{"minutes":50}"#.into())
            }
        );
        // A mod's id may hold a dot: its command's cannot.
        assert_eq!(
            read(json!("my.mod.go")).expect("read").of_a_mod(),
            Some(("my.mod", "go"))
        );
        for name in [
            ".start",
            "focus-timer.",
            "focus-timer.Start",
            "focus-timer.st art",
        ] {
            assert!(read(json!(name)).is_err(), "{name}");
        }
        let long = "x".repeat(MOD_ARGS_LENGTH);
        assert!(read(json!({ "command": "a.b", "args": { "long": long } })).is_err());
    }

    #[test]
    fn an_invocation_is_written_as_it_is_read() {
        for written in [
            json!("new-tab"),
            json!("focus-timer.start"),
            json!({ "command": "focus-timer.start", "args": { "minutes": 50 } }),
            json!({ "command": "open", "args": { "url": "https://mail.example/" } }),
            json!({ "command": "select-tab", "args": { "position": 3 } }),
            json!({ "command": "show-space", "args": { "position": 2 } }),
        ] {
            assert_eq!(read(written.clone()).expect("read").written(), written);
        }
    }

    #[test]
    fn an_invocation_is_labelled_for_the_user() {
        let known = [ModCommand {
            mod_id: "focus-timer".into(),
            mod_name: "Focus timer".into(),
            id: "start".into(),
            title: "Start focus timer".into(),
            words: vec![],
        }];
        let label = |written: Value| read(written).expect("read").label(&known);
        assert_eq!(label(json!("focus-timer.start")), "Start focus timer");
        assert_eq!(label(json!("gone.start")), "gone.start");
        assert_eq!(label(json!("reload")), "Reload");
        assert_eq!(
            label(json!({ "command": "open", "args": { "url": "https://mail.example/" } })),
            "Open mail.example"
        );
        assert_eq!(
            label(json!({ "command": "show-space", "args": { "position": 2 } })),
            "Go to space 2"
        );
    }
}
