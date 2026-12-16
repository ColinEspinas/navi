//! kbd — a keyboard hint, one or more keys.

use crate::{ActiveTheme as _, Elevated as _, elevation, tokens};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div, px,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KbdVariant {
    /// Each key a small raised key: palettes, documentation.
    #[default]
    Boxed,
    /// Text in the surrounding color: tooltips, menu rows.
    Plain,
}

#[derive(IntoElement)]
pub struct Kbd {
    keys: SharedString,
    variant: KbdVariant,
}

impl Kbd {
    /// `keys` names the keys joined by `+`, as in `Ctrl+Shift+T`.
    pub fn new(keys: impl Into<SharedString>) -> Self {
        Self {
            keys: keys.into(),
            variant: KbdVariant::default(),
        }
    }

    pub fn variant(mut self, variant: KbdVariant) -> Self {
        self.variant = variant;
        self
    }
}

impl RenderOnce for Kbd {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        match self.variant {
            KbdVariant::Plain => div()
                .flex_none()
                .text_size(px(tokens::TEXT_2XS))
                .child(self.keys),
            KbdVariant::Boxed => div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .children(self.keys.split('+').map(|key| {
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(18.))
                        .h(px(18.))
                        .px(px(5.))
                        .rounded(px(tokens::RADIUS_CHIP))
                        .bg(colors.surface)
                        .elevated(px(tokens::RADIUS_CHIP), elevation(shadows.btn))
                        .text_size(px(tokens::TEXT_2XS))
                        .text_color(colors.ink_2)
                        .child(SharedString::from(key.to_string()))
                })),
        }
    }
}
