//! What the user decided about what sites may do: use the camera, know
//! where they are, show notifications.
//!
//! A decision is for one site and one permission. Where the user decided
//! nothing they are to be asked: nothing is allowed that they did not allow.
//! The decisions are kept in the profile.

use crate::address;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Something a page may do only when the user allows it for its site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Permission {
    Camera,
    Microphone,
    /// Knowing where the user is.
    Location,
    Notifications,
    /// Reading what the user copied, without them pasting it.
    Clipboard,
    /// Recording the screen, and the sound the computer plays.
    ScreenCapture,
}

impl Permission {
    pub const ALL: [Permission; 6] = [
        Permission::Camera,
        Permission::Microphone,
        Permission::Location,
        Permission::Notifications,
        Permission::Clipboard,
        Permission::ScreenCapture,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Permission::Camera => "Camera",
            Permission::Microphone => "Microphone",
            Permission::Location => "Location",
            Permission::Notifications => "Notifications",
            Permission::Clipboard => "Clipboard",
            Permission::ScreenCapture => "Screen capture",
        }
    }
}

/// What the user decided about one permission for one site.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Decision {
    Allowed,
    Refused,
}

impl Decision {
    pub const ALL: [Decision; 2] = [Decision::Allowed, Decision::Refused];

    pub fn label(self) -> &'static str {
        match self {
            Decision::Allowed => "Allowed",
            Decision::Refused => "Blocked",
        }
    }
}

/// The user's decisions, site by site.
///
/// Every method that takes a `url` takes a site as well, as
/// [`Permissions::sites`] lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Permissions {
    /// What was decided, by site as [`address::site_of`] names them.
    sites: BTreeMap<String, BTreeMap<Permission, Decision>>,
    /// When the user last decided something for each site, in seconds
    /// since the Unix epoch: unknown of what a version that did not say
    /// kept. Clearing a span of time forgets the sites decided in it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    decided: BTreeMap<String, u64>,
}

impl Permissions {
    /// What the user decided about `permission` for the site of `url`.
    /// `None` when they decided nothing: they are to be asked.
    pub fn decision(&self, url: &str, permission: Permission) -> Option<Decision> {
        self.sites
            .get(address::site_of(url))?
            .get(&permission)
            .copied()
    }

    /// What to answer a page of the site of `url` that asks for all of
    /// `permissions` at once, as one does for the camera with the
    /// microphone. Such a page is answered once, for all of it: it is
    /// allowed when each permission is, and refused when one of them is.
    ///
    /// `None` when the user is to be asked: they have not decided about
    /// every permission, or none was named. What is not among
    /// [`Permission`] has no decision, so a page that asks for such a thing
    /// too is to be asked about whatever this says.
    pub fn decision_for(
        &self,
        url: &str,
        permissions: impl IntoIterator<Item = Permission>,
    ) -> Option<Decision> {
        let mut asked = false;
        let mut undecided = false;
        for permission in permissions {
            asked = true;
            match self.decision(url, permission) {
                Some(Decision::Refused) => return Some(Decision::Refused),
                Some(Decision::Allowed) => {}
                None => undecided = true,
            }
        }
        (asked && !undecided).then_some(Decision::Allowed)
    }

    /// Keeps what the user decided about `permission` for the site of
    /// `url`, in place of what they had decided before. Nothing is kept for
    /// an empty `url`: a decision is always somebody's.
    pub fn decide(&mut self, url: &str, permission: Permission, decision: Decision) {
        let site = address::site_of(url);
        if !site.is_empty() {
            self.sites
                .entry(site.to_string())
                .or_default()
                .insert(permission, decision);
        }
    }

    /// As [`Permissions::decide`], at `now`, in seconds since the Unix
    /// epoch.
    pub fn decide_at(&mut self, url: &str, permission: Permission, decision: Decision, now: u64) {
        self.decide(url, permission, decision);
        let site = address::site_of(url);
        if !site.is_empty() {
            self.decided.insert(site.to_string(), now);
        }
    }

