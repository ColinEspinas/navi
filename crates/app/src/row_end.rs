//! What stands at the end of a row of the sidebar: a square box, as far
//! from the row's end as from its top and bottom. A tab's close button, its
//! speaker and its pin, what is unread, a folder's caret and a live
//! folder's spinner are all in one, so that they line up and the titles end
//! on one line.

use crate::sidebar::ROW_HEIGHT;
use fndn::{
    ActiveTheme as _, Icon, IconName, Tooltip,
    motion::{self, faded, mix},
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The side of the box.
pub const SIZE: f32 = 20.;
/// The room between the box and the row's top, bottom and end.
pub const INSET: f32 = (ROW_HEIGHT - SIZE) / 2.;
/// The corners of the box, where it has a fill: they follow the row's, which
/// are around them.
pub const RADIUS: f32 = 3.;
/// The side of a glyph in the box.
pub const GLYPH: f32 = 14.;

/// `row`, with the room at its end that a box takes.
pub fn ending<T: Styled>(row: T) -> T {
    row.pr(px(INSET))
}

/// The box, with what it holds in its middle.
pub fn boxed() -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(SIZE))
}

type OnPress = Box<dyn Fn(&mut Window, &mut App)>;

/// A button of a row, a glyph in the box, quiet until the pointer is on it.
/// It fills the box alone, and takes the pointer over the whole height of
/// the row: past the square there is nothing else to press. The row keeps
/// the keys.
#[derive(IntoElement)]
pub struct RowButton {
    id: ElementId,
    icon: IconName,
    reach: f32,
    tooltip: Option<SharedString>,
    on_press: OnPress,
}

impl RowButton {
    pub fn new(
        id: impl Into<ElementId>,
        icon: IconName,
        on_press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            icon,
            reach: 0.,
            tooltip: None,
            on_press: Box::new(on_press),
        }
    }

    /// How much of [`INSET`], from 0 to 1, the button takes the pointer over
    /// past the box: all of it for the last of a row.
    pub fn reach(mut self, share: f32) -> Self {
        self.reach = INSET * share;
        self
    }

    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }
}

impl RenderOnce for RowButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let group = SharedString::from(format!("row-button-{:?}", self.id));
        let (hovered, on_hover) = motion::hover(
            ElementId::NamedChild(std::sync::Arc::new(self.id.clone()), "hover".into()),
            window,
            cx,
        );
        let on_press = self.on_press;
        div()
            .id(self.id)
            .group(group.clone())
            .flex()
            .flex_none()
            .items_center()
            .h(px(ROW_HEIGHT))
            .w(px(SIZE + self.reach))
            // The room it reaches over is the row's own.
            .mr(px(-self.reach))
            .cursor_pointer()
            .on_hover(on_hover)
            .on_click(move |_, window, cx| {
                // The row under the button would take the click as its own.
                cx.stop_propagation();
                on_press(window, cx);
            })
            .child(
                boxed()
                    .id("square")
                    .rounded(px(RADIUS))
                    .bg(faded(colors.hover, hovered))
                    .group_active(group, |square| square.bg(colors.hover_2))
                    .child(Icon::new(self.icon).size(px(GLYPH)).color(mix(
                        colors.ink_3,
                        colors.ink,
                        hovered,
                    ))),
            )
            .when_some(self.tooltip, |button, said| {
                button.tooltip(move |_, cx| Tooltip::build(said.clone(), None, cx))
            })
    }
}
