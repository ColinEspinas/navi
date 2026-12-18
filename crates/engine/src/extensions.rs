//! Chrome's extensions, as pages in Chrome's style run them.
//!
//! Chrome adds, updates and runs extensions itself; CEF tells nothing of
//! them. What is known of them here is read from the profile's preferences,
//! where Chrome keeps each one's settings and manifest, and from the folder
//! it unpacked each one in.

use crate::Extension;
use cef::*;
use serde_json::Value as Json;
use std::path::{Path, PathBuf};

/// Where Chrome fetches an extension from the Chrome Web Store, once the
/// user agreed in Chrome's own dialog to add it
/// (`extension_urls::GetWebstoreUpdateUrl`).
const WEB_STORE_DOWNLOADS: &str = "https://clients2.google.com/service/update2/crx?";

/// The Chrome Web Store, whose pages add extensions.
const WEB_STORE: &str = "https://chromewebstore.google.com/";

/// The preference that holds every extension's settings, its manifest
/// among them, by its id.
const SETTINGS: &str = "extensions.settings";

/// The languages the user reads, first the one they prefer: an extension's
/// name is taken in the first of them it has.
const LANGUAGES: &str = "intl.accept_languages";

/// The folder of the profile's storage where Chrome unpacks the extensions
/// it adds.
const INSTALLED: &str = "Extensions";

/// Where an extension comes from, as Chrome numbers it
/// (`extensions::mojom::ManifestLocation`). Those of Chrome's own parts are
/// not the user's to see.
const COMPONENT: i64 = 5;
const EXTERNAL_COMPONENT: i64 = 10;
/// Loaded from a folder the user named: its path is that folder's, in
/// full.
const UNPACKED: i64 = 4;
const COMMAND_LINE: i64 = 8;

/// The permissions that let an extension change how the browser keeps the
/// user's privacy: its settings of privacy, where it connects through, and
/// what sites may do.
const PRIVACY_PERMISSIONS: [&str; 3] = ["privacy", "proxy", "contentSettings"];

/// Where Chrome keeps the preferences an extension set, which stand over
/// the user's and the browser's own (`extension_prefs.cc`): for every
/// window, for the private ones, and for the others only.
const SET_PREFERENCES: [&str; 3] = [
    "preferences",
    "incognito_preferences",
    "regular_only_preferences",
];

/// The size an extension's icon is taken at, or the nearest above: the
/// button that shows it is 16 pixels wide, on screens of up to twice the
/// pixels.
const ICON_SIZE: u32 = 32;

/// Whether a download, first asked at `first_url` from a page on
/// `page_url`, is the file of an extension the user agreed to add in the
/// Chrome Web Store: Chrome is left to fetch and add it. Any other file, an
/// extension from another site among them, is downloaded as a file.
pub fn is_from_web_store(first_url: &str, page_url: &str) -> bool {
    first_url.starts_with(WEB_STORE_DOWNLOADS) && is_web_store(page_url)
}

/// Whether `url` is a page of the Chrome Web Store.
pub fn is_web_store(url: &str) -> bool {
    url.starts_with(WEB_STORE)
}

/// The extensions the user added, from the profile's preferences. On the
/// main thread, once CEF's context is initialized.
pub fn list(storage: &Path) -> Vec<Extension> {
    let Some(context) = request_context_get_global_context() else {
        return Vec::new();
    };
    let read = |name: &str| {
        context
            .preference(Some(&CefString::from(name)))
            .map_or(Json::Null, |value| json(&value))
    };
    let languages: Vec<String> = read(LANGUAGES)
        .as_str()
        .unwrap_or_default()
        .split(',')
        .map(|language| language.trim().to_string())
        .filter(|language| !language.is_empty())
        .collect();
    from_settings(&read(SETTINGS), &storage.join(INSTALLED), &languages)
}

/// The extensions that `settings`, Chrome's preference of them, tells of,
/// by name. `installed` is where Chrome unpacked those it added; an
/// extension's name is taken in the first of `languages` it has.
fn from_settings(settings: &Json, installed: &Path, languages: &[String]) -> Vec<Extension> {
    let Some(settings) = settings.as_object() else {
        return Vec::new();
    };
    let mut extensions: Vec<Extension> = settings
        .iter()
        .filter_map(|(id, entry)| extension(id, entry, installed, languages))
        .collect();
    extensions.sort_by_cached_key(|extension| extension.name.to_lowercase());
    extensions
}

