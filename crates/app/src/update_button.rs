//! The button beside the downloads that restarts the browser: into a new
//! version of Navi that is ready, or out of safe mode. It is there only
//! while there is a reason to restart, so the one thing it has to say is
//! seen without a notice that a page must be open to show. A version that
//! is ready comes first: it is the louder of the two.

use crate::shell::{Intent, IntentHandler};
use fndn::{
    Button, ButtonSize, ButtonVariant, IconName, Shape,
    motion::{self, Timing},
};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
};
use updater::Version;

/// Why the browser would restart.
enum Restart {
    /// Into this version, which is ready.
    Update(Version),
    /// Out of safe mode, with the user's mods and keys again.
    Normally,
}

#[derive(IntoElement)]
pub struct UpdateButton {
    restart: Restart,
    opacity: f32,
    on_intent: IntentHandler,
}

impl UpdateButton {
    /// The button for `version`, which is ready.
    pub fn new(version: Version, on_intent: IntentHandler) -> Self {
        Self {
            restart: Restart::Update(version),
            opacity: 1.,
            on_intent,
        }
    }

    /// The button that says the browser is in safe mode, and restarts it
    /// normally.
    pub fn safe_mode(on_intent: IntentHandler) -> Self {
        Self {
            restart: Restart::Normally,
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
            restart,
            opacity,
            on_intent,
        } = self;
        // It comes once, while the user is doing something else: it fades
        // in rather than appear from nowhere.
        let shown = motion::follow_from("update-button-shown", 0., 1., Timing::BASE, window, cx);
        let button = match restart {
            Restart::Update(version) => Button::new("restart-to-update")
                .icon(IconName::ArrowUp)
                .variant(ButtonVariant::Accent)
                .tooltip(
                    format!("Restart to update to Navi {version}"),
                    None::<SharedString>,
                )
                .on_click(move |_, window, cx| on_intent(Intent::RestartToUpdate, window, cx)),
            // Quiet: the user asked for safe mode, and knows.
            Restart::Normally => Button::new("restart-normally")
                .icon(IconName::Warning)
                .variant(ButtonVariant::Secondary)
                .tooltip(
                    "Safe mode: mods and your shortcuts are off. Click to restart normally",
                    None::<SharedString>,
                )
                .on_click(move |_, window, cx| {
                    on_intent(Intent::RestartInSafeMode(false), window, cx)
                }),
        };
        div()
            .flex_none()
            .opacity(opacity * shown)
            .child(button.size(ButtonSize::Sm).shape(Shape::Rounded))
    }
}
