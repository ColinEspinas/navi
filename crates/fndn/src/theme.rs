//! Which mode the application is in, and the colors and shadows that go with it.

use crate::tokens::{self, Palette, ShadowLayer, Shadows};
use gpui::{App, BoxShadow, Global, Hsla, Rgba, SharedString, WindowAppearance, point, px};
use std::{
    cell::Cell,
    sync::{Mutex, PoisonError},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

impl From<WindowAppearance> for Mode {
    fn from(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Light | WindowAppearance::VibrantLight => Mode::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Mode::Dark,
        }
    }
}

/// The theme of the running application. Read it with [`ActiveTheme::theme`].
#[derive(Clone, Debug)]
pub struct Theme {
    mode: Mode,
    font_family: SharedString,
    /// The system's typeface, which a family set in its place gives way to
    /// again.
    system_family: SharedString,
    mono_family: SharedString,
    reduced_motion: bool,
    light: Colors,
    dark: Colors,
    /// The palette of the part of the window being drawn, when it has one
    /// of its own: see [`toned`](crate::toned()).
    tone: Cell<Option<&'static Palette>>,
}

/// The colors of one mode, and the shadows that take theirs from them.
#[derive(Clone, Copy, Debug)]
struct Colors {
    palette: &'static Palette,
    shadows: &'static Shadows,
}

impl Colors {
    fn of(mode: Mode) -> Self {
        match mode {
            Mode::Light => Self {
                palette: &tokens::LIGHT,
                shadows: &tokens::LIGHT_SHADOWS,
            },
            Mode::Dark => Self {
                palette: &tokens::DARK,
                shadows: &tokens::DARK_SHADOWS,
            },
        }
    }
}

impl Global for Theme {}

impl Theme {
    pub(crate) fn new(mode: Mode, font_family: SharedString, mono_family: SharedString) -> Self {
        Self {
            mode,
            system_family: font_family.clone(),
            font_family,
            mono_family,
            reduced_motion: false,
            light: Colors::of(Mode::Light),
            dark: Colors::of(Mode::Dark),
            tone: Cell::new(None),
        }
    }

    /// Gives the application the colors of a theme in place of fndn's
    /// own, each by its name in the spec, as `ink-2`, for the light mode
    /// and the dark one, and redraws its windows. A color the theme does
    /// not give stays fndn's, as do all of a mode it gives none of: no
    /// colors at all is fndn's own look. A name the spec does not have is
    /// passed over.
    pub fn set_colors(light: &[(String, Rgba)], dark: &[(String, Rgba)], cx: &mut App) {
        let (light, dark) = (themed(Mode::Light, light), themed(Mode::Dark, dark));
        let theme = cx.theme();
        if std::ptr::eq(theme.light.palette, light.palette)
            && std::ptr::eq(theme.dark.palette, dark.palette)
        {
            return;
        }
        let theme = cx.global_mut::<Theme>();
        theme.light = light;
        theme.dark = dark;
        cx.refresh_windows();
    }

    /// The colors of `mode`, whichever mode the application is in: to
    /// show what the other would look like.
    pub fn palette(&self, mode: Mode) -> &'static Palette {
        self.of(mode).palette
    }

    fn of(&self, mode: Mode) -> Colors {
        match mode {
            Mode::Light => self.light,
            Mode::Dark => self.dark,
        }
    }

    /// Says whether the user asked their system for less motion. Then travel
    /// is dropped everywhere and fades stay: see [`motion`](crate::motion).
    pub fn set_reduced_motion(reduced: bool, cx: &mut App) {
        if cx.theme().reduced_motion != reduced {
            cx.global_mut::<Theme>().reduced_motion = reduced;
            cx.refresh_windows();
        }
    }

    pub fn reduced_motion(&self) -> bool {
        self.reduced_motion
    }

    /// Changes the mode of the application and redraws its windows.
    pub fn set_mode(mode: Mode, cx: &mut App) {
        if cx.theme().mode != mode {
            cx.global_mut::<Theme>().mode = mode;
            cx.refresh_windows();
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// Sets every text in `family` in place of the system's typeface, or
    /// in that typeface again with `None`, and redraws the windows. A
    /// family the system does not have is passed over.
    pub fn set_font_family(family: Option<&str>, cx: &mut App) {
        let installed = family.filter(|family| {
            cx.text_system()
                .all_font_names()
                .iter()
                .any(|name| name == family)
        });
        let theme = cx.theme();
        let family = match installed {
            Some(family) => SharedString::from(family.to_string()),
            None => theme.system_family.clone(),
        };
        if theme.font_family != family {
            cx.global_mut::<Theme>().font_family = family;
            cx.refresh_windows();
        }
    }

    /// The family every text is set in: the system's typeface under the name
    /// this platform knows it by.
    pub fn font_family(&self) -> SharedString {
        self.font_family.clone()
    }

    /// The family keys and code are set in: a monospaced one, or the
    /// family of the rest where the system has none.
    pub fn mono_family(&self) -> SharedString {
        self.mono_family.clone()
    }

    pub fn colors(&self) -> &'static Palette {
        self.tone
            .get()
            .unwrap_or_else(|| self.of(self.mode).palette)
    }

    /// Has `palette` given as the theme's colors from now on, or the
    /// theme's own with none, and says which was before: for
    /// [`toned`](crate::toned()), which puts it back.
    pub(crate) fn tone(&self, palette: Option<&'static Palette>) -> Option<&'static Palette> {
        self.tone.replace(palette)
    }

    pub fn shadows(&self) -> &'static Shadows {
        self.of(self.mode).shadows
    }
}