    /// Forgets what the user decided for the sites they last decided for
    /// since `since`, in seconds since the Unix epoch, or for every site
    /// when it is `None`. A site not known to have been decided for since
    /// is kept. Tells which sites were forgotten.
    pub fn forget_since(&mut self, since: Option<u64>) -> Vec<String> {
        let forgotten: Vec<String> = self
            .sites()
            .filter(|site| match (since, self.decided.get(*site)) {
                (None, _) => true,
                (Some(since), Some(at)) => *at >= since,
                (Some(_), None) => false,
            })
            .map(str::to_string)
            .collect();
        for site in &forgotten {
            self.forget_site(site);
        }
        forgotten
    }

    /// Forgets what the user decided about `permission` for the site of
    /// `url`: they are asked again.
    pub fn forget(&mut self, url: &str, permission: Permission) {
        let site = address::site_of(url);
        if let Some(decisions) = self.sites.get_mut(site) {
            decisions.remove(&permission);
            if decisions.is_empty() {
                self.sites.remove(site);
                self.decided.remove(site);
            }
        }
    }

    /// Forgets all the user decided for `site`.
    pub fn forget_site(&mut self, site: &str) {
        self.sites.remove(site);
        self.decided.remove(site);
    }

    /// Forgets every decision: the user is asked about everything again.
    pub fn forget_all(&mut self) {
        self.sites.clear();
        self.decided.clear();
    }

    /// Whether the user decided nothing yet.
    pub fn is_empty(&self) -> bool {
        self.sites().next().is_none()
    }

    /// The sites the user decided something for, in the order of the
    /// alphabet.
    pub fn sites(&self) -> impl Iterator<Item = &str> {
        self.sites
            .iter()
            .filter(|(_, decisions)| !decisions.is_empty())
            .map(|(site, _)| site.as_str())
    }

    /// What the user decided for `site`, in the order of
    /// [`Permission::ALL`].
    pub fn decisions(&self, site: &str) -> impl Iterator<Item = (Permission, Decision)> {
        self.sites
            .get(site)
            .into_iter()
            .flatten()
            .map(|(permission, decision)| (*permission, *decision))
    }

