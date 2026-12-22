//! fndn's card: a surface on a hairline ring that groups what belongs
//! together, under an optional header.
//!
//! Its parts stand on their own too ([`CardHeader`], [`CardBody`],
//! [`CardFooter`]), for a surface that is a card in all but its shadow: a
//! popover laid out as one.

use crate::{ActiveTheme as _, Elevated as _, Kbd, KbdVariant, elevation, tokens};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

#[derive(IntoElement, Default)]
pub struct Card {
    title: Option<SharedString>,
    description: Option<AnyElement>,
    action: Option<AnyElement>,
    danger: bool,
    fill: bool,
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

    /// Ends the header with `action`, such as the button that adds to what
    /// the card lists. The description is then under the title.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// Says more beside the title. Shown only with one.
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    /// A card of actions that cannot be undone: its title says so in red.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// Takes the room left in a column of its parent: cards side by side
    /// in a row end level.
    pub fn fill(mut self) -> Self {
        self.fill = true;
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
        // A card with nothing under its header has no rule under it: the
        // rule would lie on the card's own edge.
        let alone = self.children.is_empty();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .when(self.fill, |card| card.flex_1())
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .when_some(self.title, |card, title| {
                card.child(
                    CardHeader::new(title)
                        .when_some(self.description, CardHeader::description)
                        .when_some(self.action, CardHeader::action)
                        .when(self.danger, CardHeader::danger)
                        .when(alone, CardHeader::unruled),
                )
            })
            .children(self.children)
            // Over what it holds: a footer's fill stops at the ring.
            .elevated(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().card),
            )
    }
}

/// The head of a card: its title, and a few words beside it, or under it
/// when the header ends with an action.
#[derive(IntoElement)]
pub struct CardHeader {
    title: SharedString,
    description: Option<AnyElement>,
    action: Option<AnyElement>,
    keys: Option<SharedString>,
    danger: bool,
    /// No rule under it: nothing follows it in its card.
    unruled: bool,
}

impl CardHeader {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            action: None,
            keys: None,
            danger: false,
            unruled: false,
        }
    }

    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.description = Some(description.into_any_element());
        self
    }

    /// Ends the header with `action`, and puts the description under the
    /// title.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }

    /// The keys that bring the keyboard to the card, shown as a key hint at
    /// the end of the header.
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// Nothing follows the header in its card: no rule under it.
    pub fn unruled(mut self) -> Self {
        self.unruled = true;
        self
    }

    /// The title says in red that what is under it cannot be undone.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

impl RenderOnce for CardHeader {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let (under, beside) = match self.action {
            Some(_) => (self.description, None),
            None => (None, self.description),
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .py(px(10.))
            .px(px(tokens::SPACE_3))
            .when(!self.unruled, |header| {
                header.border_b_1().border_color(colors.line)
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(if self.danger { colors.red } else { colors.ink })
                    .child(self.title)
                    .when_some(under, |title, description| {
                        title.child(
                            div()
                                .font_weight(FontWeight::NORMAL)
                                .text_color(colors.ink_2)
                                .child(description),
                        )
                    }),
            )
            .when_some(beside, |header, description| {
                header.child(
                    div()
                        .min_w_0()
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(description),
                )
            })
            .when_some(self.action, |header, action| {
                header.child(div().flex_none().child(action))
            })
            .when_some(self.keys, |header, keys| {
                header.child(
                    div()
                        .flex_none()
                        .text_color(colors.ink_3)
                        .child(Kbd::new(keys).variant(KbdVariant::Plain)),
                )
            })
    }
}

/// The foot of a card, on the inset fill: where its actions go.
#[derive(IntoElement, Default)]
pub struct CardFooter {
    children: Vec<AnyElement>,
}

impl CardFooter {
    pub fn new() -> Self {
        Self::default()
    }
}

impl ParentElement for CardFooter {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for CardFooter {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .p(px(10.))
            .border_t_1()
            .border_color(colors.line)
            // It is the last part: it rounds the corners it fills.
            .rounded_b(px(tokens::RADIUS_CARD))
            .bg(colors.inset)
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
