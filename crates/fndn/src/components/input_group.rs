//! fndn's input group: a field with an icon joined to its start, or a
//! button to its end. The group is the field: it draws the box and the ring,
//! and the text field inside it draws only the text.

use crate::{
    ActiveTheme as _, Elevated as _, Icon, IconName, TextField, elevation,
    motion::{self, mix},
    tokens,
};
use gpui::{
    AnyElement, App, BoxShadow, ElementId, Entity, Focusable as _, InteractiveElement as _,
    IntoElement, ParentElement as _, RenderOnce, StatefulInteractiveElement as _, Styled as _,
    Window, div, point, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

const HEIGHT: f32 = 32.;
const INSET: f32 = 10.;
/// What a button at the end keeps around it: an xs button, 24px, sits
/// concentric in the field.
const BUTTON_INSET: f32 = 4.;

#[derive(IntoElement)]
pub struct InputGroup {
    id: ElementId,
    field: Entity<TextField>,
    start: Option<IconName>,
    lead: Option<AnyElement>,
    end: Option<AnyElement>,
}

impl InputGroup {
    pub fn new(id: impl Into<ElementId>, field: Entity<TextField>) -> Self {
        Self {
            id: id.into(),
            field,
            start: None,
            lead: None,
            end: None,
        }
    }

    /// An icon before the text.
    pub fn start(mut self, icon: IconName) -> Self {
        self.start = Some(icon);
        self
    }

    /// A button before the text, in place of an icon: one that picks what
    /// the text names, as the mark of a space. Ghost, xs and square, as the
    /// button at the end.
    pub fn lead(mut self, button: impl IntoElement) -> Self {
        self.lead = Some(button.into_any_element());
        self
    }

    /// A button after the text, as the one that shows a password: ghost,
    /// xs and square. A press on it leaves the keys in the field.
    pub fn end(mut self, button: impl IntoElement) -> Self {
        self.end = Some(button.into_any_element());
        self
    }
}

impl RenderOnce for InputGroup {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let focus = self.field.focus_handle(cx);
        let focused = focus.is_focused(window);
        let (hovered, on_hover) = motion::hover(
            ElementId::NamedChild(Arc::new(self.id.clone()), "hover".into()),
            window,
            cx,
        );
        // Focused, the field takes the surface and the accent ring; the
        // hover fill is for a field at rest.
        let (fill, shadow) = if focused {
            (
                colors.surface,
                focus_ring(colors.accent, colors.accent_tint),
            )
        } else {
            (
                mix(colors.field, colors.hover, hovered),
                elevation(cx.theme().shadows().hairline),
            )
        };
        div()
            .id(self.id)
            .flex()
            .items_center()
            .min_w_0()
            .h(px(HEIGHT))
            .pl(px(if self.lead.is_some() {
                BUTTON_INSET
            } else {
                INSET
            }))
            .pr(px(if self.end.is_some() {
                BUTTON_INSET
            } else {
                INSET
            }))
            .gap(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_CONTROL))
            .bg(fill)
            .elevated(px(tokens::RADIUS_CONTROL), shadow)
            .text_size(px(tokens::TEXT_MD))
            .cursor_text()
            .on_hover(on_hover)
            .on_click(move |_, window, cx| window.focus(&focus, cx))
            .when_some(self.start, |group, icon| {
                group.child(Icon::new(icon).size(px(14.)).color(colors.ink_3))
            })
            .when_some(self.lead, |group, button| {
                group.child(div().flex().flex_none().items_center().child(button))
            })
            .child(div().flex_1().min_w_0().child(self.field))
            .when_some(self.end, |group, button| {
                group.child(div().flex().flex_none().items_center().child(button))
            })
    }
}

/// The ring of a focused or open control: a line of the accent, on top, and
/// a tint of it 4px wide around it, as fndn's control writes it
/// (`0 0 0 1px accent, 0 0 0 4px accent-tint`).
pub fn focus_ring(accent: gpui::Rgba, tint: gpui::Rgba) -> Vec<BoxShadow> {
    let ring = |color: gpui::Rgba, spread: f32| BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    };
    vec![ring(accent, 1.), ring(tint, 4.)]
}
