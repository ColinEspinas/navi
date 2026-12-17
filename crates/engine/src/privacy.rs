//! What the engine changes in Chromium so that sites, and Chromium's own
//! background work, learn less about the user than Chromium lets them when
//! left as it comes.
//!
//! Chromium takes these in two places, and so does this module:
//!
//! * features, on the command line, before Chromium starts
//!   ([`add_to_command_line`]);
//! * preferences of the profile, once CEF's context is there
//!   ([`set_preferences`], [`block_third_party_cookies`]).
//!
//! Every name here was read in the sources of the Chromium this engine is
//! built on, 158. A name Chromium no longer knows does nothing, silently for
//! a feature: they are to be read again when the engine moves to another
//! version. What a preference became is logged, at the debug level.

use crate::Config;
use cef::*;
use std::{
    os::raw::c_int,
    sync::atomic::{AtomicBool, Ordering},
};

/// Features turned on.
const ENABLED_FEATURES: &[&str] = &[
    // Global Privacy Control: every request says `Sec-GPC: 1`, and a script
    // reads `navigator.globalPrivacyControl` as true. Chromium has no other
    // way to turn it on that it does not tie to a setting of its own UI; it
    // keeps this one for its tests
    // (third_party/blink/common/global_privacy_control).
    "GlobalPrivacyControlForce",
    // What is kept in the cache, and the connections kept open, are told
    // apart by the site of the page that asked: one site cannot learn from
    // them what was fetched for another. Chrome turns these on at start
    // unless told otherwise; saying so here does not depend on that
    // (net/base/features.cc).
    "SplitCacheByNetworkIsolationKey",
    "SplitCodeCacheByNetworkIsolationKey",
    "PartitionConnectionsByNetworkIsolationKey",
];

/// Features turned off.
const DISABLED_FEATURES: &[&str] = &[
    // Reports a site asks the browser to send it later, in the background:
    // about errors reaching it, and about what its pages did
    // (services/network/network_context.cc).
    "Reporting",
    "NetworkErrorLogging",
    // What is left of the advertising APIs of the Privacy Sandbox. Chromium
    // 158 no longer has their browser side; these are the switches that
    // remain (services/network/public/cpp/features.cc,
    // components/attribution_reporting/features.cc).
    "BrowsingTopics",
    "ConversionMeasurement",
];

