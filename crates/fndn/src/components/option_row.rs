//! option row — one row of a list the user picks from: search results, menu
//! items, suggestions.
//!
//! A row does not light up by itself: the rows of a list share one highlight,
//! which the list draws and glides between them. Put option rows in a
//! [`GlideList`](crate::GlideList) with rows as tall as [`OptionRow::HEIGHT`].
//!
//! In a list the arrows go through (a command bar, a select), the list
//! moves the highlight and the rows take no keys. In a list of a few rows
//! that open something, as in a popover, each row is a control Tab reaches
//! ([`OptionRow::tab_stop`]): it wears the focus ring inside its edge, and
//! Enter or Space press it.

use crate::{ActiveTheme as _, focus, tokens};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _,
    Window, div, prelude::FluentBuilder as _, px,
};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct OptionRow {
    id: ElementId,
    height: f32,
    leading: Option<AnyElement>,
    text: SharedString,
    description: Option<SharedString>,
    /// The label gives way to the description, and not the other way.
    description_stays: bool,
    description_mono: bool,
    meta: Option<AnyElement>,
    disabled: bool,
    danger: bool,
    tab_stop: bool,
    on_click: Option<ClickHandler>,
}

impl OptionRow {
    /// The large row of the option scale, in pixels.
    pub const HEIGHT: f32 = 36.;
    /// The height of a row in the list of a select or a menu.
    pub const HEIGHT_MD: f32 = 30.;
    /// The corners of a row, and of the highlight under it.
    pub const RADIUS: f32 = tokens::RADIUS_CHIP;

    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            height: Self::HEIGHT,
            leading: None,
            text: text.into(),
            description: None,
            description_stays: false,
            description_mono: false,
            meta: None,
            disabled: false,
            danger: false,
            tab_stop: false,
            on_click: None,
        }
    }

    /// What leads the row: an icon, or a site's own icon.
    /// Makes the row this tall instead of [`OptionRow::HEIGHT`]. The list it
    /// is in must be told the same.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn leading(mut self, leading: impl IntoElement) -> Self {
        self.leading = Some(leading.into_any_element());
        self
    }

    /// A second, quieter run after the label. It gives way to the label.
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// The description is what tells rows apart: it is shown whole, up to
    /// 70% of the row, and the label is cut before it.
    pub fn description_stays(mut self) -> Self {
        self.description_stays = true;
        self
    }

    /// The description is read letter by letter, as a password: it is set
    /// in the monospaced family.
    pub fn description_mono(mut self) -> Self {
        self.description_mono = true;
        self
    }

    /// A trailing note or shortcut.
    pub fn meta(mut self, meta: impl IntoElement) -> Self {
        self.meta = Some(meta.into_any_element());
        self
    }

    /// The row cannot be chosen now: it is faint and takes no press.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// The row destroys something: its label is in the red.
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }

    /// Tab reaches the row, which then wears the focus ring inside its edge,
    /// and Enter or Space press it: for a row of a list the arrows do not
    /// go through. A row that cannot be chosen is passed over.
    pub fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for OptionRow {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let reachable = self.tab_stop && !self.disabled && self.on_click.is_some();
        let id = self.id;
        let row = div().id(id.clone());
        let row = if reachable {
            focus::pressable(row, &id, Self::RADIUS, window, cx)
        } else {
            row
        };
        row.flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(self.height))
            .px(px(tokens::SPACE_2))
            .rounded(px(Self::RADIUS))
            .text_size(px(tokens::TEXT_DENSE))
            .text_color(if self.danger { colors.red } else { colors.ink })
            .map(|row| {
                if self.disabled {
                    row.opacity(0.5)
                } else {
                    row.cursor_pointer()
                        // Pressed: the background only, as every row.
                        .active(|style| style.bg(colors.hover_2))
                }
            })
            .when_some(self.leading, |row, leading| {
                row.child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .min_w(px(16.))
                        .h(px(16.))
                        .text_color(colors.ink_3)
                        .child(leading),
                )
            })
            .map(|row| match self.description {
                Some(description) if self.description_stays => row
                    .child(div().min_w_0().truncate().child(self.text))
                    .child(
                        div()
                            .flex_none()
                            .max_w(gpui::relative(0.7))
                            .truncate()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .when(self.description_mono, |run| {
                                run.font_family(cx.theme().mono_family())
                            })
                            .child(description),
                    ),
                // The label keeps up to 70% of the row: the description
                // gives way to it.
                Some(description) => row
                    .child(
                        div()
                            .min_w_0()
                            .max_w(gpui::relative(0.7))
                            .truncate()
                            .child(self.text),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .child(description),
                    ),
                // Alone, the label takes the free space.
                None => row.child(div().flex_1().min_w_0().truncate().child(self.text)),
            })
            .when_some(self.meta, |row, meta| {
                row.child(
                    div()
                        .flex_none()
                        .text_size(px(tokens::TEXT_2XS))
                        .text_color(colors.ink_2)
                        .child(meta),
                )
            })
            .when_some(self.on_click.filter(|_| !self.disabled), |row, handler| {
                row.on_click(handler)
            })
    }
}
