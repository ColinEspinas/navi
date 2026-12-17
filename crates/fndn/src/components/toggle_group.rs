//! fndn's toggle group in its ghost look: a row of toggles, borderless and
//! 2px apart, of which one stays pressed, as the alignments of a text.
//!
//! Each toggle is fndn's Button, ghost and square with an icon alone, named
//! by its tooltip. The one chosen keeps the pressed fill whether the pointer
//! is on it or not, and the ink of a muted group. The row wraps when it has
//! more toggles than room.

use crate::{Button, ButtonSize, ButtonVariant, IconName, Shape};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce, Rgba,
    SharedString, Styled as _, Window, div, px,
};
use std::{rc::Rc, sync::Arc};

/// Between two toggles.
const GAP: f32 = 2.;

type ChooseHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

/// One toggle of a group.
pub struct Toggle {
    icon: IconName,
    label: SharedString,
    color: Option<Rgba>,
}

impl Toggle {
    /// A toggle that shows `icon`, and is named `label`.
    pub fn new(icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            icon,
            label: label.into(),
            color: None,
        }
    }

    /// Tints its icon: a toggle that stands for a colour.
    pub fn color(mut self, color: Rgba) -> Self {
        self.color = Some(color);
        self
    }
}

#[derive(IntoElement)]
pub struct ToggleGroup {
    id: ElementId,
    toggles: Vec<Toggle>,
    chosen: Option<usize>,
    size: ButtonSize,
    muted: bool,
    on_choose: Option<ChooseHandler>,
}

impl ToggleGroup {
    pub fn new(id: impl Into<ElementId>, toggles: Vec<Toggle>) -> Self {
        Self {
            id: id.into(),
            toggles,
            chosen: None,
            size: ButtonSize::Sm,
            muted: false,
            on_choose: None,
        }
    }

    /// The toggle that is pressed, by its place in the group.
    pub fn chosen(mut self, chosen: Option<usize>) -> Self {
        self.chosen = chosen;
        self
    }

    pub fn size(mut self, size: ButtonSize) -> Self {
        self.size = size;
        self
    }

    /// Quiet at rest: the toggles take the ink when hovered or pressed.
    pub fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Called with the place of the toggle the user pressed.
    pub fn on_choose(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ToggleGroup {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let id = Arc::new(self.id.clone());
        let toggles = self.toggles.into_iter().enumerate().map(|(at, toggle)| {
            let button = Button::new(ElementId::NamedChild(id.clone(), format!("{at}").into()))
                .icon(toggle.icon)
                .variant(ButtonVariant::Ghost)
                .size(self.size)
                .shape(Shape::Rounded)
                .open(self.chosen == Some(at))
                .tooltip(toggle.label, None::<SharedString>);
            let button = match toggle.color {
                Some(color) => button.icon_color(color),
                None => button,
            };
            let button = if self.muted { button.muted() } else { button };
            match self.on_choose.clone() {
                Some(choose) => button.on_click(move |_, window, cx| choose(at, window, cx)),
                None => button,
            }
        });
        div()
            .id(self.id)
            .flex()
            .flex_wrap()
            .max_w_full()
            .min_w_0()
            .items_center()
            .gap(px(GAP))
            .children(toggles)
    }
}
