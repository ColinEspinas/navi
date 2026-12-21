//! empty state — what a list, a table or a pane shows when there is nothing
//! in it: an icon, a title, a hint that says the next step, and what does it.
//!
//! A [row](EmptyStateSize::Row) sits in a list like one of its rows. A
//! [block](EmptyStateSize::Block) is a centred stack for a pane or the body
//! of a table.
//!
//! fndn fades an empty state in when it is shown again after having been
//! hidden, never when it is first drawn. Here one is drawn when there is
//! nothing to show and not drawn otherwise: it is always its first drawing,
//! so it does not fade.

use crate::{ActiveTheme as _, Elevated as _, Glyph, Icon, tokens};
use gpui::{
    AnyElement, App, BoxShadow, FontWeight, IntoElement, ParentElement as _, RenderOnce,
    SharedString, Styled as _, Window, div, point, prelude::FluentBuilder as _, px, relative,
};

/// The height of a row, that of an option row in a list.
const ROW_HEIGHT: f32 = 30.;
/// A block's icon stands in a tile this wide and high.
const TILE: f32 = 32.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmptyStateSize {
    /// One line as tall as the rows of the list it is in.
    #[default]
    Row,
    /// A centred stack: the icon in a tile, the title, the hint, and what to
    /// do next under them.
    Block,
}

/// Where a row's line starts. A block is always centred.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmptyStateAlign {
    /// With the text of the list.
    #[default]
    Start,
    /// In the middle: a message in a card, or under a filter.
    Center,
}

#[derive(IntoElement)]
pub struct EmptyState {
    title: SharedString,
    hint: Option<SharedString>,
    icon: Option<Glyph>,
    size: EmptyStateSize,
    align: EmptyStateAlign,
    actions: Vec<AnyElement>,
}

impl EmptyState {
    /// `title` is the message: what is not there.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            hint: None,
            icon: None,
            size: EmptyStateSize::default(),
            align: EmptyStateAlign::default(),
            actions: Vec::new(),
        }
    }

    /// The next step, in a few words.
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// An icon for what is not there. It is decoration: the title says it.
    pub fn icon(mut self, icon: impl Into<Glyph>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn size(mut self, size: EmptyStateSize) -> Self {
        self.size = size;
        self
    }

    /// Rows only.
    pub fn align(mut self, align: EmptyStateAlign) -> Self {
        self.align = align;
        self
    }

    /// What to do next: a small button whose label says what it does. Under
    /// a block's text, at the end of a row's line. Nothing here styles it; a
    /// second one stands beside the first.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let hint = self.hint.filter(|hint| !hint.is_empty());
        let actions = (!self.actions.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .children(self.actions)
        });
        let base = div()
            .flex()
            .min_w_0()
            .items_center()
            .text_size(px(tokens::TEXT_XS))
            .line_height(relative(1.3))
            .text_color(colors.ink_2);

        match self.size {
            EmptyStateSize::Row => base
                .flex_wrap()
                .gap_x(px(tokens::SPACE_2))
                // A hint that does not fit drops under the title.
                .gap_y(px(2.))
                .min_h(px(ROW_HEIGHT))
                .px(px(tokens::SPACE_2))
                .py(px(6.))
                .when(self.align == EmptyStateAlign::Center, |row| {
                    row.justify_center().text_center()
                })
                .children(self.icon.map(|icon| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .child(Icon::new(icon).size(px(14.)).color(colors.ink_3))
                }))
                .child(div().min_w_0().child(row_title(self.title, hint.is_some())))
                .children(hint.map(|hint| div().min_w_0().child(hint)))
                .children(actions.map(|actions| actions.ml_auto())),
            EmptyStateSize::Block => base
                .flex_col()
                .justify_center()
                .gap(px(tokens::SPACE_1))
                .px(px(tokens::SPACE_4))
                .py(px(32.))
                .text_center()
                .children(self.icon.map(|icon| {
                    // A square in the hover grey on a soft hairline: quiet
                    // in both themes.
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .size(px(TILE))
                        .mb(px(6.))
                        .rounded(px(tokens::RADIUS_CONTROL))
                        .bg(colors.hover)
                        .elevated(
                            px(tokens::RADIUS_CONTROL),
                            vec![BoxShadow {
                                color: colors.line_soft.into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(0.),
                                spread_radius: px(1.),
                                inset: false,
                            }],
                        )
                        .child(Icon::new(icon).size(px(15.)).color(colors.ink_3))
                }))
                .child(
                    div()
                        .min_w_0()
                        .max_w_full()
                        .text_size(px(tokens::TEXT_SM))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.ink)
                        .child(self.title),
                )
                .children(hint.map(|hint| div().min_w_0().max_w_full().child(hint)))
                // Centred under the text, 14px below it with the stack's gap.
                .children(actions.map(|actions| actions.justify_center().mt(px(10.)))),
        }
    }
}

/// A row's title as it is written: followed by a hint, it ends in a dot that
/// sets the two apart on the line.
fn row_title(title: SharedString, followed: bool) -> SharedString {
    if followed {
        format!("{title} ·").into()
    } else {
        title
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_sets_its_title_apart_from_the_hint_that_follows() {
        assert_eq!(row_title("No results".into(), true), "No results ·");
        assert_eq!(row_title("No results".into(), false), "No results");
    }
}