    /// What the user decided for `site`, in one line:
    /// `Camera allowed · Location refused`. Empty when they decided nothing.
    pub fn summary(&self, site: &str) -> String {
        self.decisions(site)
            .map(|(permission, decision)| {
                format!("{} {}", permission.label(), decision.label().to_lowercase())
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// The origins `site` can stand for, as the engine writes who asks:
/// `https://example.org/`.
///
/// A site is a host whatever the scheme of its pages, and with or without
/// `www.`, while the engine remembers what it was answered origin by origin.
/// So what is forgotten for a site is to be forgotten by the engine for each
/// of these. There is none for a site without a name.
pub fn origins_of(site: &str) -> Vec<String> {
    if site.is_empty() {
        return Vec::new();
    }
    ["https://", "http://", "https://www.", "http://www."]
        .iter()
        .map(|start| format!("{start}{site}/"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decision::{Allowed, Refused};
    use Permission::{Camera, Clipboard, Location, Microphone, Notifications, ScreenCapture};

    #[test]
    fn the_user_is_asked_until_they_decide() {
        let permissions = Permissions::default();
        assert!(permissions.is_empty());
        for permission in Permission::ALL {
            assert_eq!(
                permissions.decision("https://example.com/", permission),
                None
            );
        }
    }

    #[test]
    fn a_decision_holds_for_the_site_whatever_its_page() {
        let mut permissions = Permissions::default();
        permissions.decide("https://www.example.com/call?room=1", Camera, Allowed);
        assert_eq!(
            permissions.decision("https://example.com/", Camera),
            Some(Allowed)
        );
        // By its name as the sites are listed, too.
        assert_eq!(permissions.decision("example.com", Camera), Some(Allowed));
    }

    #[test]
    fn a_decision_is_for_one_permission_of_one_site() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Camera, Allowed);
        assert_eq!(
            permissions.decision("https://example.com/", Microphone),
            None
        );
        assert_eq!(permissions.decision("https://other.example/", Camera), None);
        // Another host of the same domain is another site.
        assert_eq!(
            permissions.decision("https://ads.example.com/", Camera),
            None
        );
    }

    #[test]
    fn clearing_a_span_forgets_the_sites_decided_in_it() {
        const NOW: u64 = 1_800_000_000;
        let mut permissions = Permissions::default();
        permissions.decide_at("https://old.example/", Camera, Allowed, NOW - 7200);
        permissions.decide_at("https://new.example/", Location, Refused, NOW - 60);
        // Decided by a version that kept no time.
        permissions.decide("https://unknown.example/", Clipboard, Allowed);
        let saved = serde_json::to_string(&permissions).expect("JSON");
        let mut permissions: Permissions = serde_json::from_str(&saved).expect("read back");
        assert_eq!(permissions.forget_since(Some(NOW - 3600)), ["new.example"]);
        assert_eq!(
            permissions.sites().collect::<Vec<_>>(),
            ["old.example", "unknown.example"]
        );
        // Decided again now, a site is counted from now.
        permissions.decide_at("https://old.example/", Microphone, Allowed, NOW);
        assert_eq!(permissions.forget_since(Some(NOW - 3600)), ["old.example"]);
        assert_eq!(permissions.forget_since(None), ["unknown.example"]);
        assert!(permissions.is_empty());
    }

    #[test]
    fn a_later_decision_takes_the_place_of_the_one_before() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Location, Allowed);
        permissions.decide("https://example.com/", Location, Refused);
        assert_eq!(
            permissions.decision("https://example.com/", Location),
            Some(Refused)
        );
        assert_eq!(
            permissions.decisions("example.com").collect::<Vec<_>>(),
            [(Location, Refused)]
        );
    }

    #[test]
    fn what_is_asked_at_once_is_allowed_only_when_each_part_is() {
        let url = "https://example.com/call";
        let mut permissions = Permissions::default();
        permissions.decide(url, Camera, Allowed);
        assert_eq!(permissions.decision_for(url, [Camera]), Some(Allowed));
        assert_eq!(permissions.decision_for(url, [Camera, Microphone]), None);

        permissions.decide(url, Microphone, Allowed);
        assert_eq!(
            permissions.decision_for(url, [Camera, Microphone]),
            Some(Allowed)
        );
    }

    #[test]
    fn what_is_asked_at_once_is_refused_when_one_part_is() {
        let url = "https://example.com/call";
        let mut permissions = Permissions::default();
        permissions.decide(url, Microphone, Refused);
        // Also while the user has not decided about the rest.
        assert_eq!(
            permissions.decision_for(url, [Camera, Microphone]),
            Some(Refused)
        );
        permissions.decide(url, Camera, Allowed);
        assert_eq!(
            permissions.decision_for(url, [Camera, Microphone]),
            Some(Refused)
        );
    }

    #[test]
    fn a_page_that_asks_for_nothing_named_is_not_allowed_it() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Camera, Allowed);
        assert_eq!(permissions.decision_for("https://example.com/", []), None);
    }

    #[test]
    fn nothing_is_decided_for_nobody() {
        let mut permissions = Permissions::default();
        permissions.decide("", Camera, Allowed);
        assert!(permissions.is_empty());
        assert_eq!(permissions.decision("", Camera), None);
    }

