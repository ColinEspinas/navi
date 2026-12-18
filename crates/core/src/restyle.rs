//! A restyle: how the user changed the looks of one site from the restyle
//! panel, without writing code. Parts of its pages hidden, other colours,
//! another font, and CSS of their own.
//!
//! A restyle is a mod like any other, made for the user: a folder
//! `restyle-<site>` in the mods folder, with a `mod.json` that gives the
//! site a stylesheet, `restyle.css`. So it is turned off, deleted, copied
//! and shared as every mod is, and applies through the styles of mods: the
//! pages of the site take it as they load, and those shown take it again as
//! soon as it is written.
//!
//! The stylesheet carries what the panel shows, as JSON in its first
//! comment, and is written whole again from it at each change. Only what
//! follows its `Your CSS` line is the user's own, kept as they wrote it,
//! whether in the panel or in an editor.

use crate::site_additions;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// The stylesheet of a restyle, in its mod's folder.
pub const STYLESHEET: &str = "restyle.css";
/// What the id of every restyle's mod starts with.
pub const ID_PREFIX: &str = "restyle-";
/// What the first comment of a restyle's stylesheet starts with: what
/// follows it is what the panel shows, as JSON.
const HEADER: &str = "/* navi-restyle ";
/// The line after which the user's own CSS comes.
const OWN_CSS: &str = "/* Your CSS */";
/// The most parts of a site's pages a restyle hides.
pub const HIDDEN_AT_MOST: usize = 200;
/// The longest a hidden part's selector is kept, in bytes. One that would
/// be longer is not made.
const SELECTOR_LENGTH: usize = 1024;
/// The longest the words a hidden part is listed by, in characters.
const LABEL_LENGTH: usize = 60;
/// The sizes the text of a restyled site can take, in percent of its own.
pub const SIZES: std::ops::RangeInclusive<u16> = 70..=200;
/// How far the size moves at each step.
pub const SIZE_STEP: u16 = 10;

/// How the user changed the looks of a site.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Restyle {
    /// The parts of its pages hidden, in the order they were picked.
    pub hidden: Vec<Hidden>,
    pub colors: Colors,
    /// The hue the pages are tinted with, in degrees: none when they keep
    /// their own colours.
    pub tint: Option<u16>,
    pub font: Font,
    /// The size of the pages, in percent of their own.
    pub size: u16,
    /// The user's own CSS, after the rest.
    #[serde(skip)]
    pub css: String,
}

impl Default for Restyle {
    fn default() -> Self {
        Self {
            hidden: Vec::new(),
            colors: Colors::Original,
            tint: None,
            font: Font::Original,
            size: 100,
            css: String::new(),
        }
    }
}

/// A part of a site's pages that a restyle hides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden {
    /// The CSS selector it is found by.
    pub selector: String,
    /// What it is, in a few words, for the list of what is hidden.
    pub label: String,
}

/// The colours a restyle gives a site's pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colors {
    /// The site's own.
    #[default]
    Original,
    /// Light turned dark: the page's colours inverted, its pictures kept.
    Dark,
    /// Warmer and softer, as old paper.
    Sepia,
    /// More contrast, for text that is hard to read.
    Contrast,
}

impl Colors {
    pub const ALL: [Colors; 4] = [Self::Original, Self::Dark, Self::Sepia, Self::Contrast];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Dark => "Dark",
            Self::Sepia => "Sepia",
            Self::Contrast => "Contrast",
        }
    }
}

/// The family a restyle sets a site's text in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Font {
    /// The site's own.
    #[default]
    Original,
    Sans,
    Serif,
    Mono,
}

impl Font {
    pub const ALL: [Font; 4] = [Self::Original, Self::Sans, Self::Serif, Self::Mono];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => "Original",
            Self::Sans => "Sans",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
        }
    }

    /// The families the text is set in, the first the system has.
    fn families(self) -> Option<&'static str> {
        match self {
            Self::Original => None,
            Self::Sans => Some(
                "system-ui, -apple-system, \"Segoe UI\", Roboto, \"Helvetica Neue\", Arial, sans-serif",
            ),
            Self::Serif => Some(
                "Charter, \"Iowan Old Style\", \"Palatino Linotype\", Georgia, Cambria, \"Times New Roman\", serif",
            ),
            Self::Mono => Some(
                "ui-monospace, \"Cascadia Code\", \"SF Mono\", Menlo, Consolas, \"Liberation Mono\", monospace",
            ),
        }
    }
}

