//! fndn's card: a surface on a hairline ring that groups what belongs
//! together, under an optional header.

use crate::{ActiveTheme as _, Elevated as _, elevation, tokens};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

#[derive(IntoElement, Default)]
pub struct Card {
    title: Option<SharedString>,
    description: Option<SharedString>,
    danger: bool,
    children: Vec<AnyElement>,
}

impl Card {
    pub fn new() -> Self {
        Self::default()
    }

    /// Names the card in a header.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Says more beside the title. Shown only with one.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A card of actions that cannot be undone: its title says so in red.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

impl ParentElement for Card {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Card {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .elevated(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().card),
            )
            .when_some(self.title, |card, title| {
                card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(tokens::SPACE_2))
                        .py(px(10.))
                        .px(px(tokens::SPACE_3))
                        .border_b_1()
                        .border_color(colors.line)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(tokens::TEXT_SM))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(if self.danger { colors.red } else { colors.ink })
                                .child(title),
                        )
                        .when_some(self.description, |header, description| {
                            header.child(
                                div()
                                    .min_w_0()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(description),
                            )
                        }),
                )
            })
            .children(self.children)
    }
}

/// A part of a card's content, inset as the card's header is.
#[derive(IntoElement, Default)]
pub struct CardBody {
    divided: bool,
    children: Vec<AnyElement>,
}

impl CardBody {
    pub fn new() -> Self {
        Self::default()
    }

    /// Draws a soft hairline under the part: it is one row of several.
    pub fn divided(mut self, divided: bool) -> Self {
        self.divided = divided;
        self
    }
}

impl ParentElement for CardBody {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for CardBody {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        div()
            .p(px(tokens::SPACE_3))
            .when(self.divided, |body| {
                body.border_b_1()
                    .border_color(cx.theme().colors().line_soft)
            })
            .children(self.children)
    }
}
