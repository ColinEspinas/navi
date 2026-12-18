//! The permission prompt: a page asks to do something only the user can
//! allow, and waits for the answer.
//!
//! It floats over a corner of the page that asks, and does not stop the
//! user from going on with the page. It is a card as the blocker's panel is:
//! who asks in the header, a row for each thing asked for, and the answers
//! in the footer. It decides nothing: each answer is told to
//! the shell as an [`Intent`].
//!
//! The keys stay the page's while it shows. A command brings them to it:
//! the answer they are on wears the focus ring, Tab and the arrows go from
//! one to the next, Enter or Space gives it, and Escape puts the question
//! off.
//!
//! The engine's words for what a page asks are turned here into the user's,
//! and into the permissions the profile keeps decisions about.

use crate::shell::{Intent, IntentHandler};
use engine::{Permission, PermissionAnswer, PermissionRequestId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Elevated as _, Icon, IconName, Shape, elevation, tokens,
};
use gpui::{
    App, Bounds, FocusHandle, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, RenderOnce, SharedString, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

const WIDTH: f32 = 320.;
/// The radius of the prompt's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;
/// The glyph that stands for what is asked.
const GLYPH: f32 = 16.;

/// Told where the prompt is in the window each time it is drawn.
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// One time a page asked, as the prompt shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    pub request: PermissionRequestId,
    /// Who asks, as the user knows them: `example.org`.
    pub site: SharedString,
    pub permissions: Vec<Permission>,
    /// An answer other than "not now" is kept for the site.
    pub kept: bool,
}

/// The answers of the prompt, in the order they stand in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    NotNow,
    Refuse,
    Allow,
}

impl Choice {
    /// The answer the keys are on when they come to the prompt: the one
    /// that decides nothing.
    pub const FIRST: Choice = Choice::NotNow;

    pub fn answer(self) -> PermissionAnswer {
        match self {
            Choice::NotNow => PermissionAnswer::NotNow,
            Choice::Refuse => PermissionAnswer::Refuse,
            Choice::Allow => PermissionAnswer::Allow,
        }
    }

    /// The answer after this one, and the first after the last.
    pub fn next(self) -> Self {
        match self {
            Choice::NotNow => Choice::Refuse,
            Choice::Refuse => Choice::Allow,
            Choice::Allow => Choice::NotNow,
        }
    }

    /// The answer before this one, and the last before the first.
    pub fn previous(self) -> Self {
        match self {
            Choice::NotNow => Choice::Allow,
            Choice::Refuse => Choice::NotNow,
            Choice::Allow => Choice::Refuse,
        }
    }
}

#[derive(IntoElement)]
pub struct PermissionPrompt {
    asked: Asked,
    focus: FocusHandle,
    choice: Option<Choice>,
    shortcut: Option<SharedString>,
    on_intent: IntentHandler,
    on_bounds: BoundsHandler,
}

impl PermissionPrompt {
    /// `focus` is what has the keys while they are in the prompt.
    pub fn new(
        asked: Asked,
        focus: FocusHandle,
        on_intent: IntentHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            asked,
            focus,
            choice: None,
            shortcut: None,
            on_intent,
            on_bounds,
        }
    }

    /// The answer the keys are on, while they are in the prompt.
    pub fn choice(mut self, choice: Option<Choice>) -> Self {
        self.choice = choice;
        self
    }

    /// The keys that bring the keyboard to the prompt.
    pub fn shortcut(mut self, shortcut: Option<SharedString>) -> Self {
        self.shortcut = shortcut;
        self
    }

    fn answer(
        &self,
        answer: PermissionAnswer,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let (request, on_intent) = (self.asked.request, self.on_intent.clone());
        move |_, window, cx| on_intent(Intent::AnswerPermission(request, answer), window, cx)
    }
}

/// What a page asks for, as a row of the prompt says it: what the page
/// would do, in the user's terms.
pub fn said(permission: Permission) -> SharedString {
    match permission {
        Permission::Camera => "Use your camera".into(),
        Permission::Microphone => "Use your microphone".into(),
        Permission::Location => "Know your location".into(),
        Permission::Notifications => "Show notifications".into(),
        Permission::Clipboard => "Read what you copied".into(),
        Permission::ScreenCapture => "Record your screen".into(),
        Permission::Other(words) => capitalised(words).into(),
    }
}

/// The permission the profile keeps decisions about, for those it does.
pub fn kept(permission: Permission) -> Option<browser_core::permissions::Permission> {
    use browser_core::permissions::Permission as Kept;
    Some(match permission {
        Permission::Camera => Kept::Camera,
        Permission::Microphone => Kept::Microphone,
        Permission::Location => Kept::Location,
        Permission::Notifications => Kept::Notifications,
        Permission::Clipboard => Kept::Clipboard,
        Permission::ScreenCapture => Kept::ScreenCapture,
        Permission::Other(_) => return None,
    })
}

