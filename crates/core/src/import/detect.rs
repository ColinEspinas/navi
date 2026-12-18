//! Which browsers are installed, and their profiles: found where each keeps
//! its user's data, under the folders the system has for programs' data.
//!
//! Nothing of a profile is read here but the names the browser gives its
//! profiles: whether there are bookmarks or history is told by the files
//! being there.

use super::{Browser, Profile};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The folders programs keep their data in, as the system has them.
#[derive(Clone, Debug, PartialEq)]
pub enum Roots {
    /// Windows: `%LOCALAPPDATA%` and `%APPDATA%`.
    Windows { local: PathBuf, roaming: PathBuf },
    /// macOS: `~/Library/Application Support`.
    Mac { support: PathBuf },
}

/// Where a browser made on Chromium keeps its profiles.
struct ChromiumHome {
    browser: Browser,
    /// Under `%LOCALAPPDATA%`, or `%APPDATA%` when `roaming`.
    windows: &'static str,
    roaming: bool,
    mac: &'static str,
}

const CHROMIUM_HOMES: [ChromiumHome; 7] = [
    ChromiumHome {
        browser: Browser::Chrome,
        windows: "Google/Chrome/User Data",
        roaming: false,
        mac: "Google/Chrome",
    },
    ChromiumHome {
        browser: Browser::Edge,
        windows: "Microsoft/Edge/User Data",
        roaming: false,
        mac: "Microsoft Edge",
    },
    ChromiumHome {
        browser: Browser::Brave,
        windows: "BraveSoftware/Brave-Browser/User Data",
        roaming: false,
        mac: "BraveSoftware/Brave-Browser",
    },
    ChromiumHome {
        browser: Browser::Vivaldi,
        windows: "Vivaldi/User Data",
        roaming: false,
        mac: "Vivaldi",
    },
    ChromiumHome {
        browser: Browser::Helium,
        windows: "imput/Helium/User Data",
        roaming: false,
        mac: "net.imput.helium",
    },
    ChromiumHome {
        browser: Browser::Opera,
        windows: "Opera Software/Opera Stable",
        roaming: true,
        mac: "com.operasoftware.Opera",
    },
    ChromiumHome {
        browser: Browser::Chromium,
        windows: "Chromium/User Data",
        roaming: false,
        mac: "Chromium",
    },
];

/// Where a browser made on Firefox keeps its `profiles.ini`.
const FIREFOX_HOMES: [(Browser, &str, &str); 2] = [
    (Browser::Firefox, "Mozilla/Firefox", "Firefox"),
    (Browser::Zen, "zen", "zen"),
];

/// The browsers found under `roots`, each with its profiles, in the order
/// they are offered: Arc first, its users being those who have to leave it.
pub fn detect(roots: &Roots) -> Vec<Profile> {
    let mut found = Vec::new();
    found.extend(arc(roots));
    for home in &CHROMIUM_HOMES {
        let dir = match roots {
            Roots::Windows { local, roaming } => {
                let base = if home.roaming { roaming } else { local };
                base.join(home.windows)
            }
            Roots::Mac { support } => support.join(home.mac),
        };
        found.extend(chromium_profiles(home.browser, &dir));
    }
    for (browser, windows, mac) in FIREFOX_HOMES {
        let dir = match roots {
            Roots::Windows { roaming, .. } => roaming.join(windows),
            Roots::Mac { support } => support.join(mac),
        };
        found.extend(firefox_profiles(browser, &dir));
    }
    found
}

/// Arc, when it is installed: its sidebar, and its first profile's
/// history. On Windows it is a packaged app, under a folder of its own
/// whose name ends with the publisher's id.
fn arc(roots: &Roots) -> Option<Profile> {
    let home = match roots {
        Roots::Windows { local, .. } => {
            let packages = fs::read_dir(local.join("Packages")).ok()?;
            packages
                .filter_map(Result::ok)
                .find(|entry| {
                    entry
                        .file_name()
                        .to_string_lossy()
                        .starts_with("TheBrowserCompany.Arc")
                })?
                .path()
                .join("LocalCache/Local/Arc")
        }
        Roots::Mac { support } => support.join("Arc"),
    };
    let sidebar = home.join("StorableSidebar.json");
    if !sidebar.is_file() {
        return None;
    }
    Some(Profile {
        browser: Browser::Arc,
        name: String::new(),
        dir: home.join("User Data/Default"),
        sidebar: Some(sidebar),
    })
}

/// Whether a folder is a profile of a browser made on Chromium.
fn is_chromium_profile(dir: &Path) -> bool {
    dir.join("Bookmarks").is_file() || dir.join("History").is_file()
}

/// The profiles of a browser made on Chromium whose data is in `home`: as
/// its `Local State` names them, or as their folders are called.
fn chromium_profiles(browser: Browser, home: &Path) -> Vec<Profile> {
    // Opera keeps its one profile where the others keep them all.
    if is_chromium_profile(home) {
        return vec![Profile {
            browser,
            name: String::new(),
            dir: home.to_path_buf(),
            sidebar: None,
        }];
    }
    let named = fs::read_to_string(home.join("Local State"))
        .ok()
        .and_then(|state| serde_json::from_str::<Value>(&state).ok())
        .and_then(|state| state.pointer("/profile/info_cache").cloned());
    let mut profiles: Vec<(String, String)> = match named.as_ref().and_then(Value::as_object) {
        Some(cache) => cache
            .iter()
            .map(|(dir, info)| {
                let name = info.get("name").and_then(Value::as_str).unwrap_or(dir);
                (dir.clone(), name.to_string())
            })
            .collect(),
        None => fs::read_dir(home)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|dir| dir == "Default" || dir.starts_with("Profile "))
            .map(|dir| (dir.clone(), dir))
            .collect(),
    };
    // Default first, then in the order they were made.
    profiles.sort_by_key(|(dir, _)| {
        let number = dir
            .strip_prefix("Profile ")
            .and_then(|n| n.parse::<u32>().ok());
        (dir != "Default", number.unwrap_or(u32::MAX), dir.clone())
    });
    let lone = profiles.len() == 1;
    profiles
        .into_iter()
        .filter(|(dir, _)| is_chromium_profile(&home.join(dir)))
        .map(|(dir, name)| Profile {
            browser,
            // A browser with one profile is named alone.
            name: if lone { String::new() } else { name },
            dir: home.join(dir),
            sidebar: None,
        })
        .collect()
}