    #[test]
    fn a_forgotten_permission_is_asked_about_again() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Camera, Allowed);
        permissions.decide("https://example.com/", Notifications, Refused);

        permissions.forget("https://www.example.com/settings", Camera);
        assert_eq!(permissions.decision("https://example.com/", Camera), None);
        assert_eq!(
            permissions.decision("https://example.com/", Notifications),
            Some(Refused)
        );

        // A site nothing is decided for any more is not listed.
        permissions.forget("example.com", Notifications);
        assert_eq!(permissions.sites().count(), 0);
        assert!(permissions.is_empty());
    }

    #[test]
    fn what_was_decided_for_a_site_is_forgotten_together() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Camera, Allowed);
        permissions.decide("https://example.com/", Clipboard, Refused);
        permissions.decide("https://other.example/", Camera, Allowed);

        permissions.forget_site("example.com");
        assert_eq!(permissions.decision("https://example.com/", Camera), None);
        assert_eq!(
            permissions.decision("https://example.com/", Clipboard),
            None
        );
        assert_eq!(permissions.sites().collect::<Vec<_>>(), ["other.example"]);
    }

    #[test]
    fn everything_can_be_forgotten() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Camera, Allowed);
        permissions.decide("https://other.example/", Location, Refused);

        permissions.forget_all();
        assert_eq!(permissions, Permissions::default());
    }

    #[test]
    fn sites_are_listed_in_the_order_of_the_alphabet_with_what_was_decided() {
        let mut permissions = Permissions::default();
        permissions.decide("https://meet.example/", ScreenCapture, Refused);
        permissions.decide("https://meet.example/", Microphone, Allowed);
        permissions.decide("https://meet.example/", Camera, Allowed);
        permissions.decide("http://localhost:3000/", Location, Allowed);

        assert_eq!(
            permissions.sites().collect::<Vec<_>>(),
            ["localhost:3000", "meet.example"]
        );
        assert_eq!(
            permissions.decisions("meet.example").collect::<Vec<_>>(),
            [
                (Camera, Allowed),
                (Microphone, Allowed),
                (ScreenCapture, Refused)
            ]
        );
        assert_eq!(permissions.decisions("unknown.example").count(), 0);
    }

    #[test]
    fn what_was_decided_for_a_site_is_told_in_one_line() {
        let mut permissions = Permissions::default();
        permissions.decide("https://meet.example/", ScreenCapture, Refused);
        permissions.decide("https://meet.example/", Camera, Allowed);
        permissions.decide("https://map.example/", Location, Refused);

        assert_eq!(
            permissions.summary("meet.example"),
            "Camera allowed · Screen capture blocked"
        );
        assert_eq!(permissions.summary("map.example"), "Location blocked");
        assert_eq!(permissions.summary("unknown.example"), "");
    }

    #[test]
    fn a_site_stands_for_its_origins_of_either_scheme_with_or_without_www() {
        assert_eq!(
            origins_of("example.com"),
            [
                "https://example.com/",
                "http://example.com/",
                "https://www.example.com/",
                "http://www.example.com/",
            ]
        );
        // The port is part of the site, and of its origins.
        assert_eq!(origins_of("localhost:3000")[1], "http://localhost:3000/");
    }

    #[test]
    fn the_origins_of_a_site_are_all_of_that_site() {
        for site in ["example.com", "meet.example", "localhost:3000"] {
            for origin in origins_of(site) {
                assert_eq!(address::site_of(&origin), site);
            }
        }
        // The origin a decision was kept under is among those of its site.
        let asked_as = "https://www.example.com/";
        assert!(origins_of(address::site_of(asked_as)).contains(&asked_as.to_string()));
    }

    #[test]
    fn a_site_without_a_name_stands_for_no_origin() {
        assert!(origins_of("").is_empty());
    }

    #[test]
    fn decisions_come_back_as_they_were_saved() {
        let mut permissions = Permissions::default();
        permissions.decide("https://example.com/", Camera, Allowed);
        permissions.decide("https://example.com/", ScreenCapture, Refused);
        permissions.decide("https://other.example/", Notifications, Refused);

        let saved = serde_json::to_string(&permissions).expect("decisions that save");
        assert_eq!(
            saved,
            r#"{"sites":{"example.com":{"camera":"allowed","screen-capture":"refused"},"other.example":{"notifications":"refused"}}}"#
        );
        assert_eq!(
            serde_json::from_str::<Permissions>(&saved).ok(),
            Some(permissions)
        );
    }

    #[test]
    fn a_file_that_says_nothing_has_the_user_asked_about_everything() {
        let permissions: Permissions = serde_json::from_str("{}").expect("decisions that load");
        assert_eq!(permissions, Permissions::default());
    }

    #[test]
    fn a_site_named_in_the_file_without_a_decision_is_not_listed() {
        let permissions: Permissions =
            serde_json::from_str(r#"{ "sites": { "example.com": {} } }"#)
                .expect("decisions that load");
        assert!(permissions.is_empty());
        assert_eq!(permissions.sites().count(), 0);
    }
}
