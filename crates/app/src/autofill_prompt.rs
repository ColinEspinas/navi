//! The autofill prompt: the user sent a form with an address or a card in
//! it, and the browser offers to save it, or to update the one it has for
//! the same place or card.
//!
//! It is the password prompt's card (see [`crate::password_prompt`]), over
//! the same corner of the page: what is offered in the header, what would
//! be kept in the body, a card by its last four digits alone, the answers in
//! the footer. It decides nothing: each answer is told to the shell.

use crate::{
    password_prompt::{BoundsHandler, RADIUS},
    shell::{Intent, IntentHandler},
};
use browser_core::autofill::Kind;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, CardBody, CardFooter, CardHeader,
    Elevated as _, Icon, IconName, Shape, elevation, tokens,
};
use gpui::{
    App, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, canvas, div, px,
};

/// Wide enough for the three answers on one line, "Update" the longest.
const WIDTH: f32 = 344.;
const GLYPH: f32 = 16.;

/// What the prompt offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// Numbers the offer: an answer is to the offer it was given to.
    pub number: u64,
    pub kind: Kind,
    /// What the address or card is known by: a name, `Visa •••• 4242`.
    pub title: SharedString,
    /// Where the address is, or the name on the card and when it expires.
    pub description: SharedString,
    /// The browser has this address or card already, and offers to give
    /// it what the form had that it lacks.
    pub update: bool,
}

/// The answers of the prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Save,
    /// Never offer to save this kind on this site again.
    Never,
    NotNow,
}

#[derive(IntoElement)]
pub struct AutofillPrompt {
    offered: Offered,
    on_intent: IntentHandler,
    on_bounds: BoundsHandler,
}

impl AutofillPrompt {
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
        move |_, window, cx| on_intent(Intent::AnswerAutofillOffer(number, answer), window, cx)
    }
}

/// What the prompt asks, in its header.
pub fn question(offered: &Offered) -> &'static str {
    match (offered.kind, offered.update) {
        (Kind::Address, false) => "Save this address?",
        (Kind::Address, true) => "Update this address?",
        (Kind::Card, false) => "Save this card?",
        (Kind::Card, true) => "Update this card?",
    }
}

impl RenderOnce for AutofillPrompt {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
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
        let (first, second) = match self.offered.kind {
            Kind::Address => (IconName::User, IconName::MapPin),
            Kind::Card => (IconName::CreditCard, IconName::User),
        };
        let mut body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .child(row(first, self.offered.title.clone()));
        if !self.offered.description.is_empty() {
            body = body.child(row(second, self.offered.description.clone()));
        }
        div()
            .id("autofill-prompt")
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
            .child(CardHeader::new(question(&self.offered)))
            .child(CardBody::new().child(body))
            .child(
                CardFooter::new()
                    .child(
                        Button::new("autofill-never")
                            .label("Never for this site")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(self.answer(Answer::Never)),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("autofill-not-now")
                            .label("Not now")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(self.answer(Answer::NotNow)),
                    )
                    .child(
                        // Saving is what the prompt is for: the one main
                        // action.
                        Button::new("autofill-save")
                            .label(if self.offered.update {
                                "Update"
                            } else {
                                "Save"
                            })
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(self.answer(Answer::Save)),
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
    fn the_prompt_asks_for_what_it_offers() {
        let mut offered = Offered {
            number: 1,
            kind: Kind::Card,
            title: "Visa •••• 4242".into(),
            description: "Expires 04/28".into(),
            update: false,
        };
        assert_eq!(question(&offered), "Save this card?");
        offered.update = true;
        assert_eq!(question(&offered), "Update this card?");
        offered.kind = Kind::Address;
        assert_eq!(question(&offered), "Update this address?");
    }
}
