//! fndn's alert dialog: a [`Dialog`] that asks for a decision, with Cancel
//! and the action side by side and no close button.
//!
//! The caller keeps whether it is open and draws it either way: closed, it
//! draws nothing once it has faded. While it is open it holds the keyboard,
//! Cancel first, and gives it back to whatever had it. Escape cancels, and
//! so does a press outside it. Tab goes from Cancel to the action and back.

use crate::{Button, ButtonSize, ButtonVariant, Dialog, Shape};
use gpui::{App, ElementId, IntoElement, RenderOnce, SharedString, Window};
use std::{rc::Rc, sync::Arc};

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
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let call = |handler: &Option<Handler>| {
            let handler = handler.clone();
            move |window: &mut Window, cx: &mut App| {
                if let Some(handler) = &handler {
                    handler(window, cx);
                }
            }
        };
        let (cancel, act) = (call(&self.on_cancel), call(&self.on_action));
        // The keys go to Cancel as it opens, as in fndn's alert dialog: a
        // decision is taken on purpose, never by an Enter meant for what
        // was there before.
        let cancel_keys = window
            .use_keyed_state(part("cancel-keys"), cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone();
        Dialog::new(part("dialog"), self.open)
            .title(self.title)
            .description(self.description)
            .closable(false)
            .first_focus(&cancel_keys)
            .on_dismiss(cancel.clone())
            // fndn's alert dialog: a ghost Cancel beside the action, which
            // alone carries weight.
            .action(
                Button::new(part("cancel"))
                    .keys(&cancel_keys)
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| cancel(window, cx)),
            )
            .action(
                Button::new(part("action"))
                    .label(self.action)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(if self.danger {
                        ButtonVariant::Danger
                    } else {
                        ButtonVariant::Primary
                    })
                    .on_click(move |_, window, cx| act(window, cx)),
            )
    }
}
