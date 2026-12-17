//! A group of settings: a heading, and its rows under it.
//!
//! The settings page is a surface already: a card on it would be a box in
//! a box. A group is drawn flat on the page instead, its heading over a
//! line and its rows divided by fainter ones, and the space between two
//! groups says where one ends. It is built as fndn's card is, so the
//! page reads the same either way.

use fndn::{ActiveTheme as _, tokens};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement, RenderOnce, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

#[derive(IntoElement, Default)]
pub struct Group {
    title: Option<SharedString>,
    description: Option<SharedString>,
    danger: bool,
    children: Vec<AnyElement>,
}

impl Group {
    pub fn new() -> Self {
        Self::default()
    }

    /// Names the group in its heading.
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Says more under the title. Shown only with one.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A group of actions that cannot be undone: its title says so in red.
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

impl ParentElement for Group {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Group {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .when_some(self.title, |group, title| {
                group.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        // As far in as the rows' own words, so they line up.
                        .px(px(tokens::SPACE_3))
                        .pb(px(tokens::SPACE_2))
                        .border_b_1()
                        .border_color(colors.line)
                        .child(
                            div()
                                .text_size(px(tokens::TEXT_MD))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if self.danger { colors.red } else { colors.ink })
                                .child(title),
                        )
                        .when_some(self.description, |heading, description| {
                            heading.child(
                                div()
                                    .text_size(px(tokens::TEXT_SM))
                                    .text_color(colors.ink_2)
                                    .child(description),
                            )
                        }),
                )
            })
            .children(self.children)
    }
}
