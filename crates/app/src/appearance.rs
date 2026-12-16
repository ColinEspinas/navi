//! Making the browser look as its settings ask.
//!
//! The settings choose for the shell and for the pages alike: a site that
//! has a dark version shows it when the browser is dark.

use crate::system;
use browser_core::settings::{Appearance, Motion, Settings};
use engine::{ColorScheme, PageLook};
use fndn::{ActiveTheme as _, Mode, Theme};
use gpui::{App, WindowAppearance};

/// Brings the theme in line with `settings`, given how the system looks:
/// light or dark, and how much moves.
pub fn apply(settings: &Settings, system_appearance: WindowAppearance, cx: &mut App) {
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
