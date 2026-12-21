//! A value let go by a gesture, which settles where it is sent with the
//! speed the gesture left it with.

use std::time::{Duration, Instant};

/// How far into its course a spring from rest has come within its settling
/// time: all but 1% of the way.
const SETTLED_BY: f32 = 6.64;
/// Closer than this to its target, and slower than [`REST_SPEED`], it is at
/// rest: less than half a pixel, which is not seen.
const REST_DISTANCE: f32 = 0.5;
/// Slower than this, in units a second, it is not seen to move.
const REST_SPEED: f32 = 10.;

/// A critically damped spring: it goes to its target as fast as it can
/// without swinging about it, from where it is and at the speed it has.
///
/// A transition ([`Follower`](super::Follower)) starts still, and its curve
/// is the whole of its motion. A gesture leaves what it moved already moving:
/// where the fingers let go is where the motion goes on from, at their speed,
/// with no jump in either. That is what the spring is for, and only that.
/// From rest it never passes its target: nothing in the system bounces.
/// Thrown at it hard, it may go a few points past and come back once, as a
/// thing thrown does.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    /// Where it started, from its target.
    away: f32,
    /// Its speed when it started, in units a second.
    speed: f32,
    to: f32,
    started: Instant,
    /// Its stiffness, as the frequency it would swing at undamped.
    omega: f32,
}

impl Spring {
    /// A spring at `at`, moving at `speed` units a second, sent to `to`. From
    /// rest it would be all but there in `settle`: a named duration of the
    /// tokens.
    pub fn new(at: f32, speed: f32, to: f32, settle: Duration, now: Instant) -> Self {
        Self {
            away: at - to,
            speed,
            to,
            started: now,
            omega: SETTLED_BY / settle.as_secs_f32().max(f32::EPSILON),
        }
    }

    /// Where it is going.
    pub fn target(&self) -> f32 {
        self.to
    }

    /// Where it is at `now`.
    pub fn value_at(&self, now: Instant) -> f32 {
        if !self.is_moving_at(now) {
            return self.to;
        }
        let (away, _) = self.course(now);
        self.to + away
    }

    /// How fast it moves at `now`, in units a second.
    pub fn speed_at(&self, now: Instant) -> f32 {
        if !self.is_moving_at(now) {
            return 0.;
        }
        self.course(now).1
    }

    /// Whether it is still on its way at `now`.
    pub fn is_moving_at(&self, now: Instant) -> bool {
        let (away, speed) = self.course(now);
        away.abs() >= REST_DISTANCE || speed.abs() >= REST_SPEED
    }

    /// How far from its target it is, and how fast it goes, at `now`: the
    /// motion of a critically damped spring, `x(t) = (x0 + (v0 + ω x0) t) e^(-ω t)`.
    fn course(&self, now: Instant) -> (f32, f32) {
        let t = now.saturating_duration_since(self.started).as_secs_f32();
        let omega = self.omega;
        let decay = (-omega * t).exp();
        let lead = self.speed + omega * self.away;
        let away = (self.away + lead * t) * decay;
        let speed = (self.speed - omega * lead * t) * decay;
        (away, speed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTLE: Duration = Duration::from_millis(300);

    #[test]
    fn it_starts_where_it_is_let_go_at_the_speed_it_had() {
        let now = Instant::now();
        let spring = Spring::new(40., -900., 0., SETTLE, now);
        assert_eq!(spring.value_at(now), 40.);
        assert!((spring.speed_at(now) + 900.).abs() < 0.01);
    }

    #[test]
    fn from_rest_it_is_all_but_there_in_its_settling_time() {
        let now = Instant::now();
        let spring = Spring::new(200., 0., 0., SETTLE, now);
        let left = spring.value_at(now + SETTLE);
        assert!(left > 0. && left <= 2.5, "{left} of 200 left");
        assert!(!spring.is_moving_at(now + SETTLE * 2));
        assert_eq!(spring.value_at(now + SETTLE * 2), 0.);
    }

    #[test]
    fn it_never_passes_its_target_from_rest() {
        let now = Instant::now();
        let spring = Spring::new(-120., 0., 0., SETTLE, now);
        for ms in 0..1000 {
            let at = spring.value_at(now + Duration::from_millis(ms));
            assert!(at <= 0., "{at} past the target at {ms}ms");
        }
    }

    #[test]
    fn moving_away_from_its_target_it_turns_back_without_a_jump() {
        let now = Instant::now();
        // Flung away from where it is sent: it goes on a little, turns, and
        // comes back.
        let spring = Spring::new(0., 600., -100., SETTLE, now);
        let soon = spring.value_at(now + Duration::from_millis(16));
        assert!(soon > 0., "it goes on the way it was going first");
        assert!(!spring.is_moving_at(now + SETTLE * 3));
        assert_eq!(spring.value_at(now + SETTLE * 3), -100.);
    }

    #[test]
    fn at_rest_where_it_is_sent_it_does_not_move() {
        let now = Instant::now();
        let spring = Spring::new(5., 0., 5., SETTLE, now);
        assert!(!spring.is_moving_at(now));
        assert_eq!(spring.value_at(now), 5.);
    }
}