/// What a font is not given to: code, which keeps its own, and the icons
/// a site draws with a font of its own.
const FONT_KEPT: &str = "i, code, code *, pre, pre *, kbd, samp, svg, svg *, \
     [class*=\"icon\" i], [class*=\"icon\" i] *, [class*=\"fa-\"], [class*=\"material-\"], \
     [class*=\"glyph\" i]";

impl Restyle {
    /// Whether it changes nothing: such a restyle is no mod.
    pub fn is_empty(&self) -> bool {
        self.hidden.is_empty()
            && self.colors == Colors::Original
            && self.tint.is_none()
            && self.font == Font::Original
            && self.size == 100
            && self.css.trim().is_empty()
    }

    /// Hides the part `selector` finds, listed as `label`. A part hidden
    /// already is not hidden twice. Whether it was added.
    pub fn hide(&mut self, selector: String, label: &str) -> bool {
        if self.hidden.len() >= HIDDEN_AT_MOST
            || selector.len() > SELECTOR_LENGTH
            || self.hidden.iter().any(|hidden| hidden.selector == selector)
        {
            return false;
        }
        self.hidden.push(Hidden {
            selector,
            label: label_of(label),
        });
        true
    }

    /// The size one step up or down from this one, within [`SIZES`].
    pub fn size_stepped(&self, up: bool) -> u16 {
        let size = if up {
            self.size.saturating_add(SIZE_STEP)
        } else {
            self.size.saturating_sub(SIZE_STEP)
        };
        size.clamp(*SIZES.start(), *SIZES.end())
    }

    /// The stylesheet that gives a site's pages these looks, with what the
    /// panel reads back in its first comment.
    pub fn stylesheet(&self) -> String {
        let mut said = serde_json::to_string(self).unwrap_or_else(|_| "{}".to_string());
        // A comment ends at the first `*/`: one in a selector is written
        // with its slash escaped, as JSON lets it be.
        said = said.replace("*/", "*\\/");
        let mut css = format!(
            "{HEADER}{said} */\n\
             /* Made in the restyle panel, which writes this file again at each change.\n   \
             What follows \"Your CSS\" is yours, kept as you write it. */\n"
        );
        if !self.hidden.is_empty() {
            css.push_str("\n/* Hidden */\n");
            let selectors: Vec<&str> = self
                .hidden
                .iter()
                .map(|hidden| hidden.selector.as_str())
                .collect();
            // One rule each: a selector the engine cannot read loses its
            // own rule, and no other.
            for selector in selectors {
                css.push_str(&format!("{selector} {{ display: none !important; }}\n"));
            }
        }
        let filter = match self.colors {
            Colors::Original => None,
            Colors::Dark => Some("invert(1) hue-rotate(180deg) contrast(0.88)"),
            Colors::Sepia => Some("sepia(0.5) contrast(0.95) brightness(0.98)"),
            Colors::Contrast => Some("contrast(1.35) saturate(1.1)"),
        };
        if filter.is_some() || self.tint.is_some() {
            css.push_str("\n/* Colours */\n");
        }
        if let Some(filter) = filter {
            css.push_str(&format!("html {{ filter: {filter} !important; }}\n"));
            if self.colors == Colors::Dark {
                // The page's white is drawn under the filter, its pictures
                // are turned back.
                css.push_str(
                    "html { background-color: #fff !important; }\n\
                     img, video, picture, canvas, iframe, embed, object, svg image, \
                     [style*=\"background-image\"] { filter: invert(1) hue-rotate(180deg) !important; }\n",
                );
            }
        }
        if let Some(hue) = self.tint {
            css.push_str(&format!(
                "html::after {{ content: \"\" !important; position: fixed !important; inset: 0 !important; \
                 pointer-events: none !important; z-index: 2147483647 !important; \
                 background: hsl({} 85% 50%) !important; mix-blend-mode: color !important; \
                 opacity: 0.3 !important; }}\n",
                hue % 360
            ));
        }
        if self.font != Font::Original || self.size != 100 {
            css.push_str("\n/* Font */\n");
        }
        if let Some(families) = self.font.families() {
            css.push_str(&format!(
                "body, body :not({FONT_KEPT}) {{ font-family: {families} !important; }}\n"
            ));
        }
        if self.size != 100 {
            let size = self.size.clamp(*SIZES.start(), *SIZES.end());
            css.push_str(&format!("body {{ zoom: {}% !important; }}\n", size));
        }
        css.push('\n');
        css.push_str(OWN_CSS);
        css.push('\n');
        css.push_str(&self.css);
        css
    }

