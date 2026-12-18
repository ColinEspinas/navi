//! fndn's tabs, in their default look: a strip of labels where the selected
//! one sits on a filled pill that glides to the next selection.
//!
//! This is the strip alone. What it switches between is the caller's, which
//! draws the panel of the selected tab under it; panels swap at once.

use crate::{
    ActiveTheme as _,
    components::segmented_control::arrowed,
    focus,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Pixels, RenderOnce, SharedString, StatefulInteractiveElement as _,
    Styled as _, TextRun, Window, div, prelude::FluentBuilder as _, px,
};
use std::{rc::Rc, sync::Arc};

const HEIGHT: f32 = 26.;
const INSET: f32 = 8.;

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Tabs {
    id: ElementId,
    labels: Vec<SharedString>,
    selected: usize,
    on_change: Option<ChangeHandler>,
}

impl Tabs {
    /// A strip whose tab at `selected` is the one shown.
    pub fn new(id: impl Into<ElementId>, selected: usize) -> Self {
        Self {
            id: id.into(),
            labels: Vec::new(),
            selected,
            on_change: None,
        }
    }

    pub fn tab(mut self, label: impl Into<SharedString>) -> Self {
        self.labels.push(label.into());
        self
    }

    /// Called with the position of the tab the user chose.
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Tabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());

        // A tab is as wide as its label. The widths are worked out here, so
        // that the pill knows where each tab is without a frame to measure.
        let font = window.text_style().font();
        let widths: Vec<Pixels> = self
            .labels
            .iter()
            .map(|label| {
                let run = TextRun {
                    len: label.len(),
                    font: font.clone(),
                    color: colors.ink.into(),
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let line = window.text_system().shape_line(
                    label.clone(),
                    px(tokens::TEXT_SM),
                    &[run],
                    None,
                );
                line.width.ceil() + px(INSET * 2.)
            })
            .collect();
        let selected = self.selected.min(self.labels.len().saturating_sub(1));
        let left_of = |index: usize| {
            widths[..index]
                .iter()
                .fold(px(0.), |sum, width| sum + *width)
        };
        let timing = Timing::GLIDE;
        let (left, width) = match widths.get(selected) {
            Some(width) => (
                motion::follow(part("left"), left_of(selected).into(), timing, window, cx),
                motion::follow(part("width"), (*width).into(), timing, window, cx),
            ),
            None => (0., 0.),
        };
        // One place in the order of the keys, the selected tab's: the
        // arrows choose another.
        let keys = focus::handle(&self.id, self.on_change.is_some(), window, cx);
        let ringed = focus::shows(&keys, window);
        let total = self.labels.len();
        let on_arrow = self.on_change.clone().map(|on_change| {
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let key = event.keystroke.key.as_str();
                let Some(to) = arrowed(key, selected, total) else {
                    return;
                };
                cx.stop_propagation();
                if to != selected {
                    on_change(to, window, cx);
                }
            }
        });

        div()
            .id(self.id.clone())
            .when_some(on_arrow, |strip, on_arrow| strip.on_key_down(on_arrow))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(px(HEIGHT))
            .text_size(px(tokens::TEXT_SM))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(left))
                    .w(px(width))
                    .h(px(HEIGHT))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .bg(colors.field),
            )
            .children(self.labels.into_iter().enumerate().map(|(index, label)| {
                let key = |name: &'static str| {
                    ElementId::NamedChild(
                        Arc::new(ElementId::NamedInteger(name.into(), index as u64)),
                        format!("{:?}", self.id).into(),
                    )
                };
                let chosen = motion::follow(
                    key("chosen"),
                    if index == selected { 1. } else { 0. },
                    Timing::BASE,
                    window,
                    cx,
                );
                let (hovered, on_hover) = motion::hover(key("hover"), window, cx);
                div()
                    .id(key("tab"))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .w(widths[index])
                    .h(px(HEIGHT))
                    .rounded(px(tokens::RADIUS_CHIP))
                    // Hover is a colour, as on every single-choice strip.
                    .text_color(mix(colors.ink_2, colors.ink, chosen.max(hovered)))
                    .cursor_pointer()
                    .on_hover(on_hover)
                    .when(index == selected, |tab| {
                        tab.track_focus(&keys)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .when(ringed, |tab| {
                                tab.child(focus::ring(tokens::RADIUS_CHIP, colors.accent))
                            })
                    })
                    .child(label)
                    .when_some(self.on_change.clone(), |tab, on_change| {
                        tab.on_click(move |_, window, cx| on_change(index, window, cx))
                    })
            }))
    }
}
