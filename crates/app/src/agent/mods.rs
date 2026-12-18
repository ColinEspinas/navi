//! The user's mods as an agent reads and writes them: only inside the
//! folder of one mod, in the profile's folder of mods, and only text.

use std::{
    fmt::Write as _,
    fs,
    path::{Component, Path, PathBuf},
};

/// The most a file of a mod written by an agent holds, in bytes.
pub const FILE_AT_MOST: usize = 256 * 1024;
/// The most of a mod read back at once, in bytes.
const READ_AT_MOST: usize = 512 * 1024;
/// The most files of a mod read back.
const FILES_AT_MOST: usize = 64;
/// The longest id of a mod.
const ID_AT_MOST: usize = 64;

/// The id of a mod, as its folder is named: small letters, digits, dashes
/// and underscores, starting with a letter or a digit.
pub fn mod_id(id: &str) -> Result<String, String> {
    let id = id.trim();
    let well_formed = !id.is_empty()
        && id.len() <= ID_AT_MOST
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    if well_formed {
        Ok(id.to_string())
    } else {
        Err(format!(
            "{id:?} isn't a mod id: use small letters, digits and dashes, like my-mod."
        ))
    }
}

/// `path`, a file's place inside a mod's folder, as its parts, when it
/// stays inside: relative, with no `..`, no drive, no root and no part the
/// system would read otherwise.
pub fn relative_path(path: &str) -> Result<PathBuf, String> {
    let refused = || format!("{path:?} isn't a path inside the mod's folder.");
    let path = path.trim();
    // A root, a drive or a stream of a file is no place inside the folder.
    if path.is_empty() || path.contains('\0') || path.contains(':') || path.starts_with(['/', '\\'])
    {
        return Err(refused());
    }
    // Both slashes part a path on Windows: read it so everywhere.
    let mut inside = PathBuf::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => continue,
            ".." => return Err(refused()),
            part => {
                // A name Windows reads as a device, or trims at its end.
                let stem = part.split('.').next().unwrap_or("").to_ascii_lowercase();
                let device = matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
                    || ((stem.starts_with("com") || stem.starts_with("lpt"))
                        && stem.len() == 4
                        && stem.ends_with(|c: char| c.is_ascii_digit()));
                if device || part.ends_with(['.', ' ']) {
                    return Err(refused());
                }
                inside.push(part);
            }
        }
    }
    let all_normal = inside
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if inside.as_os_str().is_empty() || !all_normal {
        return Err(refused());
    }
    Ok(inside)
}

/// Writes `content` at `path` in the folder of the mod `id`, in `mods`,
/// making the folders it needs. Says what was written.
pub fn write(mods: &Path, id: &str, path: &str, content: &str) -> Result<String, String> {
    let id = mod_id(id)?;
    let inside = relative_path(path)?;
    if content.len() > FILE_AT_MOST {
        return Err(format!(
            "A mod's file is at most {} KiB.",
            FILE_AT_MOST / 1024
        ));
    }
    let folder = mods.join(&id);
    let file = folder.join(&inside);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("The folder couldn't be made: {error}"))?;
    }
    // What is there may be a link out of the folder: it is not followed.
    refuse_links(&folder, &inside)?;
    fs::write(&file, content).map_err(|error| format!("The file couldn't be written: {error}"))?;
    Ok(format!(
        "Wrote {id}/{} ({} bytes).",
        inside.to_string_lossy().replace('\\', "/"),
        content.len()
    ))
}

/// Refuses a path of the mod's folder that goes through a link: it could
/// lead out of the folder.
fn refuse_links(folder: &Path, inside: &Path) -> Result<(), String> {
    let mut at = folder.to_path_buf();
    if fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink()) {
        return Err("The mod's folder is a link: it isn't written through.".into());
    }
    for part in inside.components() {
        at.push(part);
        if fs::symlink_metadata(&at).is_ok_and(|meta| meta.file_type().is_symlink()) {
            return Err(format!(
                "{} is a link: it isn't written through.",
                at.display()
            ));
        }
    }
    Ok(())
}

