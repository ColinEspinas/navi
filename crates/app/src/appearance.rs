//! Making the browser look as its settings ask.
//!
//! The settings choose for the shell and for the pages alike: a site that
//! has a dark version shows it when the browser is dark.

use crate::system;
use browser_core::{
    layouts::Look,
    settings::{Appearance, Motion, Settings},
    themes::{self, Theme as ModTheme},
};
use engine::{ColorScheme, PageLook};
use fndn::{ActiveTheme as _, Mode, Theme};
use gpui::{App, Rgba, WindowAppearance};
use std::sync::Arc;

/// Brings the theme in line with `settings`, given how the system looks:
/// light or dark, how much moves, and the colours of the theme they
/// choose among `themes`, those the mods give.
pub fn apply(
    settings: &Settings,
    themes: &[Arc<ModTheme>],
    look: &Look,
    system_appearance: WindowAppearance,
    cx: &mut App,
) {
    apply_colors(settings, themes, look, cx);
    // The typeface of the window's layout, where the system has it.
    Theme::set_font_family(look.font.as_deref(), cx);
    let mode = match settings.appearance {
        Appearance::System => Mode::from(system_appearance),
        Appearance::Light => Mode::Light,
        Appearance::Dark => Mode::Dark,
    };
    Theme::set_mode(mode, cx);
    let reduced = match settings.motion {
        Motion::System => system::prefers_reduced_motion(),
        Motion::Full => false,
        Motion::Reduced => true,
    };
    Theme::set_reduced_motion(reduced, cx);
    cx.refresh_windows();
}

/// Gives the browser the colours of the theme `settings` choose among
/// `themes`, or else the one the window's layout names in its `look`, or
/// its own if neither does, or names one no mod gives.
pub fn apply_colors(settings: &Settings, themes: &[Arc<ModTheme>], look: &Look, cx: &mut App) {
    let chosen = settings
        .theme
        .as_deref()
        .or(look.theme.as_deref())
        .and_then(|name| themes.iter().find(|theme| theme.name == name));
    let colors = |colors: Option<&themes::Colors>| -> Vec<(String, Rgba)> {
        colors
            .into_iter()
            .flatten()
            .map(|(name, color)| {
                let rgba = Rgba {
                    r: color.red,
                    g: color.green,
                    b: color.blue,
                    a: color.alpha,
                };
                (name.clone(), rgba)
            })
            .collect()
    };
    Theme::set_colors(
        &colors(chosen.map(|theme| &theme.light)),
        &colors(chosen.map(|theme| &theme.dark)),
        cx,
    );
}

/// How the pages look where they have not decided for themselves, once
/// [`apply`] has run: as the shell around them.
pub fn page_look(settings: &Settings, cx: &App) -> PageLook {
    PageLook {
        scheme: match settings.appearance {
            Appearance::System => ColorScheme::System,
            Appearance::Light => ColorScheme::Light,
            Appearance::Dark => ColorScheme::Dark,
        },
        background: empty_page_color(cx),
    }
}

/// The colour of a page that has drawn nothing yet, as red, green and blue.
pub fn empty_page_color(cx: &App) -> [u8; 3] {
    let page = cx.theme().colors().page;
    [page.r, page.g, page.b].map(|channel| (channel * 255.).round() as u8)
}
