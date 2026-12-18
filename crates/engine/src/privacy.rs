//! What the engine changes in Chromium so that sites, and Chromium's own
//! background work, learn less about the user than Chromium lets them when
//! left as it comes.
//!
//! Chromium takes these in three places, and so does this module:
//!
//! * features, on the command line, before Chromium starts
//!   ([`add_to_command_line`]);
//! * preferences of the profile, once CEF's context is there
//!   ([`set_preferences`], [`block_third_party_cookies`]);
//! * the address of a page, as the request for it is about to leave
//!   ([`cleaner_for`]).
//!
//! Every name here was read in the sources of the Chromium this engine is
//! built on, 158. A name Chromium no longer knows does nothing, silently for
//! a feature: they are to be read again when the engine moves to another
//! version. What a preference became is logged, at the debug level.

use crate::{AddressCleaner, Config, NameLookup};
use cef::*;
use std::{
    collections::BTreeSet,
    os::raw::c_int,
    sync::{
        Mutex, OnceLock, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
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
    // HTTPS-First "balanced" mode, which Chromium 158 turns on by itself.
    // It tries an address that starts with http: over HTTPS, as the upgrade
    // Chromium also does, but when that fails it means to show Chrome's
    // warning page in place of the page, which the pages of this engine
    // cannot show: the load ends as refused (ERR_BLOCKED_BY_CLIENT), and no
    // site without HTTPS can be visited. Without it, the upgrade that is
    // left falls back to HTTP by itself when HTTPS fails.
    "HttpsFirstBalancedModeAutoEnable",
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
    // Looking for screens and speakers to cast to. Chromium asks the local
    // network who is there, unasked, and on macOS that has the system ask
    // the user to let the browser find devices on their network
    // (chrome/browser/media/router/media_router_feature.cc).
    "MediaRouter",
    "DialMediaRouteProvider",
];

/// Features turned off on macOS only.
const DISABLED_ON_MACOS: &[&str] = &[
    // Chromium's own DNS client, which asks the network's name server
    // itself where the system would be asked to. That server is most often
    // the router, a machine of the local network, and macOS lets a program
    // talk to one only once the user allowed it to "find devices on local
    // networks": a question out of nowhere at the first page. The system's
    // resolver gives the same answers and needs no such leave
    // (chrome/common/chrome_features.cc).
    "AsyncDns",
];

/// A value for a preference.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Setting<'a> {
    Flag(bool),
    Number(i32),
    Text(&'a str),
    /// Texts in an order.
    List(&'a [String]),
}

/// The preferences set each time the engine starts, whatever the user chose.
const PREFERENCES: &[(&str, Setting<'static>)] = &[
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
    // What is typed in forms is not kept to be offered again, nor are
    // addresses and cards: the browser offers its own saved logins, and
    // takes the keys of its list before the page. Chromium keeps the
    // entries of forms under the profile preference
    // (components/autofill/core/common/autofill_prefs.h).
    ("autofill.profile_enabled", Setting::Flag(false)),
    ("autofill.credit_card_enabled", Setting::Flag(false)),
    // Chromium's own password manager never offers to save, never fills
    // and never signs in by itself: the passwords are the user's password
    // manager's, and its `Login Data` file of the profile stays empty
    // (components/password_manager/core/common/password_manager_pref_names.h).
    ("credentials_enable_service", Setting::Flag(false)),
    ("credentials_enable_autosignin", Setting::Flag(false)),
    (
        "profile.password_manager_leak_detection",
        Setting::Flag(false),
    ),
];

/// Which cookies Chromium refuses. 1 is `CookieControlsMode::kBlockThirdParty`
/// and 0 `kOff` (components/content_settings/core/browser/cookie_settings.h).
const COOKIE_CONTROLS: &str = "profile.cookie_controls_mode";

/// What may give a cleaner address for a page. Global because CEF asks on
/// its network thread.
static CLEANER: OnceLock<AddressCleaner> = OnceLock::new();

/// Whether the cookies of other sites are refused when the engine starts.
static BLOCK_THIRD_PARTY_COOKIES: AtomicBool = AtomicBool::new(true);

/// Whether a page is kept from loading over HTTP. See
/// [`crate::Engine::keep_to_https`].
static KEEP_TO_HTTPS: AtomicBool = AtomicBool::new(false);

/// The sites the user chose to go to over HTTP all the same, by host, until
/// the browser quits.
static HTTP_ALLOWED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Where names are looked up when the engine starts.
static NAME_LOOKUP: Mutex<NameLookup> = Mutex::new(NameLookup::Automatic);

/// The preferences of DNS over HTTPS, which Chromium keeps for the whole
/// browser and not for a profile: whether it is used, and the servers
/// asked (chrome/common/pref_names.h). The modes are those of
/// `SecureDnsConfig` (net/dns/public/secure_dns_mode.h).
const DOH_MODE: &str = "dns_over_https.mode";
const DOH_TEMPLATES: &str = "dns_over_https.templates";

/// Takes from `config` what this module needs later, on other threads.
/// Called once, before CEF starts.
pub fn configure(config: &Config) {
    if let Some(cleaner) = &config.address_cleaner {
        // Set once: the engine starts once in the life of a process.
        let _ = CLEANER.set(cleaner.clone());
    }
    BLOCK_THIRD_PARTY_COOKIES.store(config.block_third_party_cookies, Ordering::Relaxed);
    KEEP_TO_HTTPS.store(config.keep_to_https, Ordering::Relaxed);
    if let Ok(mut lookup) = NAME_LOOKUP.lock() {
        *lookup = config.name_lookup.clone();
    }
}

/// Adds the features to the command line Chromium starts with. Those that
/// were named before, by CEF, by the engine or by the user, are kept: CEF
/// turns some off that crash it otherwise.
pub fn add_to_command_line(command_line: &CommandLine) {
    let disabled: Vec<&str> = if cfg!(target_os = "macos") {
        [DISABLED_FEATURES, DISABLED_ON_MACOS].concat()
    } else {
        DISABLED_FEATURES.to_vec()
    };
    for (switch, features) in [
        ("enable-features", ENABLED_FEATURES),
        ("disable-features", disabled.as_slice()),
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

/// The name of every preference the engine sets in a profile: those of
/// [`profile_preferences`]. A preference changed while the engine runs is
/// set in every profile the pages use, and must be one of these, or the
/// profiles made later would be left as Chromium has them.
const PROFILE_PREFERENCES: &[&str] = &[
    "webrtc.ip_handling_policy",
    "net.network_prediction_options",
    "privacy_sandbox.first_party_sets_enabled",
    "autofill.profile_enabled",
    "autofill.credit_card_enabled",
    "credentials_enable_service",
    "credentials_enable_autosignin",
    "profile.password_manager_leak_detection",
    COOKIE_CONTROLS,
    crate::languages::SPELLED,
];

/// Every preference a profile of pages is given, with the value it is to
/// have now: those set whatever the user chose, then those that follow
/// what the user chose. `spelled` is what spelling is checked in.
fn profile_preferences(spelled: &[String]) -> Vec<(&'static str, Setting<'_>)> {
    let mut preferences = PREFERENCES.to_vec();
    preferences.push((
        COOKIE_CONTROLS,
        Setting::Number(i32::from(BLOCK_THIRD_PARTY_COOKIES.load(Ordering::Relaxed))),
    ));
    preferences.push((crate::languages::SPELLED, Setting::List(spelled)));
    if crate::EXTENSIONS {
        preferences.extend_from_slice(crate::chrome_ui::PREFERENCES);
    }
    preferences
}

/// Gives a profile every preference the engine sets, as it is now: the
/// profile the engine starts with, and that of each separate storage of
/// pages as it is made (see [`crate::Storage::Separate`]). On the main
/// thread, once the profile is there.
pub(crate) fn prepare_profile(context: &impl ImplPreferenceManager) {
    let spelled = crate::languages::spelled();
    for (name, setting) in profile_preferences(&spelled) {
        set_in(context, name, setting);
    }
}

/// Sets the profile's preferences. To be called on the main thread once
/// CEF's context is initialized: there is no profile before.
pub fn set_preferences() {
    match request_context_get_global_context() {
        Some(context) => prepare_profile(&context),
        None => log::debug!("the preferences were not set: CEF has no context yet"),
    }
    let lookup = NAME_LOOKUP
        .lock()
        .map(|lookup| lookup.clone())
        .unwrap_or_default();
    look_up_names(&lookup);
}

/// Has names looked up as `lookup` says. It holds at once, and Chromium
/// keeps it. On the main thread.
pub fn look_up_names(lookup: &NameLookup) {
    let Some(global) = preference_manager_get_global() else {
        log::debug!("names are looked up as before: CEF has no preferences yet");
        return;
    };
    let (mode, templates) = match lookup {
        NameLookup::Automatic => ("automatic", ""),
        NameLookup::Encrypted(template) => ("secure", template.as_str()),
    };
    // The servers first: a secure mode with none would look nothing up.
    set_in(&global, DOH_TEMPLATES, Setting::Text(templates));
    set_in(&global, DOH_MODE, Setting::Text(mode));
}

/// Has Chromium refuse, or give back, the cookies of a site that is only a
/// part of another site's page. It holds at once, for the pages already
/// open too, and Chromium keeps it in the profile. On the main thread.
pub fn block_third_party_cookies(block: bool) {
    BLOCK_THIRD_PARTY_COOKIES.store(block, Ordering::Relaxed);
    set_preference(COOKIE_CONTROLS, Setting::Number(i32::from(block)));
}

/// Sets one preference in every profile the pages use, and logs what
/// Chromium made of it: the profile of the global context, which the pages
/// of the profile's storage share, and that of each separate storage made
/// so far. One made later is given it as it is made.
pub(crate) fn set_preference(name: &str, setting: Setting) {
    debug_assert!(
        PROFILE_PREFERENCES.contains(&name),
        "{name} would be missing from the profiles made later: add it to `profile_preferences`"
    );
    match request_context_get_global_context() {
        Some(context) => set_in(&context, name, setting),
        None => log::debug!("preference {name} was not set: CEF has no context yet"),
    }
    for context in crate::storages::ready_contexts() {
        set_in(&context, name, setting);
    }
}

/// Sets one preference in what keeps it, and logs what Chromium made of it.
fn set_in(context: &impl ImplPreferenceManager, name: &str, setting: Setting) {
    let Some(mut value) = value_create() else {
        log::debug!("preference {name} was not set: CEF gave no value to put in it");
        return;
    };
    match setting {
        Setting::Flag(flag) => value.set_bool(c_int::from(flag)),
        Setting::Number(number) => value.set_int(number),
        Setting::Text(text) => value.set_string(Some(&CefString::from(text))),
        Setting::List(texts) => {
            let Some(mut list) = list_value_create() else {
                log::debug!("preference {name} was not set: CEF gave no list to put in it");
                return;
            };
            for (place, text) in texts.iter().enumerate() {
                list.set_string(place, Some(&CefString::from(text.as_str())));
            }
            value.set_list(Some(&mut list))
        }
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
    } else if kind == ValueType::LIST {
        let texts: Vec<String> = value.list().map_or_else(Vec::new, |list| {
            (0..list.size())
                .map(|place| CefString::from(&list.string(place)).to_string())
                .collect()
        });
        format!("{texts:?}")
    } else {
        format!("a value of another type ({kind:?})")
    }
}

/// Has pages kept from loading over HTTP, or no longer.
pub fn keep_to_https(keep: bool) {
    KEEP_TO_HTTPS.store(keep, Ordering::Relaxed);
}

/// Lets the site of `url` load over HTTP all the same, until the browser
/// quits.
pub fn allow_http(url: &str) {
    if let Some(host) = http_host(url) {
        log::info!("{host} may be loaded over HTTP, until the browser quits");
        HTTP_ALLOWED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(host);
    }
}

/// Whether a page at `url` is kept from loading: it is asked for over HTTP,
/// from a site of the internet the user did not let load that way, while
/// pages are kept to HTTPS.
///
/// Chromium asks for an `http:` address over HTTPS first, and over HTTP only
/// once that failed (or failed lately): a page that comes to be asked for
/// over HTTP is one that could not be had over HTTPS.
pub fn is_kept_from(url: &str) -> bool {
    KEEP_TO_HTTPS.load(Ordering::Relaxed)
        && http_host(url).is_some_and(|host| {
            is_of_the_internet(&host)
                && !HTTP_ALLOWED
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .contains(&host)
        })
}

/// The host of `url`, in small letters, when it is asked for over HTTP.
fn http_host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    if url.scheme() != "http" {
        return None;
    }
    Some(url.host_str()?.to_ascii_lowercase())
}

/// Whether `host` is a name the internet knows, as Chromium also tells
/// apart the hosts it asks for over HTTPS: not an address written in
/// numbers, which is most often a device of the local network, nor a name
/// of one word or under a name kept for local networks and tests.
fn is_of_the_internet(host: &str) -> bool {
    const LOCAL: [&str; 11] = [
        "localhost",
        // A router of one maker, fritz.box.
        "box",
        "local",
        "internal",
        "lan",
        "home",
        "arpa",
        "test",
        "example",
        "invalid",
        "intranet",
    ];
    let host = host.trim_end_matches('.');
    if host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return false;
    }
    match host.rsplit_once('.') {
        Some((_, last)) => !LOCAL.contains(&last),
        None => false,
    }
}

/// What sends a request to a cleaner address than its own, when the
/// application has one to give for it: `None` leaves the request as it is.
///
/// Only the fetching of the page in the tab is looked at, and only when it
/// asks without sending anything. Called on CEF's network thread.
pub fn cleaner_for(request: &Request) -> Option<ResourceRequestHandler> {
    let cleaner = CLEANER.get()?;
    if request.resource_type() != ResourceType::MAIN_FRAME {
        return None;
    }
    let text = |text: CefStringUserfree| CefString::from(&text).to_string();
    if !text(request.method()).eq_ignore_ascii_case("GET") {
        return None;
    }
    let url = text(request.url());
    let cleaned = cleaner(&url, &text(request.referrer_url())).filter(|cleaned| *cleaned != url)?;
    log::debug!("going to {cleaned} in place of {url}");
    Some(CleanAddress::new(cleaned))
}

// Sends the request it is made for to another address.
//
// CEF answers a request whose address was changed here with a redirect of
// its own making, before anything left for the network: the page, its
// history and the server only ever see the new address. The request that
// follows the redirect is asked about again like any other, which is why
// `cleaner_for` must give nothing for an address that is already clean.
//
// CEF reads the cookies for a request that has a handler by itself, without
// asking whether the site may have them, and puts them on the request. That
// does no harm here, where the request never leaves and the redirect drops
// them. It is the reason no handler is given to a request that is let
// through as it is.
wrap_resource_request_handler! {
    struct CleanAddress {
        address: String,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            if let Some(request) = request {
                request.set_url(Some(&CefString::from(self.address.as_str())));
            }
            ReturnValue::CONTINUE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_sites_of_the_internet_are_kept_to_https() {
        for host in ["info.cern.ch", "www.a.example.com", "neverssl.com"] {
            assert!(is_of_the_internet(host), "{host}");
        }
        for host in [
            "localhost",
            "router",
            "printer.local",
            "nas.lan",
            "app.localhost",
            "fritz.box",
            "gateway.home",
            "a.example",
            "192.168.1.1",
            "8.8.8.8",
            "[::1]",
        ] {
            assert!(!is_of_the_internet(host), "{host}");
        }
    }

    #[test]
    fn only_an_address_asked_for_over_http_has_a_host_to_keep_from() {
        assert_eq!(
            http_host("http://Info.CERN.ch/hypertext/").as_deref(),
            Some("info.cern.ch")
        );
        assert_eq!(http_host("https://info.cern.ch/"), None);
        assert_eq!(http_host("navi://settings"), None);
        assert_eq!(http_host("not an address"), None);
    }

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
    fn chromium_s_own_password_manager_is_kept_off() {
        let off = |name: &str| {
            PREFERENCES
                .iter()
                .any(|(set, setting)| *set == name && matches!(setting, Setting::Flag(false)))
        };
        assert!(off("credentials_enable_service"));
        assert!(off("credentials_enable_autosignin"));
        assert!(off("autofill.profile_enabled"));
    }

    #[test]
    fn every_profile_is_given_every_preference_the_engine_sets() {
        let spelled = vec!["fr".to_string()];
        let given = profile_preferences(&spelled);
        let names: Vec<&str> = given.iter().map(|(name, _)| *name).collect();
        let chrome = crate::chrome_ui::PREFERENCES.iter().map(|(name, _)| *name);
        let expected: Vec<&str> = PROFILE_PREFERENCES
            .iter()
            .copied()
            .chain(chrome.filter(|_| crate::EXTENSIONS))
            .collect();
        assert_eq!(names, expected);
        // Those that follow the user's choices, as they are now.
        assert!(given.iter().any(
            |(name, setting)| *name == COOKIE_CONTROLS && matches!(setting, Setting::Number(_))
        ));
        assert!(given.iter().any(|(name, setting)| *name == crate::languages::SPELLED
            && matches!(setting, Setting::List(languages) if *languages == spelled.as_slice())));
        // Each once: the last would otherwise win over the first.
        let mut unique = names.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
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
