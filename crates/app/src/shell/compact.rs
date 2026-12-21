//! The sidebar, or the bar at the top, kept out of the way until the
//! pointer reaches its edge of the window, as Zen's compact mode and Arc's
//! hidden sidebar have it.
//!
//! A layout says so with `autohide` (see [`browser_core::layouts`]): the
//! shipped ones offer it as an option. The page then has the room of what
//! hides. A strip along that edge of the window, where the page leaves the
//! shell its gutter, brings it: it slides in over the page, which stays as
//! it is, and the page leaves the pointer to it where it lies (see
//! [`Over::Revealed`]). It goes again a moment after the pointer left it and
//! the edge, unless something of it is still in use: a menu, the command
//! bar its address opened, a panel, a dialog, a drag.
//!
//! The command that folds the sidebar shows and hides it at once, without
//! motion: the keys asked. Shown so, it stays until they hide it again. Hid
//! while the pointer is at the edge, it waits for the pointer to leave the
//! edge before the edge brings it again.
//!
//! It comes as fndn has a region travel, on the strong ease-out; under
//! reduced motion it fades in place.

use super::{GUTTER, Shell};
use crate::{pages::Over, window_controls};
use browser_core::{layouts::Hidden, settings::Side};
use fndn::{
    ActiveTheme as _, Elevated as _, elevation,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    AnyElement, Bounds, Context, DispatchPhase, InteractiveElement as _, IntoElement,
    MouseMoveEvent, ParentElement as _, Pixels, StatefulInteractiveElement as _, Styled as _, Task,
    Window, canvas, div, prelude::FluentBuilder as _, px,
};
use std::time::Duration;

/// How long it stays once nothing keeps it: the pointer may have left it
/// by a little, and come back.
const LINGER: Duration = Duration::from_millis(300);
/// The corners of the sidebar while it lies over the page.
const RADIUS: f32 = tokens::RADIUS_CARD;
/// How tall the strip along the top is that brings the bar. A window not
/// maximized has its edge for resizing along its top, as tall as a gutter:
/// the strip reaches past it.
const TOP_EDGE: f32 = 12.;
/// How far past its own width it is drawn while away: its shadow too is out
/// of sight.
const SHADOW_ROOM: f32 = 32.;

/// What hides, as the window keeps it from one moment to the next.
#[derive(Default)]
pub(super) struct Compact {
    /// It is shown.
    shown: bool,
    /// The last change was the keys': it was at once.
    at_once: bool,
    /// The keys showed it: it stays until they hide it.
    by_keys: bool,
    /// The pointer is on the strip along the edge.
    at_edge: bool,
    /// The pointer is over it.
    over: bool,
    /// Hidden by the keys while the pointer was at the edge: the edge
    /// brings it again once the pointer has left it.
    dismissed: bool,
    /// Hides it once it has lingered.
    leaving: Option<Task<()>>,
}

impl Compact {
    /// Whether what hides is shown now.
    pub(super) fn is_shown(&self) -> bool {
        self.shown
    }
}

/// Where what hides goes when it comes.
pub(super) enum Place {
    /// The sidebar, on this side, from `top` down to the window's foot
    /// but a gutter, this wide.
    Sidebar { side: Side, top: f32, width: f32 },
    /// The bar at the top, this tall.
    Top { height: f32 },
}

impl Compact {
    /// Whether it is wanted now: `in_use` says that something of it is
    /// used, a menu or a drag, which keeps it but does not bring it.
    fn wanted(&self, in_use: bool) -> bool {
        self.by_keys || (self.at_edge && !self.dismissed) || self.over || (self.shown && in_use)
    }
}

impl Shell {
    /// How tall the strip is that brings the bar at the top, which the page
    /// starts under: room enough for a Mac's own buttons where they are
    /// drawn.
    pub(super) fn top_edge(window: &Window) -> f32 {
        if window_controls::leading_room(window) > 0. {
            window_controls::LIGHTS_STRIP
        } else {
            TOP_EDGE
        }
    }

    /// The keys show it, or hide it: `false` when nothing hides in the
    /// layout, and the command is the sidebar's own.
    pub(super) fn toggle_hidden(&mut self, hidden: bool) -> bool {
        if !hidden {
            return false;
        }
        let compact = &mut self.compact;
        compact.at_once = true;
        compact.leaving = None;
        if compact.shown {
            compact.shown = false;
            compact.by_keys = false;
            compact.over = false;
            compact.dismissed = compact.at_edge;
        } else {
            compact.shown = true;
            compact.by_keys = true;
        }
        true
    }

