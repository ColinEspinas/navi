//! What a space is known by at a glance: its mark, an icon chosen from a
//! short list and, if the user gives it one, a colour that tints it. And
//! what a space holds apart from the others: where a separate space keeps
//! what sites store, and the sites a space claims.
//!
//! Both parts of the mark are saved by name, as the rest of the session is.
//! A name this version does not know, written by a later one, is not a
//! reason to lose the session: an icon it does not know is the first one,
//! and a colour it does not know is none.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::IgnoredAny};

/// The icon of a space's mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SpaceIcon {
    #[default]
    Globe,
    House,
    Folder,
    Users,
    Code,
    Article,
    ChatCircle,
    Palette,
    Lightbulb,
    RocketLaunch,
    Star,
    Heart,
    Sun,
    Moon,
}

impl SpaceIcon {
    /// Every icon a space can have, in the order they are offered.
    /// The first is the first space's, and the one a new space is given
    /// while no space has it: the web, which says nothing of what the space
    /// is for.
    pub const ALL: [SpaceIcon; 14] = [
        SpaceIcon::Globe,
        SpaceIcon::Folder,
        SpaceIcon::Users,
        SpaceIcon::Code,
        SpaceIcon::Article,
        SpaceIcon::ChatCircle,
        SpaceIcon::Palette,
        SpaceIcon::Lightbulb,
        SpaceIcon::RocketLaunch,
        SpaceIcon::Star,
        SpaceIcon::Heart,
        SpaceIcon::House,
        SpaceIcon::Sun,
        SpaceIcon::Moon,
    ];

    /// The name it is saved under: the name of its picture among fndn's
    /// icons.
    pub fn name(self) -> &'static str {
        match self {
            SpaceIcon::Globe => "globe",
            SpaceIcon::House => "house",
            SpaceIcon::Folder => "folder",
            SpaceIcon::Users => "users",
            SpaceIcon::Code => "code",
            SpaceIcon::Article => "article",
            SpaceIcon::ChatCircle => "chat-circle",
            SpaceIcon::Palette => "palette",
            SpaceIcon::Lightbulb => "lightbulb",
            SpaceIcon::RocketLaunch => "rocket-launch",
            SpaceIcon::Star => "star",
            SpaceIcon::Heart => "heart",
            SpaceIcon::Sun => "sun",
            SpaceIcon::Moon => "moon",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|icon| icon.name() == name)
    }
}

/// The colour that tints a space's mark: one of the hues of fndn's tags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpaceColor {
    Blue,
    Green,
    Orange,
    Red,
    Purple,
    Cyan,
    Yellow,
    Pink,
}

impl SpaceColor {
    /// Every colour a space can have, in the order they are offered.
    pub const ALL: [SpaceColor; 8] = [
        SpaceColor::Blue,
        SpaceColor::Cyan,
        SpaceColor::Green,
        SpaceColor::Yellow,
        SpaceColor::Orange,
        SpaceColor::Red,
        SpaceColor::Pink,
        SpaceColor::Purple,
    ];

    /// The name it is saved under, and the one its hue has among fndn's
    /// tags, after `tag-`.
    pub fn name(self) -> &'static str {
        match self {
            SpaceColor::Blue => "blue",
            SpaceColor::Green => "green",
            SpaceColor::Orange => "orange",
            SpaceColor::Red => "red",
            SpaceColor::Purple => "purple",
            SpaceColor::Cyan => "cyan",
            SpaceColor::Yellow => "yellow",
            SpaceColor::Pink => "pink",
        }
    }

    /// What the user calls it.
    pub fn label(self) -> &'static str {
        match self {
            SpaceColor::Blue => "Blue",
            SpaceColor::Green => "Green",
            SpaceColor::Orange => "Orange",
            SpaceColor::Red => "Red",
            SpaceColor::Purple => "Purple",
            SpaceColor::Cyan => "Cyan",
            SpaceColor::Yellow => "Yellow",
            SpaceColor::Pink => "Pink",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|color| color.name() == name)
    }
}

