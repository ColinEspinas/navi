//! What the program does when it is asked from a terminal rather than
//! started as the browser: `navi check <folder>`, `navi status` and
//! `navi mcp`. None starts the engine or a window.
//!
//! - `navi check <folder>` reads the mod in `folder` as the browser would,
//!   runs each of its views once, and prints what is wrong, or `ok`. It
//!   ends with 1 when something is wrong.
//! - `navi status` lists the mods of the profile, the shipped ones first,
//!   with whether each is on and what is wrong with it, found as `check`
//!   finds it: what a running browser wrote may be of files since mended.
//! - `navi mcp` serves the Model Context Protocol on standard input and
//!   output, for AI tools to control the browser that runs (see
//!   [`crate::agent`]).

use crate::{profile::Profile, profile_mods};
use browser_core::{
    Invocation,
    mods::{MANIFEST, Mod, Mods, Origin, Switched},
};
use mod_views::{Host, Request, Space, Tab, View};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
};

/// What the program was asked from a terminal.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Check(PathBuf),
    Status,
    Mcp,
    /// A subcommand without what it needs.
    Usage(&'static str),
}

const CHECK_USAGE: &str = "usage: navi check <folder of a mod>";

/// Reads `arguments`, those after the program's name: a subcommand, or
/// nothing when the browser is to start.
fn asked(arguments: &[String]) -> Option<Asked> {
    match arguments {
        [command, folder] if command == "check" => Some(Asked::Check(PathBuf::from(folder))),
        [command, ..] if command == "check" => Some(Asked::Usage(CHECK_USAGE)),
        [command] if command == "status" => Some(Asked::Status),
        [command] if command == "mcp" => Some(Asked::Mcp),
        _ => None,
    }
}

/// Does what the program was asked from a terminal, and says how it
/// ended: nothing when it is to start as the browser.
pub fn run(arguments: &[String]) -> Option<i32> {
    let asked = asked(arguments)?;
    // Its standard output is the protocol's, its client's pipe: the
    // terminal is not borrowed, nor is anything else printed.
    if asked == Asked::Mcp {
        return Some(crate::agent::serve_mcp());
    }
    attach_to_terminal();
    let (said, code) = match asked {
        Asked::Check(folder) => check(&folder),
        Asked::Status => match Profile::open() {
            Ok(profile) => (status(&profile), 0),
            Err(error) => (format!("the profile could not be opened: {error:#}"), 1),
        },
        Asked::Usage(usage) => (usage.to_string(), 2),
        Asked::Mcp => unreachable!("served above"),
    };
    println!("{said}");
    Some(code)
}

/// What `navi check` says of the mod in `folder`, and how it ends.
pub(crate) fn check(folder: &Path) -> (String, i32) {
    let id = folder
        .canonicalize()
        .unwrap_or_else(|_| folder.to_path_buf())
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let Some(source) = profile_mods::source_in(folder, id.clone()) else {
        return (format!("there is no {MANIFEST} in {}", folder.display()), 1);
    };
    let mods = Mods::shipped().read(vec![source], &Switched::default());
    match mods.list().iter().find(|one| one.id() == id) {
        // A folder named as a shipped mod is taken for none.
        None => (
            format!("{id} is the id of a mod Navi ships: name the folder otherwise"),
            1,
        ),
        Some(one) => match problems_of(one) {
            None => ("ok".into(), 0),
            Some(problems) => (problems, 1),
        },
    }
}

