//! The password prompt: the user signed in to a page, and the browser
//! offers to save the password in their password manager, or to update the
//! one it has under the same name.
//!
//! It floats over a corner of the page as the permission prompt does, and
//! is drawn the same way: what is offered in the header, the name, a hidden
//! password and where it goes in the body, the answers in the footer. With
//! two managers connected, the body has the user choose between them. It
//! decides nothing: each answer is told to the shell.
//!
//! The name and the password are fields, as in Chrome and 1Password: a page
//! does not always say which of its fields was the name, and it is seen
//! here before it is saved wrong. The page keeps the keys as the prompt
//! comes; a press in a field, or the keys that go to a prompt, bring them
//! here. Tab goes through its controls, Enter in a field saves, and Escape
//! gives the keys back to the page.

use crate::shell::{Intent, IntentHandler};
use browser_core::passwords::manager::ManagerId;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Elevated as _, Field, Icon, IconName, InputGroup, PasswordInput, Select, Shape, TextField,
    elevation, focus, tokens,
};
use gpui::{
    App, Bounds, Entity, FocusHandle, Focusable as _, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, Pixels, RenderOnce, SharedString, Styled as _,
    Window, canvas, div, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

const WIDTH: f32 = 320.;
/// The radius of the prompt's corners.
pub const RADIUS: f32 = tokens::RADIUS_CARD;
const GLYPH: f32 = 16.;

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
    /// The password is one the browser made.
    pub strong: bool,
}

/// What the user can change before it is saved, and what has the keys.
#[derive(Clone)]
pub struct Fields {
    pub username: Entity<TextField>,
    pub password: Entity<TextField>,
    /// What holds the controls of the prompt.
    pub scope: FocusHandle,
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
    fields: Fields,
    on_intent: IntentHandler,
    on_bounds: BoundsHandler,
}

impl PasswordPrompt {
    pub fn new(
        offered: Offered,
        fields: Fields,
        on_intent: IntentHandler,
        on_bounds: BoundsHandler,
    ) -> Self {
        Self {
            offered,
            fields,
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
    } else if offered.strong {
        "Save strong password?".into()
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
        let Fields {
            username,
            password,
            scope,
        } = self.fields.clone();
        let (username_focus, password_focus) =
            (username.focus_handle(cx), password.focus_handle(cx));
        let takes_keys = {
            let on_intent = self.on_intent.clone();
            move |_: &gpui::MouseDownEvent, window: &mut Window, cx: &mut App| {
                on_intent(Intent::TypeInPasswordOffer(true), window, cx)
            }
        };
        // Nothing is saved without a password.
        let empty = password.read(cx).text().is_empty();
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
        let on_key = {
            let number = self.offered.number;
            let on_intent = self.on_intent.clone();
            let in_field = [username_focus.clone(), password_focus.clone()];
            let scope = scope.clone();
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if let Some(forward) = focus::tabbed(event) {
                    focus::cycle(&scope, forward, window, cx);
                } else if event.keystroke.modifiers.modified() {
                    return;
                } else if event.keystroke.key == "escape" {
                    on_intent(Intent::TypeInPasswordOffer(false), window, cx);
                } else if let ("enter", Some(to), false) = (event.keystroke.key.as_str(), to, empty)
                    && in_field.iter().any(|field| field.is_focused(window))
                {
                    let answer = Answer::Save(to);
                    on_intent(Intent::AnswerPasswordOffer(number, answer), window, cx);
                } else {
                    return;
                }
                cx.stop_propagation();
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
                .disabled(empty)
                .on_click(self.answer(Answer::Save(to)))
        });
        div()
            .id("password-prompt")
            .track_focus(&scope)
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
            .child(CardHeader::new(question(&self.offered)).description(self.offered.site.clone()))
            .child(
                CardBody::new().child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_3))
                        // The login updated is the one it names.
                        .when(self.offered.update, |body| {
                            let name = match self.offered.username.as_ref() {
                                "" => "No username".into(),
                                _ => self.offered.username.clone(),
                            };
                            body.child(row(IconName::User, name))
                        })
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(tokens::SPACE_3))
                                .on_mouse_down(MouseButton::Left, takes_keys)
                                .when(!self.offered.update, |fields| {
                                    fields.child(
                                        Field::new(
                                            "password-prompt-username-label",
                                            "Username",
                                            InputGroup::new("password-prompt-username", username),
                                        )
                                        .focus(&username_focus),
                                    )
                                })
                                .child(
                                    Field::new(
                                        "password-prompt-password-label",
                                        if self.offered.update {
                                            "New password"
                                        } else {
                                            "Password"
                                        },
                                        PasswordInput::new("password-prompt-password", password)
                                            .shape(Shape::Rounded),
                                    )
                                    .focus(&password_focus),
                                ),
                        )
                        .child(place),
                ),
            )
            .child(
                CardFooter::new()
                    // Not for an update, as in Chrome: the site has a login
                    // saved already, and the user meant to.
                    .when(!self.offered.update, |footer| {
                        footer.child(
                            Button::new("password-never")
                                .label("Never for this site")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(self.answer(Answer::Never)),
                        )
                    })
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
            strong: false,
        };
        assert_eq!(question(&offered), "Save password?");
        offered.strong = true;
        assert_eq!(question(&offered), "Save strong password?");
        offered.update = true;
        assert_eq!(question(&offered), "Update password?");
    }
}