/// The files of the mod `id` in `mods`, each with its text, or why there
/// are none to read.
pub fn read(mods: &Path, id: &str) -> Result<String, String> {
    let id = mod_id(id)?;
    let folder = mods.join(&id);
    if !folder.is_dir() {
        return Err(format!(
            "No mod {id} in the user's mods. Shipped mods are read with list_mods; write_mod_file makes a new one."
        ));
    }
    let mut files = Vec::new();
    collect(&folder, &mut files);
    files.sort();
    let mut said = String::new();
    let mut read = 0;
    for (shown, file) in files.iter().enumerate() {
        if shown >= FILES_AT_MOST {
            let _ = writeln!(said, "(and {} more files)", files.len() - shown);
            break;
        }
        let name = file
            .strip_prefix(&folder)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        match fs::read(file) {
            Ok(bytes) if read + bytes.len() > READ_AT_MOST => {
                let _ = writeln!(
                    said,
                    "--- {name} ({} bytes, not shown: too much)",
                    bytes.len()
                );
            }
            Ok(bytes) => match String::from_utf8(bytes) {
                Ok(text) => {
                    read += text.len();
                    let _ = writeln!(said, "--- {name}\n{text}");
                }
                Err(not_text) => {
                    let _ = writeln!(
                        said,
                        "--- {name} ({} bytes, not text)",
                        not_text.as_bytes().len()
                    );
                }
            },
            Err(error) => {
                let _ = writeln!(said, "--- {name} (couldn't be read: {error})");
            }
        }
    }
    if files.is_empty() {
        said.push_str("The mod's folder is empty.");
    }
    Ok(said)
}

/// The files under `folder`, links left out.
fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_symlink() || files.len() > FILES_AT_MOST * 4 {
            continue;
        }
        if kind.is_dir() {
            collect(&path, files);
        } else if kind.is_file() {
            files.push(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_folder_names_of_one_part() {
        assert_eq!(mod_id("my-mod"), Ok("my-mod".to_string()));
        assert_eq!(mod_id(" clock2 "), Ok("clock2".to_string()));
        for wrong in ["", "..", "a/b", "a\\b", "My-Mod", "-a", "c:", "a.b"] {
            assert!(mod_id(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn paths_that_leave_the_folder_are_refused() {
        for wrong in [
            "",
            "..",
            "../x.js",
            "views/../../x.js",
            "..\\..\\x.js",
            "/etc/passwd",
            "C:\\Windows\\x.js",
            "C:x.js",
            "\\\\server\\share\\x",
            "nul",
            "views/con.js",
            "COM1.txt",
            "trailing.",
            "a\0b",
        ] {
            assert!(relative_path(wrong).is_err(), "{wrong:?}");
        }
        assert_eq!(relative_path("mod.json"), Ok(PathBuf::from("mod.json")));
        assert_eq!(
            relative_path("./views//clock.js"),
            Ok(PathBuf::from("views").join("clock.js"))
        );
        assert_eq!(
            relative_path("views\\clock.js"),
            Ok(PathBuf::from("views").join("clock.js"))
        );
    }

    #[test]
    fn a_mod_is_written_and_read_back_inside_its_folder() {
        let mods = tempfile::tempdir().expect("a folder");
        let said =
            write(mods.path(), "clock", "views/clock.js", "export default 1;").expect("written");
        assert_eq!(said, "Wrote clock/views/clock.js (17 bytes).");
        write(mods.path(), "clock", "mod.json", "{}").expect("written");
        assert!(mods.path().join("clock/views/clock.js").is_file());
        let read = read(mods.path(), "clock").expect("read");
        assert!(
            read.starts_with("--- mod.json\n{}\n--- views/clock.js\n"),
            "{read}"
        );
        assert!(write(mods.path(), "clock", "../evil.js", "x").is_err());
        assert!(!mods.path().join("evil.js").exists());
        assert!(read_missing(mods.path()));
    }

    fn read_missing(mods: &Path) -> bool {
        read(mods, "none").is_err()
    }

    #[test]
    fn a_file_too_large_is_refused() {
        let mods = tempfile::tempdir().expect("a folder");
        let big = "x".repeat(FILE_AT_MOST + 1);
        assert!(write(mods.path(), "big", "a.js", &big).is_err());
    }
}
