//! What the folder of the mods holds for whoever writes one, a person or
//! an agent: `AGENTS.md`, the whole guide (`docs/mods.md`), and
//! `navi.d.ts`, the TypeScript declarations of the module a view imports,
//! with every command and icon named.
//!
//! Both are written again each time the browser starts, so that they are
//! those of the version that runs: each says so on its first line. Notes of
//! one's own go in `AGENTS.local.md`, which the browser never touches.

use browser_core::{Command, mods::compat};
use std::{fs, io, path::Path};

/// The guide for agents, and its name in the folder.
pub const AGENTS: &str = "AGENTS.md";
/// Where the author keeps notes of their own, which the browser never
/// touches.
pub const LOCAL: &str = "AGENTS.local.md";
/// The declarations of the view API, and their name in the folder.
pub const DECLARATIONS: &str = "navi.d.ts";

/// The guide to writing a mod, as the source has it.
const GUIDE: &str = include_str!("../../../docs/mods.md");
/// The icons, by name: fndn's table.
const ICONS: &str = include_str!("../../fndn/spec/icon-paths.json");
/// Where the guide's links into the source lead, read from the folder.
const SOURCE: &str = "https://github.com/ColinEspinas/navi/blob/master/";

/// Writes the guides into `folder`, the folder of the mods, made if it is
/// not there. A guide that says the same already is left as it is.
pub fn write(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    for (name, text) in [(AGENTS, agents()), (DECLARATIONS, declarations())] {
        let path = folder.join(name);
        if fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            fs::write(&path, text)?;
        }
    }
    Ok(())
}

/// What `AGENTS.md` says before the guide. `{version}` and `{since}` are
/// this version, whole and as a manifest asks for it.
const HOW_TO_WORK: &str = r#"> Navi rewrites this file each time it starts. Keep your own notes in AGENTS.local.md.

# Writing Navi mods

This is the `mods` folder of a Navi profile. Each folder in it with a
`mod.json` is a mod; the folder's name is its id. This file is for an
agent or a person writing one: how to work here, then the whole guide,
for Navi {version}.

## How to work here

- Make a folder, write its `mod.json`, and save. Navi follows a saved
  `mod.json`, `.css` or `.js` of a mod within a second: there is nothing
  to install or reload. Styles reach open pages at once, a site script
  runs from the next page loaded, and a view starts again.
- When something is wrong, Navi writes it to `mod.error` beside the
  manifest, and takes that file away once it is mended. Read it after
  each save.
- `navi check <folder>` reads a mod's manifest and runs each of its views
  once, without opening a window. It prints the problem, or `ok`, and
  exits with 1 on a problem. `navi status` lists the profile's mods, with
  whether each is on and what is wrong with it.
- `navi.d.ts`, beside this file, declares the module a view imports, with
  every command and icon named. Start a view's script with `// @ts-check`
  and `/// <reference path="../navi.d.ts" />`, and put
  `/** @param {import("navi").Cx} cx */` above `render(cx)`: then
  `tsc --noEmit --allowJs --checkJs` or an editor checks it.
- Write `"navi": ">={since}"` in a manifest that needs what this version
  has.
- Holding Shift while Navi starts, or starting it with `--safe-mode`,
  leaves every mod of this folder off: a mod that locks the user out can
  always be set aside.
- Do not edit `AGENTS.md` or `navi.d.ts`: they are written again at each
  start. `AGENTS.local.md` is yours.

---

"#;

/// `AGENTS.md`: how to work in the folder, then the whole guide.
pub fn agents() -> String {
    let version = compat::running();
    let how_to_work = HOW_TO_WORK
        .replace("{version}", &version.to_string())
        .replace("{since}", &format!("{}.{}", version.major, version.minor));
    let guide = GUIDE.replace("](../", &format!("]({SOURCE}"));
    how_to_work + &guide
}

/// `navi.d.ts`: the declarations, with the commands and the icons named.
pub fn declarations() -> String {
    let commands = union(Command::LISTED.iter().map(|command| command.name()));
    let icons = union(icon_names());
    let declared = mod_views::DECLARATIONS
        .replace(
            "export type CommandName = string;",
            &format!("export type CommandName =\n{commands};"),
        )
        .replace(
            "export type IconName = string;",
            &format!("export type IconName =\n{icons};"),
        );
    format!(
        "// Navi rewrites this file each time it starts: changes made here are lost.\n{declared}"
    )
}

/// The names of fndn's icons, in their order.
fn icon_names() -> Vec<String> {
    match serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(ICONS) {
        Ok(icons) => icons.keys().cloned().collect(),
        Err(error) => {
            log::warn!("fndn's icons could not be read: {error}");
            Vec::new()
        }
    }
}

/// A union of string types, one per line, as TypeScript writes it; a
/// string when there is none.
fn union(names: impl IntoIterator<Item = String>) -> String {
    let lines: Vec<String> = names
        .into_iter()
        .map(|name| format!("    | {}", serde_json::Value::String(name)))
        .collect();
    if lines.is_empty() {
        "    string".into()
    } else {
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_guides_say_they_are_rewritten_on_their_first_line() {
        let agents = agents();
        let first = agents.lines().next().unwrap_or_default();
        assert!(
            first.contains("rewrites this file each time it starts"),
            "{first}"
        );
        assert!(first.contains("AGENTS.local.md"));
        let declarations = declarations();
        let first = declarations.lines().next().unwrap_or_default();
        assert!(
            first.contains("rewrites this file each time it starts"),
            "{first}"
        );
    }

    #[test]
    fn the_agents_guide_holds_the_whole_guide_with_links_that_lead_somewhere() {
        let agents = agents();
        assert!(agents.contains("## The manifest"));
        assert!(agents.contains("#### `cx`"));
        assert!(!agents.contains("](../"));
        assert!(agents.contains(&format!("]({SOURCE}crates/fndn/spec/tokens.json)")));
    }

    #[test]
    fn the_declarations_name_every_command_and_icon() {
        let declarations = declarations();
        assert!(!declarations.contains("export type CommandName = string;"));
        assert!(!declarations.contains("export type IconName = string;"));
        for command in Command::LISTED {
            assert!(
                declarations.contains(&format!("| \"{}\"", command.name())),
                "{command:?}"
            );
        }
        assert!(declarations.contains("| \"clock\""));
        assert!(declarations.contains("| \"check-circle\""));
        assert!(icon_names().len() > 50);
    }

    #[test]
    fn the_guides_are_written_and_a_local_one_is_left_alone() {
        let folder = tempfile::tempdir().expect("a folder");
        let mods = folder.path().join("mods");
        write(&mods).expect("written");
        assert_eq!(
            fs::read_to_string(mods.join(AGENTS)).expect("the guide"),
            agents()
        );
        assert_eq!(
            fs::read_to_string(mods.join(DECLARATIONS)).expect("the declarations"),
            declarations()
        );

        // An edited guide is written again; the user's own is not touched.
        fs::write(mods.join(AGENTS), "edited").expect("edited");
        fs::write(mods.join(LOCAL), "mine").expect("mine");
        write(&mods).expect("written");
        assert_eq!(
            fs::read_to_string(mods.join(AGENTS)).expect("the guide"),
            agents()
        );
        assert_eq!(fs::read_to_string(mods.join(LOCAL)).expect("mine"), "mine");
    }
}
