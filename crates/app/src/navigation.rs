//! The buttons that move the tab in view through where it has been: back,
//! forward, and load again.
//!
//! They stand beside the address, in the sidebar or in a bar at the top of
//! the window, as the layout has it.

use crate::{
    shell::{Intent, IntentHandler},
    tab_face::{TOOL, tool},
};
use browser_core::{Command, Keymap, Tab};
use fndn::IconName;
use gpui::{
    App, ClickEvent, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, px,
};

/// The keys that run `command`, as a tooltip says them.
pub fn shortcut(keymap: &Keymap, command: Command) -> Option<SharedString> {
    keymap
        .chord_for(command)
        .map(|chord| SharedString::from(chord.to_string()))
}

/// The room the buttons take in a row.
pub const WIDTH: f32 = 3. * TOOL + 2. * GAP;
/// What separates two of the buttons, and them from one that stands with them.
pub const GAP: f32 = 2.;

#[derive(IntoElement)]
pub struct NavButtons {
    has_page: bool,
    /// The page is loading: the button that reloads stops it instead.
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
    back: Option<SharedString>,
    forward: Option<SharedString>,
    reload: Option<SharedString>,
    opacity: f32,
    on_intent: IntentHandler,
}

impl NavButtons {
    /// The buttons for `tab`, the one in view.
    pub fn new(tab: Option<&Tab>, keymap: &Keymap, on_intent: IntentHandler) -> Self {
        Self {
            has_page: tab.is_some_and(Tab::has_page),
            loading: tab.is_some_and(|tab| tab.has_page() && tab.is_loading()),
            can_go_back: tab.is_some_and(Tab::can_go_back),
            can_go_forward: tab.is_some_and(Tab::can_go_forward),
            back: shortcut(keymap, Command::Back),
            forward: shortcut(keymap, Command::Forward),
            reload: shortcut(keymap, Command::Reload),
            opacity: 1.,
            on_intent,
        }
    }

    /// How opaque the buttons are: the sidebar that holds them folds.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl RenderOnce for NavButtons {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let run = |command: Command| {
            let on_intent = self.on_intent.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::Run(command), window, cx)
            }
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(GAP))
            .opacity(self.opacity)
            .child(
                tool("back", IconName::ArrowLeft)
                    .disabled(!self.can_go_back)
                    .tooltip("Back", self.back)
                    .on_click(run(Command::Back)),
            )
            .child(
                tool("forward", IconName::ArrowRight)
                    .disabled(!self.can_go_forward)
                    .tooltip("Forward", self.forward)
                    .on_click(run(Command::Forward)),
            )
            // One button, in one place: it reloads the page, or stops it
            // while it loads.
            .child(if self.loading {
                tool("reload", IconName::X)
                    .tooltip("Stop loading", None::<SharedString>)
                    .on_click(run(Command::Stop))
            } else {
                tool("reload", IconName::ArrowClockwise)
                    .disabled(!self.has_page)
                    .tooltip("Reload", self.reload)
                    .on_click(run(Command::Reload))
            })
    }
}
