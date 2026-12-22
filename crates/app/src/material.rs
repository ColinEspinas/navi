//! What the window's own background is made of, as the user's settings ask,
//! or its layout in its `look`: the canvas colour, or what is behind the
//! window, blurred, where the system can show it.
//!
//! - Windows 11 (22H2 and later) puts its Mica material behind the window:
//!   the wallpaper, blurred and tinted light or dark as the browser is. The
//!   shell's canvas, around the pages, is laid over it see-through.
//! - macOS blurs what is behind the window. The blur is the toolkit's, bare:
//!   the system's own sidebar material is nearly opaque when light (over
//!   black it is #d3d3d2, over white #e8e7e6, measured on macOS 27), and
//!   leaves nothing for a tint to choose.
//! - Elsewhere, and on Windows before 22H2, the window stays solid.
//!
//! Only the window's frame is see-through: the pages, the shell's own among
//! them, and what opens over them stay opaque. So is the whole of a window
//! that is not the active one, as the systems' own are, and of every window
//! while the user asks the system for less transparency. The canvas fades
//! from one to the other: the blur stays under it in the first case.
//!
//! What is behind can be any colour, so the frame has colours of its own
//! ([`frame`]), made from the theme's: fills that let it through, and inks
//! strong enough to read over black and over white alike. See [`Glass`].
//!
//! The shell rounds a site's page by drawing its corners over it in the
//! canvas colour; over a blurred background the engine rounds the page
//! itself, and the corners are see-through as the canvas around them is.

use browser_core::settings::Tint;
use fndn::{
    ActiveTheme as _, Mode, Toned,
    motion::{self, Timing, faded, mix},
    tokens::Palette,
};
use gpui::{App, Global, IntoElement, Rgba, Window, WindowId};
use std::collections::HashMap;

/// The contrast text is to have with what is under it, and an icon: WCAG's
/// AA.
const TEXT_CONTRAST: f32 = 4.5;
const ICON_CONTRAST: f32 = 3.;

/// How many steps the frame's colours take from the theme's to the glass's.
/// Views keep palettes for good, so each made is kept: a few, not one for
/// each frame.
const STEPS: u8 = 8;

/// How much of the canvas colour is laid over what shows through.
fn coverage(tint: Tint) -> f32 {
    // Mica is tinted already, and never far from the window's own grey: as
    // much canvas over it as over a bare blur would leave nothing of it.
    if cfg!(windows) {
        match tint {
            Tint::Clear => 0.3,
            Tint::Balanced => 0.5,
            Tint::Subtle => 0.7,
        }
    } else {
        match tint {
            Tint::Clear => 0.7,
            Tint::Balanced => 0.8,
            Tint::Subtle => 0.9,
        }
    }
}

/// The darkest and the lightest the blurred background can be under the
/// canvas.
fn extremes(mode: Mode) -> [Rgba; 2] {
    let grey = |level: f32| Rgba {
        r: level,
        g: level,
        b: level,
        a: 1.,
    };
    if cfg!(windows) {
        // Mica keeps to the light or the dark it is told, whatever the
        // wallpaper. How far it strays is an estimate, on the safe side.
        match mode {
            Mode::Light => [grey(0.78), grey(1.)],
            Mode::Dark => [grey(0.), grey(0.35)],
        }
    } else {
        [grey(0.), grey(1.)]
    }
}

/// The colours of a frame that lets what is behind the window through.
#[derive(Clone, Copy, Debug)]
struct Glass {
    /// How much of the canvas colour covers it.
    coverage: f32,
    palette: &'static Palette,
    /// The fill of the current item of a list, which the rows' hover would
    /// not be told from.
    chosen: Rgba,
}

