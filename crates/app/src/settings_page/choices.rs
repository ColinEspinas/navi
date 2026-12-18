//! A choice among a few things that are easier shown than named.
//!
//! Each option is a small picture of what choosing it gives, with its name
//! under it. The chosen one is edged in the accent and ticked.
//!
//! The pictures of the browser's own window are here too. They are drawn
//! from the window's colours, so they cannot fall out of step with it, and
//! every measure in them is a multiple of four: on a display scaled by 125%
//! their parts still fall on whole device pixels.

use browser_core::settings::{Frame, Side, Top};
use fndn::{
    ActiveTheme as _, Elevated as _, Icon, IconName,
    motion::{self, Timing, faded, mix},
    tokens::{self, Palette},
};
use gpui::{
    AnyElement, App, BoxShadow, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, RenderOnce, Rgba, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, point, prelude::FluentBuilder as _,
    px,
};
use std::rc::Rc;

const PICTURE_WIDTH: f32 = 120.;
const PICTURE_HEIGHT: f32 = 80.;
/// The corners of a picture, and of the edge drawn around it.
const PICTURE_RADIUS: f32 = tokens::RADIUS_CONTROL;
/// The tick of the chosen option, and how far inside the picture's corner
/// it sits.
const TICK: f32 = 16.;
const TICK_INSET: f32 = 8.;

type ChangeHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Choices {
    id: &'static str,
    chosen: usize,
    options: Vec<Choice>,
    on_change: Option<ChangeHandler>,
}

struct Choice {
    picture: AnyElement,
    name: SharedString,
}

impl Choices {
    /// A choice whose option at `chosen` is the one in effect.
    pub fn new(id: &'static str, chosen: usize) -> Self {
        Self {
            id,
            chosen,
            options: Vec::new(),
            on_change: None,
        }
    }

    /// Adds an option. Its picture is as large as [`window_picture`] is and
    /// rounds its own corners: nothing here clips it.
    pub fn option(mut self, picture: impl IntoElement, name: impl Into<SharedString>) -> Self {
        self.options.push(Choice {
            picture: picture.into_any_element(),
            name: name.into(),
        });
        self
    }

    /// Called with the place of the option the user chose.
    pub fn on_change(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Choices {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            id,
            chosen,
            options,
            on_change,
        } = self;
        let ring = |color: Rgba, width: f32| BoxShadow {
            color: color.into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(0.),
            spread_radius: px(width),
            inset: false,
        };
        let radius = px(PICTURE_RADIUS);
        // The options are one stop for the keys, on the one chosen, and the
        // arrows go from option to option, as a radio group's do.
        let keys = fndn::focus::handle(
            &ElementId::Name(format!("{id}-keys").into()),
            on_change.is_some(),
            window,
            cx,
        );
        let ringed = fndn::focus::shows(&keys, window);
        let total = options.len();
        let arrows = on_change.clone().map(|on_change| {
            move |event: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let Some(to) = fndn::focus::arrowed(&event.keystroke.key, chosen, total) else {
                    return;
                };
                cx.stop_propagation();
                if to != chosen {
                    on_change(to, window, cx);
                }
            }
        });

        div()
            .flex()
            .flex_wrap()
            .w_full()
            .gap(px(tokens::SPACE_3))
            .when_some(arrows, |group, arrows| group.on_key_down(arrows))
            .children(options.into_iter().enumerate().map(|(place, option)| {
                let key = |part: &str| {
                    ElementId::NamedInteger(format!("{id}-{part}").into(), place as u64)
                };
                let is_chosen = motion::follow(
                    key("chosen"),
                    if place == chosen { 1. } else { 0. },
                    Timing::FAST,
                    window,
                    cx,
                );
                let (hovered, on_hover) = motion::hover(key("hover"), window, cx);
                // Inside the picture, at the corner every picture leaves empty.
                let tick = div()
                    .absolute()
                    .bottom(px(TICK_INSET))
                    .right(px(TICK_INSET))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(TICK))
                    .rounded_full()
                    .bg(colors.accent)
                    .opacity(is_chosen)
                    .child(
                        Icon::new(IconName::Check)
                            .size(px(10.))
                            .color(colors.on_accent),
                    );
                let picture = div()
                    .relative()
                    .flex_none()
                    .w(px(PICTURE_WIDTH))
                    .h(px(PICTURE_HEIGHT))
                    .rounded(radius)
                    .child(option.picture)
                    .elevated(
                        radius,
                        vec![
                            ring(faded(colors.accent, is_chosen), 2.),
                            ring(mix(colors.line, colors.line_strong, hovered), 1.),
                        ],
                    )
                    .when(is_chosen > 0., |picture| picture.child(tick))
                    .when(place == chosen && ringed, |picture| {
                        picture.child(fndn::focus::ring(PICTURE_RADIUS, colors.accent))
                    });

                div()
                    .id(key("option"))
                    .when(place == chosen, |option| {
                        option
                            .track_focus(&keys)
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                window.prevent_default()
                            })
                    })
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(tokens::SPACE_2))
                    .cursor_pointer()
                    .on_hover(on_hover)
                    .when_some(on_change.clone(), |option, on_change| {
                        option.on_click(move |_, window, cx| on_change(place, window, cx))
                    })
                    .child(picture)
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(mix(colors.ink_2, colors.ink, is_chosen))
                            .child(option.name),
                    )
            }))
    }
}

