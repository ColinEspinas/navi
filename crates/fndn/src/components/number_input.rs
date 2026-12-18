//! fndn's number input: a number field with a minus and a plus button
//! inside its end.
//!
//! As fndn's recipe has it, the field is the real input (here the input
//! group, 32px, its fill, hairline and ring) with room kept at its end for
//! the two buttons, which are ghost, muted, square and `xs` (24px), 4px
//! from the edge. The figures are tabular, so stepping never makes the
//! value jitter in width. The button at a bound is disabled.
//!
//! What is typed is the caller's to read and settle: on Enter, or when the
//! field loses the keys. The buttons hand over the value a step away.

use crate::{
    Button, ButtonSize, ButtonVariant, IconName, InputGroup, Shape, TextField, tabular_figures,
};
use gpui::{
    App, ElementId, Entity, IntoElement, ParentElement as _, Pixels, RenderOnce, Styled as _,
    Window, div,
};
use std::{rc::Rc, sync::Arc};

type StepHandler = Rc<dyn Fn(f64, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct NumberInput {
    id: ElementId,
    field: Entity<TextField>,
    value: f64,
    min: Option<f64>,
    max: Option<f64>,
    step: f64,
    width: Pixels,
    on_step: Option<StepHandler>,
}

impl NumberInput {
    /// A number input `width` wide whose field is `field`, showing `value`.
    pub fn new(
        id: impl Into<ElementId>,
        field: Entity<TextField>,
        value: f64,
        width: Pixels,
    ) -> Self {
        Self {
            id: id.into(),
            field,
            value,
            min: None,
            max: None,
            step: 1.,
            width,
            on_step: None,
        }
    }

    /// The bounds of the value: the buttons stop at them.
    pub fn range(mut self, min: Option<f64>, max: Option<f64>) -> Self {
        self.min = min;
        self.max = max;
        self
    }

    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }

    /// Called with the value a step down or up, within the bounds, when a
    /// button is pressed.
    pub fn on_step(mut self, handler: impl Fn(f64, &mut Window, &mut App) + 'static) -> Self {
        self.on_step = Some(Rc::new(handler));
        self
    }
}

/// `value` moved by `by`, then held within the bounds.
pub fn stepped(value: f64, by: f64, min: Option<f64>, max: Option<f64>) -> f64 {
    let moved = value + by;
    let moved = min.map_or(moved, |min| moved.max(min));
    max.map_or(moved, |max| moved.min(max))
}

impl RenderOnce for NumberInput {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let button = |name: &'static str, icon: IconName, by: f64| {
            let next = stepped(self.value, by, self.min, self.max);
            let on_step = self.on_step.clone();
            Button::new(part(name))
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .disabled(next == self.value)
                .on_click(move |_, window, cx| {
                    if let Some(on_step) = &on_step {
                        on_step(next, window, cx);
                    }
                })
        };
        let buttons = div()
            .flex()
            .items_center()
            .child(button("decrease", IconName::Minus, -self.step))
            .child(button("increase", IconName::Plus, self.step));
        div()
            .w(self.width)
            .font_features(tabular_figures())
            .child(InputGroup::new(self.id.clone(), self.field).end(buttons))
    }
}

#[cfg(test)]
mod tests {
    use super::stepped;

    #[test]
    fn a_step_stops_at_the_bounds() {
        assert_eq!(stepped(5., 1., Some(1.), Some(6.)), 6.);
        assert_eq!(stepped(6., 1., Some(1.), Some(6.)), 6.);
        assert_eq!(stepped(1., -1., Some(1.), None), 1.);
        assert_eq!(stepped(1., -5., None, None), -4.);
    }
}