impl Glass {
    /// The glass of `solid`, the theme's palette in `mode`, under `tint`,
    /// `step` of [`STEPS`] of the way from the theme's colours.
    ///
    /// The canvas covers as much as the tint says, or more in a theme whose
    /// own ink would not read over it. The dimmer inks are then moved toward
    /// that ink by as little as makes them read, on the bare frame and on a
    /// row under the pointer, over the darkest background and the lightest.
    /// A theme is never asked for more contrast than its ink has when solid.
    fn of(solid: &Palette, mode: Mode, tint: Tint, step: u8) -> Self {
        let chosen = match mode {
            Mode::Light => faded(solid.surface, 0.62),
            Mode::Dark => faded(solid.ink, 0.11),
        };
        let hover = faded(solid.ink, 0.07);
        let grounds = |coverage: f32, fills: &[Rgba]| -> Vec<Rgba> {
            extremes(mode)
                .into_iter()
                .flat_map(|behind| {
                    let bare = over(faded(solid.canvas, coverage), behind);
                    fills
                        .iter()
                        .map(move |fill| over(*fill, bare))
                        .chain([bare])
                })
                .collect()
        };
        let wanted = TEXT_CONTRAST.min(contrast(solid.ink, solid.canvas));
        let from = (coverage(tint) * 100.).round() as u8;
        let coverage = (from..=100)
            .map(|hundredths| f32::from(hundredths) / 100.)
            .find(|coverage| reads(solid.ink, &grounds(*coverage, &[hover, chosen]), wanted))
            .unwrap_or(1.);
        let under = grounds(coverage, &[hover]);
        let strengthened = |ink: Rgba, wanted: f32| {
            (0..=100_u8)
                .map(|hundredths| mix(ink, solid.ink, f32::from(hundredths) / 100.))
                .find(|ink| reads(*ink, &under, wanted))
                .unwrap_or(solid.ink)
        };
        let amount = f32::from(step) / f32::from(STEPS);
        let mut palette = solid.clone();
        for (slot, glass) in [
            (&mut palette.ink_2, strengthened(solid.ink_2, wanted)),
            (&mut palette.ink_3, strengthened(solid.ink_3, ICON_CONTRAST)),
            (&mut palette.inset, faded(solid.ink, 0.05)),
            (&mut palette.hover, hover),
            (&mut palette.hover_2, faded(solid.ink, 0.1)),
            (&mut palette.line_soft, faded(solid.ink, 0.08)),
            (&mut palette.line, faded(solid.ink, 0.12)),
            (&mut palette.line_strong, faded(solid.ink, 0.18)),
        ] {
            *slot = mix(*slot, glass, amount);
        }
        Self {
            coverage,
            palette: Box::leak(Box::new(palette)),
            chosen: mix(solid.hover_2, chosen, amount),
        }
    }
}

/// Whether `ink` has the contrast `wanted` with each of `grounds`.
fn reads(ink: Rgba, grounds: &[Rgba], wanted: f32) -> bool {
    grounds
        .iter()
        .all(|ground| contrast(ink, *ground) >= wanted)
}

/// What shows of `top` laid over `under`, which is opaque.
fn over(top: Rgba, under: Rgba) -> Rgba {
    let through =
        |top_channel: f32, under_channel: f32| top_channel * top.a + under_channel * (1. - top.a);
    Rgba {
        r: through(top.r, under.r),
        g: through(top.g, under.g),
        b: through(top.b, under.b),
        a: 1.,
    }
}

