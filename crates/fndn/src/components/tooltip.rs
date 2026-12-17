//! tooltip — a dark chip that names a control, with the key that does the same.

use crate::{ActiveTheme as _, Elevated as _, Kbd, KbdVariant, motion::Timing, tokens};
use gpui::{
    AnimationExt as _, AnyView, App, AppContext as _, BoxShadow, Context, Div, FontWeight,
    IntoElement, ParentElement as _, Render, SharedString, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};

pub struct Tooltip {
    label: SharedString,
    shortcut: Option<SharedString>,
}

impl Tooltip {
    /// The view to return from an element's `.tooltip(...)`.
    pub fn build(
        label: impl Into<SharedString>,
        shortcut: Option<SharedString>,
        cx: &mut App,
    ) -> AnyView {
        let label = label.into();
        cx.new(|_| Tooltip { label, shortcut }).into()
    }
}

impl Render for Tooltip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // GPUI puts a tooltip at the pointer: this margin sets it off from it.
        let chip =
            div()
                .pt(px(6.))
                .child(tooltip_chip(self.label.clone(), self.shortcut.clone(), cx));
        // It fades in each time it is shown: a tooltip is built anew then.
        chip.with_animation("tooltip-in", Timing::TOOLTIP.animation(), |chip, shown| {
            chip.opacity(shown)
        })
    }
}

/// The chip of a tooltip, for what shows one somewhere else than at the
/// pointer: a few words over the content, that take no input.
pub fn tooltip_chip(
    label: impl Into<SharedString>,
    shortcut: Option<SharedString>,
    cx: &App,
) -> Div {
    let colors = cx.theme().colors();
    div()
        .flex()
        .items_baseline()
        .gap(px(tokens::SPACE_2))
        .max_w(px(280.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(tokens::RADIUS_CHIP))
        .bg(colors.tooltip_bg)
        .text_color(colors.tooltip_fg)
        .text_size(px(tokens::TEXT_XS))
        .font_family(cx.theme().font_family())
        .font_weight(FontWeight::MEDIUM)
        .elevated_around(
            px(tokens::RADIUS_CHIP),
            vec![BoxShadow {
                color: colors.tooltip_border.into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(1.),
                inset: false,
            }],
        )
        // A long label is cut short rather than spilling out of the chip.
        .child(div().min_w_0().truncate().child(label.into()))
        .when_some(shortcut, |chip, shortcut| {
            chip.child(
                div()
                    .text_color(colors.tooltip_muted)
                    .child(Kbd::new(shortcut).variant(KbdVariant::Plain)),
            )
        })
}
