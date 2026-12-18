//! The keys going from control to control, as fndn has them.
//!
//! Tab and Shift+Tab go through the controls of one part of the window, in
//! the order they are drawn and around its ends: a page, a dialog, a
//! popover. What has the keys wears the focus ring while they came from the
//! keyboard, never after a press of the pointer (`:focus-visible`), and a
//! press of the pointer leaves the keys where they were. Enter or Space
//! press the button that has them.
//! A control the keys go to out of sight is scrolled into view by the area
//! around it: see [`keep_in_view`].
//!
//! The ring of a button, a switch or a checkbox is a line of the accent
//! 2px wide, 2px out of the control (`outline-2 outline-offset-2`); a row of
//! a list that clips wears it inside its edge, as fndn's tree rows do.

use crate::ActiveTheme as _;
use gpui::{
    App, Bounds, Div, ElementId, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    MouseButton, ParentElement as _, Pixels, Rgba, ScrollHandle, Stateful, Styled as _, Window,
    canvas, div, point, prelude::FluentBuilder as _, px,
};
use std::{cell::Cell, sync::Arc};

/// The ring: a line of the accent this wide, this far out of what has the
/// keys.
pub const RING_LINE: f32 = 2.;
pub const RING_OUT: f32 = 2.;

/// The place in the order of the keys of the control drawn as `id`, kept as
/// long as it is drawn. A control that cannot be used now, or that the
/// keys reach another way, is left out of the order: `reachable` false.
pub fn handle(id: &ElementId, reachable: bool, window: &mut Window, cx: &mut App) -> FocusHandle {
    let key = ElementId::NamedChild(Arc::new(id.clone()), "keys".into());
    window
        .use_keyed_state(key, cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
        .tab_stop(reachable)
}

/// Whether `handle` has the keys and they came from the keyboard: it then
/// wears the ring.
pub fn shows(handle: &FocusHandle, window: &Window) -> bool {
    handle.is_focused(window) && window.last_input_was_keyboard()
}

/// The ring round a control whose corners are `radius`, laid over it: put
/// it in the control, which must be positioned.
pub fn ring(radius: f32, accent: Rgba) -> Div {
    let out = px(-(RING_OUT + RING_LINE));
    div()
        .absolute()
        .top(out)
        .bottom(out)
        .left(out)
        .right(out)
        .rounded(px(radius + RING_OUT + RING_LINE))
        .border(px(RING_LINE))
        .border_color(accent)
        .child(noted())
}

/// The ring inside the edge of a row whose corners are `radius`, for a row
/// of a list that clips what reaches past it.
pub fn inset_ring(radius: f32, accent: Rgba) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .border(px(RING_LINE))
        .border_color(accent)
        .child(noted())
}

thread_local! {
    /// The keys went to a control from the keyboard, and the area that
    /// scrolls around it has not brought it into view yet.
    static REVEALING: Cell<bool> = const { Cell::new(false) };
    /// Where the control with the ring was last drawn, while it is to be
    /// brought into view.
    static RINGED_AT: Cell<Option<Bounds<Pixels>>> = const { Cell::new(None) };
}

/// How much room is left between a control brought into view and the edge
/// of the area it scrolls in.
const REVEAL_ROOM: f32 = 16.;

