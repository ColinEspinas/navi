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
//! # The ring
//!
//! There is one ring, defined here, and every control of fndn and of the
//! app wears it from here:
//!
//! - A button, a switch, a checkbox, a segmented control, a picture to
//!   choose: a line of the accent [`RING_LINE`] wide, [`RING_OUT`] out of
//!   the control (`outline-2 outline-offset-2`): [`ring`], or
//!   [`bordered_ring`] for a control drawn with a border.
//! - A field, and a control that opens as one (a select): a line of the
//!   accent on its edge and a tint of it around (`0 0 0 1px accent, 0 0 0
//!   4px accent-tint`): [`field_ring`], drawn with
//!   [`Elevated::elevated`](crate::Elevated::elevated).
//!
//! Either follows the corners of what wears it: its radius, and the ring's
//! own offset added to it, never a square ring on a round control. Neither
//! takes room: it lies over what is around the control, so nothing moves by
//! a pixel when the keys come or go. Neither reaches more than
//! [`RING_REACH`] past the control's edge.
//!
//! # What holds a control must not cut its ring
//!
//! An element that clips (`overflow_hidden`, a scroll) cuts whatever reaches
//! past it, the ring with the rest. Each kind of container gives it room
//! its own way, so that the spacing seen without the keys stays the same:
//!
//! - **An area that scrolls** ([`ScrollArea`](crate::ScrollArea), a
//!   [`GlideList`](crate::GlideList) given a height, any element that
//!   scrolls) keeps what it holds at least [`RING_REACH`] from its edges:
//!   a page's own padding does. GPUI cuts all four of them, whichever way
//!   the area scrolls. Where what it holds runs up to its edge,
//!   [`ring_room`] moves its edges out by [`RING_REACH`] and what it holds
//!   back in by as much: the area clips further out, and nothing in it
//!   moves.
//! - **A container that clips only to animate** (a region that opens or
//!   closes, a panel that slides, a field that folds with the sidebar) clips
//!   only while it moves. At rest it does not clip, and a ring reaches past
//!   it as it does past any other element.
//! - **A row that fills a list edge to edge** (the sidebar's rows, a tree's,
//!   a field the name of a row is edited in) has no room around it: it wears
//!   the ring inside its edge, as macOS draws it in its lists, with
//!   [`inset_ring`] or [`inset_field_ring`]. [`pressable`] does it for a
//!   row that opens something.

use crate::ActiveTheme as _;
use gpui::{
    App, Bounds, BoxShadow, Div, ElementId, FocusHandle, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, Pixels, Rgba, ScrollHandle, Stateful, Styled,
    Window, canvas, div, point, prelude::FluentBuilder as _, px,
};
use std::{cell::Cell, sync::Arc};

/// The ring: a line of the accent this wide, this far out of what has the
/// keys.
pub const RING_LINE: f32 = 2.;
pub const RING_OUT: f32 = 2.;
/// How far a ring reaches past the edge of what wears it, the one of a
/// control and the tint of a field's alike: the room a container that clips
/// leaves it.
pub const RING_REACH: f32 = RING_OUT + RING_LINE;
/// The line of a field's ring, on its edge.
const FIELD_LINE: f32 = 1.;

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
    bordered_ring(radius, 0., accent)
}

/// [`ring`], for a control drawn with a border `border` wide: what is put
/// in an element is placed inside its border, and the ring is moved out
/// past it.
pub fn bordered_ring(radius: f32, border: f32, accent: Rgba) -> Div {
    let out = px(-(border + RING_REACH));
    div()
        .absolute()
        .top(out)
        .bottom(out)
        .left(out)
        .right(out)
        .rounded(px(radius + RING_REACH))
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

/// The ring of a focused field, or of a control open as one: a line of the
/// `accent` on top, and a `tint` of it [`RING_REACH`] wide around it, as
/// fndn's control writes it (`0 0 0 1px accent, 0 0 0 4px accent-tint`).
/// Draw it with [`Elevated::elevated`](crate::Elevated::elevated), which
/// puts the line on the field's own edge.
pub fn field_ring(accent: Rgba, tint: Rgba) -> Vec<BoxShadow> {
    let ring = |color: Rgba, spread: f32| BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    };
    vec![ring(accent, FIELD_LINE), ring(tint, RING_REACH)]
}

