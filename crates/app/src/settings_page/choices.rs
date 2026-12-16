//! A choice among a few things that are easier shown than named.
//!
//! Each option is a small picture of what choosing it gives, with its name
//! and a few words under it. The chosen one is edged in the accent and
//! ticked at its corner.
//!
//! The pictures of the browser's own window are here too: they are drawn
//! from the same colours as the window, so they cannot fall out of step
//! with it.

use browser_core::settings::Layout;
use fndn::{
    ActiveTheme as _, Elevated as _, Icon, IconName,
    motion::{self, Timing, faded, mix},
    tokens::{self, Palette},
};
use gpui::{
    AnyElement, App, BoxShadow, Div, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, RenderOnce, Rgba, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div, point, prelude::FluentBuilder as _, px,
};
use std::rc::Rc;

const PICTURE_WIDTH: f32 = 160.;
const PICTURE_HEIGHT: f32 = 100.;
/// The tick of the chosen option, and how far it stands out of the corner.
const TICK: f32 = 20.;
const TICK_OUT: f32 = 7.;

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
    hint: SharedString,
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

    /// Adds an option. Its picture is as large as [`window_picture`] is.
    pub fn option(
        mut self,
        picture: impl IntoElement,
        name: impl Into<SharedString>,
        hint: impl Into<SharedString>,
    ) -> Self {
        self.options.push(Choice {
            picture: picture.into_any_element(),
            name: name.into(),
            hint: hint.into(),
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
        let radius = px(tokens::RADIUS_CONTROL);

        div().flex().flex_wrap().gap(px(tokens::SPACE_4)).children(
            options.into_iter().enumerate().map(|(place, option)| {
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
                let tick = div()
                    .absolute()
                    .top(px(-TICK_OUT))
                    .right(px(-TICK_OUT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(TICK))
                    .rounded_full()
                    .bg(colors.accent)
                    // Set off from the edge it sits on.
                    .border_2()
                    .border_color(colors.surface)
                    .opacity(is_chosen)
                    .child(
                        Icon::new(IconName::Check)
                            .size(px(10.))
                            .color(colors.on_accent),
                    );
                let picture = div()
                    .relative()
                    .w_full()
                    .h(px(PICTURE_HEIGHT))
                    .mb(px(tokens::SPACE_2))
                    .rounded(radius)
                    // The edges are outside the picture: what clips it is a
                    // box inside.
                    .child(
                        div()
                            .size_full()
                            .rounded(radius)
                            .overflow_hidden()
                            .child(option.picture),
                    )
                    .elevated(
                        radius,
                        vec![
                            ring(faded(colors.accent, is_chosen), 2.),
                            ring(mix(colors.line, colors.line_strong, hovered), 1.),
                        ],
                    )
                    .when(is_chosen > 0., |picture| picture.child(tick));

                div()
                    .id(key("option"))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .w(px(PICTURE_WIDTH))
                    .gap(px(2.))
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
                            .child(option.name),
                    )
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_SM))
                            .text_color(colors.ink_2)
                            .child(option.hint),
                    )
            }),
        )
    }
}

/// The browser's window, very small: its sidebar and a page, in the colours
/// of `palette` and laid out as `layout` says.
pub fn window_picture(palette: &'static Palette, layout: Layout) -> Div {
    let line = |width: f32, color: Rgba| {
        div()
            .flex_none()
            .w(px(width))
            .h(px(4.))
            .rounded(px(2.))
            .bg(color)
    };
    let tab = |fill: Option<Rgba>, title: f32, color: Rgba| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(10.))
            .px(px(3.))
            .rounded(px(3.))
            .when_some(fill, |tab, fill| tab.bg(fill))
            .child(line(title, color))
    };
    let sidebar = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(46.))
        .h_full()
        .p(px(5.))
        .gap(px(2.))
        // Where the address is.
        .child(
            div()
                .flex_none()
                .h(px(10.))
                .mb(px(3.))
                .rounded(px(3.))
                .bg(palette.hover),
        )
        .child(tab(Some(palette.hover_2), 20., palette.ink_2))
        .child(tab(None, 26., palette.ink_3))
        .child(tab(None, 16., palette.ink_3));
    let page = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .my(px(5.))
        .p(px(8.))
        .gap(px(5.))
        .rounded(px(4.))
        .bg(palette.surface)
        .child(line(34., palette.ink_3))
        .child(line(72., palette.line_strong))
        .child(line(54., palette.line_strong));
    let gutter = div().flex_none().w(px(5.));
    let window = div()
        .flex()
        .flex_none()
        .w(px(PICTURE_WIDTH))
        .h(px(PICTURE_HEIGHT))
        .bg(palette.canvas);
    match layout {
        Layout::SidebarLeft => window.child(sidebar).child(page).child(gutter),
        Layout::SidebarRight => window.child(gutter).child(page).child(sidebar),
    }
}

/// The window as it follows the system: light on one half and dark on the
/// other.
pub fn system_picture(layout: Layout) -> Div {
    let half = |palette: &'static Palette, hidden: f32| {
        div()
            .flex_none()
            .w(px(PICTURE_WIDTH / 2.))
            .h_full()
            .overflow_hidden()
            .child(
                div()
                    .relative()
                    .left(px(-hidden))
                    .child(window_picture(palette, layout)),
            )
    };
    div()
        .flex()
        .w(px(PICTURE_WIDTH))
        .h(px(PICTURE_HEIGHT))
        .child(half(&tokens::LIGHT, 0.))
        .child(half(&tokens::DARK, PICTURE_WIDTH / 2.))
}
