//! What stands in the page area in place of a page that stopped working:
//! what happened to it, and the one thing to do about it, which is to load
//! it again.
//!
//! It is drawn on the surface built-in pages are drawn on, so that it reads
//! as the browser speaking and not as a page of the site. It shows what it
//! is given and reports the press of its button as an [`Intent`].

use crate::{
    navigation::shortcut,
    shell::{Intent, IntentHandler},
};
use browser_core::{Command, Keymap, session::Stoppage};
use fndn::{Button, ButtonSize, ButtonVariant, EmptyState, EmptyStateSize, IconName, Kbd, Shape};
use gpui::{
    App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

/// The widest the message is set: a few words to a line.
const WIDTH: f32 = 480.;
/// How far down the area the message starts, as a share of the area's
/// height: near the top, where a page starts, and not in the middle of
/// nothing.
const FROM_TOP: f32 = 0.12;

#[derive(IntoElement)]
pub struct StoppedPage {
    stoppage: Stoppage,
    /// The keys that reload, shown beside the button that does.
    reload: Option<SharedString>,
    on_intent: IntentHandler,
}

impl StoppedPage {
    pub fn new(stoppage: Stoppage, keymap: &Keymap, on_intent: IntentHandler) -> Self {
        Self {
            stoppage,
            reload: shortcut(keymap, Command::Reload),
            on_intent,
        }
    }
}

/// What is said of a page that stopped working: what happened, then what to
/// do. Neither the page's fault nor the user's is looked for.
pub fn words(stoppage: Stoppage) -> (&'static str, &'static str) {
    match stoppage {
        Stoppage::Failed => ("This page stopped working", "Reload it to open it again."),
        Stoppage::OutOfMemory => (
            "This page ran out of memory",
            "Closing other tabs leaves it more room. Reload it to open it again.",
        ),
        Stoppage::ClosedFromOutside => (
            "This page was stopped",
            "Something outside the browser ended it. Reload it to open it again.",
        ),
    }
}

impl RenderOnce for StoppedPage {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (title, hint) = words(self.stoppage);
        let on_intent = self.on_intent;
        let message = EmptyState::new(title)
            .size(EmptyStateSize::Block)
            .icon(IconName::File)
            .hint(hint)
            .action(
                Button::new("stopped-page-reload")
                    .label("Reload")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Run(Command::Reload), window, cx)
                    }),
            )
            .when_some(self.reload, |message, keys| message.action(Kbd::new(keys)));
        div()
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .overflow_hidden()
            .child(div().flex_none().h(relative(FROM_TOP)))
            .child(div().flex_none().w(px(WIDTH)).max_w_full().child(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Stoppage; 3] = [
        Stoppage::Failed,
        Stoppage::OutOfMemory,
        Stoppage::ClosedFromOutside,
    ];

    #[test]
    fn each_way_of_stopping_is_told_apart() {
        let titles: std::collections::HashSet<_> =
            ALL.iter().map(|stoppage| words(*stoppage).0).collect();
        assert_eq!(titles.len(), ALL.len());
    }

    #[test]
    fn what_is_said_is_plain_and_ends_on_what_to_do() {
        for stoppage in ALL {
            let (title, hint) = words(stoppage);
            // A title is a few words, not a sentence that stops.
            assert!(!title.ends_with('.'), "{title}");
            assert!(title.starts_with("This page "), "{title}");
            // The hint ends on the one thing to do, named as the button is.
            assert!(hint.ends_with("Reload it to open it again."), "{hint}");
            for text in [title, hint] {
                assert!(!text.contains('!'), "{text}");
                // Keys are shown as keys, never written into the sentence.
                assert!(!text.contains("Ctrl") && !text.contains("F5"), "{text}");
            }
        }
    }
}
