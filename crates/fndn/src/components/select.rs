//! fndn's select: a field-like trigger that shows the chosen option, and a
//! raised list of the options that drops from it.
//!
//! The list shows over whatever is around the trigger and closes when one of
//! its options is chosen or the pointer is pressed anywhere else.

use crate::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, OptionRow,
    components::input_group::focus_ring,
    elevation,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, anchored, deferred, div,
    point, prelude::FluentBuilder as _, px,
};
use std::{rc::Rc, sync::Arc};

const HEIGHT: f32 = 32.;
const INSET: f32 = 10.;
/// The room between the trigger and its list.
const GAP: f32 = 4.;
/// A list is never narrower than this, however narrow its trigger.
const MIN_LIST_WIDTH: f32 = 120.;
const MAX_LIST_HEIGHT: f32 = 360.;

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    options: Vec<SharedString>,
    selected: usize,
    width: Pixels,
    on_change: Option<ChangeHandler>,
}

impl Select {
    /// A select `width` wide that shows the option at `selected`.
    pub fn new(id: impl Into<ElementId>, selected: usize, width: Pixels) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            selected,
            width,
            on_change: None,
        }
    }

    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push(label.into());
        self
    }

    /// Called with the position of the option the user chose.
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let open = window.use_keyed_state(part("open"), cx, |_, _| false);
        let is_open = *open.read(cx);
        let set_open = move |to: bool| {
            let open = open.clone();
            move |_: &mut Window, cx: &mut App| {
                open.update(cx, |open, cx| {
                    *open = to;
                    cx.notify();
                })
            }
        };

        // The list comes with a fade and leaves with a shorter one.
        let shown = motion::follow(
            part("shown"),
            if is_open { 1. } else { 0. },
            if is_open {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        let turned = motion::follow(
            part("caret"),
            if is_open { 1. } else { 0. },
            Timing::MOVE,
            window,
            cx,
        );
        let (hovered, on_hover) = motion::hover(part("hover"), window, cx);

        let (fill, shadow) = if is_open {
            (
                colors.surface,
                focus_ring(colors.accent, colors.accent_tint),
            )
        } else {
            (
                mix(colors.field, colors.hover, hovered),
                elevation(shadows.hairline),
            )
        };
        let value = self.options.get(self.selected).cloned().unwrap_or_default();
        let trigger = div()
            .id(part("trigger"))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .w_full()
            .h(px(HEIGHT))
            .pl(px(INSET))
            // The caret's side is 2px tighter than the text's.
            .pr(px(INSET - 2.))
            .rounded(px(tokens::RADIUS_CONTROL))
            .bg(fill)
            .elevated(px(tokens::RADIUS_CONTROL), shadow)
            .text_size(px(tokens::TEXT_MD))
            .text_color(colors.ink)
            .cursor_pointer()
            .on_hover(on_hover)
            // Pressed, a trigger darkens.
            .when(!is_open, |trigger| {
                trigger.active(|style| style.bg(colors.hover_2))
            })
            .on_click({
                let toggle = set_open(!is_open);
                move |_, window, cx| toggle(window, cx)
            })
            .child(div().min_w_0().truncate().child(value))
            .child(
                Icon::new(if turned > 0.5 {
                    IconName::CaretUp
                } else {
                    IconName::CaretDown
                })
                .size(px(12.))
                .color(colors.ink_3),
            );

        let list = (shown > 0.).then(|| {
            let close = set_open(false);
            let rows = self.options.iter().enumerate().fold(
                GlideList::new(part("options"), px(OptionRow::HEIGHT_MD))
                    .radius(px(OptionRow::RADIUS))
                    .max_height(px(MAX_LIST_HEIGHT - 8.)),
                |list, (index, label)| {
                    let chosen = index == self.selected;
                    let on_change = self.on_change.clone();
                    let close = close.clone();
                    list.row(
                        ("option-slot", index),
                        OptionRow::new(("option", index), label.clone())
                            .height(OptionRow::HEIGHT_MD)
                            .when(chosen, |row| {
                                row.meta(Icon::new(IconName::Check).size(px(13.)).color(colors.ink))
                            })
                            .on_click(move |_, window, cx| {
                                close(window, cx);
                                if let Some(on_change) = &on_change
                                    && !chosen
                                {
                                    on_change(index, window, cx);
                                }
                            }),
                    )
                },
            );
            // Drawn after everything else, so over it, and kept inside the
            // window: a list near the bottom edge opens upward.
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(8.))
                    .offset(point(
                        px(0.),
                        px(HEIGHT + GAP) - motion::popup_shift(shown, cx),
                    ))
                    .child(
                        div()
                            .id(part("list"))
                            .occlude()
                            .min_w(self.width.max(px(MIN_LIST_WIDTH)))
                            .p(px(tokens::SPACE_1))
                            .rounded(px(tokens::RADIUS_CARD))
                            .bg(colors.surface)
                            .opacity(shown)
                            .when(is_open, |list| {
                                let close = close.clone();
                                list.on_mouse_down_out(move |_, window, cx| close(window, cx))
                            })
                            .child(rows)
                            .elevated_around(px(tokens::RADIUS_CARD), elevation(shadows.raised)),
                    ),
            )
            .with_priority(1)
        });

        div()
            .id(self.id.clone())
            .relative()
            .flex_none()
            .w(self.width)
            .child(trigger)
            .when_some(list, |select, list| {
                select.child(div().absolute().top_0().left_0().child(list))
            })
    }
}
