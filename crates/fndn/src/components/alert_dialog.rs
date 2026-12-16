//! fndn's alert dialog: a small window over the dimmed application that asks
//! for a decision, with Cancel and the action side by side.
//!
//! The caller keeps whether it is open and draws it either way: closed, it
//! draws nothing once it has faded. While it is open it holds the keyboard,
//! and gives it back to whatever had it. Escape cancels.

use crate::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, Shape, elevation,
    motion::{self, Timing, faded},
    tokens,
};
use gpui::{
    App, ElementId, FocusHandle, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, RenderOnce, SharedString, Styled as _, Window, anchored, deferred, div,
    point, px, relative,
};
use std::{rc::Rc, sync::Arc};

const WIDTH: f32 = 440.;
/// Over the popups of the page under it.
const PRIORITY: usize = 2;

type Handler = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct AlertDialog {
    id: ElementId,
    open: bool,
    title: SharedString,
    description: SharedString,
    action: SharedString,
    danger: bool,
    on_action: Option<Handler>,
    on_cancel: Option<Handler>,
}

/// What the dialog keeps from one frame to the next.
struct Held {
    focus: FocusHandle,
    was_open: bool,
    /// What had the keyboard when the dialog opened.
    before: Option<FocusHandle>,
}

impl AlertDialog {
    pub fn new(id: impl Into<ElementId>, open: bool) -> Self {
        Self {
            id: id.into(),
            open,
            title: SharedString::default(),
            description: SharedString::default(),
            action: "OK".into(),
            danger: false,
            on_action: None,
            on_cancel: None,
        }
    }

    /// The question, in a few words.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// What saying yes does.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = description.into();
        self
    }

    /// Names the action's button: a verb, the one of the title.
    pub fn action(mut self, label: impl Into<SharedString>) -> Self {
        self.action = label.into();
        self
    }

    /// The action destroys something: its button is filled red.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn on_action(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_action = Some(Rc::new(handler));
        self
    }

    /// Called when the user backs out: Cancel, Escape, or a press outside
    /// the dialog.
    pub fn on_cancel(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_cancel = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for AlertDialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let held = window.use_keyed_state(part("held"), cx, |_, cx| Held {
            focus: cx.focus_handle(),
            was_open: false,
            before: None,
        });

        // The keyboard goes to the dialog as it opens, and back as it closes.
        let focus = held.read(cx).focus.clone();
        if held.read(cx).was_open != self.open {
            let before = window.focused(cx);
            let give_to = held.update(cx, |held, _| {
                held.was_open = self.open;
                if self.open {
                    held.before = before;
                    Some(held.focus.clone())
                } else {
                    held.before.take()
                }
            });
            if let Some(handle) = give_to {
                window.defer(cx, move |window, cx| window.focus(&handle, cx));
            }
        }

        // It comes slowly enough to be seen arriving and leaves faster.
        let shown = motion::follow(
            part("shown"),
            if self.open { 1. } else { 0. },
            if self.open {
                Timing::SLOW
            } else {
                Timing::FAST
            }
            .unless(window.last_input_was_keyboard()),
            window,
            cx,
        );
        if shown <= 0. {
            return div().into_any_element();
        }

        let cancel = self.on_cancel.clone();
        let act = self.on_action.clone();
        let call = |handler: &Option<Handler>| {
            let handler = handler.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(handler) = &handler {
                    handler(window, cx);
                }
            }
        };
        let dialog = div()
            .id(part("window"))
            .occlude()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .max_w_full()
            .rounded(px(tokens::RADIUS_WINDOW))
            .bg(colors.surface)
            .elevated(
                px(tokens::RADIUS_WINDOW),
                elevation(cx.theme().shadows().overlay),
            )
            .child(
                div()
                    .px(px(tokens::SPACE_4))
                    .pt(px(tokens::SPACE_4))
                    .text_size(px(tokens::TEXT_MD))
                    .line_height(relative(1.4))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
                    .child(self.title),
            )
            .child(
                div()
                    .px(px(tokens::SPACE_4))
                    .pt(px(tokens::SPACE_1))
                    .text_size(px(tokens::TEXT_SM))
                    .line_height(relative(1.5))
                    .text_color(colors.ink_2)
                    .child(self.description),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(tokens::SPACE_2))
                    .p(px(tokens::SPACE_4))
                    .child(
                        Button::new(part("cancel"))
                            .label("Cancel")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click({
                                let cancel = call(&cancel);
                                move |_, window, cx| cancel(window, cx)
                            }),
                    )
                    .child(
                        Button::new(part("action"))
                            .label(self.action)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .variant(if self.danger {
                                ButtonVariant::Danger
                            } else {
                                ButtonVariant::Primary
                            })
                            .on_click({
                                let act = call(&act);
                                move |_, window, cx| act(window, cx)
                            }),
                    ),
            );

        let viewport = window.viewport_size();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .id(part("backdrop"))
                    .track_focus(&focus)
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(viewport.width)
                    .h(viewport.height)
                    .p(px(tokens::SPACE_4))
                    .bg(faded(colors.scrim, shown))
                    .on_key_down({
                        let cancel = call(&cancel);
                        move |event: &KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape" {
                                cancel(window, cx);
                            }
                            // No key reaches what is under the dialog.
                            cx.stop_propagation();
                        }
                    })
                    .on_mouse_down(gpui::MouseButton::Left, {
                        let cancel = call(&cancel);
                        move |_, window, cx| cancel(window, cx)
                    })
                    .child(
                        div()
                            .opacity(shown)
                            // A press in the window is not one outside it.
                            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation()
                            })
                            .child(dialog),
                    ),
            ),
        )
        .with_priority(PRIORITY)
        .into_any_element()
    }
}
