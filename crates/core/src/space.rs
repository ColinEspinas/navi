//! What a space is known by at a glance: its mark, an icon chosen from a
//! short list and, if the user gives it one, a colour that tints it.
//!
//! Both are saved by name, as the rest of the session is. A name this
//! version does not know, written by a later one, is not a reason to lose
//! the session: an icon it does not know is the first one, and a colour it
//! does not know is none.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::IgnoredAny};

/// The icon of a space's mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SpaceIcon {
    #[default]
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
    pub const ALL: [SpaceIcon; 13] = [
        SpaceIcon::House,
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
        SpaceIcon::Sun,
        SpaceIcon::Moon,
    ];

    /// The name it is saved under: the name of its picture among fndn's
    /// icons.
    pub fn name(self) -> &'static str {
        match self {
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
    fn an_icon_this_version_does_not_know_is_the_first_one() {
        let read = |text: &str| serde_json::from_str::<SpaceIcon>(text).expect("an icon is read");
        assert_eq!(read("\"rocket-launch\""), SpaceIcon::RocketLaunch);
        assert_eq!(read("\"anchor\""), SpaceIcon::House);
        assert_eq!(read("7"), SpaceIcon::House);
        assert_eq!(
            serde_json::to_string(&SpaceIcon::ChatCircle).expect("an icon is written"),
            "\"chat-circle\""
        );
    }
}