fn extension(id: &str, entry: &Json, installed: &Path, languages: &[String]) -> Option<Extension> {
    let location = entry.get("location").and_then(Json::as_i64)?;
    if location == COMPONENT || location == EXTERNAL_COMPONENT {
        return None;
    }
    let path = entry.get("path").and_then(Json::as_str)?;
    let unpacked = location == UNPACKED || location == COMMAND_LINE;
    let folder = if unpacked {
        PathBuf::from(path)
    } else {
        installed.join(path)
    };
    // Chrome keeps no manifest of an extension loaded from a folder: it
    // reads the folder's at each start.
    let read;
    let manifest = match entry.get("manifest") {
        Some(manifest) => manifest.as_object()?,
        None if unpacked => {
            read = read_json(&folder.join("manifest.json"))?;
            read.as_object()?
        }
        None => return None,
    };
    // Themes and apps are added the same way, and are no extension.
    if manifest.contains_key("theme") || manifest.contains_key("app") {
        return None;
    }
    let text = |key: &str| manifest.get(key).and_then(Json::as_str);
    let name = text("name").map(|name| localized(name, &folder, text("default_locale"), languages));
    let action = ["action", "browser_action", "page_action"]
        .into_iter()
        .find_map(|key| manifest.get(key));
    let page = |path: &str| format!("chrome-extension://{id}/{}", path.trim_start_matches('/'));
    let popup = action
        .and_then(|action| action.get("default_popup"))
        .and_then(Json::as_str)
        .filter(|popup| !popup.is_empty())
        .map(page);
    let options = manifest
        .get("options_ui")
        .and_then(|options| options.get("page"))
        .and_then(Json::as_str)
        .or_else(|| text("options_page"))
        .filter(|options| !options.is_empty())
        .map(page);
    let icon = action
        .and_then(|action| action.get("default_icon"))
        .and_then(icon_in)
        .or_else(|| manifest.get("icons").and_then(icon_in))
        .map(|icon| folder.join(icon.trim_start_matches('/')));
    // An extension is turned off for as many reasons as it has; Chrome
    // before them said so in a state of its own.
    let enabled = entry
        .get("disable_reasons")
        .and_then(Json::as_array)
        .is_none_or(Vec::is_empty)
        && entry.get("state").and_then(Json::as_i64) != Some(0);
    let permissions = |kind: &str| -> Vec<String> {
        entry
            .get(kind)
            .and_then(|granted| granted.get("api"))
            .and_then(Json::as_array)
            .map(|api| {
                api.iter()
                    .filter_map(Json::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let changes_privacy = permissions("active_permissions")
        .iter()
        .chain(&permissions("granted_permissions"))
        .any(|permission| PRIVACY_PERMISSIONS.contains(&permission.as_str()));
    let mut overrides: Vec<String> = SET_PREFERENCES
        .iter()
        .filter_map(|kind| entry.get(*kind).and_then(Json::as_object))
        .flat_map(|set| set.keys().cloned())
        .collect();
    overrides.sort();
    overrides.dedup();
    Some(Extension {
        id: id.to_string(),
        name: name.unwrap_or_else(|| id.to_string()),
        icon,
        popup,
        options,
        enabled,
        in_private: entry.get("incognito").and_then(Json::as_bool) == Some(true),
        split_in_private: manifest.get("incognito").and_then(Json::as_str) == Some("split"),
        changes_privacy,
        overrides,
    })
}

/// The file of the icon of a manifest's `icons`, or an action's
/// `default_icon`: one file, or one for each size.
fn icon_in(icon: &Json) -> Option<String> {
    if let Some(path) = icon.as_str() {
        return Some(path.to_string());
    }
    let sizes: Vec<(u32, &str)> = icon
        .as_object()?
        .iter()
        .filter_map(|(size, path)| Some((size.parse().ok()?, path.as_str()?)))
        .collect();
    // The smallest that is large enough, or else the largest there is.
    let large_enough = sizes
        .iter()
        .filter(|(size, _)| *size >= ICON_SIZE)
        .min_by_key(|(size, _)| *size);
    let largest = sizes.iter().max_by_key(|(size, _)| *size);
    large_enough
        .or(largest)
        .map(|(_, path)| (*path).to_string())
}

/// A manifest's text, which may name a message of the extension's own
/// (`__MSG_name__`) to be read in the user's language.
fn localized(text: &str, folder: &Path, default: Option<&str>, languages: &[String]) -> String {
    let Some(key) = text
        .strip_prefix("__MSG_")
        .and_then(|rest| rest.strip_suffix("__"))
    else {
        return text.to_string();
    };
    // `en-GB` is in the folder `en_GB`, and failing that `en`.
    let folders = languages
        .iter()
        .flat_map(|language| {
            let language = language.replace('-', "_");
            let base = language.split('_').next().unwrap_or_default().to_string();
            [language, base]
        })
        .chain(default.map(str::to_string));
    folders
        .filter_map(|locale| message(&folder.join("_locales").join(locale), key))
        .next()
        .unwrap_or_else(|| text.to_string())
}

/// A file of an extension's, in JSON, which may start with a byte order
/// mark.
fn read_json(file: &Path) -> Option<Json> {
    let text = std::fs::read_to_string(file).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// The message named `key`, whatever its case, of one locale's folder.
fn message(locale: &Path, key: &str) -> Option<String> {
    let messages = read_json(&locale.join("messages.json"))?;
    messages
        .as_object()?
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .and_then(|(_, message)| message.get("message")?.as_str())
        .map(str::to_string)
}

/// A value of CEF's, as JSON.
fn json(value: &Value) -> Json {
    let kind = value.get_type();
    if kind == ValueType::BOOL {
        Json::Bool(value.bool() != 0)
    } else if kind == ValueType::INT {
        Json::from(value.int())
    } else if kind == ValueType::DOUBLE {
        Json::from(value.double())
    } else if kind == ValueType::STRING {
        Json::String(CefString::from(&value.string()).to_string())
    } else if kind == ValueType::DICTIONARY {
        value.dictionary().map_or(Json::Null, |dictionary| {
            let mut keys = CefStringList::new();
            dictionary.keys(Some(&mut keys));
            let entries = keys.into_iter().filter_map(|key| {
                let value = dictionary.value(Some(&CefString::from(key.as_str())))?;
                Some((key, json(&value)))
            });
            Json::Object(entries.collect())
        })
    } else if kind == ValueType::LIST {
        value.list().map_or(Json::Null, |list| {
            Json::Array(
                (0..list.size())
                    .filter_map(|index| list.value(index))
                    .map(|value| json(&value))
                    .collect(),
            )
        })
    } else {
        Json::Null
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_web_store_adds_extensions() {
        let store = "https://chromewebstore.google.com/detail/ublock-origin-lite/ddkjiahejlhfcafbddmgiahcphecmpfh";
        let file = "https://clients2.google.com/service/update2/crx?response=redirect&x=id%3Dddkjiahejlhfcafbddmgiahcphecmpfh%26installsource%3Dondemand%26uc";
        assert!(is_from_web_store(file, store));
        // Another site can link to the same file: it is only downloaded.
        assert!(!is_from_web_store(file, "https://example.com/"));
        assert!(!is_from_web_store(
            file,
            "https://chromewebstore.google.com.example.com/"
        ));
        for other in [
            "https://clients2.googleusercontent.com/crx/blobs/abc/extension.crx",
            "https://example.com/service/update2/crx?x=id",
            "https://clients2.google.com.example.com/service/update2/crx?x=id",
            "http://clients2.google.com/service/update2/crx?x=id",
        ] {
            assert!(!is_from_web_store(other, store), "{other}");
        }
    }

    #[test]
    fn the_web_store_is_told_by_its_address() {
        assert!(is_web_store(crate::WEB_STORE));
        assert!(is_web_store(
            "https://chromewebstore.google.com/detail/bitwarden/nngceckbapebfimnlniiiahkandclblb"
        ));
        assert!(!is_web_store(
            "https://chromewebstore.google.com.example.com/"
        ));
        assert!(!is_web_store(
            "https://example.com/?chromewebstore.google.com/"
        ));
    }

    fn settings() -> Json {
        json!({
            "ddkjiahejlhfcafbddmgiahcphecmpfh": {
                "location": 1,
                "path": "ddkjiahejlhfcafbddmgiahcphecmpfh\\2026.1214.1444_0",
                "disable_reasons": [],
                "active_permissions": { "api": ["storage", "declarativeNetRequest"] },
                "manifest": {
                    "name": "uBlock Origin Lite",
                    "action": {
                        "default_icon": { "16": "img/icon_16.png", "32": "img/icon_32.png", "64": "img/icon_64.png" },
                        "default_popup": "popup.html"
                    },
                    "options_page": "dashboard.html"
                }
            },
            "eimadpbcbfnmbkopoojfekhnkhdbieeh": {
                "location": 1,
                "path": "eimadpbcbfnmbkopoojfekhnkhdbieeh\\4.9.99_0",
                "disable_reasons": [1],
                "incognito": true,
                "granted_permissions": { "api": ["privacy", "storage"] },
                "preferences": { "webrtc.ip_handling_policy": "default" },
                "incognito_preferences": { "webrtc.ip_handling_policy": "default" },
                "manifest": {
                    "name": "Dark Reader",
                    "incognito": "split",
                    "icons": { "16": "icons/dr_16.png", "128": "icons/dr_128.png" },
                    "options_ui": { "page": "/ui/options.html" }
                }
            },
            "mhjfbmdgcfjbbpaeojofohoefgiehjai": {
                "location": 5,
                "path": "C:\\cef\\pdf",
                "manifest": { "name": "Chromium PDF Viewer" }
            },
            "theme": {
                "location": 1,
                "path": "theme\\1_0",
                "manifest": { "name": "Dark", "theme": {} }
            }
        })
    }

    #[test]
    fn the_user_s_extensions_are_listed_by_name() {
        let installed = Path::new("C:\\profile\\Extensions");
        let listed = from_settings(&settings(), installed, &[]);
        let names: Vec<&str> = listed
            .iter()
            .map(|extension| extension.name.as_str())
            .collect();
        // Chrome's own parts, and themes, are not.
        assert_eq!(names, ["Dark Reader", "uBlock Origin Lite"]);

        let ublock = &listed[1];
        let folder = installed.join("ddkjiahejlhfcafbddmgiahcphecmpfh\\2026.1214.1444_0");
        assert_eq!(
            ublock.popup.as_deref(),
            Some("chrome-extension://ddkjiahejlhfcafbddmgiahcphecmpfh/popup.html")
        );
        assert_eq!(
            ublock.options.as_deref(),
            Some("chrome-extension://ddkjiahejlhfcafbddmgiahcphecmpfh/dashboard.html")
        );
        assert_eq!(ublock.icon, Some(folder.join("img/icon_32.png")));
        assert!(ublock.enabled && !ublock.in_private && !ublock.changes_privacy);
        assert!(ublock.overrides.is_empty() && !ublock.split_in_private);

        let dark_reader = &listed[0];
        assert_eq!(dark_reader.popup, None);
        assert_eq!(
            dark_reader.options.as_deref(),
            Some("chrome-extension://eimadpbcbfnmbkopoojfekhnkhdbieeh/ui/options.html")
        );
        // No icon of 32 pixels or more but the largest.
        assert!(
            dark_reader
                .icon
                .as_ref()
                .is_some_and(|icon| icon.ends_with("icons/dr_128.png"))
        );
        assert!(!dark_reader.enabled && dark_reader.in_private && dark_reader.changes_privacy);
        assert_eq!(dark_reader.overrides, ["webrtc.ip_handling_policy"]);
        assert!(dark_reader.split_in_private);
    }

    #[test]
    fn a_name_is_read_in_the_user_s_language() {
        let folder = std::env::temp_dir().join(format!("navi-extension-{}", std::process::id()));
        let write = |locale: &str, name: &str| {
            let locale = folder.join("_locales").join(locale);
            std::fs::create_dir_all(&locale).expect("the folder is made");
            let messages = json!({ "extName": { "message": name } });
            std::fs::write(locale.join("messages.json"), format!("\u{feff}{messages}"))
                .expect("the messages are written");
        };
        write("en", "Blocker");
        write("fr", "Bloqueur");
        let read = |languages: &[&str]| {
            let languages: Vec<String> = languages
                .iter()
                .map(|language| language.to_string())
                .collect();
            localized("__MSG_extname__", &folder, Some("en"), &languages)
        };
        assert_eq!(read(&["fr-FR", "en"]), "Bloqueur");
        assert_eq!(read(&["de"]), "Blocker");
        assert_eq!(read(&[]), "Blocker");
        assert_eq!(localized("Plain", &folder, Some("en"), &[]), "Plain");
        // A message that is nowhere leaves the name as written.
        assert_eq!(
            localized("__MSG_other__", &folder, Some("en"), &[]),
            "__MSG_other__"
        );
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
    }

    #[test]
    fn an_extension_loaded_from_a_folder_is_read_there() {
        let folder = std::env::temp_dir().join(format!("navi-unpacked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        let manifest = json!({ "name": "Probe", "action": { "default_popup": "popup.html" } });
        std::fs::write(folder.join("manifest.json"), manifest.to_string())
            .expect("the manifest is written");
        let settings = json!({
            "anaeejogbgfopldjcbhhleoffcbbmfib": {
                "location": 8,
                "path": folder.to_string_lossy(),
                "preferences": { "webrtc.ip_handling_policy": "default" }
            }
        });
        let listed = from_settings(&settings, Path::new("unused"), &[]);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Probe");
        assert_eq!(
            listed[0].popup.as_deref(),
            Some("chrome-extension://anaeejogbgfopldjcbhhleoffcbbmfib/popup.html")
        );
        assert_eq!(listed[0].overrides, ["webrtc.ip_handling_policy"]);
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
    }
}
