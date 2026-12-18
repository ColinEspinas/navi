//! checkbox — a choice taken along with what it stands beside. Unlike a
//! switch, ticking one changes nothing yet: it is read when the user
//! answers.
//!
//! A 16px box, its corners at 5, with the label beside it on an 18px line;
//! the box sits one pixel down, so box and first line share a centre and a
//! label that wraps keeps the box on its first line. The label is part of
//! what is pressed.
//!
//! Ticked, the box fills with ink and carries the check. The fill fades
//! over `fast` and the mark with it: the system draws the mark with a wipe,
//! which needs a clip this toolkit has not, so the mark fades, as the
//! system has it where motion is reduced. A change made from the keyboard
//! fades as one made with the pointer.

use crate::{
    ActiveTheme as _, Icon, IconName, focus,
    motion::{self, Timing, faded, mix},
    tokens,
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

const BOX: f32 = 16.;
const RADIUS: f32 = 5.;
/// The box's edge, drawn inside it.
const EDGE: f32 = 1.5;
const MARK: f32 = 12.;
/// The label's line, which the box is centred on.
const LINE: f32 = 18.;
/// The focus ring: its width, and how far it stands off the box.
const FOCUS_LINE: f32 = 2.;
const FOCUS_OUT: f32 = 2.;

type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    label: Option<SharedString>,
    disabled: bool,
    tab_stop: bool,
    focused: bool,
    on_change: Option<ChangeHandler>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            label: None,
            disabled: false,
            tab_stop: true,
            focused: false,
            on_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Leaves it out of the order Tab goes through, for a control whose
    /// keys its caller holds. It is in the order unless told otherwise.
    pub fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The keys go to this checkbox: its box wears the system's focus ring.
    /// For the keyboard only, never for a press of the pointer.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
    }

    /// Called with what the checkbox should become when the user presses
    /// it. The checkbox shows what it is given: the caller keeps the choice.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let tint = motion::follow(
            part("tint"),
            if self.checked { 1. } else { 0. },
            Timing::FAST,
            window,
            cx,
        );
        let (hovered, on_hover) = motion::hover(part("hover"), window, cx);
        let hovered = if self.disabled { 0. } else { hovered };

        // Empty, the edge darkens under the pointer; ticked, it is the fill's.
        let edge = mix(
            mix(colors.line_strong, colors.ink_3, hovered),
            colors.ink,
            tint,
        );
        let checked = self.checked;
        // With the keys, Space or Enter ticks it.
        let reachable = self.tab_stop && !self.disabled && self.on_change.is_some();
        let keys = focus::handle(&self.id, reachable, window, cx);
        let focused = self.focused || focus::shows(&keys, window);
        let control = div()
            .relative()
            .flex_none()
            .size(px(BOX))
            .my(px((LINE - BOX) / 2.))
            .rounded(px(RADIUS))
            .border(px(EDGE))
            .border_color(edge)
            .bg(faded(colors.ink, tint))
            .flex()
            .items_center()
            .justify_center()
            .child(
                Icon::new(IconName::Check)
                    .size(px(MARK))
                    .color(faded(colors.on_ink, tint)),
            )
            // The ring follows the box's corners, and is not part of it.
            .when(focused && !self.disabled, |control| {
                let out = px(-(EDGE + FOCUS_OUT + FOCUS_LINE));
                control.child(
                    div()
                        .absolute()
                        .top(out)
                        .bottom(out)
                        .left(out)
                        .right(out)
                        .rounded(px(RADIUS + FOCUS_OUT + FOCUS_LINE))
                        .border(px(FOCUS_LINE))
                        .border_color(colors.accent),
                )
            });

        div()
            .id(self.id)
            .track_focus(&keys)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(|event, _, cx| {
                if focus::presses(event) {
                    cx.stop_propagation();
                }
            })
            .flex()
            .items_start()
            .gap(px(tokens::SPACE_2))
            .min_w_0()
            .max_w_full()
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(LINE))
            .text_color(colors.ink)
            .when(self.disabled, |checkbox| checkbox.opacity(0.5))
            .child(control)
            .when_some(self.label, |checkbox, label| {
                checkbox.child(div().min_w_0().child(label))
            })
            .when(!self.disabled, |checkbox| {
                checkbox.cursor_pointer().on_hover(on_hover).when_some(
                    self.on_change,
                    |checkbox, on_change| {
                        checkbox.on_click(move |_, window, cx| on_change(!checked, window, cx))
                    },
                )
            })
    }
}
