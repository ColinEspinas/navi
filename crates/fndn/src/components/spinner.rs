//! spinner — something is under way and has no measurable progress.

use crate::{ActiveTheme as _, IconName};
use gpui::{
    Animation, AnimationExt as _, App, ElementId, IntoElement, Pixels, RenderOnce, Styled as _,
    Transformation, Window, percentage, px, svg,
};
use std::time::Duration;

#[derive(IntoElement)]
pub struct Spinner {
    id: ElementId,
    size: Pixels,
}

impl Spinner {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            size: px(16.),
        }
    }

    pub fn size(mut self, size: Pixels) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Spinner {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        svg()
            .path(IconName::SpinnerGap.path())
            .flex_none()
            .size(self.size)
            .text_color(cx.theme().colors().ink_3)
            // A loop: the one motion that is linear and longer than the UI's.
            .with_animation(
                self.id,
                Animation::new(Duration::from_millis(800)).repeat(),
                |spinner, turn| {
                    spinner.with_transformation(Transformation::rotate(percentage(turn)))
                },
            )
    }
}
