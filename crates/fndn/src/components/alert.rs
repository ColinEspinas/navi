//! fndn's alert: a message that sits in the page, with an icon, a title,
//! a description and actions under them.
//!
//! As fndn's recipe has it: the box is a card's (neutral is the card on the
//! surface), the other tones fill with their tint, and only the icon takes
//! the tone's colour, the words staying in ink and ink-2. The icon sits on
//! the title's first line, however many lines the text wraps to. Static:
//! nothing moves.

use crate::{ActiveTheme as _, Elevated as _, Icon, IconName, elevation, tokens};
use gpui::{
    AnyElement, App, FontWeight, IntoElement, ParentElement as _, RenderOnce, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

/// The tone of an alert, one of the status tones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertTone {
    /// The card, on the surface.
    #[default]
    Neutral,
    Accent,
    Green,
    Orange,
    Red,
}

#[derive(IntoElement)]
pub struct Alert {
    tone: AlertTone,
    title: Option<SharedString>,
    description: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl Alert {
    pub fn new(tone: AlertTone) -> Self {
        Self {
            tone,
            title: None,
            description: None,
            actions: Vec::new(),
        }
    }

    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// A button under the text, `sm`, in the order given.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for Alert {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let (fill, glyph, icon) = match self.tone {
            AlertTone::Neutral => (colors.surface, colors.ink_3, IconName::Info),
            AlertTone::Accent => (colors.accent_tint, colors.accent, IconName::Info),
            AlertTone::Green => (colors.green_tint, colors.green, IconName::CheckCircle),
            AlertTone::Orange => (colors.orange_tint, colors.orange, IconName::Warning),
            AlertTone::Red => (colors.red_tint, colors.red, IconName::WarningCircle),
        };
        div()
            .flex()
            .items_start()
            .gap(px(10.))
            .min_w_0()
            .p(px(tokens::SPACE_3))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(fill)
            .when(self.tone == AlertTone::Neutral, |alert| {
                alert.elevated(
                    px(tokens::RADIUS_CARD),
                    elevation(cx.theme().shadows().card),
                )
            })
            .text_size(px(tokens::TEXT_SM))
            .line_height(px(20.))
            .text_color(colors.ink)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(20.))
                    .child(Icon::new(icon).size(px(16.)).color(glyph)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .when_some(self.title, |content, title| {
                        content.child(div().font_weight(FontWeight::MEDIUM).child(title))
                    })
                    .when_some(self.description, |content, description| {
                        content.child(div().text_color(colors.ink_2).child(description))
                    })
                    .when(!self.actions.is_empty(), |content| {
                        content.child(
                            div()
                                .flex()
                                .flex_wrap()
                                .items_center()
                                .gap(px(tokens::SPACE_2))
                                .mt(px(10.))
                                .children(self.actions),
                        )
                    }),
            )
    }
}
