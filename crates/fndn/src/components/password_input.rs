//! fndn's password input: a field that hides what is typed, with a button
//! at its end that shows it and hides it again.
//!
//! It is an input group around a masked text field: every look is the
//! group's and the button's. The button's icon says what a press does next,
//! and swaps at once. A press on it with the pointer leaves the keys in the
//! field.

use crate::{Button, ButtonSize, ButtonVariant, IconName, InputGroup, Shape, TextField};
use gpui::{App, ElementId, Entity, IntoElement, RenderOnce, SharedString, Window};
use std::sync::Arc;

#[derive(IntoElement)]
pub struct PasswordInput {
    id: ElementId,
    field: Entity<TextField>,
    shape: Shape,
    button_focused: bool,
}

impl PasswordInput {
    /// `field` holds the password: a text field that is
    /// [masked](TextField::masked) until the button shows it.
    pub fn new(id: impl Into<ElementId>, field: Entity<TextField>) -> Self {
        Self {
            id: id.into(),
            field,
            shape: Shape::default(),
            button_focused: false,
        }
    }

    /// The shape of the button, which is the application's.
    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    /// The keys are on the button and not in the field: it wears the focus
    /// ring. Whatever holds the field gives the button's press to
    /// [`PasswordInput::toggle`] then.
    pub fn button_focused(mut self, focused: bool) -> Self {
        self.button_focused = focused;
        self
    }

    /// Shows the password in `field`, or hides it again: what a press on
    /// the button does.
    pub fn toggle(field: &Entity<TextField>, cx: &mut App) {
        field.update(cx, |field, cx| field.set_masked(!field.is_masked(), cx));
    }
}

impl RenderOnce for PasswordInput {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let hidden = self.field.read(cx).is_masked();
        let (icon, label) = if hidden {
            (IconName::Eye, "Show password")
        } else {
            (IconName::EyeSlash, "Hide password")
        };
        let field = self.field.clone();
        // The button is another one once it is pressed: a tooltip that was
        // on its way would come with the words of the one before.
        let button = Button::new(ElementId::NamedChild(
            Arc::new(self.id.clone()),
            if hidden { "show" } else { "hide" }.into(),
        ))
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .shape(self.shape)
        .muted()
        .focused(self.button_focused)
        .tooltip(label, None::<SharedString>)
        // The group under the button takes the press too, and keeps the
        // keys in the field.
        .on_click(move |_, _, cx| Self::toggle(&field, cx));
        InputGroup::new(self.id, self.field).end(button)
    }
}