/// A value for a preference.
#[derive(Clone, Copy, Debug)]
enum Setting {
    Flag(bool),
    Number(i32),
    Text(&'static str),
}

/// The preferences set each time the engine starts, whatever the user chose.
const PREFERENCES: &[(&str, Setting)] = &[
    // WebRTC connects by the route the page's own requests take, and names
    // no address of the local network to the page or to its peers
    // (third_party/blink/public/common/peerconnection/webrtc_ip_handling_policy.h).
    (
        "webrtc.ip_handling_policy",
        Setting::Text("default_public_interface_only"),
    ),
    // Nothing is looked up, connected to or fetched before the user asks:
    // neither what Chromium guesses comes next nor what a page hints at.
    // 2 is `NetworkPredictionOptions::kDisabled`
    // (chrome/browser/preloading/preloading_prefs.h).
    ("net.network_prediction_options", Setting::Number(2)),
    // Sites that declare one owner are still kept apart
    // (components/privacy_sandbox/privacy_sandbox_prefs.h).
    (
        "privacy_sandbox.first_party_sets_enabled",
        Setting::Flag(false),
    ),
];

/// Which cookies Chromium refuses. 1 is `CookieControlsMode::kBlockThirdParty`
/// and 0 `kOff` (components/content_settings/core/browser/cookie_settings.h).
const COOKIE_CONTROLS: &str = "profile.cookie_controls_mode";

/// Whether the cookies of other sites are refused when the engine starts.
static BLOCK_THIRD_PARTY_COOKIES: AtomicBool = AtomicBool::new(true);

/// Takes from `config` what this module needs later, on other threads.
/// Called once, before CEF starts.
pub fn configure(config: &Config) {
    BLOCK_THIRD_PARTY_COOKIES.store(config.block_third_party_cookies, Ordering::Relaxed);
}

/// Adds the features to the command line Chromium starts with. Those that
/// were named before, by CEF, by the engine or by the user, are kept: CEF
/// turns some off that crash it otherwise.
pub fn add_to_command_line(command_line: &CommandLine) {
    for (switch, features) in [
        ("enable-features", ENABLED_FEATURES),
        ("disable-features", DISABLED_FEATURES),
    ] {
        let name = CefString::from(switch);
        let already = CefString::from(&command_line.switch_value(Some(&name))).to_string();
        let all = with_features(&already, features);
        log::debug!("--{switch}={all}");
        // Taken away first, as CEF does for its own: a switch given twice
        // is not sure to be read as the last one says.
        command_line.remove_switch(Some(&name));
        command_line.append_switch_with_value(Some(&name), Some(&CefString::from(all.as_str())));
    }
}

/// The value of a switch that lists features, with `more` added to what it
/// `already` lists.
fn with_features(already: &str, more: &[&str]) -> String {
    let mut all: Vec<&str> = already
        .split(',')
        .map(str::trim)
        .filter(|feature| !feature.is_empty())
        .collect();
    for feature in more {
        if !all.contains(feature) {
            all.push(feature);
        }
    }
    all.join(",")
}

/// Sets the profile's preferences. To be called on the main thread once
/// CEF's context is initialized: there is no profile before.
pub fn set_preferences() {
    for (name, setting) in PREFERENCES {
        set_preference(name, *setting);
    }
    block_third_party_cookies(BLOCK_THIRD_PARTY_COOKIES.load(Ordering::Relaxed));
}

/// Has Chromium refuse, or give back, the cookies of a site that is only a
/// part of another site's page. It holds at once, for the pages already
/// open too, and Chromium keeps it in the profile. On the main thread.
pub fn block_third_party_cookies(block: bool) {
    set_preference(COOKIE_CONTROLS, Setting::Number(i32::from(block)));
}

/// Sets one preference of the profile and logs what Chromium made of it.
///
/// Pages are made without a request context of their own, so the profile
/// is the one of the global context.
fn set_preference(name: &str, setting: Setting) {
    let Some(context) = request_context_get_global_context() else {
        log::debug!("preference {name} was not set: CEF has no context yet");
        return;
    };
    let Some(mut value) = value_create() else {
        log::debug!("preference {name} was not set: CEF gave no value to put in it");
        return;
    };
    match setting {
        Setting::Flag(flag) => value.set_bool(c_int::from(flag)),
        Setting::Number(number) => value.set_int(number),
        Setting::Text(text) => value.set_string(Some(&CefString::from(text))),
    };
    let key = CefString::from(name);
    let known = context.has_preference(Some(&key)) != 0;
    let settable = context.can_set_preference(Some(&key)) != 0;
    // CEF writes why it refused in here. It must be given a string to write
    // in: without one it sets nothing.
    let mut error = CefString::from("");
    let set = context.set_preference(Some(&key), Some(&mut value), Some(&mut error)) != 0;
    let now = context
        .preference(Some(&key))
        .map_or_else(|| "nothing".to_string(), |value| written(&value));
    log::debug!(
        "preference {name}: asked for {setting:?}, known to Chromium: {known}, can be set: \
         {settable}, was set: {set}, is now {now}{}{error}",
        if set { "" } else { ", refused with: " },
    );
}

/// A preference's value, for the log.
fn written(value: &Value) -> String {
    let kind = value.get_type();
    if kind == ValueType::BOOL {
        (value.bool() != 0).to_string()
    } else if kind == ValueType::INT {
        value.int().to_string()
    } else if kind == ValueType::STRING {
        format!("{:?}", CefString::from(&value.string()).to_string())
    } else {
        format!("a value of another type ({kind:?})")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn features_are_added_to_those_already_named() {
        assert_eq!(
            with_features("OverlayScrollbar", &["GlobalPrivacyControlForce", "Other"]),
            "OverlayScrollbar,GlobalPrivacyControlForce,Other"
        );
        assert_eq!(with_features("", &["Reporting"]), "Reporting");
        assert_eq!(with_features("A,B", &[]), "A,B");
    }

    #[test]
    fn a_feature_named_already_is_not_named_twice() {
        assert_eq!(
            with_features(
                "Reporting, LensOverlay,,",
                &["LensOverlay", "Reporting", "New"]
            ),
            "Reporting,LensOverlay,New"
        );
    }

    #[test]
    fn no_feature_is_both_turned_on_and_off() {
        for feature in ENABLED_FEATURES {
            assert!(!DISABLED_FEATURES.contains(feature), "{feature}");
        }
        for feature in ENABLED_FEATURES.iter().chain(DISABLED_FEATURES) {
            assert!(
                feature.chars().all(|letter| letter.is_ascii_alphanumeric()),
                "{feature} would not be read as one feature"
            );
        }
    }
}