/// The contrast of two opaque colours, from 1 to 21, as WCAG has it.
fn contrast(one: Rgba, other: Rgba) -> f32 {
    let luminance = |color: Rgba| {
        let linear = |channel: f32| {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
    };
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// What a [`Glass`] is made for: the theme's palette, which is kept for good
/// and told by where it is, the tint, and how far from solid it is.
type MadeFor = (*const Palette, Tint, u8);

/// What each window's background is made of, and the page backdrop asked
/// for last.
#[derive(Default)]
struct Materials {
    /// The windows' backgrounds are blurred. It is the same for all of them:
    /// they have the same settings and the same layout.
    blurred: bool,
    /// What each window was given, by its id.
    given: HashMap<WindowId, Given>,
    /// The colour last asked for where pages have not drawn yet.
    backdrop: Option<[u8; 3]>,
    /// Whether the system was asked for less transparency, when it was last
    /// asked.
    reduced: Option<bool>,
    /// The tint the glass had last: a window that turns solid keeps it on
    /// its way.
    tint: Tint,
    /// How see-through the canvas of the window being drawn is, from 0 to
    /// 1, and its colours when it is at all.
    shown: f32,
    glass: Option<Glass>,
    /// The glasses made so far.
    made: Vec<(MadeFor, Glass)>,
}

impl Global for Materials {}

/// What a window's background was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Given {
    blurred: bool,
    dark: bool,
    /// The window was the active one.
    active: bool,
}

/// Brings the background of `window` in line with `tint`, the one it is to
/// be translucent under, or solid with none, and with the browser's light or
/// dark. Called first as the window is drawn: what the other functions here
/// say is of that window.
pub fn follow(tint: Option<Tint>, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let active = window.is_window_active();
    let mode = cx.theme().mode();
    let materials = cx.default_global::<Materials>();
    let before = materials.given.get(&id).copied();
    // The user changes it in another program, and comes back.
    let came_back = active && before.is_some_and(|before| !before.active);
    if materials.reduced.is_none() || came_back {
        materials.reduced = Some(crate::system::prefers_reduced_transparency());
    }
    let reduced = materials.reduced == Some(true);
    let tint = tint.filter(|_| !reduced);
    if let Some(tint) = tint {
        materials.tint = tint;
    }
    let shown = motion::follow(
        "window-material",
        if tint.is_some() && active { 1. } else { 0. },
        Timing::BASE,
        window,
        cx,
    );
    let wanted = Given {
        // Until the canvas has covered it, the blur stays.
        blurred: tint.is_some() || shown > 0.,
        dark: mode == Mode::Dark,
        active,
    };
    let same =
        before.is_some_and(|before| (before.blurred, before.dark) == (wanted.blurred, wanted.dark));
    let blurred = if same {
        blurred(cx)
    } else {
        platform::give(window, wanted.blurred, wanted.dark)
    };
    let solid = cx.theme().palette(mode);
    let open: Vec<WindowId> = cx
        .windows()
        .iter()
        .map(|window| window.window_id())
        .collect();
    let materials = cx.global_mut::<Materials>();
    materials.given.insert(id, wanted);
    materials.given.retain(|id, _| open.contains(id));
    materials.shown = if blurred { shown } else { 0. };
    materials.glass = (materials.shown > 0.).then(|| {
        let step = (materials.shown * f32::from(STEPS)).ceil() as u8;
        let made_for = (std::ptr::from_ref(solid), materials.tint, step);
        let made = materials.made.iter().find(|(of, _)| *of == made_for);
        made.map(|(_, glass)| *glass).unwrap_or_else(|| {
            let glass = Glass::of(solid, mode, materials.tint, step);
            materials.made.push((made_for, glass));
            glass
        })
    });
    if materials.blurred != blurred {
        materials.blurred = blurred;
        let backdrop = materials.backdrop;
        show_backdrop(blurred, backdrop);
        window.refresh();
    }
}

/// Whether the window's background is blurred, under the canvas: the system
/// shows it.
pub fn blurred(cx: &App) -> bool {
    cx.try_global::<Materials>()
        .is_some_and(|materials| materials.blurred)
}

/// Whether the system was asked for less transparency: every window is
/// solid then.
pub fn reduced(cx: &App) -> bool {
    cx.try_global::<Materials>()
        .is_some_and(|materials| materials.reduced == Some(true))
}

fn glass(cx: &App) -> Option<Glass> {
    cx.try_global::<Materials>()?.glass
}

/// The colour of the window's own background, around the pages: the
/// canvas, see-through when the background is blurred.
pub fn canvas(cx: &App) -> Rgba {
    // The theme's, in the frame's colours too.
    let canvas = cx.theme().colors().canvas;
    match glass(cx) {
        Some(glass) => {
            let shown = cx.global::<Materials>().shown;
            faded(canvas, 1. - (1. - glass.coverage) * shown)
        }
        None => canvas,
    }
}

/// `child`, a part of the window's frame, in the colours that read on it
/// while it is see-through: what lies on [`canvas`] goes through here, but
/// for what is drawn over a page.
pub fn frame(child: impl IntoElement, cx: &App) -> Toned {
    fndn::toned(glass(cx).map(|glass| glass.palette), child)
}

/// The colours [`frame`] gives, for what a view reads of them itself as it
/// is drawn.
pub fn frame_colors(cx: &App) -> &'static Palette {
    glass(cx).map_or_else(|| cx.theme().colors(), |glass| glass.palette)
}