/// The profiles `profiles.ini` names in `home`, with their places.
fn firefox_profiles(browser: Browser, home: &Path) -> Vec<Profile> {
    let Ok(ini) = fs::read_to_string(home.join("profiles.ini")) else {
        return Vec::new();
    };
    let mut profiles = Vec::new();
    let mut section: Option<(String, Option<String>, bool)> = None;
    let mut finish = |section: Option<(String, Option<String>, bool)>| {
        if let Some((name, Some(path), relative)) = section {
            let dir = if relative {
                home.join(&path)
            } else {
                PathBuf::from(&path)
            };
            if dir.join("places.sqlite").is_file() {
                profiles.push(Profile {
                    browser,
                    name,
                    dir,
                    sidebar: None,
                });
            }
        }
    };
    for line in ini.lines().map(str::trim) {
        if line.starts_with('[') {
            finish(section.take());
            if line.starts_with("[Profile") {
                section = Some((String::new(), None, true));
            }
            continue;
        }
        let (Some(current), Some((key, value))) = (section.as_mut(), line.split_once('=')) else {
            continue;
        };
        match key.trim() {
            "Name" => current.0 = value.trim().to_string(),
            "Path" => current.1 = Some(value.trim().to_string()),
            "IsRelative" => current.2 = value.trim() == "1",
            _ => {}
        }
    }
    finish(section);
    if profiles.len() == 1 {
        profiles[0].name.clear();
    }
    profiles
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("a folder")).expect("its folder");
        fs::write(path, text).expect("the file");
    }

    fn labels(found: &[Profile]) -> Vec<String> {
        found.iter().map(Profile::label).collect()
    }

    #[test]
    fn the_browsers_and_profiles_found_under_windows_folders() {
        let root = tempfile::tempdir().expect("a folder");
        let local = root.path().join("Local");
        let roaming = root.path().join("Roaming");
        let arc = local.join("Packages/TheBrowserCompany.Arc_ttt1ap7aakyb4/LocalCache/Local/Arc");
        file(&arc.join("StorableSidebar.json"), "{}");
        file(&arc.join("User Data/Default/History"), "");
        let chrome = local.join("Google/Chrome/User Data");
        file(
            &chrome.join("Local State"),
            r#"{ "profile": { "info_cache": {
                "Profile 2": { "name": "Work" },
                "Default": { "name": "Me" },
                "Profile 3": { "name": "Gone" } } } }"#,
        );
        file(&chrome.join("Default/Bookmarks"), "{}");
        file(&chrome.join("Profile 2/History"), "");
        file(
            &local.join("Microsoft/Edge/User Data/Default/Bookmarks"),
            "{}",
        );
        file(&roaming.join("Opera Software/Opera Stable/Bookmarks"), "{}");
        let firefox = roaming.join("Mozilla/Firefox");
        file(
            &firefox.join("profiles.ini"),
            "[General]\nStartWithLastProfile=1\n\n[Profile0]\nName=default-release\nIsRelative=1\nPath=Profiles/abc.default-release\n\n[Profile1]\nName=empty\nIsRelative=1\nPath=Profiles/none\n",
        );
        file(
            &firefox.join("Profiles/abc.default-release/places.sqlite"),
            "",
        );
        let found = detect(&Roots::Windows { local, roaming });
        assert_eq!(
            labels(&found),
            [
                "Arc",
                "Chrome – Me",
                "Chrome – Work",
                "Edge",
                "Opera",
                "Firefox"
            ]
        );
        let offered = |at: usize| found[at].offers();
        assert!(offered(0).spaces && offered(0).history && !offered(0).bookmarks);
        assert!(offered(1).bookmarks && !offered(1).history);
        assert!(!offered(2).bookmarks && offered(2).history);
        assert!(offered(5).bookmarks && offered(5).history);
    }

    #[test]
    fn the_browsers_found_under_the_macs_folder() {
        let root = tempfile::tempdir().expect("a folder");
        let support = root.path().to_path_buf();
        file(&support.join("Arc/StorableSidebar.json"), "{}");
        file(&support.join("net.imput.helium/Default/Bookmarks"), "{}");
        file(
            &support.join("BraveSoftware/Brave-Browser/Default/History"),
            "",
        );
        let found = detect(&Roots::Mac { support });
        assert_eq!(labels(&found), ["Arc", "Brave", "Helium"]);
        // Arc without its history offers its spaces still.
        assert!(found[0].offers().spaces && !found[0].offers().history);
    }

    #[test]
    fn nothing_is_found_where_nothing_is_installed() {
        let root = tempfile::tempdir().expect("a folder");
        let roots = Roots::Windows {
            local: root.path().join("Local"),
            roaming: root.path().join("Roaming"),
        };
        assert!(detect(&roots).is_empty());
    }
}
