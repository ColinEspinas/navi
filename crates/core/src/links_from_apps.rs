//! Where a link another program hands the browser opens: in a tab of the
//! window in front, or in a mini window of its own.

use serde::{Deserialize, Serialize};

/// Where a link another program hands over opens, when no space claims
/// its site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LinksFromApps {
    /// In a small window of its own, over the others, to be looked at and
    /// closed, or opened in the window in front: Arc's Little Arc. What a new
    /// profile starts with.
    #[default]
    MiniWindow,
    /// In a new tab of the window in front.
    NewTab,
}

impl LinksFromApps {
    pub const ALL: [LinksFromApps; 2] = [LinksFromApps::MiniWindow, LinksFromApps::NewTab];

    /// What a profile from before the choice existed has: links went to a
    /// new tab, and keep going there until the user says otherwise.
    pub fn for_existing_profiles() -> Self {
        LinksFromApps::NewTab
    }

    pub fn label(self) -> &'static str {
        match self {
            LinksFromApps::MiniWindow => "A small window",
            LinksFromApps::NewTab => "A new tab",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_profile_has_the_small_window_and_an_older_one_the_new_tab() {
        assert_eq!(LinksFromApps::default(), LinksFromApps::MiniWindow);
        assert_eq!(
            LinksFromApps::for_existing_profiles(),
            LinksFromApps::NewTab
        );
    }
}