    /// What the panel shows of the restyle `stylesheet` gives: `None` for
    /// a stylesheet that is not a restyle's.
    pub fn read(stylesheet: &str) -> Option<Restyle> {
        let said = stylesheet.strip_prefix(HEADER)?;
        let end = said.find(" */")?;
        let mut restyle: Restyle = serde_json::from_str(&said[..end]).ok()?;
        restyle.css = stylesheet
            .split_once(&format!("\n{OWN_CSS}\n"))
            .map(|(_, own)| own.to_string())
            .unwrap_or_default();
        restyle.size = restyle.size.clamp(*SIZES.start(), *SIZES.end());
        restyle.hidden.truncate(HIDDEN_AT_MOST);
        Some(restyle)
    }
}

/// The words a part is listed by: on one line, and short.
fn label_of(said: &str) -> String {
    let words = said.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.chars().count() <= LABEL_LENGTH {
        return words;
    }
    let mut short: String = words.chars().take(LABEL_LENGTH - 1).collect();
    short = short.trim_end().to_string();
    short.push('…');
    short
}

/// The site the page at `url` is restyled as: its host without `www.`.
/// `None` for an address that has no site a mod can name, as a file or an
/// address by IPv6.
pub fn site_for(url: &str) -> Option<String> {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme)?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let host = site_additions::host_of(url)?;
    let site = host.strip_prefix("www.").unwrap_or(&host).to_string();
    site_additions::problem_with(&site)
        .is_none()
        .then_some(site)
}

/// The id of the mod that restyles `site`: the folder it is kept in.
pub fn mod_id(site: &str) -> String {
    format!("{ID_PREFIX}{}", site.replace('.', "-"))
}

/// The manifest of the mod that restyles `site`.
pub fn manifest(site: &str) -> String {
    let mut name = format!("{site} restyled");
    if name.chars().count() > 60 {
        name = "Restyled site".to_string();
    }
    let manifest = serde_json::json!({
        "name": name,
        "description": format!("How {site} looks, changed in the restyle panel."),
        "version": "1.0.0",
        "styles": { site: STYLESHEET },
    });
    serde_json::to_string_pretty(&manifest).unwrap_or_default() + "\n"
}

/// Where the restyle of `site` is kept among the mods in `mods`.
pub fn folder(mods: &Path, site: &str) -> PathBuf {
    mods.join(mod_id(site))
}

/// Something of the user's own is where the restyle of a site goes.
#[derive(Debug)]
pub enum Kept {
    Io(io::Error),
    /// A mod of that id is there that is not a restyle.
    InTheWay(String),
}

impl std::fmt::Display for Kept {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::InTheWay(id) => write!(f, "A mod named {id} is already in your mods folder."),
        }
    }
}

impl From<io::Error> for Kept {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// The restyle of `site` among the mods in `mods`: the default one, which
/// changes nothing, when there is none yet.
pub fn load(mods: &Path, site: &str) -> Result<Restyle, Kept> {
    let folder = folder(mods, site);
    if !folder.exists() {
        return Ok(Restyle::default());
    }
    let stylesheet = match fs::read_to_string(folder.join(STYLESHEET)) {
        Ok(stylesheet) => stylesheet,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(Kept::InTheWay(mod_id(site)));
        }
        Err(error) => return Err(error.into()),
    };
    Restyle::read(&stylesheet).ok_or_else(|| Kept::InTheWay(mod_id(site)))
}

