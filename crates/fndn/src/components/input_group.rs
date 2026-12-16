//! fndn's input group: a field with an icon joined to its start. The group
//! is the field: it draws the box and the ring, and the text field inside it
//! draws only the text.

use crate::{
    ActiveTheme as _, Elevated as _, Icon, IconName, TextField, elevation,
    motion::{self, mix},
    tokens,
};
use gpui::{
    App, BoxShadow, ElementId, Entity, Focusable as _, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, StatefulInteractiveElement as _, Styled as _, Window, div,
    point, prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

const HEIGHT: f32 = 32.;
const INSET: f32 = 10.;

#[derive(IntoElement)]
pub struct InputGroup {
    id: ElementId,
    field: Entity<TextField>,
    start: Option<IconName>,
}

impl InputGroup {
    pub fn new(id: impl Into<ElementId>, field: Entity<TextField>) -> Self {
        Self {
            id: id.into(),
            field,
            start: None,
        }
    }

    /// An icon before the text.
    pub fn start(mut self, icon: IconName) -> Self {
        self.start = Some(icon);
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
            .px(px(INSET))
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
            .child(div().flex_1().min_w_0().child(self.field))
    }
}

/// The ring of a focused or open control: a line of the accent and a wider
/// tint of it.
pub(crate) fn focus_ring(accent: gpui::Rgba, tint: gpui::Rgba) -> Vec<BoxShadow> {
    let ring = |color: gpui::Rgba, spread: f32| BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(spread),
        inset: false,
    };
    vec![ring(tint, 4.), ring(accent, 1.)]
}
