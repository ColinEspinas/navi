//! A group of settings is fndn's card: its title in its header and its rows
//! under it. The page under the cards is the darker canvas, so each card
//! stands out from it by its surface and its ring, as in fndn's settings
//! recipe.
//!
//! The group keeps its title, by which the command bar brings it into view:
//! see [`super::finding`].

use fndn::Card;
use gpui::{
    AnyElement, App, IntoElement, ParentElement, RenderOnce, SharedString, Styled as _, Window, div,
};

#[derive(IntoElement)]
pub struct Group {
    card: Card,
    title: Option<SharedString>,
}

impl Group {
    pub fn new() -> Self {
        Self {
            card: Card::new(),
            title: None,
        }
    }

    /// Names the group in its header.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        let title = title.into();
        self.card = self.card.title(title.clone());
        self.title = Some(title);
        self
    }

    /// Says more beside the title.
    pub fn description(mut self, description: impl IntoElement) -> Self {
        self.card = self.card.description(description);
        self
    }
}

impl Group {
    /// Ends the header with `action`; the description goes under the title.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.card = self.card.action(action);
        self
    }
}

impl ParentElement for Group {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.card.extend(elements);
    }
}

impl RenderOnce for Group {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        // Laid out as the card alone would be, in the column of cards.
        div()
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .child(self.card)
            .children(super::finding::brought_into_view(self.title.as_ref(), cx))
    }
}
