//! segmented control — a choice between a few options, all in view.
//!
//! A track on the control height scale, with one thumb that glides to the
//! chosen segment: 28px segments in a 32px track. The segments are equal in
//! width, so the thumb needs no measuring and does not slide in on first
//! paint: each as wide as it is told, or, filling (fndn's `fill`), a share
//! of the width the control is given. It glides to a choice made from the keyboard as to one
//! made with the pointer.

use crate::{
    ActiveTheme as _, Elevated as _, Shape, elevation, focus,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    App, ElementId, FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton,
    ParentElement as _, Pixels, RenderOnce, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px, relative,
};
use std::{rc::Rc, sync::Arc};

const SEGMENT_HEIGHT: f32 = 28.;
/// The track's padding around the segments.
const PADDING: f32 = 2.;

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct SegmentedControl {
    id: ElementId,
    options: Vec<SharedString>,
    selected: usize,
    segment_width: Pixels,
    fill: bool,
    shape: Shape,
    on_change: Option<ChangeHandler>,
}

impl SegmentedControl {
    /// `selected` is the position of the chosen option.
    pub fn new(id: impl Into<ElementId>, selected: usize) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            selected,
            segment_width: px(76.),
            fill: false,
            shape: Shape::default(),
            on_change: None,
        }
    }

    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push(label.into());
        self
    }

    /// The width of every segment. Labels are not cut: give room for the
    /// longest.
    pub fn segment_width(mut self, width: Pixels) -> Self {
        self.segment_width = width;
        self
    }

    /// Fills the width it is given, its segments sharing it equally: for a
    /// control on a row of its own, as in a form.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    pub fn shape(mut self, shape: Shape) -> Self {
        self.shape = shape;
        self
    }

    /// Called with the position of the option the user chose. The control
    /// shows what it is given: the caller keeps the choice.
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SegmentedControl {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let radius = match self.shape {
            Shape::Pill => tokens::RADIUS_PILL,
            Shape::Rounded => tokens::RADIUS_CONTROL,
        };
        // Concentric: the thumb's corners are the track's less the padding.
        let thumb_radius = (radius - PADDING).max(0.);
        let segment_width = f32::from(self.segment_width);
        let (fill, count) = (self.fill, self.options.len().max(1) as f32);
        let place = motion::follow(
            part("thumb"),
            self.selected as f32,
            Timing::GLIDE,
            window,
            cx,
        );

        // One place in the order of the keys, the chosen option's, as a
        // group of radio buttons has: the arrows choose another.
        let keys = focus::handle(&self.id, self.on_change.is_some(), window, cx);
        let ring = focus::shows(&keys, window);
        let total = self.options.len();
        let selected = self.selected;
        let on_arrow = self.on_change.clone().map(|on_change| {
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(to) = arrowed(event.keystroke.key.as_str(), selected, total) else {
                    return;
                };
                cx.stop_propagation();
                if to != selected {
                    on_change(to, window, cx);
                }
            }
        });

        let options: Vec<_> = self
            .options
            .into_iter()
            .enumerate()
            .map(|(index, label)| {
                let key = ElementId::NamedInteger("segment".into(), index as u64);
                let (hovered, on_hover) = motion::hover(
                    ElementId::NamedChild(Arc::new(part("hover")), index.to_string().into()),
                    window,
                    cx,
                );
                let chosen = index == self.selected;
                let on_change = self.on_change.clone();
                div()
                    .id(key)
                    .flex()
                    .map(|option| match fill {
                        true => option.flex_1(),
                        false => option.flex_none().w(px(segment_width)),
                    })
                    .items_center()
                    .justify_center()
                    .h(px(SEGMENT_HEIGHT))
                    .whitespace_nowrap()
                    .text_color(if chosen {
                        colors.ink
                    } else {
                        mix(colors.ink_2, colors.ink, hovered)
                    })
                    .cursor_pointer()
                    .on_hover(on_hover)
                    .when_some(on_change.filter(|_| !chosen), |option, on_change| {
                        option.on_click(move |_, window, cx| on_change(index, window, cx))
                    })
                    .when(chosen, |option| {
                        option
                            .relative()
                            .track_focus(&keys)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                            .when(ring, |option| {
                                option.child(focus::ring(thumb_radius, colors.accent))
                            })
                    })
                    .child(label)
            })
            .collect();

        div()
            .id(self.id)
            .when_some(on_arrow, |track, on_arrow| track.on_key_down(on_arrow))
            .flex()
            .flex_none()
            .when(fill, |track| track.w_full())
            .p(px(PADDING))
            .rounded(px(radius))
            .bg(colors.field)
            .text_size(px(tokens::TEXT_SM))
            .font_weight(FontWeight::MEDIUM)
            .child(
                div()
                    .relative()
                    .flex()
                    .when(fill, |segments| segments.w_full())
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .map(|thumb| match fill {
                                true => thumb.left(relative(place / count)).w(relative(1. / count)),
                                false => thumb.left(px(segment_width * place)).w(px(segment_width)),
                            })
                            .h(px(SEGMENT_HEIGHT))
                            .rounded(px(thumb_radius))
                            .bg(colors.surface)
                            .elevated(px(thumb_radius), elevation(shadows.btn)),
                    )
                    .children(options),
            )
    }
}

/// The option an arrow, Home or End chooses from `selected`, of `total`:
/// the next or the previous around the ends, the first or the last. `None`
/// for any other key.
pub(crate) fn arrowed(key: &str, selected: usize, total: usize) -> Option<usize> {
    if total == 0 {
        return None;
    }
    let selected = selected.min(total - 1);
    Some(match key {
        "right" | "down" => (selected + 1) % total,
        "left" | "up" => (selected + total - 1) % total,
        "home" => 0,
        "end" => total - 1,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_go_from_option_to_option_around_the_ends() {
        assert_eq!(arrowed("right", 0, 3), Some(1));
        assert_eq!(arrowed("down", 2, 3), Some(0));
        assert_eq!(arrowed("left", 0, 3), Some(2));
        assert_eq!(arrowed("up", 1, 3), Some(0));
        assert_eq!(arrowed("home", 2, 3), Some(0));
        assert_eq!(arrowed("end", 0, 3), Some(2));
        assert_eq!(arrowed("enter", 0, 3), None);
        assert_eq!(arrowed("right", 0, 0), None);
    }
}