/// Whether the part of the window being drawn is in the colours of a
/// see-through [`frame`].
fn framed(cx: &App) -> Option<Glass> {
    glass(cx).filter(|glass| std::ptr::eq(glass.palette, cx.theme().colors()))
}

/// The fill of the current item of a list: the active tab's.
pub fn chosen(cx: &App) -> Rgba {
    framed(cx).map_or_else(|| cx.theme().colors().hover_2, |glass| glass.chosen)
}

/// The fill of a tile, `hovered` as much as the pointer is on it. On the
/// see-through frame it is a well in it: a solid tile would be a hole.
pub fn tile(hovered: f32, cx: &App) -> Rgba {
    let colors = cx.theme().colors();
    if framed(cx).is_some() {
        mix(colors.inset, colors.hover_2, hovered)
    } else {
        mix(colors.surface, colors.inset, hovered)
    }
}

/// Chooses what shows where the page has not drawn yet, such as the edge
/// it has just grown by: `color`, or, when the background is blurred, the
/// background, as everywhere around the page.
pub fn set_page_backdrop(color: [u8; 3], cx: &mut App) {
    let materials = cx.default_global::<Materials>();
    materials.backdrop = Some(color);
    show_backdrop(materials.blurred, Some(color));
}

fn show_backdrop(blurred: bool, color: Option<[u8; 3]>) {
    match (blurred, color) {
        (true, _) => crate::system::clear_page_backdrop(),
        (false, Some(color)) => crate::system::set_page_backdrop(color),
        (false, None) => {}
    }
}

#[cfg(windows)]
mod platform {
    use gpui::{Window, WindowBackgroundAppearance};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::{
        Win32::{
            Foundation::HWND,
            Graphics::Dwm::{
                DWMSBT_AUTO, DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE,
                DWMWA_USE_IMMERSIVE_DARK_MODE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
            },
            UI::Controls::MARGINS,
        },
        core::BOOL,
    };

    /// A height no window has, in the screen's own pixels.
    const TALLER_THAN_ANY: i32 = 32_000;

