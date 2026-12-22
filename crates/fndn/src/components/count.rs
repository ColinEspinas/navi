//! count — a number badge, next to a label, a tab or a heading.
//!
//! One line that never shrinks: a large number widens the badge. Plain is
//! the number in the second ink; boxed sits in a small inset box with a
//! hairline; solid is a pill filled with the accent, for what waits for the
//! user. The number is given formatted, as "12" or "+3".

use crate::{ActiveTheme as _, Elevated as _, elevation, tokens};
use gpui::{
    App, FontFeatures, FontWeight, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::sync::{Arc, LazyLock};

/// Figures of one width, so that a number that changes keeps its place:
/// fndn's tabular numbers.
pub fn tabular_figures() -> FontFeatures {
    static TABULAR: LazyLock<Arc<Vec<(String, u32)>>> =
        LazyLock::new(|| Arc::new(vec![("tnum".into(), 1)]));
    FontFeatures(TABULAR.clone())
}

/// How high a solid count is, and how wide with one figure: a disc.
const SOLID_HEIGHT: f32 = 16.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountVariant {
    /// The number in the second ink, in the size around it.
    #[default]
    Plain,
    /// The number in a small inset box.
    Boxed,
    /// The number in a pill of the accent, [`SOLID_HEIGHT`] high whatever
    /// the size: something waits for the user.
    Solid,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CountSize {
    /// Plain in the size around it, boxed 20px high.
    #[default]
    Md,
    /// Plain at 12px, boxed 18px high.
    Sm,
}

#[derive(IntoElement)]
pub struct Count {
    value: SharedString,
    variant: CountVariant,
    size: CountSize,
}

impl Count {
    pub fn new(value: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            variant: CountVariant::default(),
            size: CountSize::default(),
        }
    }

    pub fn variant(mut self, variant: CountVariant) -> Self {
        self.variant = variant;
        self
    }

    pub fn size(mut self, size: CountSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Count {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let badge = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .font_features(tabular_figures())
            .line_height(gpui::relative(1.))
            .text_color(colors.ink_2);
        match self.variant {
            CountVariant::Plain => badge
                .when(self.size == CountSize::Sm, |badge| {
                    badge.text_size(px(tokens::TEXT_XS))
                })
                .child(self.value),
            CountVariant::Solid => badge
                .min_w(px(SOLID_HEIGHT))
                .h(px(SOLID_HEIGHT))
                .px(px(tokens::SPACE_1))
                .rounded_full()
                .bg(colors.accent)
                .text_color(colors.on_accent)
                .text_size(px(tokens::TEXT_2XS))
                .font_weight(FontWeight::SEMIBOLD)
                .child(self.value),
            CountVariant::Boxed => {
                let (height, inset) = match self.size {
                    CountSize::Md => (20., 6.),
                    CountSize::Sm => (18., 5.),
                };
                badge
                    .min_w(px(height))
                    .h(px(height))
                    .px(px(inset))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .bg(colors.inset)
                    .elevated(
                        px(tokens::RADIUS_CHIP),
                        elevation(cx.theme().shadows().hairline),
                    )
                    .text_size(px(tokens::TEXT_2XS))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.value)
            }
        }
    }
}
