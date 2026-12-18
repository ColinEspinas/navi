//! What the window's own background is made of, as the window's layout asks
//! in its `look`: the canvas colour, or what is behind the window, blurred,
//! where the system can show it.
//!
//! - Windows 11 (22H2 and later) puts its Mica material behind the window:
//!   the wallpaper, blurred and tinted light or dark as the browser is. The
//!   shell's canvas, around the pages, is laid over it see-through.
//! - macOS blurs what is behind the window.
//! - Elsewhere, and on Windows before 22H2, the window stays solid: a
//!   layout's `blur` is the canvas colour there.
//!
//! The pages stay opaque. The shell rounds a site's page by drawing its
//! corners over it in the canvas colour; over a blurred background the
//! engine rounds the page itself, and the corners are see-through as the
//! canvas around them is.

use browser_core::layouts::Material;
use fndn::{ActiveTheme as _, Mode};
use gpui::{App, Global, Rgba, Window, WindowId};
use std::collections::HashMap;

/// How much of the canvas colour is laid over the blurred background: some
/// of the theme's colour stays, the rest is what is behind the window.
const TINT: f32 = 0.5;

/// What each window's background is made of, and the page backdrop asked
/// for last.
#[derive(Default)]
struct Materials {
    /// The windows' backgrounds are blurred.
    blurred: bool,
    /// What each window was given, by its id.
    given: HashMap<WindowId, Given>,
    /// The colour last asked for where pages have not drawn yet.
    backdrop: Option<[u8; 3]>,
}

impl Global for Materials {}

/// What a window's background was given.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Given {
    blurred: bool,
    dark: bool,
}

/// Brings the background of `window` in line with `material`, the one its
/// layout asks for, and with the browser's light or dark. Called as the
/// window is drawn: it acts only when something changed.
pub fn follow(material: Option<Material>, window: &mut Window, cx: &mut App) {
    let wanted = Given {
        blurred: material == Some(Material::Blur),
        dark: cx.theme().mode() == Mode::Dark,
    };
    let id = window.window_handle().window_id();
    if cx.default_global::<Materials>().given.get(&id) == Some(&wanted) {
        return;
    }
    let blurred = platform::give(window, wanted.blurred, wanted.dark);
    let open: Vec<WindowId> = cx
        .windows()
        .iter()
        .map(|window| window.window_id())
        .collect();
    let materials = cx.global_mut::<Materials>();
    materials.given.insert(id, wanted);
    materials.given.retain(|id, _| open.contains(id));
    if materials.blurred != blurred {
        materials.blurred = blurred;
        let backdrop = materials.backdrop;
        show_backdrop(blurred, backdrop);
        window.refresh();
    }
}

/// Whether the window's background is blurred: the system shows it.
pub fn blurred(cx: &App) -> bool {
    cx.try_global::<Materials>()
        .is_some_and(|materials| materials.blurred)
}

/// The colour of the window's own background, around the pages: the
/// canvas, see-through when the background is blurred.
pub fn canvas(cx: &App) -> Rgba {
    let canvas = cx.theme().colors().canvas;
    if blurred(cx) {
        Rgba {
            a: canvas.a * TINT,
            ..canvas
        }
    } else {
        canvas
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
                // where the material is to show.
                let frame = if blurred { -1 } else { 0 };
                let margins = MARGINS {
                    cxLeftWidth: frame,
                    cxRightWidth: frame,
                    cyTopHeight: frame,
                    cyBottomHeight: frame,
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
