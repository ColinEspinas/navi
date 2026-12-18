//! fndn's select: a field-like trigger that shows the chosen option, and a
//! raised list of the options that drops from it.
//!
//! The list shows over whatever is around the trigger and closes when one of
//! its options is chosen or the pointer is pressed anywhere else. With no
//! option chosen, the trigger shows its placeholder, faint.
//!
//! A select is as wide as it is told, or fills the width it is given
//! ([`Select::fill`]): its list is then as wide as its trigger was last
//! drawn.

use crate::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, OptionRow,
    components::input_group::focus_ring,
    elevation,
    motion::{self, Timing, mix},
    tokens,
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, Pixels, RenderOnce,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, anchored, canvas, deferred,
    div, point, prelude::FluentBuilder as _, px,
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
    fill: bool,
    placeholder: SharedString,
    on_change: Option<ChangeHandler>,
}

impl Select {
    /// A select `width` wide that shows the option at `selected`, or its
    /// placeholder when there is no option there.
    pub fn new(id: impl Into<ElementId>, selected: usize, width: Pixels) -> Self {
        Self {
            id: id.into(),
            options: Vec::new(),
            selected,
            width,
            fill: false,
            placeholder: SharedString::default(),
            on_change: None,
        }
    }

    /// Fills the width it is given rather than its own.
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }

    /// What the trigger shows while no option is chosen.
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = placeholder.into();
        self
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
        let value = self.options.get(self.selected).cloned();
        // The width the trigger was last drawn at, for a select that fills.
        let drawn = window.use_keyed_state(part("width"), cx, |_, _| self.width);
        let width = if self.fill {
            *drawn.read(cx)
        } else {
            self.width
        };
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
            .child(match value {
                Some(value) => div().min_w_0().truncate().child(value),
                None => div()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.ink_3)
                    .child(self.placeholder.clone()),
            })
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
                            .min_w(width.max(px(MIN_LIST_WIDTH)))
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
            // Over a dialog too, which a select can be in.
            .with_priority(3)
        });

        div()
            .id(self.id.clone())
            .relative()
            .map(|select| {
                if self.fill {
                    select.w_full().min_w_0()
                } else {
                    select.flex_none().w(self.width)
                }
            })
            .when(self.fill, |select| {
                select.child(
                    canvas(
                        move |bounds, _, cx| {
                            let width = bounds.size.width;
                            if *drawn.read(cx) != width {
                                drawn.update(cx, |drawn, cx| {
                                    *drawn = width;
                                    cx.notify();
                                });
                            }
                        },
                        |_, (), _, _| (),
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .child(trigger)
            .when_some(list, |select, list| {
                select.child(div().absolute().top_0().left_0().child(list))
            })
    }
}