    /// Gives the window Mica behind it, or takes it away, and says whether
    /// it has it now. Mica is tinted as the window is light or dark, which
    /// the browser says rather than the system: its theme can be either.
    pub fn give(window: &Window, blurred: bool, dark: bool) -> bool {
        let Some(hwnd) = handle(window) else {
            return false;
        };
        let dark = BOOL::from(dark);
        // SAFETY: the window is alive while it is drawn, and each attribute
        // is given a 4-byte value as it takes.
        let told = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of::<BOOL>() as u32,
            )
        };
        if let Err(error) = told {
            log::warn!("the window could not be told it is dark or light: {error}");
        }
        let backdrop = if blurred {
            DWMSBT_MAINWINDOW
        } else {
            DWMSBT_AUTO
        };
        // SAFETY: as above. Before Windows 11 22H2 the attribute is not
        // known, and the call fails: the window stays solid.
        let given = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const backdrop).cast(),
                size_of_val(&backdrop) as u32,
            )
        };
        // The window's see-through background is drawn by the system with an
        // accent of its own, which would lie over the material: the window
        // takes the toolkit's Mica background instead, which has none.
        // Turning the accent off is what the opaque background does; the
        // window is left see-through all the same.
        if given.is_ok() && blurred {
            window.set_background_appearance(WindowBackgroundAppearance::Opaque);
            window.set_background_appearance(WindowBackgroundAppearance::MicaBackdrop);
        } else {
            window.set_background_appearance(WindowBackgroundAppearance::Transparent);
        }
        match given {
            Ok(()) => {
                // The material is drawn under the window's frame, which
                // covers the whole window while it is blurred: the window
                // draws its content over it, and leaves it see-through
                // where the material is to show. It is laid from the bottom
                // edge up: a frame that comes in from the top, or from all
                // sides, has the system's own buttons drawn in it, which
                // show through beside the ones the shell draws.
                let margins = MARGINS {
                    cyBottomHeight: if blurred { TALLER_THAN_ANY } else { 0 },
                    ..MARGINS::default()
                };
                // SAFETY: as above.
                if let Err(error) = unsafe { DwmExtendFrameIntoClientArea(hwnd, &margins) } {
                    log::warn!("the window's frame could not be laid under it: {error}");
                    return false;
                }
                blurred
            }
            Err(error) => {
                if blurred {
                    log::info!(
                        "the system has no backdrop material ({error}): the window stays solid"
                    );
                }
                false
            }
        }
    }

    fn handle(window: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as _)),
            _ => None,
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use gpui::{Window, WindowBackgroundAppearance};

    /// Blurs what is behind the window, or makes it opaque again, as the
    /// toolkit does. The pages are views of their own, opaque either way.
    pub fn give(window: &Window, blurred: bool, _dark: bool) -> bool {
        window.set_background_appearance(if blurred {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        });
        blurred
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use gpui::Window;

    /// Nothing is blurred here: the window stays solid.
    pub fn give(_window: &Window, _blurred: bool, _dark: bool) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fndn::tokens;

    /// Every ground text can lie on in the frame, over any wallpaper.
    fn grounds(glass: &Glass, mode: Mode) -> Vec<Rgba> {
        extremes(mode)
            .into_iter()
            .flat_map(|behind| {
                let bare = over(faded(glass.palette.canvas, glass.coverage), behind);
                [
                    bare,
                    over(glass.palette.inset, bare),
                    over(glass.palette.hover, bare),
                ]
            })
            .collect()
    }

    #[test]
    fn text_reads_over_any_wallpaper_under_every_tint() {
        for (mode, solid) in [(Mode::Light, &tokens::LIGHT), (Mode::Dark, &tokens::DARK)] {
            for tint in Tint::ALL {
                let glass = Glass::of(solid, mode, tint, STEPS);
                let grounds = grounds(&glass, mode);
                let palette = glass.palette;
                assert!(
                    reads(palette.ink, &grounds, TEXT_CONTRAST),
                    "{mode:?} {tint:?}"
                );
                assert!(
                    reads(palette.ink_2, &grounds, TEXT_CONTRAST),
                    "{mode:?} {tint:?}"
                );
                assert!(
                    reads(palette.ink_3, &grounds, ICON_CONTRAST),
                    "{mode:?} {tint:?}"
                );
                for behind in extremes(mode) {
                    let bare = over(faded(palette.canvas, glass.coverage), behind);
                    let chosen = over(glass.chosen, bare);
                    assert!(
                        reads(palette.ink, &[chosen], TEXT_CONTRAST),
                        "{mode:?} {tint:?}"
                    );
                }
                assert_eq!(glass.coverage, coverage(tint), "fndn's own needs no more");
            }
        }
    }

    #[test]
    fn a_theme_with_a_faint_ink_lets_less_through() {
        let mut faint = tokens::DARK.clone();
        faint.ink = Rgba {
            r: 0.55,
            g: 0.55,
            b: 0.55,
            a: 1.,
        };
        let glass = Glass::of(&faint, Mode::Dark, Tint::Clear, STEPS);
        assert!(glass.coverage > coverage(Tint::Clear));
        let wanted = TEXT_CONTRAST.min(contrast(faint.ink, faint.canvas));
        assert!(reads(
            glass.palette.ink_2,
            &grounds(&glass, Mode::Dark),
            wanted
        ));
    }

    #[test]
    fn the_first_step_from_solid_is_a_small_one() {
        let solid = &tokens::LIGHT;
        let none = Glass::of(solid, Mode::Light, Tint::Balanced, 0);
        assert_eq!(none.palette, solid);
        assert_eq!(none.chosen, solid.hover_2);
    }

    #[test]
    fn contrast_is_wcag_s() {
        let grey = |level: f32| Rgba {
            r: level,
            g: level,
            b: level,
            a: 1.,
        };
        assert!((contrast(grey(0.), grey(1.)) - 21.).abs() < 0.01);
        assert!((contrast(grey(1.), grey(1.)) - 1.).abs() < 0.01);
    }
}
