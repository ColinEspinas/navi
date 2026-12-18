//! The keys going from control to control, as fndn has them.
//!
//! Tab and Shift+Tab go through the controls of one part of the window, in
//! the order they are drawn and around its ends: a page, a dialog, a
//! popover. What has the keys wears the focus ring while they came from the
//! keyboard, never after a press of the pointer (`:focus-visible`), and a
//! press of the pointer leaves the keys where they were. Enter or Space
//! press the button that has them.
//!
//! The ring of a button, a switch or a checkbox is a line of the accent
//! 2px wide, 2px out of the control (`outline-2 outline-offset-2`); a row of
//! a list that clips wears it inside its edge, as fndn's tree rows do.

use gpui::{App, Div, ElementId, FocusHandle, KeyDownEvent, Rgba, Styled as _, Window, div, px};
use std::sync::Arc;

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
    fn enter_and_space_alone_press() {
        assert!(presses(&key("enter")));
        assert!(presses(&key("space")));
        assert!(!presses(&key("ctrl-enter")));
        assert!(!presses(&key("shift-space")));
        assert!(!presses(&key("tab")));
    }
}
