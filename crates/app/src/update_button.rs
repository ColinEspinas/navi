//! The button that says a new version of Navi is ready, beside the
//! downloads: pressed, the browser restarts into it. It is there only while
//! a version waits, so the one thing it has to say is seen without a notice
//! that a page must be open to show.

use crate::shell::{Intent, IntentHandler};
use fndn::{
    Button, ButtonSize, ButtonVariant, IconName, Shape,
    motion::{self, Timing},
};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
};
use updater::Version;

#[derive(IntoElement)]
pub struct UpdateButton {
    version: Version,
    opacity: f32,
    on_intent: IntentHandler,
}

impl UpdateButton {
    /// The button for `version`, which is ready.
    pub fn new(version: Version, on_intent: IntentHandler) -> Self {
        Self {
            version,
            opacity: 1.,
            on_intent,
        }
    }

    /// How opaque the button is: the sidebar that holds it folds.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl RenderOnce for UpdateButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            version,
            opacity,
            on_intent,
        } = self;
        // It comes once, while the user is doing something else: it fades
        // in rather than appear from nowhere.
        let shown = motion::follow_from("update-button-shown", 0., 1., Timing::BASE, window, cx);
        div().flex_none().opacity(opacity * shown).child(
            Button::new("restart-to-update")
                .icon(IconName::ArrowUp)
                .variant(ButtonVariant::Accent)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .tooltip(
                    format!("Restart to update to Navi {version}"),
                    None::<SharedString>,
                )
                .on_click(move |_, window, cx| on_intent(Intent::RestartToUpdate, window, cx)),
        )
    }
}