    /// Follows what keeps it: called as the window is drawn, and when the
    /// pointer comes or goes.
    pub(super) fn follow_hidden(&mut self, in_use: bool, cx: &mut Context<Self>) {
        let compact = &mut self.compact;
        if compact.wanted(in_use) {
            compact.leaving = None;
            if !compact.shown {
                compact.shown = true;
                compact.at_once = false;
                cx.notify();
            }
            return;
        }
        if !compact.shown || compact.leaving.is_some() {
            return;
        }
        compact.leaving = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(LINGER).await;
            let _ = shell.update(cx, |shell, cx| {
                shell.compact.leaving = None;
                let in_use = shell.hidden_in_use(cx);
                if !shell.compact.wanted(in_use) {
                    shell.compact.shown = false;
                    shell.compact.at_once = false;
                }
                cx.notify();
            });
        }));
    }

    /// Nothing hides in the window's layout any more: it starts afresh.
    pub(super) fn forget_hidden(&mut self) {
        if self.compact.shown || self.compact.by_keys {
            self.compact = Compact::default();
            self.pages.set_overlay(Over::Revealed, None, 1.);
        }
    }

    /// Whether something of what hides is in use: it stays while it is.
    pub(super) fn hidden_in_use(&self, cx: &gpui::App) -> bool {
        self.menu.is_some()
            || self.bar.is_some()
            || self.downloads_open
            || self.blocking_panel.is_some()
            || self.carrying
            || self.sidebar_resizing
            || cx.has_active_drag()
            || self.links_over.is_some()
            || self.spaces.is_open()
            || self.folders.is_open()
            || self.importing.is_open()
            || self.layout_views.overlay.is_some()
            // The keys are among its rows, or its tabs and buttons.
            || self.sidebar_keys.is_some()
            || self.controls_keys == Some(super::keyboard_areas::Controls::TopBar)
    }

    /// The strip along the edge that brings what hides.
    pub(super) fn hidden_edge(
        &mut self,
        hidden: Hidden,
        top: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let strip = div().id("compact-edge").absolute().on_hover(cx.listener(
            |shell, hovered: &bool, _, cx| {
                shell.compact.at_edge = *hovered;
                if !*hovered {
                    shell.compact.dismissed = false;
                }
                let in_use = shell.hidden_in_use(cx);
                shell.follow_hidden(in_use, cx);
            },
        ));
        match hidden {
            Hidden::Sidebar(side) => {
                strip
                    .top(px(top))
                    .bottom_0()
                    .w(px(GUTTER))
                    .map(|strip| match side {
                        Side::Left => strip.left_0(),
                        Side::Right => strip.right_0(),
                    })
            }
            Hidden::Top => strip
                .top_0()
                .left_0()
                .right_0()
                .h(px(Self::top_edge(window))),
        }
        .into_any_element()
    }

    /// What hides, drawn over the page while it is shown or on its way:
    /// nothing once it is away.
    pub(super) fn hidden_panel(
        &mut self,
        place: Place,
        content: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // On Windows a pointer that went onto a page, a window of its own,
        // or out of the window, is told by no move: the window knows it
        // lost the pointer, and is drawn again then. The pointer is no
        // longer on it nor at the edge, and it goes as it would have.
        if cfg!(windows)
            && !window.is_window_hovered()
            && (self.compact.over || self.compact.at_edge)
        {
            self.compact.over = false;
            self.compact.at_edge = false;
            self.compact.dismissed = false;
            let in_use = self.hidden_in_use(cx);
            self.follow_hidden(in_use, cx);
        }
        let target = if self.compact.shown { 1. } else { 0. };
        let at_once = self.compact.at_once;
        let slide = motion::follow(
            "compact-slide",
            target,
            Timing::MOVE.unless(at_once),
            window,
            cx,
        );
        let fade = motion::follow(
            "compact-fade",
            target,
            Timing::BASE.unless(at_once),
            window,
            cx,
        );
        let reduced = cx.theme().reduced_motion();
        let present = if reduced { fade } else { slide };
        if present <= 0. {
            self.pages.set_overlay(Over::Revealed, None, 1.);
            return None;
        }
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let shell = cx.weak_entity();
        // The page leaves the pointer to it where it lies, wherever it is
        // on its way. Whether the pointer is over it is told by where the
        // pointer is: what it holds has hitboxes of its own that keep
        // GPUI's hover from the panel.
        let on_bounds =
            move |bounds: Bounds<Pixels>, radius: f32, window: &mut Window, cx: &mut gpui::App| {
                let scale = window.scale_factor();
                let _ = shell.update(cx, |shell: &mut Shell, _| {
                    let overlay = shell.compact.shown.then_some((bounds, px(radius)));
                    shell.pages.set_overlay(Over::Revealed, overlay, scale);
                });
                let shell = shell.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let over = bounds.contains(&event.position);
                    let _ = shell.update(cx, |shell: &mut Shell, cx| {
                        if shell.compact.over != over {
                            shell.compact.over = over;
                            let in_use = shell.hidden_in_use(cx);
                            shell.follow_hidden(in_use, cx);
                        }
                    });
                });
            };
        let opacity = if reduced { fade } else { 1. };
        let panel = match place {
            Place::Sidebar { side, top, width } => {
                let away = if reduced {
                    0.
                } else {
                    (width + GUTTER + SHADOW_ROOM) * (1. - slide)
                };
                div()
                    .id("compact-sidebar")
                    .absolute()
                    .top(px(top))
                    .bottom(px(GUTTER))
                    .w(px(width))
                    .map(|panel| match side {
                        Side::Left => panel.left(px(GUTTER - away)),
                        Side::Right => panel.right(px(GUTTER - away)),
                    })
                    .opacity(opacity)
                    .rounded(px(RADIUS))
                    .bg(colors.canvas)
                    .occlude()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| on_bounds(bounds, RADIUS, window, cx),
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(
                        div()
                            .size_full()
                            .rounded(px(RADIUS))
                            .overflow_hidden()
                            .child(content),
                    )
                    // The rings of its edge go over what it holds.
                    .elevated(px(RADIUS), elevation(shadows.overlay))
            }
            Place::Top { height } => {
                let away = if reduced {
                    0.
                } else {
                    (height + SHADOW_ROOM) * (1. - slide)
                };
                div()
                    .id("compact-top")
                    .absolute()
                    .top(px(-away))
                    .left_0()
                    .right_0()
                    .h(px(height))
                    .opacity(opacity)
                    .bg(colors.canvas)
                    .occlude()
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, cx| on_bounds(bounds, 0., window, cx),
                        )
                        .absolute()
                        .size_full(),
                    )
                    .child(content)
                    .elevated(px(0.), elevation(shadows.raised))
            }
        };
        Some(panel.into_any_element())
    }
}
