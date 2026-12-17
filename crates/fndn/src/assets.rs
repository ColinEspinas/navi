//! The files the design system brings: its icons and its font.

use crate::tokens;
use gpui::{App, AssetSource, SharedString};
use std::borrow::Cow;

/// Inter, the system's typeface (SIL Open Font License, see `assets/fonts`).
const INTER: &[u8] = include_bytes!("../assets/fonts/InterVariable.ttf");

/// Serves the system's icons to GPUI. An application with assets of its own
/// asks this source for the paths under `fndn/`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(crate::icon::svg_file(path).map(Cow::Borrowed))
    }

    fn list(&self, _path: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

/// The names a platform may give the family of the Inter variable font.
/// DirectWrite splits it by optical size and calls the text sizes
/// "Inter Variable Text".
const INTER_FAMILIES: [&str; 2] = [tokens::FONT_SANS, "Inter Variable Text"];

/// What GPUI resolves to the platform's own interface font.
const PLATFORM_FONT: &str = ".SystemUIFont";

/// The monospaced families keys are set in, the first one installed: fndn's
/// own, then the systems' own, as fndn's stack falls back to them. None is
/// shipped: a few keys do not earn a font of their own in the download.
const MONO_FAMILIES: [&str; 7] = [
    "JetBrains Mono",
    "Cascadia Mono",
    "Consolas",
    "SF Mono",
    "Menlo",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

/// The families text is set in.
pub(crate) struct Families {
    pub sans: SharedString,
    pub mono: SharedString,
}

/// Loads fndn's typeface and returns the families to set text in.
///
/// Without the font the text falls back to the platform's own, which is
/// usable: a failure here does not stop the application. Without a
/// monospaced family, keys are set as the rest.
pub(crate) fn register_fonts(cx: &App) -> Families {
    if let Err(error) = cx.text_system().add_fonts(vec![Cow::Borrowed(INTER)]) {
        log::warn!("the Inter font could not be loaded: {error:#}");
    }
    let known = cx.text_system().all_font_names();
    let family = INTER_FAMILIES
        .into_iter()
        .find(|family| known.iter().any(|name| name == family));
    if family.is_none() {
        log::warn!("the Inter font is not among the fonts loaded: using the platform's font");
    }
    let sans: SharedString = family.unwrap_or(PLATFORM_FONT).into();
    let mono = MONO_FAMILIES
        .into_iter()
        .find(|family| known.iter().any(|name| name == family))
        .map_or_else(|| sans.clone(), SharedString::from);
    Families { sans, mono }
}