/// [`field_ring`] inside the edge of a field whose corners are `radius`, for
/// a field that fills a row of a list that clips: the line on its edge, the
/// tint inside it. Put it in the field, which must be positioned, after
/// what it holds.
pub fn inset_field_ring(radius: f32, accent: Rgba, tint: Rgba) -> Div {
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .border(px(FIELD_LINE))
        .border_color(accent)
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px((radius - FIELD_LINE).max(0.)))
                .border(px(RING_REACH - FIELD_LINE))
                .border_color(tint),
        )
        .child(noted())
}

/// Gives `element`, which clips, room for the rings of what it holds
/// without moving anything: its edges go [`RING_REACH`] further out, and
/// what it holds stays where it was, as far in. For an element whose size
/// comes from what holds it or from what it holds: one given a size of its
/// own (a height to stay within) is given it twice [`RING_REACH`] larger,
/// or what it holds loses the room.
pub fn ring_room<E: Styled>(element: E) -> E {
    let reach = px(RING_REACH);
    element.m(-reach).p(reach)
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
    keyed(element, id, window, cx, |accent| inset_ring(radius, accent))
}

/// [`pressable`], for a control drawn by hand that stands as a button does,
/// as a tile with a picture: it wears the ring outside its edge, rounded by
/// `radius` and the ring's offset, as fndn's buttons do.
pub fn control(
    element: Stateful<Div>,
    id: &ElementId,
    radius: f32,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    keyed(element, id, window, cx, |accent| ring(radius, accent))
}

fn keyed(
    element: Stateful<Div>,
    id: &ElementId,
    window: &mut Window,
    cx: &mut App,
    ring: impl FnOnce(Rgba) -> Div,
) -> Stateful<Div> {
    let keys = handle(id, true, window, cx);
    let shown = shows(&keys, window);
    let accent = cx.theme().colors().accent;
    element
        .relative()
        .track_focus(&keys)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .when(shown, |element| element.child(ring(accent)))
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
    use gpui::{AbsoluteLength, DefiniteLength, Length};

    fn length(pixels: f32) -> Option<Length> {
        Some(px(pixels).into())
    }

    fn definite(pixels: f32) -> Option<DefiniteLength> {
        Some(px(pixels).into())
    }

    #[test]
    fn the_rings_reach_as_far_as_each_other() {
        assert_eq!(RING_REACH, RING_OUT + RING_LINE);
        // The tint of a field's ring is the farthest of it.
        let field = field_ring(gpui::red().into(), gpui::blue().into());
        let farthest = field.iter().map(|ring| ring.spread_radius).max();
        assert_eq!(farthest, Some(px(RING_REACH)));
        assert!(
            field
                .iter()
                .all(|ring| !ring.inset && ring.blur_radius == px(0.))
        );
    }

    #[test]
    fn a_ring_stands_off_the_border_and_follows_the_corners() {
        let mut ring = bordered_ring(5., 1.5, gpui::red().into());
        let style = ring.style();
        let out = length(-(1.5 + RING_REACH));
        assert_eq!(
            (
                style.inset.top,
                style.inset.right,
                style.inset.bottom,
                style.inset.left
            ),
            (out, out, out, out)
        );
        let corner = Some(AbsoluteLength::Pixels(px(5. + RING_REACH)));
        assert_eq!(style.corner_radii.top_left, corner);
        assert_eq!(style.corner_radii.bottom_right, corner);
        assert_eq!(
            style.border_widths.top,
            Some(AbsoluteLength::Pixels(px(RING_LINE)))
        );
    }

    #[test]
    fn a_ring_inside_takes_as_much_room_as_one_outside() {
        let mut ring = inset_field_ring(6., gpui::red().into(), gpui::blue().into());
        let style = ring.style();
        assert_eq!(style.inset.top, length(0.));
        assert_eq!(
            style.border_widths.top,
            Some(AbsoluteLength::Pixels(px(FIELD_LINE)))
        );
        let mut ring = inset_ring(6., gpui::red().into());
        assert_eq!(ring.style().inset.left, length(0.));
    }

    #[test]
    fn ring_room_moves_the_edge_out_and_nothing_it_holds() {
        let mut room = ring_room(div());
        let style = room.style();
        for (margin, padding) in [
            (style.margin.top, style.padding.top),
            (style.margin.right, style.padding.right),
            (style.margin.bottom, style.padding.bottom),
            (style.margin.left, style.padding.left),
        ] {
            assert_eq!(margin, length(-RING_REACH));
            assert_eq!(padding, definite(RING_REACH));
        }
    }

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
