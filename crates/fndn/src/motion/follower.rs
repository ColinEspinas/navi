//! A value that follows where it is sent: the system's transition.

use super::Timing;
use gpui::{App, ElementId, Entity, Window};
use std::time::{Duration, Instant};

/// A value that goes to where it is sent, from wherever it is. Sent somewhere
/// else on its way, it turns from where it has got to: nothing jumps and
/// nothing starts over.
#[derive(Clone, Copy, Debug)]
pub struct Follower {
    from: f32,
    to: f32,
    started: Instant,
    timing: Timing,
}

impl Follower {
    /// At rest at `value`.
    pub fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            started: Instant::now(),
            timing: Timing::NONE,
        }
    }

    /// Where it is going, or is.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// Where it is now.
    pub fn value(&self) -> f32 {
        self.value_at(Instant::now())
    }

    /// Whether it is still on its way.
    pub fn is_moving(&self) -> bool {
        self.is_moving_at(Instant::now())
    }

    /// Sends it to `to`. Sending it where it is already going changes nothing.
    pub fn send(&mut self, to: f32, timing: Timing) {
        self.send_at(to, timing, Instant::now());
    }

    /// Puts it at `to`, at rest.
    pub fn jump(&mut self, to: f32) {
        *self = Self::at(to);
    }

    /// Moves its whole course by `delta`: what it follows moved under it.
    pub fn shift(&mut self, delta: f32) {
        self.from += delta;
        self.to += delta;
    }

    pub(crate) fn send_at(&mut self, to: f32, timing: Timing, now: Instant) {
        if to == self.to {
            return;
        }
        self.from = self.value_at(now);
        self.to = to;
        self.started = now;
        self.timing = timing;
    }

    pub(crate) fn value_at(&self, now: Instant) -> f32 {
        if !self.is_moving_at(now) {
            return self.to;
        }
        let elapsed = now.saturating_duration_since(self.started);
        let progress = elapsed.as_secs_f32() / self.timing.duration.as_secs_f32();
        self.from + (self.to - self.from) * self.timing.curve.ease(progress)
    }

    pub(crate) fn is_moving_at(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.started) < self.timing.duration
    }
}

/// The value named `key`, on its way to `target`: call it each time the view
/// is drawn, with where the value should be. It starts at the first target it
/// is given, and the view is drawn again until it has arrived.
pub fn follow(
    key: impl Into<ElementId>,
    target: f32,
    timing: Timing,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    follow_from(key, target, target, timing, window, cx)
}

/// As [`follow`], for a value that starts at `start` and not at its first
/// target: something that arrives.
pub fn follow_from(
    key: impl Into<ElementId>,
    start: f32,
    target: f32,
    timing: Timing,
    window: &mut Window,
    cx: &mut App,
) -> f32 {
    let follower = window.use_keyed_state(key, cx, |_, _| Follower::at(start));
    let timing = timing.in_effect(cx);
    let (value, moving) = follower.update(cx, |follower, _| {
        follower.send(target, timing);
        (follower.value(), follower.is_moving())
    });
    if moving {
        window.request_animation_frame();
    }
    value
}

struct Hover {
    on: bool,
    /// When the pointer came onto the element, while it is on it.
    since: Option<Instant>,
    amount: Follower,
}

/// How much the pointer is on an element, from 0 to 1, fading as hover does;
/// and the listener to give to that element's `on_hover`.
pub fn hover(
    key: impl Into<ElementId>,
    window: &mut Window,
    cx: &mut App,
) -> (f32, impl Fn(&bool, &mut Window, &mut App) + 'static) {
    hover_after(key, Duration::ZERO, window, cx)
}

