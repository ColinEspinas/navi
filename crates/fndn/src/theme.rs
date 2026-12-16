//! Which mode the application is in, and the colors and shadows that go with it.

use crate::tokens::{self, Palette, ShadowLayer, Shadows};
use gpui::{App, BoxShadow, Global, SharedString, WindowAppearance, point, px};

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
    reduced_motion: bool,
}

impl Global for Theme {}

impl Theme {
    pub(crate) fn new(mode: Mode, font_family: SharedString) -> Self {
        Self {
            mode,
            font_family,
            reduced_motion: false,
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

    /// The family every text is set in: the system's typeface under the name
    /// this platform knows it by.
    pub fn font_family(&self) -> SharedString {
        self.font_family.clone()
    }

    pub fn colors(&self) -> &'static Palette {
        match self.mode {
            Mode::Light => &tokens::LIGHT,
            Mode::Dark => &tokens::DARK,
        }
    }

    pub fn shadows(&self) -> &'static Shadows {
        match self.mode {
            Mode::Light => &tokens::LIGHT_SHADOWS,
            Mode::Dark => &tokens::DARK_SHADOWS,
        }
    }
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
        .map(|layer| BoxShadow {
            color: layer.color.into(),
            offset: point(px(layer.x), px(layer.y)),
            blur_radius: px(layer.blur),
            spread_radius: px(layer.spread),
            inset: false,
        })
        .collect()
}
