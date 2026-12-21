//! switch — a setting that is on or off, and takes effect at once.
//!
//! The track is 40 by 24 with a 20px thumb, or 32 by 18 with a 14px thumb
//! where rows are dense. The track's colour fades; the thumb glides from one
//! end to the other, whatever made the change.

use crate::{
    ActiveTheme as _, css_shadow, focus,
    motion::{self, Timing, mix},
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    RenderOnce, StatefulInteractiveElement as _, Styled as _, Window, div, hsla,
    prelude::FluentBuilder as _, px,
};
use std::sync::Arc;

/// The space between the thumb and the track's edge.
const INSET: f32 = 2.;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwitchSize {
    /// 40 by 24: the switch of a settings row.
    #[default]
    Md,
    /// 32 by 18: the switch of a dense row, as in a popover.
    Sm,
}

impl SwitchSize {
    /// The track's width and height.
    fn track(self) -> (f32, f32) {
        match self {
            SwitchSize::Md => (40., 24.),
            SwitchSize::Sm => (32., 18.),
        }
    }
}

type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    on: bool,
    size: SwitchSize,
    disabled: bool,
    tab_stop: bool,
    focused: bool,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self {
            id: id.into(),
            on,
            size: SwitchSize::default(),
            disabled: false,
            tab_stop: true,
            focused: false,
            on_change: None,
        }
    }

    pub fn size(mut self, size: SwitchSize) -> Self {
        self.size = size;
        self
    }

    /// Leaves it out of the order Tab goes through, for a control whose
    /// keys its caller holds. It is in the order unless told otherwise.
    pub fn tab_stop(mut self, stop: bool) -> Self {
        self.tab_stop = stop;
        self
    }

    /// Wears the focus ring, for a switch whose keys its caller holds: a
    /// control of a card that goes through its controls itself.
    pub fn focused(mut self, focused: bool) -> Self {
        self.focused = focused;
        self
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
        // Two values, each with its own timing: the colour fades, the thumb travels.
        let tint = motion::follow(part("tint"), target, Timing::BASE, window, cx);
        let place = motion::follow(part("place"), target, Timing::GLIDE, window, cx);
        let (hovered, on_hover) = motion::hover(part("hover"), window, cx);
        let hovered = if self.disabled { 0. } else { hovered };

        let off = mix(
            colors.line_strong,
            mix(colors.line_strong, colors.ink_3, 0.3),
            hovered,
        );
        let on = self.on;
        let (width, height) = self.size.track();
        let thumb = height - 2. * INSET;
        // How far the thumb goes: the track less the thumb and its insets.
        let travel = width - thumb - 2. * INSET;
        // With the keys, Space or Enter flips it.
        let reachable = self.tab_stop && !self.disabled && self.on_change.is_some();
        let keys = focus::handle(&self.id, reachable, window, cx);
        let ring = !self.disabled && (self.focused || focus::shows(&keys, window));
        div()
            .id(self.id)
            .track_focus(&keys)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_key_down(|event, _, cx| {
                if focus::presses(event) {
                    cx.stop_propagation();
                }
            })
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(height))
            .rounded(px(height / 2.))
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
                    .left(px(INSET + travel * place))
                    .size(px(thumb))
                    .rounded(px(thumb / 2.))
                    .bg(mix(colors.on_accent, colors.on_ink, tint))
                    .shadow(vec![css_shadow(hsla(0., 0., 0., 0.2), 0., 1., 2., 0.)]),
            )
            .when(ring, |switch| {
                switch.child(focus::ring(height / 2., colors.accent))
            })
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