/// Keeps `restyle` as the mod that restyles `site` among the mods in
/// `mods`, or takes that mod away when the restyle changes nothing. A
/// folder of that id that is not a restyle's is left as it is.
pub fn save(mods: &Path, site: &str, restyle: &Restyle) -> Result<(), Kept> {
    let folder = folder(mods, site);
    if folder.exists() {
        // Refuses what is not a restyle.
        load(mods, site)?;
    }
    if restyle.is_empty() {
        return remove(mods, site);
    }
    fs::create_dir_all(&folder)?;
    let manifest = manifest(site);
    let manifest_path = folder.join(crate::mods::MANIFEST);
    if fs::read_to_string(&manifest_path).ok().as_deref() != Some(manifest.as_str()) {
        write_whole(&manifest_path, manifest.as_bytes())?;
    }
    write_whole(&folder.join(STYLESHEET), restyle.stylesheet().as_bytes())?;
    Ok(())
}

/// Takes the restyle of `site` away, its mod and all. A folder of that id
/// that is not a restyle's is left as it is.
pub fn remove(mods: &Path, site: &str) -> Result<(), Kept> {
    let folder = folder(mods, site);
    if !folder.exists() {
        return Ok(());
    }
    load(mods, site)?;
    fs::remove_dir_all(folder)?;
    Ok(())
}

/// Writes `bytes` to `path` whole: to a file beside it first, which then
/// takes its place, so that the folder's watcher never reads half of it.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".writing");
    let beside = PathBuf::from(beside);
    fs::write(&beside, bytes)?;
    fs::rename(&beside, path)
}

/// One element on the way from a part of a page the user picked up to the
/// top of its document, as the page tells it: the part itself first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Step {
    /// Its tag, in small letters.
    pub tag: String,
    /// Its id, empty when it has none.
    pub id: String,
    /// No other element of the document has that id.
    pub id_unique: bool,
    pub classes: Vec<String>,
    /// Its place among the elements of its tag under the same parent,
    /// counted from 1.
    pub index: u32,
    /// How many elements of its tag the parent has, it among them.
    pub of_type: u32,
    /// The classes of the others of its tag under the same parent.
    pub siblings: Vec<Vec<String>>,
}

/// The most steps a selector goes up.
const STEPS_AT_MOST: usize = 32;
/// The most classes a step of a selector names.
const CLASSES_AT_MOST: usize = 2;

/// The selector that finds the part at the start of `steps` again, the
/// next time the page is loaded: from the nearest element with an id of
/// its own, or from the body, down to it, by the tags, the lasting classes
/// and the places on the way. `None` when there is no way to name it.
pub fn selector(steps: &[Step]) -> Option<String> {
    let first = steps.first()?;
    if !is_name(&first.tag) || matches!(first.tag.as_str(), "html" | "body" | "head") {
        return None;
    }
    let mut parts = Vec::new();
    for step in steps.iter().take(STEPS_AT_MOST) {
        if !is_name(&step.tag) {
            return None;
        }
        if step.tag == "body" || step.tag == "html" {
            parts.push("body".to_string());
            break;
        }
        if step.id_unique && is_lasting(&step.id) {
            parts.push(format!("#{}", escaped(&step.id)));
            break;
        }
        parts.push(compound(step));
    }
    parts.reverse();
    let selector = parts.join(" > ");
    (selector.len() <= SELECTOR_LENGTH).then_some(selector)
}

/// One element of a selector: its tag, its lasting classes, and its place
/// when they do not tell it from the others of its tag beside it.
fn compound(step: &Step) -> String {
    let classes: Vec<&str> = step
        .classes
        .iter()
        .map(String::as_str)
        .filter(|class| is_lasting(class) && !is_state(class))
        .take(CLASSES_AT_MOST)
        .collect();
    let mut compound = step.tag.clone();
    for class in &classes {
        compound.push('.');
        compound.push_str(&escaped(class));
    }
    let told_apart = !classes.is_empty()
        && step.siblings.iter().all(|other| {
            !classes
                .iter()
                .all(|class| other.iter().any(|theirs| theirs == class))
        });
    if step.of_type > 1 && !told_apart {
        compound.push_str(&format!(":nth-of-type({})", step.index.max(1)));
    }
    compound
}

