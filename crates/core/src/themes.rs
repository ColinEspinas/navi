//! Themes the user's mods give the browser: colours for its own interface,
//! the windows around the pages, by the names fndn gives them.
//!
//! fndn describes its colours in a file of its own, `spec/tokens.json`, that
//! no framework owns: a theme names the colours that file names, and writes
//! them as it does, in OKLCH, or in the hexadecimal of the web. A colour a
//! theme does not give is fndn's own. A theme gives the light mode, the dark
//! one, or both: a mode it leaves out looks as it does without it.

use std::{collections::BTreeMap, sync::OnceLock};

#[path = "../../fndn/build/oklch.rs"]
mod oklch;

/// fndn's description of itself, whose colours a theme names.
const SPEC: &str = include_str!("../../fndn/spec/tokens.json");

/// A colour in sRGB, each part from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

/// A colour is read only of numbers: none of its parts is ever NaN, the one
/// number not equal to itself.
impl Eq for Color {}

/// One mode of a theme: the colours it gives, by name.
pub type Colors = BTreeMap<String, Color>;

/// A theme, as a mod gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    pub name: String,
    /// The colours of the light mode: empty for one the theme leaves out.
    pub light: Colors,
    pub dark: Colors,
}

/// The names of the colours a theme may give, as fndn's description has
/// them: `canvas`, `ink-2`, `accent`.
pub fn color_names() -> &'static [String] {
    static NAMES: OnceLock<Vec<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        let spec: serde_json::Value =
            serde_json::from_str(SPEC).expect("fndn's description of itself is JSON");
        spec["color"]
            .as_object()
            .map(|colors| {
                colors
                    .keys()
                    .filter(|name| !name.starts_with('$'))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// Reads a colour written as `oklch(L C H)`, `oklch(L C H / A)`, or in
/// hexadecimal: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`.
pub fn parse_color(text: &str) -> Option<Color> {
    let text = text.trim();
    if let Some(digits) = text.strip_prefix('#') {
        return hexadecimal(digits);
    }
    oklch::parse(text)
        .map(|color| Color {
            red: color.r,
            green: color.g,
            blue: color.b,
            alpha: color.a.clamp(0., 1.),
        })
        // `NaN` and `inf` are numbers to Rust, and no colour.
        .filter(|color| {
            [color.red, color.green, color.blue, color.alpha]
                .iter()
                .all(|part| part.is_finite())
        })
}

fn hexadecimal(digits: &str) -> Option<Color> {
    if !digits.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let part = |index: usize, width: usize| {
        let text = &digits[index * width..(index + 1) * width];
        let value = u8::from_str_radix(text, 16).ok()?;
        // A single digit stands for itself twice: `f` is `ff`.
        let value = if width == 1 { value * 17 } else { value };
        Some(f32::from(value) / 255.)
    };
    let (width, parts) = match digits.len() {
        3 => (1, 3),
        4 => (1, 4),
        6 => (2, 3),
        8 => (2, 4),
        _ => return None,
    };
    Some(Color {
        red: part(0, width)?,
        green: part(1, width)?,
        blue: part(2, width)?,
        alpha: if parts == 4 { part(3, width)? } else { 1. },
    })
}

/// Reads one mode of a theme, as a manifest writes it: a colour for each
/// name. The whole mode is refused for one name fndn does not have or one
/// colour that cannot be read, with words that say which.
pub fn read_colors(written: &BTreeMap<String, String>) -> Result<Colors, String> {
    written
        .iter()
        .map(|(name, text)| {
            if !color_names().iter().any(|known| known == name) {
                return Err(format!(
                    "there is no colour {name:?}: the colours are {}",
                    color_names().join(", ")
                ));
            }
            let color = parse_color(text).ok_or_else(|| {
                format!("{name:?}: {text:?} is not a colour: write oklch(L C H) or #rrggbb")
            })?;
            Ok((name.clone(), color))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(color: Color) -> [u8; 4] {
        [color.red, color.green, color.blue, color.alpha].map(|part| (part * 255.).round() as u8)
    }

    #[test]
    fn colours_are_read_in_hexadecimal_and_in_oklch() {
        assert_eq!(parse_color("#fff").map(bytes), Some([255, 255, 255, 255]));
        assert_eq!(parse_color("#0008").map(bytes), Some([0, 0, 0, 136]));
        assert_eq!(parse_color("#2e3440").map(bytes), Some([46, 52, 64, 255]));
        assert_eq!(
            parse_color(" #2E344080 ").map(bytes),
            Some([46, 52, 64, 128])
        );
        assert_eq!(
            parse_color("oklch(1 0 0 / 0.5)").map(bytes),
            Some([255, 255, 255, 128])
        );
        for text in [
            "",
            "#",
            "#12",
            "#12345",
            "#ggg",
            "red",
            "rgb(0 0 0)",
            "#ffé",
            "oklch(NaN 0 0)",
            "oklch(0.5 0 0 / NaN)",
        ] {
            assert_eq!(parse_color(text), None, "{text:?}");
        }
    }

    #[test]
    fn a_theme_names_the_colours_fndn_has() {
        let names = color_names();
        for name in ["canvas", "ink", "ink-2", "accent", "line"] {
            assert!(names.iter().any(|known| known == name), "{name}");
        }
        assert!(names.iter().all(|name| !name.starts_with('$')));

        let written = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
            pairs
                .iter()
                .map(|(name, text)| (name.to_string(), text.to_string()))
                .collect()
        };
        let colors =
            read_colors(&written(&[("canvas", "#2e3440"), ("accent", "#88c0d0")])).expect("read");
        assert_eq!(colors.len(), 2);
        let unknown = read_colors(&written(&[("background", "#000")])).expect_err("unknown");
        assert!(
            unknown.contains("\"background\"") && unknown.contains("canvas"),
            "{unknown}"
        );
        let unreadable = read_colors(&written(&[("canvas", "black")])).expect_err("unreadable");
        assert!(unreadable.contains("not a colour"), "{unreadable}");
    }
}