/// The browser's window, very small: the page and what `frame` puts around
/// it of the tabs and the address. Its left half is in the colours of `left`
/// and its right half in those of `right`: one palette twice shows a theme,
/// two show a window that follows the system.
///
/// It is made of two halves that each round their outer corners, and no
/// part of it reaches a corner: it needs no clipping.
pub fn window_picture(left: &'static Palette, right: &'static Palette, frame: Frame) -> Div {
    const HALF: f32 = PICTURE_WIDTH / 2.;
    const SIDEBAR: f32 = 32.;
    const GUTTER: f32 = 4.;
    const PAGE_RADIUS: f32 = 4.;
    /// A tab, and the address in the row it shares with the tabs.
    const TAB: f32 = 12.;
    const ROW_ADDRESS: f32 = 20.;

    // Everything written in the window is a short line.
    let mark = |color: Rgba| div().flex_none().h(px(4.)).rounded(px(2.)).bg(color);
    let sidebar = |palette: &'static Palette| {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDEBAR))
            .pt(px(12.))
            .px(px(8.))
            .gap(px(4.))
            .child(mark(palette.ink_2).w(px(16.)))
            .child(mark(palette.line_strong).w(px(16.)))
            .child(mark(palette.line_strong).w(px(16.)))
    };
    // What a half shows of the bar at the top: the tabs as marks, the one in
    // view darker, and the address as a longer, lighter one that runs on
    // into the other half.
    let bar = |palette: &'static Palette, first: bool| {
        let row = || div().flex().flex_none().h(px(8.)).pt(px(4.)).gap(px(4.));
        let tab = |color: Rgba| mark(color).w(px(TAB));
        let address = || {
            let address = mark(palette.line).flex_1();
            if first {
                address.rounded_r(px(0.))
            } else {
                address.rounded_l(px(0.))
            }
        };
        let rows = match (frame.top, first) {
            (Top::Bare, _) => vec![],
            (Top::Address, true) => vec![row().child(address())],
            (Top::Address, false) => vec![row().pr(px(8.)).child(address())],
            (Top::TabsOverAddress, true) => vec![
                row()
                    .child(tab(palette.ink_2))
                    .child(tab(palette.line_strong))
                    .child(tab(palette.line_strong)),
                row().child(address()),
            ],
            (Top::TabsOverAddress, false) => vec![row(), row().child(address())],
            (Top::OneRow, true) => vec![
                row()
                    .child(mark(palette.line).w(px(ROW_ADDRESS)))
                    .child(tab(palette.ink_2))
                    .child(tab(palette.line_strong)),
            ],
            (Top::OneRow, false) => vec![row().child(tab(palette.line_strong))],
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .pb(px(GUTTER))
            .children(rows)
    };
    let column = |palette: &'static Palette, first: bool| {
        let page = div().flex_1().bg(palette.surface);
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(bar(palette, first))
            .child(if first {
                page.rounded_l(px(PAGE_RADIUS))
            } else {
                page.rounded_r(px(PAGE_RADIUS))
            })
            .child(div().flex_none().h(px(GUTTER)))
    };
    let gutter = || div().flex_none().w(px(GUTTER));
    let half = |palette: &'static Palette| {
        div()
            .flex()
            .flex_none()
            .w(px(HALF))
            .h_full()
            .bg(palette.canvas)
    };
    // The page keeps a gutter on the sides the sidebar is not on.
    let beside = |palette: &'static Palette, side: Side| {
        if frame.sidebar == Some(side) {
            sidebar(palette)
        } else {
            gutter()
        }
    };

    div()
        .flex()
        .w(px(PICTURE_WIDTH))
        .h(px(PICTURE_HEIGHT))
        .child(
            half(left)
                .rounded_l(px(PICTURE_RADIUS))
                .child(beside(left, Side::Left))
                .child(column(left, true)),
        )
        .child(
            half(right)
                .rounded_r(px(PICTURE_RADIUS))
                .child(column(right, false))
                .child(beside(right, Side::Right)),
        )
}
