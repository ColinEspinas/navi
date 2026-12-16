//! progress line — a hairline along the top of something that is loading,
//! which shows how far it has come.
//!
//! It grows smoothly from one report to the next, runs to the end when the
//! load is done, and then fades. A load that starts over starts the line
//! over: it never runs backwards.

use crate::{
    ActiveTheme as _,
    motion::{Follower, Timing, faded},
    tokens,
};
use gpui::{
    App, ElementId, IntoElement, ParentElement as _, RenderOnce, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

/// A load that has just started still shows this much of the line.
const START: f32 = 0.05;
const THICKNESS: f32 = 2.;

#[derive(IntoElement)]
pub struct ProgressLine {
    id: ElementId,
    progress: Option<f32>,
}

struct Line {
    length: Follower,
    shown: Follower,
}

impl ProgressLine {
    /// `progress` goes from 0 to 1 while loading, and is `None` otherwise.
    /// `id` names what is loading: another id is another line.
    pub fn new(id: impl Into<ElementId>, progress: Option<f32>) -> Self {
        Self {
            id: id.into(),
            progress,
        }
    }
}

impl RenderOnce for ProgressLine {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let color = cx.theme().colors().accent;
        let progress = self.progress.map(|progress| progress.clamp(START, 1.));
        // What is already loading when first drawn is shown as far as it is.
        let line = window.use_keyed_state(self.id, cx, |_, _| Line {
            length: Follower::at(progress.unwrap_or(0.)),
            shown: Follower::at(if progress.is_some() { 1. } else { 0. }),
        });
        let travel = Timing::MOVE.in_effect(cx);
        let (length, shown, moving) = line.update(cx, |line, _| {
            match progress {
                Some(progress) => {
                    let starting_over =
                        line.shown.target() == 0. || progress < line.length.target();
                    if starting_over {
                        line.length.jump(progress);
                    } else {
                        line.length.send(progress, travel);
                    }
                    line.shown.send(1., Timing::FAST);
                }
                // Nothing was loading: there is no line to finish.
                None if line.shown.target() == 0. => {}
                None => {
                    // Done: it runs to the end, and then it goes.
                    line.length.send(1., travel);
                    if !line.length.is_moving() {
                        line.shown.send(0., Timing::BASE);
                    }
                }
            }
            (
                line.length.value(),
                line.shown.value(),
                line.length.is_moving() || line.shown.is_moving(),
            )
        });
        if moving {
            window.request_animation_frame();
        }

        div().h(px(THICKNESS)).w_full().when(shown > 0., |track| {
            track.child(
                div()
                    .h_full()
                    .w(relative(length))
                    .rounded(px(tokens::RADIUS_PILL))
                    .bg(faded(color, shown)),
            )
        })
    }
}
