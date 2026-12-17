//! page header — the strip at the top of a page's content: its title, a
//! description under it, and the actions at the end of the title's line.
//!
//! fndn's `page` size: the title 20px semibold on a 28px line, the
//! description 13px in the second ink. No padding and no edge of its own:
//! it sits in the page's content column, which gives the inset and the gap
//! to what follows. Its `pane` size and its back link are not ported: no
//! view here has a use for them yet.
//!
//! Nothing is cut: the title and the description wrap. The text keeps at
//! least 10rem beside the actions; when they do not fit beside that, they
//! drop to their own line under the text, at its start. Static: nothing in
//! it moves.

use crate::{ActiveTheme as _, tokens};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, div, px, rems,
};

#[derive(IntoElement)]
pub struct PageHeader {
    title: SharedString,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl PageHeader {
    /// `title` is the page's one title.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            actions: Vec::new(),
        }
    }

    /// What the page is for, in a sentence, under the title.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What the page offers to do as a whole: a small button, at the end of
    /// the title's line. Nothing here styles it; a second one stands beside
    /// the first.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for PageHeader {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let text = div()
            .flex()
            .flex_col()
            .flex_grow(1.)
            .flex_shrink(1.)
            .flex_basis(rems(10.))
            .min_w_0()
            .gap(px(tokens::SPACE_1))
            .child(
                div()
                    .text_size(px(tokens::TEXT_XL))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
                    .child(self.title),
            )
            .children(
                self.description
                    .filter(|text| !text.is_empty())
                    .map(|text| {
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .line_height(px(20.))
                            .text_color(colors.ink_2)
                            .child(text)
                    }),
            );
        let actions = (!self.actions.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .min_w_0()
                .max_w_full()
                .gap(px(tokens::SPACE_2))
                .children(self.actions)
        });
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .items_start()
            .min_w_0()
            .gap_x(px(tokens::SPACE_4))
            .gap_y(px(tokens::SPACE_3))
            .child(text)
            .children(actions)
    }
}