/// Whether `tag` is a tag a selector can name as it is.
fn is_name(tag: &str) -> bool {
    !tag.is_empty()
        && tag.chars().next().is_some_and(|c| c.is_ascii_lowercase())
        && tag
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether a class or an id looks as if it will be there the next time:
/// made by a person, not by a tool that names things afresh at each
/// build (`css-1q2w3e`, `sc-AxjAm`, `ember123`).
fn is_lasting(name: &str) -> bool {
    if name.is_empty() || name.len() > 64 {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if [
        "css-", "sc-", "jsx-", "svelte-", "emotion-", "styled-", "ember",
    ]
    .iter()
    .any(|tool| lower.starts_with(tool))
    {
        return false;
    }
    // A run of three digits, or a part that mixes letters and digits at
    // random, is a number given by a tool.
    let mut digits = 0;
    for c in name.chars() {
        digits = if c.is_ascii_digit() { digits + 1 } else { 0 };
        if digits >= 3 {
            return false;
        }
    }
    let hashed = name.split(['-', '_']).any(|part| {
        part.len() >= 5
            && part.chars().any(|c| c.is_ascii_digit())
            && part.chars().any(|c| c.is_ascii_alphabetic())
    });
    !hashed
}

/// Whether a class says what state its element is in, which changes as
/// the page is used: such a class finds it no more once it has.
fn is_state(class: &str) -> bool {
    let lower = class.to_ascii_lowercase();
    lower.starts_with("is-")
        || lower.starts_with("has-")
        || [
            "active",
            "open",
            "opened",
            "closed",
            "hover",
            "focus",
            "focused",
            "selected",
            "visible",
            "hidden",
            "show",
            "shown",
            "collapsed",
            "expanded",
            "current",
            "loaded",
            "loading",
            "sticky",
            "fixed",
        ]
        .contains(&lower.as_str())
}

/// `name` as a selector writes an identifier: what is not a letter, a
/// digit, `-` or `_` escaped, and a digit at its start too.
fn escaped(name: &str) -> String {
    let mut escaped = String::with_capacity(name.len());
    for (at, c) in name.chars().enumerate() {
        let plain = c.is_ascii_alphanumeric() || c == '-' || c == '_' || !c.is_ascii();
        let leading_digit = c.is_ascii_digit() && (at == 0 || (at == 1 && name.starts_with('-')));
        if leading_digit {
            escaped.push_str(&format!("\\{:x} ", c as u32));
        } else if plain && !(at == 0 && c == '-' && name.len() == 1) {
            escaped.push(c);
        } else if c.is_control() {
            escaped.push_str(&format!("\\{:x} ", c as u32));
        } else {
            escaped.push('\\');
            escaped.push(c);
        }
    }
    escaped
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(tag: &str) -> Step {
        Step {
            tag: tag.to_string(),
            index: 1,
            of_type: 1,
            ..Step::default()
        }
    }

    fn classes(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_part_with_an_id_of_its_own_is_found_by_it() {
        let mut aside = step("aside");
        aside.id = "newsletter".to_string();
        aside.id_unique = true;
        assert_eq!(
            selector(&[aside, step("main"), step("body")]).as_deref(),
            Some("#newsletter")
        );
    }

    #[test]
    fn a_part_is_found_from_the_nearest_id_by_tags_classes_and_places() {
        let mut aside = step("aside");
        aside.classes = classes(&["promo", "card"]);
        let mut div = step("div");
        div.index = 2;
        div.of_type = 3;
        let mut main = step("main");
        main.id = "content".to_string();
        main.id_unique = true;
        assert_eq!(
            selector(&[aside, div, main, step("body")]).as_deref(),
            Some("#content > div:nth-of-type(2) > aside.promo.card")
        );
    }

    #[test]
    fn classes_that_tell_a_part_from_its_siblings_need_no_place() {
        let mut item = step("li");
        item.classes = classes(&["sponsored"]);
        item.index = 3;
        item.of_type = 5;
        item.siblings = vec![classes(&["story"]), classes(&["story", "top"])];
        assert_eq!(
            selector(&[item.clone(), step("body")]).as_deref(),
            Some("body > li.sponsored")
        );
        // A sibling with the same class: the place tells them apart.
        item.siblings.push(classes(&["sponsored"]));
        assert_eq!(
            selector(&[item, step("body")]).as_deref(),
            Some("body > li.sponsored:nth-of-type(3)")
        );
    }

    #[test]
    fn names_made_by_tools_and_states_are_left_out() {
        let mut div = step("div");
        div.id = "ember1234".to_string();
        div.id_unique = true;
        div.classes = classes(&["css-1q2w3e4", "is-open", "sc-AxjAm9z", "banner", "active"]);
        assert_eq!(
            selector(&[div, step("body")]).as_deref(),
            Some("body > div.banner")
        );
    }

    #[test]
    fn an_id_shared_with_another_element_is_not_relied_on() {
        let mut div = step("div");
        div.id = "ad".to_string();
        div.id_unique = false;
        assert_eq!(
            selector(&[div, step("body")]).as_deref(),
            Some("body > div")
        );
    }

    #[test]
    fn names_are_escaped_as_selectors_write_them() {
        let mut div = step("div");
        div.id = "top:part".to_string();
        div.id_unique = true;
        assert_eq!(selector(&[div]).as_deref(), Some("#top\\:part"));
        assert_eq!(escaped("1st"), "\\31 st");
        assert_eq!(escaped("-2x"), "-\\32 x");
        assert_eq!(escaped("a.b"), "a\\.b");
        assert_eq!(escaped("-"), "\\-");
        assert_eq!(escaped("é-ok_1"), "é-ok_1");
    }

    #[test]
    fn the_page_itself_and_odd_tags_are_not_picked() {
        assert_eq!(selector(&[step("body")]), None);
        assert_eq!(selector(&[step("html")]), None);
        assert_eq!(selector(&[step("Div")]), None);
        assert_eq!(selector(&[step("div{color:red}")]), None);
        assert_eq!(selector(&[]), None);
        // A custom element is a tag like the others.
        assert_eq!(
            selector(&[step("cookie-banner"), step("body")]).as_deref(),
            Some("body > cookie-banner")
        );
    }

    #[test]
    fn a_restyle_reads_back_from_its_stylesheet() {
        let mut restyle = Restyle {
            colors: Colors::Dark,
            tint: Some(210),
            font: Font::Serif,
            size: 120,
            css: "a { color: red; }\n/* a comment */\n".to_string(),
            ..Restyle::default()
        };
        assert!(restyle.hide("#promo".to_string(), "  Subscribe\n to   our letter "));
        assert!(restyle.hide("div[title=\"*/\"]".to_string(), "odd"));
        assert!(!restyle.hide("#promo".to_string(), "again"));
        let stylesheet = restyle.stylesheet();
        assert!(stylesheet.contains("#promo { display: none !important; }"));
        assert!(stylesheet.contains("invert(1) hue-rotate(180deg)"));
        assert!(stylesheet.contains("hsl(210 85% 50%)"));
        assert!(stylesheet.contains("Charter"));
        assert!(stylesheet.contains("zoom: 120%"));
        assert!(stylesheet.ends_with("/* Your CSS */\na { color: red; }\n/* a comment */\n"));
        // The comment that carries it is not ended early.
        let header = stylesheet.lines().next().unwrap_or_default();
        assert_eq!(header.matches("*/").count(), 1);
        let read = Restyle::read(&stylesheet).expect("a restyle");
        assert_eq!(read, restyle);
        assert_eq!(read.hidden[0].label, "Subscribe to our letter");
    }

    #[test]
    fn what_the_user_writes_after_their_line_is_theirs() {
        let restyle = Restyle {
            colors: Colors::Sepia,
            ..Restyle::default()
        };
        let edited = restyle.stylesheet() + "p { margin: 0; }\n";
        let read = Restyle::read(&edited).expect("a restyle");
        assert_eq!(read.colors, Colors::Sepia);
        assert_eq!(read.css, "p { margin: 0; }\n");
        assert_eq!(Restyle::read("body { color: red }"), None);
    }

    #[test]
    fn labels_are_kept_short() {
        let long = "word ".repeat(40);
        let label = label_of(&long);
        assert_eq!(label.chars().count(), LABEL_LENGTH);
        assert!(label.ends_with('…'));
    }

    #[test]
    fn sizes_step_within_their_bounds() {
        let mut restyle = Restyle::default();
        assert_eq!(restyle.size_stepped(true), 110);
        restyle.size = *SIZES.end();
        assert_eq!(restyle.size_stepped(true), *SIZES.end());
        restyle.size = *SIZES.start();
        assert_eq!(restyle.size_stepped(false), *SIZES.start());
    }

    #[test]
    fn sites_are_named_as_mods_name_them() {
        assert_eq!(
            site_for("https://www.example.com/a?b").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            site_for("http://localhost:8080/").as_deref(),
            Some("localhost")
        );
        assert_eq!(
            site_for("http://127.0.0.1:3000/x").as_deref(),
            Some("127.0.0.1")
        );
        assert_eq!(site_for("file:///C:/page.html"), None);
        assert_eq!(site_for("about:blank"), None);
        assert_eq!(site_for("http://[::1]/"), None);
        assert_eq!(
            mod_id("news.ycombinator.com"),
            "restyle-news-ycombinator-com"
        );
    }

    #[test]
    fn a_restyle_is_kept_as_a_mod_that_the_browser_reads() {
        let mods = tempfile::tempdir().expect("a folder");
        let mut restyle = Restyle::default();
        restyle.hide("body > div.banner".to_string(), "Banner");
        restyle.colors = Colors::Contrast;
        save(mods.path(), "example.com", &restyle).expect("kept");

        let folder = mods.path().join("restyle-example-com");
        assert!(folder.join("mod.json").is_file());
        assert!(folder.join(STYLESHEET).is_file());
        assert!(!folder.join("restyle.css.writing").exists());
        assert_eq!(load(mods.path(), "example.com").expect("read"), restyle);

        // The browser reads it as any mod of the user's, and its pages
        // take the stylesheet.
        let sources = vec![crate::mods::Source {
            id: "restyle-example-com".to_string(),
            manifest: fs::read_to_string(folder.join("mod.json")).expect("manifest"),
            files: [(
                STYLESHEET.to_string(),
                fs::read_to_string(folder.join(STYLESHEET)).expect("stylesheet"),
            )]
            .into(),
        }];
        let read = crate::mods::Mods::shipped().read(sources, &Default::default());
        let made = read
            .list()
            .iter()
            .find(|one| one.id() == "restyle-example-com")
            .expect("listed");
        assert_eq!(made.problem(), None);
        assert_eq!(made.name(), "example.com restyled");
        let styles = read.site_styles().for_url("https://www.example.com/news");
        assert!(
            styles
                .concat()
                .contains("div.banner { display: none !important; }")
        );

        // Changing nothing any more, it is no mod.
        save(mods.path(), "example.com", &Restyle::default()).expect("taken away");
        assert!(!folder.exists());
    }

    #[test]
    fn a_mod_of_the_user_s_in_the_way_is_left_alone() {
        let mods = tempfile::tempdir().expect("a folder");
        let folder = mods.path().join("restyle-example-com");
        fs::create_dir_all(&folder).expect("folder");
        fs::write(folder.join("mod.json"), r#"{ "name": "Mine" }"#).expect("manifest");
        let restyle = Restyle {
            colors: Colors::Dark,
            ..Restyle::default()
        };
        assert!(matches!(
            save(mods.path(), "example.com", &restyle),
            Err(Kept::InTheWay(_))
        ));
        assert!(matches!(
            remove(mods.path(), "example.com"),
            Err(Kept::InTheWay(_))
        ));
        assert!(folder.join("mod.json").is_file());
        assert!(!folder.join(STYLESHEET).exists());
    }
}
