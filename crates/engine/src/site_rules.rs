//! What the user chose for a site beyond its permissions, as the engine
//! carries it out: Chromium's own settings for JavaScript and pop-ups, a
//! script that keeps media from starting by itself, and the clearing of
//! what a site stored.
//!
//! JavaScript and pop-ups are Chromium's content settings, kept by Chromium
//! in the profile, set for each of a site's origins in every request context
//! the pages use. Autoplay has no such setting: `autoplay.js` runs in each
//! document, given the sites where it is blocked. Every renderer is told
//! them on its command line as it starts, and by a message when they
//! change.
//!
//! This file builds what is sent. Nothing in it touches CEF.

use serde_json::json;

/// The script run in each document.
pub const AUTOPLAY_SCRIPT: &str = include_str!("autoplay.js");

/// The name the script is known by in the developer tools of a page.
pub const AUTOPLAY_SCRIPT_NAME: &str = "navi-internal://autoplay.js";

/// The name of the message that tells a renderer the sites where autoplay
/// is blocked, and of the switch that tells a renderer as it starts: the
/// sites, parted by commas, which no host has.
pub const AUTOPLAY_BLOCKED: &str = "navi-autoplay-blocked";

/// The number of the request that clears what a site stored. Its answer is
/// not waited for.
pub const CLEAR_REQUEST: i32 = 4;
const _: () = assert!(CLEAR_REQUEST < crate::hiding::FIRST_REQUEST);
const _: () = assert!(CLEAR_REQUEST < crate::sound::FIRST_REQUEST);
const _: () = assert!(CLEAR_REQUEST != crate::background::REQUEST);

/// The sites where autoplay is blocked, as they are sent.
pub fn sites_said(sites: &[String]) -> String {
    sites.join(",")
}

/// The sites where autoplay is blocked, as they were sent.
pub fn sites_read(said: &str) -> Vec<String> {
    said.split(',')
        .map(str::trim)
        .filter(|site| !site.is_empty())
        .map(str::to_string)
        .collect()
}

/// The script's argument: the sites as a JavaScript array.
pub fn script_argument(sites: &[String]) -> String {
    json!(sites).to_string()
}

/// The request of the developer tools protocol that clears all an origin
/// stored: its cookies, its storage, its caches and its service workers.
/// `origin` is written as the engine writes who asks, `https://a.example/`.
pub fn clear_request(origin: &str) -> String {
    json!({
        "id": CLEAR_REQUEST,
        "method": "Storage.clearDataForOrigin",
        "params": {
            "origin": origin.trim_end_matches('/'),
            "storageTypes": "all",
        },
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn the_sites_come_through_as_they_were_sent() {
        let sites = vec!["video.example".to_string(), "localhost:3000".to_string()];
        assert_eq!(sites_read(&sites_said(&sites)), sites);
        assert_eq!(sites_said(&sites), "video.example,localhost:3000");
        assert!(sites_read("").is_empty());
        assert_eq!(
            script_argument(&sites),
            r#"["video.example","localhost:3000"]"#
        );
    }

    #[test]
    fn clearing_is_asked_for_the_origin_without_its_slash() {
        let request: Value =
            serde_json::from_str(&clear_request("https://a.example/")).expect("JSON");
        assert_eq!(request["id"], CLEAR_REQUEST);
        assert_eq!(request["method"], "Storage.clearDataForOrigin");
        assert_eq!(request["params"]["origin"], "https://a.example");
        assert_eq!(request["params"]["storageTypes"], "all");
    }
}
