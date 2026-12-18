//! Web panels: sites the user keeps at hand in a narrow column beside the
//! page, as Vivaldi's and Edge's sidebars do, whatever tab is in view.
//!
//! What is kept here is the list, in the profile: each panel's address,
//! the name it was added under, whether it asks sites for their mobile
//! version, and how wide the user made the column. The pages of the panels
//! are each window's own.

use crate::{BuiltIn, address};
use serde::{Deserialize, Serialize};

/// How wide the column of a panel is until the user makes it another
/// width: a phone's, which is what most sites lay out for at that size.
pub const WIDTH: f32 = 400.;
pub const LEAST_WIDTH: f32 = 320.;
pub const MOST_WIDTH: f32 = 720.;

/// One site kept as a panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct WebPanel {
    /// Named by the list, and never given to another panel while it is
    /// there.
    pub id: u64,
    /// Where the panel opens: the address it was added on.
    pub url: String,
    /// What the page was called when it was added.
    #[serde(default)]
    pub title: String,
    /// The panel's page asks sites for what they show a phone.
    #[serde(default)]
    pub mobile: bool,
}

impl WebPanel {
    /// What to call the panel: the name it was added under, or its site.
    pub fn name(&self) -> &str {
        match self.title.trim() {
            "" => address::site_of(&self.url),
            title => title,
        }
    }

    pub fn site(&self) -> &str {
        address::site_of(&self.url)
    }
}

/// The panels of the profile, in the order the user gave them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct WebPanels {
    panels: Vec<WebPanel>,
    /// How wide the user made the column, in pixels: its own width when
    /// they never did, or put it back.
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<u16>,
}

/// Whether a page at `url` can be a panel: one of the web, not one the
/// browser draws itself.
pub fn can_be_panel(url: &str) -> bool {
    BuiltIn::of(url).is_none() && (url.starts_with("https://") || url.starts_with("http://"))
}

impl WebPanels {
    pub fn iter(&self) -> impl Iterator<Item = &WebPanel> {
        self.panels.iter()
    }

    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }

    pub fn len(&self) -> usize {
        self.panels.len()
    }

    pub fn get(&self, id: u64) -> Option<&WebPanel> {
        self.panels.iter().find(|panel| panel.id == id)
    }

    /// The panel on `url`, if there is one.
    pub fn on(&self, url: &str) -> Option<&WebPanel> {
        self.panels.iter().find(|panel| panel.url == url)
    }

    /// Adds a panel on `url`, called `title`, after the others, and gives
    /// its id. A page that already is one is not added twice: that one's
    /// id is given. `None` for a page that cannot be a panel.
    pub fn add(&mut self, url: &str, title: &str) -> Option<u64> {
        if !can_be_panel(url) {
            return None;
        }
        if let Some(panel) = self.on(url) {
            return Some(panel.id);
        }
        let id = self.panels.iter().map(|panel| panel.id).max().unwrap_or(0) + 1;
        self.panels.push(WebPanel {
            id,
            url: url.to_string(),
            title: title.trim().to_string(),
            mobile: false,
        });
        Some(id)
    }

    /// Takes the panel away. Says whether there was one.
    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.panels.len();
        self.panels.retain(|panel| panel.id != id);
        self.panels.len() != before
    }

    /// Moves the panel one place up the list, or down: at either end it
    /// stays.
    pub fn shift(&mut self, id: u64, earlier: bool) {
        let Some(at) = self.panels.iter().position(|panel| panel.id == id) else {
            return;
        };
        let to = if earlier {
            at.checked_sub(1)
        } else {
            Some(at + 1).filter(|to| *to < self.panels.len())
        };
        if let Some(to) = to {
            self.panels.swap(at, to);
        }
    }

    /// Whether the panel is first of the list, and whether it is last.
    pub fn ends(&self, id: u64) -> (bool, bool) {
        let at = self.panels.iter().position(|panel| panel.id == id);
        (
            at == Some(0),
            at.is_some() && at == self.panels.len().checked_sub(1),
        )
    }

    /// Has the panel ask sites for their mobile version, or not.
    pub fn set_mobile(&mut self, id: u64, mobile: bool) {
        if let Some(panel) = self.panels.iter_mut().find(|panel| panel.id == id) {
            panel.mobile = mobile;
        }
    }

    /// How wide the column is, within what it can be.
    pub fn width(&self) -> f32 {
        self.width.map_or(WIDTH, |width| {
            f32::from(width).clamp(LEAST_WIDTH, MOST_WIDTH)
        })
    }

    /// Makes the column this wide, or its own width again with `None`.
    pub fn set_width(&mut self, width: Option<f32>) {
        self.width = width.map(|width| width.clamp(LEAST_WIDTH, MOST_WIDTH).round() as u16);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_added_once_and_only_a_page_of_the_web() {
        let mut panels = WebPanels::default();
        let first = panels
            .add("https://chat.example/", " Chat ")
            .expect("a page of the web");
        assert_eq!(panels.add("https://chat.example/", "Again"), Some(first));
        assert_eq!(panels.add("about:settings", "Settings"), None);
        assert_eq!(panels.add("file:///C:/notes.txt", "Notes"), None);
        assert_eq!(panels.len(), 1);
        assert_eq!(panels.get(first).expect("a panel").name(), "Chat");
    }

    #[test]
    fn a_panel_without_a_title_is_called_by_its_site() {
        let mut panels = WebPanels::default();
        let id = panels
            .add("https://www.music.example/play", "")
            .expect("a page of the web");
        assert_eq!(panels.get(id).expect("a panel").name(), "music.example");
    }

    #[test]
    fn ids_are_not_given_twice_while_their_panel_is_there() {
        let mut panels = WebPanels::default();
        let a = panels
            .add("https://a.example/", "A")
            .expect("a page of the web");
        let b = panels
            .add("https://b.example/", "B")
            .expect("a page of the web");
        assert!(panels.remove(a));
        assert!(!panels.remove(a));
        let c = panels
            .add("https://c.example/", "C")
            .expect("a page of the web");
        assert_ne!(c, b);
    }

    #[test]
    fn panels_move_up_and_down_and_stay_at_the_ends() {
        let mut panels = WebPanels::default();
        let a = panels
            .add("https://a.example/", "A")
            .expect("a page of the web");
        let b = panels
            .add("https://b.example/", "B")
            .expect("a page of the web");
        panels.shift(a, true);
        panels.shift(b, false);
        assert_eq!(panels.ends(a), (true, false));
        panels.shift(b, true);
        let order: Vec<u64> = panels.iter().map(|panel| panel.id).collect();
        assert_eq!(order, [b, a]);
        assert_eq!(panels.ends(a), (false, true));
    }

    #[test]
    fn the_width_stays_within_what_the_column_can_be() {
        let mut panels = WebPanels::default();
        assert_eq!(panels.width(), WIDTH);
        panels.set_width(Some(5000.));
        assert_eq!(panels.width(), MOST_WIDTH);
        panels.set_width(Some(410.4));
        assert_eq!(panels.width(), 410.);
        panels.set_width(None);
        assert_eq!(panels.width(), WIDTH);
    }

    #[test]
    fn the_list_is_read_back_as_it_was_written() {
        let mut panels = WebPanels::default();
        let id = panels
            .add("https://a.example/", "A")
            .expect("a page of the web");
        panels.set_mobile(id, true);
        panels.set_width(Some(380.));
        let written = serde_json::to_string(&panels).expect("written");
        let read: WebPanels = serde_json::from_str(&written).expect("read");
        assert_eq!(read, panels);
        assert!(read.get(id).expect("a panel").mobile);
    }
}
