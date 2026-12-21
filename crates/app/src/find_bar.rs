//! The find bar: looks for a text in the page in view.
//!
//! It floats over a corner of the page. It holds what is typed and shows
//! what the search found, and does not search itself: the shell has the page
//! searched for the text, and tells the bar what came of it.
//!
//! It follows fndn's search: a raised card with the field in it, a magnifier
//! before the text and quiet square buttons after it, at the size of the
//! browser's other bars.
//!
//! The keys are in the field as it opens. Tab and Shift+Tab go through the
//! field and the buttons, around the ends, and the button the keys are on
//! wears the focus ring; Enter or Space press it. Enter in the field goes
//! to the next place found, Shift+Enter to the one before, and Escape
//! closes the bar from anywhere in it.

use crate::tab_face::{TOOL, tool};
use fndn::{
    ActiveTheme as _, Elevated as _, Icon, IconName, TextField, TextFieldEvent, elevation, tokens,
};
use gpui::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Pixels,
    Render, SharedString, Styled as _, Window, canvas, div, px,
};
use std::rc::Rc;

const WIDTH: f32 = 320.;
/// The bar holds buttons of the working size, 4px in from its edges.
pub const HEIGHT: f32 = TOOL + 2. * INSET;
const INSET: f32 = 4.;
/// Where the magnifier starts: the text starts where the address does.
const START: f32 = 10.;
/// The radius of the bar's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;

/// Told where the bar is in the window each time it is drawn.
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

pub enum FindBarEvent {
    /// The text changed: the page is to be searched for it.
    Edited,
    /// Go to the next place the text is, or back to the one before.
    Step { forward: bool },
    /// The pointer was pressed in the bar: the keys are for it again.
    Pressed,
    /// The user is done searching.
    Dismissed,
}

/// What a search found: which place is marked, of how many.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub current: u32,
    pub total: u32,
}

impl Found {
    /// The count as the bar says it. The page counts what it found before
    /// it says which one is marked: until then there is no place to give.
    fn said(self) -> String {
        match (self.current, self.total) {
            (_, 0) => "No results".to_string(),
            (0, 1) => "1 result".to_string(),
            (0, total) => format!("{total} results"),
            (current, total) => format!("{current} of {total}"),
        }
    }
}

pub struct FindBar {
    field: Entity<TextField>,
    /// What holds the field and the buttons: Tab goes through them.
    scope: FocusHandle,
    /// What the search for the text found. `None` until the page said, and
    /// with no text.
    found: Option<Found>,
    on_bounds: BoundsHandler,
}

impl EventEmitter<FindBarEvent> for FindBar {}

impl Focusable for FindBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl FindBar {
    /// `on_bounds` is told where the bar is each time it is drawn: the page
    /// under it leaves the pointer to it there.
    pub fn new(on_bounds: BoundsHandler, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| TextField::new(window, cx).placeholder("Find in page"));
        cx.subscribe(&field, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.emit(FindBarEvent::Edited),
        })
        .detach();
        Self {
            field,
            scope: cx.focus_handle(),
            found: None,
            on_bounds,
        }
    }

    /// Makes the bar ready to be typed in: what it held is selected, so that
    /// typing replaces it and Enter searches for it again.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.select_all(cx));
        cx.notify();
    }

    /// Whether the keys are in the bar: in the field or on a button.
    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.scope.contains_focused(window, cx)
    }

    pub fn text(&self, cx: &App) -> String {
        self.field.read(cx).text().to_string()
    }

    /// Takes in what the search found, or that there is nothing to say.
    pub fn tell(&mut self, found: Option<Found>, cx: &mut Context<Self>) {
        if self.found != found {
            self.found = found;
            cx.notify();
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(forward) = fndn::focus::tabbed(event) {
            fndn::focus::cycle(&self.scope, forward, window, cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        match keystroke.key.as_str() {
            "escape" => cx.emit(FindBarEvent::Dismissed),
            "enter" => cx.emit(FindBarEvent::Step {
                forward: !modifiers.shift,
            }),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Render for FindBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let none = self.found.is_none_or(|found| found.total == 0);
        let step = |forward: bool| {
            cx.listener(move |_, _: &gpui::ClickEvent, _, cx| {
                cx.emit(FindBarEvent::Step { forward })
            })
        };
        let on_bounds = self.on_bounds.clone();

        div()
            .id("find-bar")
            .track_focus(&self.scope)
            .relative()
            .flex()
            .items_center()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .pl(px(START))
            .pr(px(INSET))
            .gap(px(tokens::SPACE_2))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .elevated(px(RADIUS), elevation(shadows.raised))
            .text_size(px(tokens::TEXT_SM))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(FindBarEvent::Pressed)),
            )
            // Where the bar is: the page leaves the pointer to it there.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(
                Icon::new(IconName::MagnifyingGlass)
                    .size(px(14.))
                    .color(colors.ink_3),
            )
            .child(div().flex_1().min_w_0().child(self.field.clone()))
            .children(self.found.map(|found| {
                div()
                    .flex_none()
                    .mr(px(tokens::SPACE_1))
                    .text_size(px(tokens::TEXT_XS))
                    // Text read for meaning, as much when it says that
                    // nothing was found.
                    .text_color(colors.ink_2)
                    .child(found.said())
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(2.))
                    .child(
                        tool("find-previous", IconName::CaretUp)
                            .disabled(none)
                            .tooltip("Previous", Some(SharedString::from("Shift+Enter")))
                            .on_click(step(false)),
                    )
                    .child(
                        tool("find-next", IconName::CaretDown)
                            .disabled(none)
                            .tooltip("Next", Some(SharedString::from("Enter")))
                            .on_click(step(true)),
                    )
                    .child(
                        tool("find-close", IconName::X)
                            .tooltip("Close", Some(SharedString::from("Esc")))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(FindBarEvent::Dismissed))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_found_is_said_as_a_place_among_many() {
        let said = |current, total| Found { current, total }.said();
        assert_eq!(said(3, 12), "3 of 12");
        assert_eq!(said(1, 1), "1 of 1");
        assert_eq!(said(0, 0), "No results");
    }

    #[test]
    fn what_is_counted_before_one_is_marked_has_no_place() {
        let said = |current, total| Found { current, total }.said();
        assert_eq!(said(0, 10), "10 results");
        assert_eq!(said(0, 1), "1 result");
    }
}