/// As [`hover`], for an element the pointer only counts as on once it has
/// rested there for `rest`: a thin one the pointer crosses on its way
/// elsewhere, such as the edge a panel is resized by, which would flash.
pub fn hover_after(
    key: impl Into<ElementId>,
    rest: Duration,
    window: &mut Window,
    cx: &mut App,
) -> (f32, impl Fn(&bool, &mut Window, &mut App) + 'static) {
    let hover: Entity<Hover> = window.use_keyed_state(key, cx, |_, _| Hover {
        on: false,
        since: None,
        amount: Follower::at(0.),
    });
    let timing = Timing::FAST.in_effect(cx);
    // On Windows, when the pointer leaves the window, for a page's own
    // window above all, the element is told nothing of it and would stay
    // hovered until the pointer came back: the window knows, and is drawn
    // again when it loses the pointer. Elsewhere the window's check is
    // whether it is active, which says nothing of the pointer.
    //
    // The element's own hover is kept, not cleared: the element is told of
    // it only as the pointer crosses its edge, so a window that loses the
    // pointer for a moment while it rests on the element would otherwise
    // leave it unhovered under the pointer until it left and came back.
    let in_window = !cfg!(windows) || window.is_window_hovered();
    let (amount, moving) = hover.update(cx, |hover, _| {
        let rested = hover.since.is_none_or(|since| since.elapsed() >= rest);
        let on = hover.on && in_window && rested;
        hover.amount.send(if on { 1. } else { 0. }, timing);
        // While the pointer rests, the frames go on until it has rested
        // long enough.
        let waiting = hover.on && in_window && !rested;
        (hover.amount.value(), hover.amount.is_moving() || waiting)
    });
    if moving {
        window.request_animation_frame();
    }
    let listener = move |on: &bool, _: &mut Window, cx: &mut App| {
        hover.update(cx, |hover, cx| {
            if hover.on != *on {
                hover.on = *on;
                hover.since = on.then(Instant::now);
                cx.notify();
            }
        });
    };
    (amount, listener)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;

    #[test]
    fn it_rests_where_it_is_put() {
        let follower = Follower::at(3.);
        assert_eq!(follower.value(), 3.);
        assert!(!follower.is_moving());
    }

    #[test]
    fn it_goes_from_where_it_is_to_where_it_is_sent() {
        let mut follower = Follower::at(0.);
        let start = Instant::now();
        follower.send_at(10., Timing::MOVE, start);
        assert_eq!(follower.value_at(start), 0.);
        let halfway = follower.value_at(start + tokens::DURATION_MOVE / 2);
        assert!(halfway > 5. && halfway < 10., "the curve starts fast");
        assert!(follower.is_moving_at(start + tokens::DURATION_MOVE / 2));
        assert_eq!(follower.value_at(start + tokens::DURATION_MOVE), 10.);
        assert!(!follower.is_moving_at(start + tokens::DURATION_MOVE));
    }

    #[test]
    fn sent_elsewhere_on_its_way_it_turns_without_a_jump() {
        let mut follower = Follower::at(0.);
        let start = Instant::now();
        follower.send_at(10., Timing::MOVE, start);
        let turn = start + tokens::DURATION_MOVE / 4;
        let reached = follower.value_at(turn);
        follower.send_at(0., Timing::MOVE, turn);
        assert_eq!(follower.value_at(turn), reached);
        assert_eq!(follower.value_at(turn + tokens::DURATION_MOVE), 0.);
    }

    #[test]
    fn sent_where_it_already_goes_it_does_not_start_over() {
        let mut follower = Follower::at(0.);
        let start = Instant::now();
        follower.send_at(10., Timing::MOVE, start);
        let later = start + tokens::DURATION_MOVE / 2;
        let reached = follower.value_at(later);
        follower.send_at(10., Timing::MOVE, later);
        assert_eq!(follower.value_at(later), reached);
        assert_eq!(follower.value_at(start + tokens::DURATION_MOVE), 10.);
    }

    #[test]
    fn without_a_timing_it_is_there_at_once() {
        let mut follower = Follower::at(0.);
        let now = Instant::now();
        follower.send_at(10., Timing::NONE, now);
        assert_eq!(follower.value_at(now), 10.);
        assert!(!follower.is_moving_at(now));
    }

    #[test]
    fn what_it_follows_can_move_under_it() {
        let mut follower = Follower::at(0.);
        let start = Instant::now();
        follower.send_at(10., Timing::MOVE, start);
        follower.shift(5.);
        assert_eq!(follower.value_at(start), 5.);
        assert_eq!(follower.target(), 15.);
    }
}
