//! switch — a setting that is on or off, and takes effect at once.
//!
//! The track is 40 by 24 with a 20px thumb. The track's colour fades; the
//! thumb glides from one end to the other, at once when the change came from
//! the keyboard.

use crate::{
    ActiveTheme as _,
    motion::{self, Timing, mix},
};
use gpui::{
    App, BoxShadow, ElementId, InteractiveElement as _, IntoElement, ParentElement as _,
    RenderOnce, StatefulInteractiveElement as _, Styled as _, Window, div, hsla, point,
    prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

const WIDTH: f32 = 40.;
const HEIGHT: f32 = 24.;
const THUMB: f32 = 20.;
/// The space between the thumb and the track's edge.
const INSET: f32 = (HEIGHT - THUMB) / 2.;
/// How far the thumb goes: the track less the thumb and its two insets.
const TRAVEL: f32 = WIDTH - THUMB - 2. * INSET;

type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            disabled: false,
            on_change: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with what the switch should become when the user flips it. The
    /// switch shows what it is given: the caller keeps the setting.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let target = if self.on { 1. } else { 0. };
        let instant = window.last_input_was_keyboard();
        // Two values, each with its own timing: the colour fades, the thumb travels.
        let tint = motion::follow(
            part("tint"),
            target,
            Timing::BASE.unless(instant),
            window,
            cx,
        );
        let place = motion::follow(
            part("place"),
            target,
            Timing::GLIDE.unless(instant),
            window,
            cx,
        );
        let (hovered, on_hover) = motion::hover(part("hover"), window, cx);
        let hovered = if self.disabled { 0. } else { hovered };

        let off = mix(
            colors.line_strong,
            mix(colors.line_strong, colors.ink_3, 0.3),
            hovered,
        );
        let on = self.on;
        div()
            .id(self.id)
            .relative()
            .flex_none()
            .w(px(WIDTH))
            .h(px(HEIGHT))
            .rounded(px(HEIGHT / 2.))
            .bg(mix(off, colors.ink, tint))
            // On, the hover is a dimming: the ink has no darker step.
            .opacity(if self.disabled {
                0.5
            } else {
                1. - 0.1 * hovered * tint
            })
            .child(
                div()
                    .absolute()
                    .top(px(INSET))
                    .left(px(INSET + TRAVEL * place))
                    .size(px(THUMB))
                    .rounded(px(THUMB / 2.))
                    .bg(mix(colors.on_accent, colors.on_ink, tint))
                    .shadow(vec![BoxShadow {
                        color: hsla(0., 0., 0., 0.2),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(2.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
            .when(!self.disabled, |switch| {
                switch.cursor_pointer().on_hover(on_hover).when_some(
                    self.on_change,
                    |switch, on_change| {
                        switch.on_click(move |_, window, cx| on_change(!on, window, cx))
                    },
                )
            })
    }
}