/// Where a separate space keeps what sites store: a name drawn at random
/// when the user makes the space separate, which the engine keeps that
/// storage under. Made separate again after it was not, a space gets
/// another, and starts with nothing stored.
///
/// It is saved as sixteen hexadecimal digits, as the folder of the
/// storage is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StorageId(u64);

impl StorageId {
    /// A name no storage had before, as far as chance goes: one in 2^64.
    pub fn new() -> Self {
        let mut bytes = [0; 8];
        if getrandom::fill(&mut bytes).is_err() {
            // Without the system's randomness, the time is unlikely to
            // name a storage twice either.
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| since.as_nanos());
            bytes = (nanos as u64).to_le_bytes();
        }
        Self(u64::from_le_bytes(bytes))
    }

    pub fn from_u64(id: u64) -> Self {
        Self(id)
    }

    pub fn as_u64(self) -> u64 {
        self.0
    }

    /// The name it is saved under.
    pub fn name(self) -> String {
        format!("{:016x}", self.0)
    }

    pub fn from_name(name: &str) -> Option<Self> {
        if name.len() != 16 || !name.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
        u64::from_str_radix(name, 16).ok().map(Self)
    }
}

impl Default for StorageId {
    fn default() -> Self {
        Self::new()
    }
}

impl Serialize for StorageId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.name())
    }
}

/// Reads where a space keeps what sites store: none when the file names
/// none, or a name this version cannot read, which leaves the space
/// sharing the profile's storage rather than losing the session.
pub(crate) fn read_storage<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<StorageId>, D::Error> {
    let named = Option::<Named>::deserialize(deserializer)?;
    Ok(named
        .as_ref()
        .and_then(Named::name)
        .and_then(StorageId::from_name))
}

/// The site the user means by `typed`, as a space claims it: the host of
/// an address, or a host written alone, in small letters, without a
/// leading `www.`, a port or a path. `None` for what names no site of the
/// web: a word alone, an address of another kind.
pub fn claimed_site(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return None;
    }
    let url = if typed.contains("://") {
        url::Url::parse(typed)
    } else if typed.contains('@') {
        // A mail address, or a name to sign in with: no site the user
        // would write so.
        return None;
    } else {
        url::Url::parse(&format!("https://{typed}"))
    }
    .ok()?;
    let host = web_host(&url)?;
    // One word alone is a typo far more often than a machine of the
    // network: only this machine's own name is taken.
    (host.contains(['.', ':']) || host == "localhost").then_some(host)
}

/// The host of `url` as sites are claimed by: small letters, no trailing
/// dot, no leading `www.`. `None` for an address that is not of the web.
pub fn site_to_claim(url: &str) -> Option<String> {
    web_host(&url::Url::parse(url).ok()?)
}

fn web_host(url: &url::Url) -> Option<String> {
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_string())
}

/// Whether `site`, as a space claims it, claims `host`: the site itself,
/// and every host under it. `example.org` claims `mail.example.org`, not
/// `myexample.org`.
pub fn claims(site: &str, host: &str) -> bool {
    host == site
        || host
            .strip_suffix(site)
            .is_some_and(|above| above.ends_with('.'))
}

/// How closely `site` claims `host`, for choosing among the spaces that
/// claim it: the longer the site, the closer. `None` when it does not.
pub(crate) fn closeness(site: &str, host: &str) -> Option<usize> {
    claims(site, host).then_some(site.len())
}

/// A name as it is read from a file, whatever else may stand in its place.
#[derive(Deserialize)]
#[serde(untagged)]
enum Named {
    Name(String),
    Other(IgnoredAny),
}

impl Named {
    fn name(&self) -> Option<&str> {
        match self {
            Named::Name(name) => Some(name),
            Named::Other(_) => None,
        }
    }
}

impl Serialize for SpaceIcon {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for SpaceIcon {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let named = Named::deserialize(deserializer)?;
        Ok(named
            .name()
            .and_then(SpaceIcon::from_name)
            .unwrap_or_default())
    }
}

