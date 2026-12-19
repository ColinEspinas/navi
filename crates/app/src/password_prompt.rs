//! The password prompt: the user signed in to a page, and the browser
//! offers to save the password in their password manager, or to update the
//! one it has under the same name.
//!
//! It floats over a corner of the page as the permission prompt does, and
//! is drawn the same way: what is offered in the header, the name, a hidden
//! password and where it goes in the body, the answers in the footer. With
//! two managers connected, the body has the user choose between them. It
//! decides nothing: each answer is told to the shell.

use crate::shell::{Intent, IntentHandler};
use browser_core::passwords::manager::ManagerId;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Elevated as _, Icon, IconName, Select, Shape, elevation, tokens,
};
use gpui::{
    App, Bounds, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    SharedString, Styled as _, Window, canvas, div, px,
};
use std::rc::Rc;

const WIDTH: f32 = 320.;
/// The radius of the prompt's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;
const GLYPH: f32 = 16.;
/// How a password is shown in the prompt: never as it is.
const HIDDEN: &str = "••••••••";

/// Told where the prompt is in the window each time it is drawn.
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// What the prompt offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// Numbers the offer: an answer is to the offer it was given to.
    pub number: u64,
    /// The site signed in to, as the user knows it: `example.org`.
    pub site: SharedString,
    pub username: SharedString,
    /// Where the login can go, and how each place is named: one when the
    /// offer is to update the login a manager has.
    pub to: Vec<(ManagerId, SharedString)>,
    /// The place of `to` chosen as the prompt opens: where the user saved
    /// last.
    pub chosen: usize,
    /// The manager has a password under this name for this site, and the
    /// offer is to change it.
    pub update: bool,
}

/// The answers of the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Save, or update, in this manager.
    Save(ManagerId),
    /// Never offer to save on this site again.
    Never,
    NotNow,
}

#[derive(IntoElement)]
pub struct PasswordPrompt {
    offered: Offered,
    on_intent: IntentHandler,
    on_bounds: BoundsHandler,
}

impl PasswordPrompt {
    pub fn new(offered: Offered, on_intent: IntentHandler, on_bounds: BoundsHandler) -> Self {
        Self {
            offered,
            on_intent,
            on_bounds,
        }
    }

    fn answer(
        &self,
        answer: Answer,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
        let (number, on_intent) = (self.offered.number, self.on_intent.clone());
        move |_, window, cx| on_intent(Intent::AnswerPasswordOffer(number, answer), window, cx)
    }
}

/// What the prompt asks, in its header; the site is said under it.
pub fn question(offered: &Offered) -> SharedString {
    if offered.update {
        "Update password?".into()
    } else {
        "Save password?".into()
    }
}

impl RenderOnce for PasswordPrompt {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let on_bounds = self.on_bounds.clone();
        let row = |glyph: IconName, text: SharedString| {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(Icon::new(glyph).size(px(GLYPH)).color(colors.ink_3))
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let username = if self.offered.username.is_empty() {
            SharedString::from("No username")
        } else {
            self.offered.username.clone()
        };
        // Which of two managers the user chose: the prompt's own, for this
        // offer.
        let chosen =
            window.use_keyed_state(("password-prompt-to", self.offered.number as usize), cx, {
                let chosen = self.offered.chosen;
                move |_, _| chosen
            });
        let at = (*chosen.read(cx)).min(self.offered.to.len().saturating_sub(1));
        let to = self.offered.to.get(at).map(|(manager, _)| *manager);
        // Where the login goes: a row like the others, its name, or a
        // choice of the places when there are several.
        let place = match self.offered.to.as_slice() {
            [(_, name)] => row(IconName::Database, name.clone()).into_any_element(),
            several => {
                let select = several
                    .iter()
                    .fold(
                        Select::new("password-prompt-manager", at, px(0.)).fill(),
                        |select, (_, name)| select.option(name.clone()),
                    )
                    .on_change(move |index, _, cx| {
                        chosen.update(cx, |chosen, cx| {
                            *chosen = index;
                            cx.notify();
                        })
                    });
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(
                        Icon::new(IconName::Database)
                            .size(px(GLYPH))
                            .color(colors.ink_3),
                    )
                    .child(div().flex_1().min_w_0().child(select))
                    .into_any_element()
            }
        };
        let save = to.map(|to| {
            // Saving is what the prompt is for: the one main action.
            Button::new("password-save")
                .label(if self.offered.update {
                    "Update"
                } else {
                    "Save"
                })
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .on_click(self.answer(Answer::Save(to)))
        });
        div()
            .id("password-prompt")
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
            .child(CardHeader::new(question(&self.offered)).description(self.offered.site.clone()))
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_2))
                        .child(row(IconName::User, username))
                        .child(row(IconName::Lock, HIDDEN.into()))
                        .child(place),
                ),
            )
            .child(
                CardFooter::new()
                    .child(
                        Button::new("password-never")
                            .label("Never for this site")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(self.answer(Answer::Never)),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("password-not-now")
                            .label("Not now")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(self.answer(Answer::NotNow)),
                    )
                    .children(save),
            )
            // Over the footer: its fill stops at the ring.
            .elevated(px(RADIUS), elevation(shadows.raised))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_asks_to_update_a_password_the_manager_has_under_the_same_name() {
        let mut offered = Offered {
            number: 1,
            site: "example.com".into(),
            username: "ada".into(),
            to: vec![(ManagerId::OnePassword, "1Password · Private".into())],
            chosen: 0,
            update: false,
        };
        assert_eq!(question(&offered), "Save password?");
        offered.update = true;
        assert_eq!(question(&offered), "Update password?");
    }
}
