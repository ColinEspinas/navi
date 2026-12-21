//! Tidy download names: a file that arrives under a name that says
//! nothing ("IMG_2381.pdf", "document(3).pdf") is offered a better one,
//! made by the model from the title of the page it came from. The list of the
//! downloads shows it as a button; nothing is renamed until the user
//! presses it.

use browser_core::downloads::DownloadId;
use gpui::{App, Global};
use std::collections::HashMap;

/// The words that name no file in particular, once the numbers and signs
/// around them are taken off.
const SAYING_NOTHING: &[&str] = &[
    "attachment",
    "blob",
    "content",
    "default",
    "doc",
    "document",
    "download",
    "dsc",
    "dscn",
    "export",
    "file",
    "getfile",
    "image",
    "img",
    "mvimg",
    "newdocument",
    "output",
    "photo",
    "picture",
    "pic",
    "pxl",
    "scan",
    "temp",
    "tmp",
    "unnamed",
    "untitled",
    "untitleddocument",
    "vid",
    "video",
];

/// Whether the file name `name` says nothing of what the file is: a
/// camera's or a scanner's counter, a word any file could have, or a
/// string of hexadecimal or digits.
pub fn says_nothing(name: &str) -> bool {
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };
    let letters: String = stem
        .chars()
        .filter(|character| character.is_alphabetic())
        .flat_map(char::to_lowercase)
        .collect();
    let digits = stem
        .chars()
        .filter(|character| character.is_ascii_digit())
        .count();
    if letters.is_empty() || SAYING_NOTHING.contains(&letters.as_str()) {
        return true;
    }
    // A hash or an id: long, of hexadecimal and dashes, with digits.
    let hexadecimal = stem
        .chars()
        .all(|character| character.is_ascii_hexdigit() || "-_".contains(character));
    if hexadecimal && stem.len() >= 16 && digits > 0 {
        return true;
    }
    // A few letters before a long number: "AB0012345".
    letters.chars().count() <= 3 && digits >= 4
}

/// The page a download came from, as it was when it was asked for: what is
/// sent to have the file named. Never a private tab's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub title: String,
    pub site: String,
}

/// The names offered for downloads, by download: shared by the windows,
/// as the list of downloads is.
#[derive(Default)]
pub struct DownloadNames {
    offered: HashMap<DownloadId, String>,
}

impl Global for DownloadNames {}

impl DownloadNames {
    /// The name offered for `download`, if one is.
    pub fn offered(download: DownloadId, cx: &App) -> Option<String> {
        cx.try_global::<Self>()?.offered.get(&download).cloned()
    }

    /// Offers `name` for `download`.
    pub fn offer(download: DownloadId, name: String, cx: &mut App) {
        cx.default_global::<Self>().offered.insert(download, name);
        cx.refresh_windows();
    }

    /// Takes back the name offered for `download`, and gives it.
    pub fn take(download: DownloadId, cx: &mut App) -> Option<String> {
        let taken = cx.default_global::<Self>().offered.remove(&download);
        cx.refresh_windows();
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_say_nothing_are_told_from_the_others() {
        for name in [
            "IMG_2381.pdf",
            "document(3).pdf",
            "document (3).pdf",
            "Download.pdf",
            "DSC01234.JPG",
            "PXL_20261201_101010.jpg",
            "scan0001.pdf",
            "untitled.txt",
            "Untitled document.docx",
            "3f2a9c4e-7b1d-4e8a-9c0f-1a2b3c4d5e6f.pdf",
            "20261218.csv",
            "AB0012345.pdf",
            "file",
        ] {
            assert!(says_nothing(name), "{name} says nothing");
        }
        for name in [
            "Invoice March 2026.pdf",
            "report-final.docx",
            "navi-setup.exe",
            "budget.xlsx",
            "cafe.png",
            "résumé.pdf",
        ] {
            assert!(!says_nothing(name), "{name} says something");
        }
    }
}