impl Serialize for SpaceColor {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// Reads the colour of a space, which is none when the file names none, or
/// one this version does not know.
pub(crate) fn read_color<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<SpaceColor>, D::Error> {
    let named = Option::<Named>::deserialize(deserializer)?;
    Ok(named
        .as_ref()
        .and_then(Named::name)
        .and_then(SpaceColor::from_name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_and_colour_is_known_by_its_own_name() {
        for icon in SpaceIcon::ALL {
            assert_eq!(SpaceIcon::from_name(icon.name()), Some(icon));
        }
        for color in SpaceColor::ALL {
            assert_eq!(SpaceColor::from_name(color.name()), Some(color));
        }
        assert_eq!(SpaceIcon::from_name("anchor"), None);
        assert_eq!(SpaceColor::from_name("teal"), None);
    }

    #[test]
    fn a_storage_is_saved_under_its_name_and_a_name_unread_is_none() {
        let id = StorageId::from_u64(0x00ab_cdef_0123_4567);
        assert_eq!(id.name(), "00abcdef01234567");
        assert_eq!(StorageId::from_name(&id.name()), Some(id));
        for name in [
            "",
            "abc",
            "00abcdef0123456g",
            "+0abcdef01234567",
            "00abcdef012345678",
        ] {
            assert_eq!(StorageId::from_name(name), None, "{name}");
        }
        assert_ne!(StorageId::new(), StorageId::new());
    }

    #[test]
    fn a_site_is_claimed_by_its_host_however_it_is_typed() {
        for typed in [
            "github.com",
            "GitHub.com",
            "www.github.com",
            "https://github.com/colin/navi?tab=1",
            "http://www.github.com:8080",
            "  github.com.  ",
        ] {
            assert_eq!(
                claimed_site(typed).as_deref(),
                Some("github.com"),
                "{typed}"
            );
        }
        assert_eq!(
            claimed_site("mail.google.com").as_deref(),
            Some("mail.google.com")
        );
        assert_eq!(claimed_site("localhost:3000").as_deref(), Some("localhost"));
        assert_eq!(claimed_site("127.0.0.1:8000").as_deref(), Some("127.0.0.1"));
        for typed in [
            "",
            "   ",
            "github",
            "mailto:me@example.org",
            "ftp://example.org",
        ] {
            assert_eq!(claimed_site(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_site_claims_itself_and_the_hosts_under_it_alone() {
        assert!(claims("example.org", "example.org"));
        assert!(claims("example.org", "mail.example.org"));
        assert!(claims("example.org", "a.b.example.org"));
        assert!(!claims("example.org", "myexample.org"));
        assert!(!claims("example.org", "example.org.evil.test"));
        assert!(!claims("mail.example.org", "example.org"));
        assert_eq!(closeness("mail.example.org", "mail.example.org"), Some(16));
        assert_eq!(closeness("example.org", "mail.example.org"), Some(11));
        assert_eq!(closeness("example.com", "mail.example.org"), None);
    }

    #[test]
    fn only_an_address_of_the_web_has_a_site_to_claim() {
        assert_eq!(
            site_to_claim("https://www.Example.org/a").as_deref(),
            Some("example.org")
        );
        assert_eq!(site_to_claim("about:newtab"), None);
        assert_eq!(site_to_claim("file:///C:/a.html"), None);
        assert_eq!(site_to_claim("not an address"), None);
    }

    #[test]
    fn an_icon_this_version_does_not_know_is_the_first_one() {
        let read = |text: &str| serde_json::from_str::<SpaceIcon>(text).expect("an icon is read");
        assert_eq!(read("\"rocket-launch\""), SpaceIcon::RocketLaunch);
        assert_eq!(read("\"anchor\""), SpaceIcon::Globe);
        assert_eq!(read("7"), SpaceIcon::Globe);
        assert_eq!(
            serde_json::to_string(&SpaceIcon::ChatCircle).expect("an icon is written"),
            "\"chat-circle\""
        );
    }
}