fn glyph(permission: Permission) -> IconName {
    match permission {
        Permission::Camera => IconName::Camera,
        Permission::Microphone => IconName::Microphone,
        Permission::Location => IconName::MapPin,
        Permission::Notifications => IconName::Bell,
        Permission::Clipboard => IconName::Copy,
        Permission::ScreenCapture => IconName::Monitor,
        Permission::Other(_) => IconName::Question,
    }
}

/// `words` with a capital first letter, as a row starts.
fn capitalised(words: &str) -> String {
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => String::new(),
    }
}

impl RenderOnce for PermissionPrompt {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let not_now = self.answer(PermissionAnswer::NotNow);
        let refuse = self.answer(PermissionAnswer::Refuse);
        let allow = self.answer(PermissionAnswer::Allow);
        let on_bounds = self.on_bounds;
        let on_key = {
            let (request, choice, on_intent) =
                (self.asked.request, self.choice, self.on_intent.clone());
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let Some(choice) = choice else { return };
                let keys = &event.keystroke;
                let held = &keys.modifiers;
                if held.control || held.alt || held.platform {
                    return;
                }
                let intent = match keys.key.as_str() {
                    "tab" if held.shift => Intent::ChooseAnswer(choice.previous()),
                    "tab" | "right" | "down" => Intent::ChooseAnswer(choice.next()),
                    "left" | "up" => Intent::ChooseAnswer(choice.previous()),
                    "enter" | "space" => Intent::AnswerPermission(request, choice.answer()),
                    // Putting the question off is always at hand.
                    "escape" => Intent::AnswerPermission(request, PermissionAnswer::NotNow),
                    _ => return,
                };
                cx.stop_propagation();
                on_intent(intent, window, cx);
            }
        };
        let header = CardHeader::new(format!("{} wants to", self.asked.site));

        let rows = self.asked.permissions.iter().map(|permission| {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(
                    Icon::new(glyph(*permission))
                        .size(px(GLYPH))
                        .color(colors.ink_3),
                )
                .child(div().flex_1().min_w_0().child(said(*permission)))
        });

        div()
            .id("permission-prompt")
            .track_focus(&self.focus)
            .on_key_down(on_key)
            .relative()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            // A press in the prompt is not one in the page under it.
            .occlude()
            // Where the prompt is: the page leaves the pointer to it there.
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            // The header and the rows under it read as one sentence: who
            // asks comes first, as it is what the answer depends on.
            .child(match self.shortcut {
                Some(shortcut) => header.keys(shortcut),
                None => header,
            })
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_2))
                        .children(rows)
                        .when(self.asked.kept, |body| {
                            body.child(
                                div()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child("Your choice is kept for this site."),
                            )
                        }),
                ),
            )
            .child(
                CardFooter::new()
                    // Every answer stands at the end, as in fndn's dialogs.
                    .child(div().flex_1())
                    .child(
                        Button::new("permission-not-now")
                            .label("Not now")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tab_stop(false)
                            .focused(self.choice == Some(Choice::NotNow))
                            .on_click(not_now),
                    )
                    .child(
                        Button::new("permission-refuse")
                            .label("Block")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tab_stop(false)
                            .focused(self.choice == Some(Choice::Refuse))
                            .on_click(refuse),
                    )
                    .child(
                        // Neither answer is the one to take: they weigh the same.
                        Button::new("permission-allow")
                            .label("Allow")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .tab_stop(false)
                            .focused(self.choice == Some(Choice::Allow))
                            .on_click(allow),
                    ),
            )
            // Over the footer: its fill stops at the ring.
            .elevated(px(RADIUS), elevation(shadows.raised))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_is_said_as_what_the_page_would_do() {
        assert_eq!(said(Permission::Camera), "Use your camera");
        assert_eq!(said(Permission::Location), "Know your location");
    }

    #[test]
    fn the_keys_go_around_the_answers_and_start_on_the_one_that_decides_nothing() {
        assert_eq!(Choice::FIRST.answer(), PermissionAnswer::NotNow);
        let order = [Choice::NotNow, Choice::Refuse, Choice::Allow];
        for (at, choice) in order.iter().enumerate() {
            assert_eq!(choice.next(), order[(at + 1) % 3]);
            assert_eq!(choice.next().previous(), *choice);
        }
    }

    #[test]
    fn decisions_are_kept_about_what_has_a_name() {
        assert_eq!(
            kept(Permission::Microphone),
            Some(browser_core::permissions::Permission::Microphone)
        );
        assert_eq!(kept(Permission::Other("control your MIDI devices")), None);
    }

    #[test]
    fn what_has_no_name_here_is_said_in_the_engines_words() {
        assert_eq!(
            said(Permission::Other("control your MIDI devices")),
            "Control your MIDI devices"
        );
        assert_eq!(said(Permission::Other("")), "");
    }
}
