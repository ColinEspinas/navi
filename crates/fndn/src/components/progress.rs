//! progress — a thin bar that shows how far something has come.
//!
//! The recipe's bar: a track the colour of a line, a range in the accent
//! that travels when the value changes. With no value, a band a quarter of
//! the track wide sweeps along it: the loading signal, which keeps moving
//! under reduced motion as the spinner does.

use crate::{
    ActiveTheme as _,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    App, ElementId, InteractiveElement as _, IntoElement, ParentElement as _, RenderOnce,
    Styled as _, Window, div, px, relative,
};
use std::{sync::Arc, time::Instant};

/// The share of the track the sweeping band covers.
const BAND: f32 = 0.25;
/// How long the band takes from one end to the other, in seconds.
const SWEEP: f32 = 1.4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressSize {
    /// 4px: in a row of a list.
    Sm,
    /// 6px.
    #[default]
    Md,
}

#[derive(IntoElement)]
pub struct Progress {
    id: ElementId,
    value: Option<f32>,
    size: ProgressSize,
}

impl Progress {
    /// `value` goes from 0 to 1; `None` is something under way whose end
    /// is not known.
    pub fn new(id: impl Into<ElementId>, value: Option<f32>) -> Self {
        Self {
            id: id.into(),
            value: value.map(|value| value.clamp(0., 1.)),
            size: ProgressSize::default(),
        }
    }

    pub fn size(mut self, size: ProgressSize) -> Self {
        self.size = size;
        self
    }
}

impl RenderOnce for Progress {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let part =
            |name: &'static str| ElementId::NamedChild(Arc::new(self.id.clone()), name.into());
        let height = match self.size {
            ProgressSize::Sm => 4.,
            ProgressSize::Md => 6.,
        };
        let range = || {
            div()
                .absolute()
                .top_0()
                .h_full()
                .rounded(px(tokens::RADIUS_PILL))
                .bg(colors.accent)
        };
        let track = div()
            .id(self.id.clone())
            .relative()
            .w_full()
            .h(px(height))
            .rounded(px(tokens::RADIUS_PILL))
            .bg(colors.line)
            .overflow_hidden();
        match self.value {
            Some(value) => {
                let shown = motion::follow(part("value"), value, Timing::MOVE, window, cx);
                track.child(range().left_0().w(relative(shown)))
            }
            None => {
                let started = window.use_keyed_state(part("sweep"), cx, |_, _| Instant::now());
                let turn = started.read(cx).elapsed().as_secs_f32() / SWEEP;
                window.request_animation_frame();
                // From wholly out at the start to wholly out at the end.
                let left = -BAND + turn.fract() * (1. + BAND);
                track.child(range().left(relative(left)).w(relative(BAND)))
            }
        }
    }
}