/// Notes where the control that wears the ring is drawn, for the area that
/// scrolls around it: put it in the ring, or in what draws a ring of its
/// own.
pub fn noted() -> impl IntoElement {
    canvas(
        |bounds, _, _| {
            if REVEALING.get() {
                RINGED_AT.set(Some(bounds));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// Has the area the next ring is drawn in scroll it into view, for keys
/// that moved the ring another way than Tab: arrows through a list.
pub fn reveal() {
    RINGED_AT.set(None);
    REVEALING.set(true);
}

/// Put last in an area that scrolls with `scroll`: when the keys went to a
/// control in it from the keyboard and it is out of view, the area scrolls
/// it into view, as a browser does with `:focus-visible`.
pub fn keep_in_view(scroll: &ScrollHandle) -> impl IntoElement {
    let scroll = scroll.clone();
    canvas(
        move |_, window, _| {
            let Some(shown) = RINGED_AT.get() else {
                return;
            };
            let view = scroll.bounds();
            // The control is in another area.
            if shown.right() < view.left() || shown.left() > view.right() {
                return;
            }
            RINGED_AT.set(None);
            REVEALING.set(false);
            let room = px(REVEAL_ROOM);
            let off = if shown.top() < view.top() {
                view.top() + room - shown.top()
            } else if shown.bottom() > view.bottom() {
                view.bottom() - room - shown.bottom()
            } else {
                return;
            };
            let offset = scroll.offset();
            let lowest = -scroll.max_offset().y;
            let y = (offset.y + off).clamp(lowest, px(0.));
            if y != offset.y {
                // Asked while drawing, a new drawing would be lost: the
                // next frame moves the page and draws it again.
                let scroll = scroll.clone();
                window.on_next_frame(move |window, _| {
                    scroll.set_offset(point(offset.x, y));
                    window.refresh();
                });
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
}

/// Makes `element`, which the pointer presses, a control the keys reach
/// with Tab, as `id`: Enter or Space press it, and it wears the ring inside
/// its edge, rounded by `radius`, as fndn's rows that open something do
/// (`focus-visible:-outline-offset-2`). A press of the pointer leaves the
/// keys where they were.
pub fn pressable(
    element: Stateful<Div>,
    id: &ElementId,
    radius: f32,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let keys = handle(id, true, window, cx);
    let shown = shows(&keys, window);
    let accent = cx.theme().colors().accent;
    element
        .relative()
        .track_focus(&keys)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .when(shown, |element| element.child(inset_ring(radius, accent)))
}

/// Which way a key goes through the controls: `Some(true)` for Tab,
/// `Some(false)` for Shift+Tab, `None` for any other key or chord.
pub fn tabbed(event: &KeyDownEvent) -> Option<bool> {
    let keystroke = &event.keystroke;
    let held = keystroke.modifiers;
    (keystroke.key == "tab" && !held.control && !held.alt && !held.platform && !held.function)
        .then_some(!held.shift)
}

/// Whether a key presses what has the keys: Enter or Space alone.
pub fn presses(event: &KeyDownEvent) -> bool {
    let keystroke = &event.keystroke;
    matches!(keystroke.key.as_str(), "enter" | "space") && !keystroke.modifiers.modified()
}

/// The option an arrow, Home or End chooses from `selected`, of `total`,
/// in a group the keys reach as one stop and the arrows go through, as a
/// segmented control or tabs: the next or the previous around the ends, the
/// first or the last. `None` for any other key.
pub fn arrowed(key: &str, selected: usize, total: usize) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let selected = selected.min(total - 1);
    Some(match key {
        "right" | "down" => (selected + 1) % total,
        "left" | "up" => (selected + total - 1) % total,
        "home" => 0,
        "end" => total - 1,
        _ => return None,
    })
}

/// Gives the keys to the next control inside `scope`, going `forward` or
/// back, around its ends. From outside it, the first or the last. With no
/// control in it, the keys stay where they are: `false`.
pub fn cycle(scope: &FocusHandle, forward: bool, window: &mut Window, cx: &mut App) -> bool {
    let start = window.focused(cx);
    let mut first: Option<FocusHandle> = None;
    // The window's order holds every part of it: the next control of the
    // scope is found by going through it, which tells nothing until it is
    // drawn again.
    loop {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        let Some(now) = window.focused(cx) else {
            break;
        };
        if now != *scope && scope.contains(&now, window) {
            reveal();
            return true;
        }
        match &first {
            Some(seen) if *seen == now => break,
            Some(_) => {}
            None => first = Some(now),
        }
    }
    match start {
        Some(start) => window.focus(&start, cx),
        None => window.blur(cx),
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(source: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: gpui::Keystroke::parse(source).expect("a key"),
            is_held: false,
            prefer_character_input: false,
        }
    }

    #[test]
    fn tab_goes_forward_and_shift_tab_back() {
        assert_eq!(tabbed(&key("tab")), Some(true));
        assert_eq!(tabbed(&key("shift-tab")), Some(false));
        // Ctrl+Tab goes through the tabs, not the controls.
        assert_eq!(tabbed(&key("ctrl-tab")), None);
        assert_eq!(tabbed(&key("ctrl-shift-tab")), None);
        assert_eq!(tabbed(&key("alt-tab")), None);
        assert_eq!(tabbed(&key("a")), None);
    }

    #[test]
    fn the_arrows_go_from_option_to_option_around_the_ends() {
        assert_eq!(arrowed("right", 0, 3), Some(1));
        assert_eq!(arrowed("down", 2, 3), Some(0));
        assert_eq!(arrowed("left", 0, 3), Some(2));
        assert_eq!(arrowed("up", 1, 3), Some(0));
        assert_eq!(arrowed("home", 2, 3), Some(0));
        assert_eq!(arrowed("end", 0, 3), Some(2));
        assert_eq!(arrowed("enter", 0, 3), None);
        assert_eq!(arrowed("right", 0, 0), None);
    }

    #[test]
    fn enter_and_space_alone_press() {
        assert!(presses(&key("enter")));
        assert!(presses(&key("space")));
        assert!(!presses(&key("ctrl-enter")));
        assert!(!presses(&key("shift-space")));
        assert!(!presses(&key("tab")));
    }
}
