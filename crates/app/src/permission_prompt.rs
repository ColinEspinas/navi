//! The permission prompt: a page asks to do something only the user can
//! allow, and waits for the answer.
//!
//! It floats over a corner of the page that asks, and does not stop the
//! user from going on with the page. It is a card as the blocker's panel is:
//! who asks in the header, a row for each thing asked for, and the answers
//! in the footer. It decides nothing: each answer is told to
//! the shell as an [`Intent`].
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
    App, Bounds, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    SharedString, Styled as _, Window, canvas, div, prelude::FluentBuilder as _, px,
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

#[derive(IntoElement)]
pub struct PermissionPrompt {
    asked: Asked,
    on_intent: IntentHandler,
    on_bounds: BoundsHandler,
}

impl PermissionPrompt {
    pub fn new(asked: Asked, on_intent: IntentHandler, on_bounds: BoundsHandler) -> Self {
        Self {
            asked,
            on_intent,
            on_bounds,
        }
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
        Permission::Location => "Know where you are".into(),
        Permission::Notifications => "Show you notifications".into(),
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
            .relative()
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .elevated(px(RADIUS), elevation(shadows.raised))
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
            .child(CardHeader::new(format!("{} asks to", self.asked.site)))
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
                                    .child("Your answer is kept for this site."),
                            )
                        }),
                ),
            )
            .child(
                CardFooter::new()
                    .child(
                        Button::new("permission-not-now")
                            .label("Not now")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(not_now),
                    )
                    // The answers that are kept stand together at the end.
                    .child(div().flex_1())
                    .child(
                        Button::new("permission-refuse")
                            .label("Refuse")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(refuse),
                    )
                    .child(
                        // Neither answer is the one to take: they weigh the same.
                        Button::new("permission-allow")
                            .label("Allow")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(allow),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_asked_is_said_as_what_the_page_would_do() {
        assert_eq!(said(Permission::Camera), "Use your camera");
        assert_eq!(said(Permission::Location), "Know where you are");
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
