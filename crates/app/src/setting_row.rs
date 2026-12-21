//! The row of a setting: its name and what it does, and its control at the
//! end. Cards of settings are made of these, wherever they are shown.

use fndn::{ActiveTheme as _, CardBody, tokens};
use gpui::{
    AnyElement, App, IntoElement, ParentElement as _, RenderOnce, SharedString, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

#[derive(IntoElement)]
pub struct SettingRow {
    title: SharedString,
    /// A mark before the name, such as an agent's maker's.
    glyph: Option<fndn::Glyph>,
    /// What the setting does, in a sentence. A setting that its name says
    /// whole has none.
    hint: Option<SharedString>,
    /// What is wrong with what the row is about, said under what it does.
    problem: Option<SharedString>,
    /// How what the row is about stands, under its name: marks and words.
    detail: Option<AnyElement>,
    control: AnyElement,
    /// A line parts the row from the next.
    divided: bool,
    /// The control is taller than the name and what it does: they start at
    /// its top, and are not centred beside it.
    tall: bool,
    /// As dense as the row of a table, for a small card: less room above
    /// and under, and the name keeps less room beside its control.
    dense: bool,
}

impl SettingRow {
    pub fn new(
        title: impl Into<SharedString>,
        hint: impl Into<SharedString>,
        control: impl IntoElement,
    ) -> Self {
        Self {
            hint: Some(hint.into()),
            ..Self::named(title, control)
        }
    }

    /// A row whose name says all there is to say.
    pub fn named(title: impl Into<SharedString>, control: impl IntoElement) -> Self {
        Self {
            title: title.into(),
            glyph: None,
            hint: None,
            problem: None,
            detail: None,
            control: control.into_any_element(),
            divided: false,
            tall: false,
            dense: false,
        }
    }

    /// Says what is wrong with what the row is about, as a field says its
    /// error: under the words that say what it does, in red.
    /// Says how what the row is about stands, under its name.
    pub fn detail(mut self, detail: impl IntoElement) -> Self {
        self.detail = Some(detail.into_any_element());
        self
    }

    /// Puts `glyph` before the name.
    pub fn glyph(mut self, glyph: fndn::Glyph) -> Self {
        self.glyph = Some(glyph);
        self
    }

    pub fn problem(mut self, problem: Option<impl Into<SharedString>>) -> Self {
        self.problem = problem.map(Into::into);
        self
    }

    pub fn tall(mut self) -> Self {
        self.tall = true;
        self
    }

    pub fn divided(mut self, divided: bool) -> Self {
        self.divided = divided;
        self
    }

    /// For a small card, such as one that opens over the page: the row is
    /// as dense as a table's. Its control is to be of the small size.
    pub fn dense(mut self) -> Self {
        self.dense = true;
        self
    }
}

impl RenderOnce for SettingRow {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let content = div()
            .flex()
            .flex_wrap()
            .map(|row| {
                if self.tall {
                    row.items_start()
                } else {
                    row.items_center()
                }
            })
            .justify_between()
            .gap_x(px(tokens::SPACE_6))
            .gap_y(px(tokens::SPACE_2))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(if self.dense { 96. } else { 200. }))
                    .gap(px(2.))
                    // As fndn's settings recipe has them: the name in the
                    // body's weight, what it does a size smaller.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SPACE_2))
                            .text_color(colors.ink)
                            .children(self.glyph.map(|glyph| {
                                fndn::Icon::new(glyph).size(px(16.)).color(colors.ink)
                            }))
                            .child(self.title),
                    )
                    .when_some(self.hint, |name, hint| {
                        name.child(
                            div()
                                .text_size(px(if self.dense {
                                    tokens::TEXT_XS
                                } else {
                                    tokens::TEXT_SM
                                }))
                                .text_color(colors.ink_2)
                                .child(hint),
                        )
                    })
                    .when_some(self.detail, |name, detail| name.child(detail))
                    .when_some(self.problem, |name, problem| {
                        name.child(
                            div()
                                .text_size(px(tokens::TEXT_SM))
                                .text_color(colors.red)
                                .child(problem),
                        )
                    }),
            )
            // A tall control, as pictures to choose from, takes a line of its
            // own, as wide as the row, where they wrap.
            .child(
                div()
                    .flex_none()
                    .when(self.tall, |control| control.w_full())
                    .child(self.control),
            );
        if self.dense {
            // A table's row: 35px, 12px in from the sides.
            div()
                .px(px(tokens::SPACE_3))
                .py(px(tokens::SPACE_2))
                .when(self.divided, |row| {
                    row.border_b_1().border_color(colors.line_soft)
                })
                .child(content)
                .into_any_element()
        } else {
            CardBody::new()
                .divided(self.divided)
                .child(content)
                .into_any_element()
        }
    }
}