/// The colors of `mode` with `changes` made to fndn's.
///
/// Every view reads its colors as fndn's own, for as long as it likes: a
/// palette made for a theme is kept for the life of the application, as
/// fndn's are. Each is made once: a theme taken again, or given to more
/// than one window, finds the one made the first time. Only a theme changed
/// while the browser runs, color by color, makes more of them, and each is
/// a few hundred bytes.
fn themed(mode: Mode, changes: &[(String, Rgba)]) -> Colors {
    /// A palette made for a theme, and what it was made of.
    struct Made {
        mode: Mode,
        changes: Vec<(String, [u32; 4])>,
        colors: Colors,
    }
    static MADE: Mutex<Vec<Made>> = Mutex::new(Vec::new());

    let fndn = Colors::of(mode);
    if changes.is_empty() {
        return fndn;
    }
    // Colors are numbers that need not equal themselves: they are compared
    // by their bits.
    let key: Vec<(String, [u32; 4])> = changes
        .iter()
        .map(|(name, color)| {
            let bits = [color.r, color.g, color.b, color.a].map(f32::to_bits);
            (name.clone(), bits)
        })
        .collect();
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(had) = made
        .iter()
        .find(|had| had.mode == mode && had.changes == key)
    {
        return had.colors;
    }
    let mut palette = fndn.palette.clone();
    for (name, color) in changes {
        if let Some(slot) = palette.color_mut(name) {
            *slot = *color;
        }
    }
    let palette: &'static Palette = Box::leak(Box::new(palette));
    let shadows = fndn.shadows.map(|layers| {
        if layers.iter().all(|layer| layer.token.is_none()) {
            return layers;
        }
        let layers: Vec<ShadowLayer> = layers
            .iter()
            .map(|layer| ShadowLayer {
                color: layer
                    .token
                    .and_then(|token| palette.color(token))
                    .unwrap_or(layer.color),
                ..*layer
            })
            .collect();
        Box::leak(layers.into_boxed_slice())
    });
    let colors = Colors {
        palette,
        shadows: Box::leak(Box::new(shadows)),
    };
    made.push(Made {
        mode,
        changes: key,
        colors,
    });
    colors
}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// An elevation of the theme as shadows, for [`Elevated::elevated`](crate::Elevated::elevated).
pub fn elevation(layers: &[ShadowLayer]) -> Vec<BoxShadow> {
    layers
        .iter()
        .map(|layer| css_shadow(layer.color, layer.x, layer.y, layer.blur, layer.spread))
        .collect()
}

/// A shadow as CSS writes it, with its blur in CSS's terms.
///
/// CSS's blur radius is twice the deviation of the Gaussian it blurs by,
/// while GPUI takes `blur_radius` as that deviation itself: given CSS's
/// number, a shadow would spread twice as far and look twice as heavy as
/// fndn draws it. Every shadow taken from fndn goes through here.
pub fn css_shadow(color: impl Into<Hsla>, x: f32, y: f32, blur: f32, spread: f32) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(x), px(y)),
        blur_radius: px(blur / 2.),
        spread_radius: px(spread),
        inset: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn color(r: f32, g: f32, b: f32) -> Rgba {
        Rgba { r, g, b, a: 1. }
    }

    #[test]
    fn a_theme_changes_the_colors_it_names_and_the_rings_drawn_in_them() {
        let line = color(0.9, 0.1, 0.1);
        let canvas = color(0.1, 0.2, 0.3);
        let changes = [
            ("line".to_string(), line),
            ("canvas".to_string(), canvas),
            ("no-such-color".to_string(), canvas),
        ];
        let themed = themed(Mode::Light, &changes);
        assert_eq!(themed.palette.line, line);
        assert_eq!(themed.palette.canvas, canvas);
        assert_eq!(themed.palette.ink, tokens::LIGHT.ink);
        // The ring of a card is drawn in the line color, its shadows not.
        let card = themed.shadows.card;
        assert_eq!(card[0].token, Some("line"));
        assert_eq!(card[0].color, line);
        assert_eq!(card[1].color, tokens::LIGHT_SHADOWS.card[1].color);
    }

    #[test]
    fn a_theme_is_made_once_and_none_is_fndn_s_own() {
        let changes = [("accent".to_string(), color(0.5, 0.4, 0.3))];
        let first = themed(Mode::Dark, &changes);
        let again = themed(Mode::Dark, &changes);
        assert!(std::ptr::eq(first.palette, again.palette));
        assert!(std::ptr::eq(first.shadows, again.shadows));
        let light = themed(Mode::Light, &changes);
        assert!(!std::ptr::eq(first.palette, light.palette));
        assert!(std::ptr::eq(themed(Mode::Dark, &[]).palette, &tokens::DARK));
    }
}