/// What is wrong with `one`: its manifest, or what its views do as they
/// start and are drawn once. Nothing when all is well.
fn problems_of(one: &Mod) -> Option<String> {
    if let Some(problem) = one.problem() {
        return Some(problem.to_string());
    }
    // Every view, a mod having as many in a place as it likes.
    let lines: Vec<String> = one
        .adds()
        .views()
        .filter_map(|(_, view)| {
            let problem = run_once(&view.file, &view.script, &view.props).err()?;
            let named = view.place.view_named();
            Some(format!("The {named} ({}) stopped: {problem}", view.file))
        })
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Starts a view and draws it once, in a window of one tab.
fn run_once(file: &str, script: &str, props: &str) -> Result<(), String> {
    let mut view = View::load(file, script, props, Box::new(Checking::default()))
        .map_err(|p| p.to_string())?;
    view.render().map(|_| ()).map_err(|p| p.to_string())
}

/// What `navi status` says of the mods of `profile`.
fn status(profile: &Profile) -> String {
    let settings = profile.load_settings();
    let folder = profile.mods_directory();
    let mods = Mods::shipped().read(profile_mods::sources_in(&folder), &settings.mods_switched());
    format!("{}\n{}", folder.display(), lines_of(&mods))
}

/// A line for each of `mods`: its id, whether it is on, where it comes
/// from, and what is wrong with it.
fn lines_of(mods: &Mods) -> String {
    let mut said = String::new();
    let width = mods
        .list()
        .iter()
        .map(|one| one.id().chars().count())
        .max()
        .unwrap_or(0);
    for one in mods.list() {
        let _ = writeln!(
            said,
            "{:width$}  {:3}  {:7}  {}",
            one.id(),
            if one.is_on() { "on" } else { "off" },
            match one.origin() {
                Origin::Shipped => "shipped",
                Origin::User => "yours",
            },
            problems_of(one)
                .map(|problems| problems
                    .lines()
                    .map(str::trim)
                    .collect::<Vec<_>>()
                    .join("; "))
                .unwrap_or_else(|| "ok".into()),
        );
    }
    said.trim_end().to_string()
}

/// The window a view is checked in: one space, one tab, a store of its
/// own. What it asks is checked as a window would, and not done.
#[derive(Default)]
struct Checking {
    store: Option<String>,
}

impl Host for Checking {
    fn tabs(&self) -> Vec<Tab> {
        vec![Tab {
            id: 1,
            title: "Example".into(),
            address: "https://example.com/".into(),
            active: true,
            space: 1,
            ..Tab::default()
        }]
    }

    fn spaces(&self) -> Vec<Space> {
        vec![Space {
            id: 1,
            name: "Home".into(),
            shown: true,
        }]
    }

    fn run(&mut self, name: &str) -> Result<(), String> {
        // Named as a window takes it: the browser's, or a mod's.
        Invocation::named(name).map(|_| ())
    }

    fn toast(&mut self, _: &str, _: Option<&str>) {}

    // Nothing is sent while checking: the request stays under way, as one
    // that takes long would, and the view goes on.
    fn fetch(&mut self, _: u32, _: Request) -> Result<(), String> {
        Ok(())
    }

    fn open(&mut self, address: &str) -> Result<(), String> {
        let address = address.trim();
        let scheme = address
            .split_once("://")
            .map(|(scheme, _)| scheme.to_ascii_lowercase());
        if matches!(scheme.as_deref(), Some("http" | "https")) {
            Ok(())
        } else {
            Err(format!(
                "{address:?} is not an address of the web: a view opens http and https addresses"
            ))
        }
    }

    fn read_store(&self) -> Option<String> {
        self.store.clone()
    }

    fn write_store(&mut self, json: String) {
        self.store = Some(json);
    }

    fn log(&self, message: &str) {
        eprintln!("{message}");
    }

    fn knows_icon(&self, name: &str) -> bool {
        fndn::IconName::named(name).is_some()
    }
}

/// Has what is printed reach the terminal the program was started from.
/// On Windows the browser is a program of the windows, which has none of
/// its own: it borrows that of the terminal, when there is one.
fn attach_to_terminal() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        // SAFETY: plain queries and requests of the process's console.
        unsafe {
            if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
                AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn arguments(text: &[&str]) -> Vec<String> {
        text.iter().map(ToString::to_string).collect()
    }

    fn write(folder: &Path, files: &[(&str, &str)]) {
        fs::create_dir_all(folder).expect("a folder");
        for (name, text) in files {
            fs::write(folder.join(name), text).expect("a file");
        }
    }

    #[test]
    fn only_the_subcommands_keep_the_browser_from_starting() {
        assert_eq!(asked(&arguments(&[])), None);
        assert_eq!(asked(&arguments(&["https://a.example/"])), None);
        assert_eq!(asked(&arguments(&["--safe-mode"])), None);
        assert_eq!(asked(&arguments(&["--type=renderer", "check"])), None);
        assert_eq!(asked(&arguments(&["status"])), Some(Asked::Status));
        assert_eq!(asked(&arguments(&["mcp"])), Some(Asked::Mcp));
        assert_eq!(asked(&arguments(&["mcp", "extra"])), None);
        assert_eq!(
            asked(&arguments(&["check", "mods/clock"])),
            Some(Asked::Check(PathBuf::from("mods/clock")))
        );
        assert_eq!(
            asked(&arguments(&["check"])),
            Some(Asked::Usage(CHECK_USAGE))
        );
    }

    #[test]
    fn a_mod_that_reads_well_and_draws_is_ok() {
        let folder = tempfile::tempdir().expect("a folder");
        let clock = folder.path().join("clock");
        write(
            &clock,
            &[
                (
                    MANIFEST,
                    r#"{ "name": "Clock", "sidebar": { "script": "clock.js" } }"#,
                ),
                (
                    "clock.js",
                    r#"import { View, item } from "navi";
                    export default class Clock extends View {
                      render(cx) {
                        const shown = cx.spaces().find((space) => space.shown);
                        return item({ icon: "clock", label: shown.name, detail: cx.tabs().length });
                      }
                    }"#,
                ),
            ],
        );
        assert_eq!(check(&clock), ("ok".to_string(), 0));
    }

    #[test]
    fn what_is_wrong_is_said_and_ends_in_failure() {
        let folder = tempfile::tempdir().expect("a folder");
        let none = folder.path().join("none");
        fs::create_dir_all(&none).expect("a folder");
        let (said, code) = check(&none);
        assert_eq!(code, 1);
        assert!(said.starts_with("there is no mod.json"), "{said}");

        let misspelled = folder.path().join("misspelled");
        write(
            &misspelled,
            &[(MANIFEST, r#"{ "name": "A", "serach": [] }"#)],
        );
        let (said, code) = check(&misspelled);
        assert_eq!(code, 1);
        assert!(said.contains("serach"), "{said}");

        let later = folder.path().join("later");
        write(&later, &[(MANIFEST, r#"{ "name": "A", "navi": ">=999" }"#)]);
        let (said, _) = check(&later);
        assert!(said.starts_with("Needs Navi 999 or later."), "{said}");

        let throws = folder.path().join("throws");
        write(
            &throws,
            &[
                (
                    MANIFEST,
                    r#"{ "name": "Throws", "new-tab": { "script": "page.js" } }"#,
                ),
                (
                    "page.js",
                    "import { View, item } from \"navi\";\nexport default class Page extends View {\n  render() {\n    return item({ lable: \"x\" });\n  }\n}\n",
                ),
            ],
        );
        let (said, code) = check(&throws);
        assert_eq!(code, 1);
        assert!(
            said.starts_with("The new tab view (page.js) stopped: line 4: TypeError: item"),
            "{said}"
        );
    }

    #[test]
    fn the_status_lists_every_mod_with_its_state_and_problem() {
        let folder = tempfile::tempdir().expect("a folder");
        let mods = folder.path().join("mods");
        write(&mods.join("kagi"), &[(MANIFEST, r#"{ "name": "Kagi" }"#)]);
        write(&mods.join("broken"), &[(MANIFEST, "{")]);
        write(
            &mods.join("stopped"),
            &[
                (
                    MANIFEST,
                    r#"{ "name": "Stopped", "sidebar": { "script": "no.js" } }"#,
                ),
                ("no.js", "throw new Error(\"no\");\n"),
                // What a browser wrote before the mod was mended is not said.
                ("mod.error", "unknown field `serach`"),
            ],
        );
        let said = status_of(&mods, &Switched::off(["kagi"]));
        let lines: Vec<&str> = said.lines().collect();
        assert_eq!(lines.len(), 8, "{said}");
        assert!(
            lines[0].starts_with("search-engines  on   shipped  ok"),
            "{said}"
        );
        assert!(
            lines[2].starts_with("layouts         on   shipped  ok"),
            "{said}"
        );
        assert!(
            lines[3].starts_with("focus-timer     off  shipped  ok"),
            "{said}"
        );
        assert!(
            lines[4].starts_with("tasks           off  shipped  ok"),
            "{said}"
        );
        assert!(
            lines[5].starts_with("broken          on   yours    EOF"),
            "{said}"
        );
        assert_eq!(lines[6], "kagi            off  yours    ok");
        assert_eq!(
            lines[7],
            "stopped         on   yours    The sidebar view (no.js) stopped: line 1: no"
        );
    }

    /// The lines `status` prints for the mods in `folder`, after the folder.
    fn status_of(folder: &Path, switched: &Switched) -> String {
        let mods = Mods::shipped().read(profile_mods::sources_in(folder), switched);
        lines_of(&mods)
    }
}
