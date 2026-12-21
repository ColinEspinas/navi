//! Builds into the browser the pictures of the "What's new" page: every PNG,
//! JPEG or WebP file in `assets/whats-new`, by its file name. Adding a
//! picture to the notes is then dropping it in the folder and naming it
//! there. Those of the notes being written, a draft, are only in debug
//! builds, which show it: a release would carry them and never show them.

use std::{env, fs, path::Path};

/// Where the notes and their pictures are, from the crate's folder.
const NOTES: &str = "assets/whats-new";
/// What a picture may be.
const PICTURES: [&str; 4] = ["png", "jpg", "jpeg", "webp"];

fn main() {
    println!("cargo:rerun-if-changed={NOTES}");
    let crate_folder = env::var("CARGO_MANIFEST_DIR").expect("Cargo names the crate's folder");
    let folder = Path::new(&crate_folder).join(NOTES);
    let mut names: Vec<String> = fs::read_dir(&folder)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|name| {
                    Path::new(name)
                        .extension()
                        .and_then(|extension| extension.to_str())
                        .is_some_and(|extension| {
                            PICTURES
                                .iter()
                                .any(|picture| picture.eq_ignore_ascii_case(extension))
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    if env::var_os("CARGO_CFG_DEBUG_ASSERTIONS").is_none() {
        let drafted = drafted(&folder);
        names.retain(|name| !drafted.contains(name));
    }
    let mut table = String::from(
        "// Made by build.rs from the pictures in assets/whats-new.\n\n\
         /// The pictures of the notes, by file name.\n\
         pub(crate) const IMAGES: &[(&str, &[u8])] = &[\n",
    );
    for name in names {
        let path = folder.join(&name);
        table.push_str(&format!(
            "    ({name:?}, include_bytes!({:?})),\n",
            path.display().to_string()
        ));
    }
    table.push_str("];\n");
    let out = env::var("OUT_DIR").expect("Cargo names the build's folder");
    fs::write(Path::new(&out).join("whats_new_images.rs"), table)
        .expect("the table of pictures is written");
}

/// The pictures that only a draft names. None when the notes cannot be read:
/// the browser's tests say what is wrong with them.
fn drafted(folder: &Path) -> Vec<String> {
    let notes = fs::read_to_string(folder.join("releases.json")).unwrap_or_default();
    let notes: serde_json::Value = serde_json::from_str(&notes).unwrap_or_default();
    let named = |draft: bool| -> Vec<String> {
        let releases = notes["releases"].as_array().into_iter().flatten();
        releases
            .filter(|release| (release["draft"] == true) == draft)
            .filter_map(|release| release["features"].as_array())
            .flatten()
            .filter_map(|feature| feature["image"].as_str())
            .map(str::to_string)
            .collect()
    };
    let out = named(false);
    let mut drafted = named(true);
    drafted.retain(|name| !out.contains(name));
    drafted
}
