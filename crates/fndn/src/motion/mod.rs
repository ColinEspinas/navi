//! The system's motion.
//!
//! Motion is feedback and orientation, never decoration, and it follows the
//! rules of fndn's motion book. Here they come down to this:
//!
//! - Every change takes its time and its curve from a named [`Timing`], which
//!   takes them from the tokens.
//! - A change is a transition: [`follow`] gives a value that goes to where it
//!   is sent from wherever it is, so one sent elsewhere on its way turns
//!   without a jump or a restart.
//! - Nothing plays on first paint: a value starts where it is first sent.
//! - What the keyboard does moves as what the pointer does: the motion is
//!   short enough not to hold a key back, and it says where a thing went
//!   whichever asked. fndn for the web has such a change there at once; the
//!   browser these parts are for does not. [`Timing::unless`] is for the
//!   change that has nothing to show: one made out of sight, or to a thing
//!   that was not there before.
//! - Under reduced motion ([`Theme::set_reduced_motion`]), travel is dropped
//!   and fades stay.
//! - What a gesture lets go settles on a [`Spring`], the one motion with no
//!   curve of its own: it goes on from where the fingers left it, at their
//!   speed, and settles within a named duration.
//!
//! [`Theme::set_reduced_motion`]: crate::Theme::set_reduced_motion

mod follower;
mod presence;
mod spring;

pub use follower::{Follower, follow, follow_from, hover, hover_after};
pub use presence::{Present, as_one, presence};
pub use spring::Spring;

use crate::{ActiveTheme as _, tokens};
use gpui::{Animation, App, Pixels, Rgba, px};
use std::time::Duration;

/// A CSS `cubic-bezier()` timing curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubicBezier {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

impl CubicBezier {
    /// How far the motion has come when `progress` of its time has passed.
    /// Both go from 0 to 1.
    pub fn ease(self, progress: f32) -> f32 {
        let progress = progress.clamp(0., 1.);
        // The ends are exact: the search below only comes close to them.
        if progress == 0. || progress == 1. {
            return progress;
        }
        // One coordinate of the curve at parameter `t`, for control values `a` and `b`.
        let at = |t: f32, a: f32, b: f32| {
            let inverse = 1. - t;
            3. * inverse * inverse * t * a + 3. * inverse * t * t * b + t * t * t
        };
        // The curve gives x and y for a parameter; find the parameter whose x
        // is the time passed. x grows with the parameter, so halving converges.
        let (mut low, mut high) = (0f32, 1f32);
        for _ in 0..24 {
            let middle = (low + high) / 2.;
            if at(middle, self.x1, self.x2) < progress {
                low = middle;
            } else {
                high = middle;
            }
        }
        at((low + high) / 2., self.y1, self.y2)
    }
}

/// The curve CSS calls `ease`, which the system keeps for colour and opacity.
const EASE: CubicBezier = CubicBezier {
    x1: 0.25,
    y1: 0.1,
    x2: 0.25,
    y2: 1.,
};

/// How long a change takes and along which curve. These are the only timings
/// there are: each is one of the system's named transitions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    duration: Duration,
    curve: CubicBezier,
    /// Whether this moves something across the screen, which reduced motion
    /// drops, rather than fading it, which it keeps.
    travels: bool,
}

impl Timing {
    /// No motion: the change is there at once.
    pub const NONE: Timing = Timing::fade(Duration::ZERO, EASE);
    /// Hover and colour feedback.
    pub const FAST: Timing = Timing::fade(tokens::DURATION_FAST, EASE);
    /// What leaves: a popup, a dialog, a card over the page. It goes in the
    /// time of `FAST` on the curve it came with, fndn's `fast-out`: most of
    /// it is gone in the first frames, which is when it is watched.
    pub const FAST_OUT: Timing = Timing::fade(tokens::DURATION_FAST, tokens::EASING_OUT_STRONG);
    /// Small state changes: colour, opacity.
    pub const BASE: Timing = Timing::fade(tokens::DURATION_BASE, EASE);
    /// What leaves that came over `SLOW`, as a toast does: shorter, on the
    /// curve it came with.
    pub const BASE_OUT: Timing = Timing::fade(tokens::DURATION_BASE, tokens::EASING_OUT_STRONG);
    /// Tooltips.
    pub const TOOLTIP: Timing = Timing::fade(tokens::DURATION_TOOLTIP, tokens::EASING_OUT_STRONG);
    /// Something appearing over the rest: menus, popovers, a command bar.
    pub const POPUP: Timing = Timing::fade(tokens::DURATION_POPUP, tokens::EASING_OUT_STRONG);
    /// A dialog arriving over the dimmed application.
    pub const SLOW: Timing = Timing::fade(tokens::DURATION_SLOW, tokens::EASING_OUT_STRONG);
    /// A region opening or closing, and a row making or giving back its room.
    pub const REVEAL: Timing = Timing::travel(tokens::DURATION_REVEAL, tokens::EASING_OUT_STRONG);
    /// Travel on screen that answers the user: a list's highlight, a sidebar
    /// folding.
    pub const MOVE: Timing = Timing::travel(tokens::DURATION_MOVE, tokens::EASING_OUT_STRONG);

    /// A thumb or an indicator sliding from one option to another: a
    /// switch, a segmented control.
    pub const GLIDE: Timing = Timing::travel(tokens::DURATION_MOVE, tokens::EASING_MOVE);

    const fn fade(duration: Duration, curve: CubicBezier) -> Self {
        Self {
            duration,
            curve,
            travels: false,
        }
    }

    const fn travel(duration: Duration, curve: CubicBezier) -> Self {
        Self {
            duration,
            curve,
            travels: true,
        }
    }

    /// This timing, or none when `instant`: for a change with nothing to
    /// show, which is there at once.
    pub fn unless(self, instant: bool) -> Self {
        if instant { Timing::NONE } else { self }
    }

    /// This timing as the application's settings leave it: travel is dropped
    /// under reduced motion.
    pub(crate) fn in_effect(self, cx: &App) -> Self {
        self.unless(self.travels && cx.theme().reduced_motion())
    }

    /// A one-shot animation with this timing, for something that plays once
    /// when it is added.
    pub fn animation(self) -> Animation {
        let curve = self.curve;
        Animation::new(self.duration).with_easing(move |progress| curve.ease(progress))
    }
}

/// How far a popup that hangs under its trigger is drawn toward it while it
/// opens or closes, `shown` the way it is from 0 to 1.
///
/// fndn grows a popup from its trigger, from `popup-scale`. GPUI cannot
/// scale what it draws: the popup comes from its trigger by as much as its
/// edge would travel when grown from 96% of a hundred pixels, and stays in
/// place under reduced motion, as the scale does.
pub fn popup_shift(shown: f32, cx: &App) -> Pixels {
    const SHIFT: f32 = 4.;
    if cx.theme().reduced_motion() {
        px(0.)
    } else {
        px(SHIFT * (1. - shown.clamp(0., 1.)))
    }
}

/// The colour `amount` of the way from `from` to `to`, from 0 to 1.
pub fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    let amount = amount.clamp(0., 1.);
    let along = |from: f32, to: f32| from + (to - from) * amount;
    // Mixed with their opacity applied, so that fading from or to a clear
    // colour does not pass through that colour's own hue.
    let a = along(from.a, to.a);
    if a <= f32::EPSILON {
        return Rgba { a: 0., ..to };
    }
    Rgba {
        r: along(from.r * from.a, to.r * to.a) / a,
        g: along(from.g * from.a, to.g * to.a) / a,
        b: along(from.b * from.a, to.b * to.a) / a,
        a,
    }
}

/// `color`, see-through by `1 - amount`.
pub fn faded(color: Rgba, amount: f32) -> Rgba {
    Rgba {
        a: color.a * amount.clamp(0., 1.),
        ..color
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINEAR: CubicBezier = CubicBezier {
        x1: 0.,
        y1: 0.,
        x2: 1.,
        y2: 1.,
    };

    #[test]
    fn a_curve_starts_at_rest_and_ends_arrived() {
        for curve in [
            LINEAR,
            EASE,
            tokens::EASING_OUT_STRONG,
            tokens::EASING_IN_OUT_STRONG,
        ] {
            assert_eq!(curve.ease(0.), 0.);
            assert_eq!(curve.ease(1.), 1.);
        }
    }

    #[test]
    fn the_straight_curve_changes_nothing() {
        for progress in [0.1, 0.25, 0.5, 0.9] {
            assert!((LINEAR.ease(progress) - progress).abs() < 1e-3);
        }
    }

    #[test]
    fn the_strong_ease_out_covers_most_of_the_way_early() {
        assert!(tokens::EASING_OUT_STRONG.ease(0.3) > 0.8);
    }

    #[test]
    fn motion_never_goes_backwards() {
        let mut previous = 0.;
        for step in 0..=100 {
            let eased = tokens::EASING_OUT_STRONG.ease(step as f32 / 100.);
            assert!(eased >= previous - 1e-4);
            previous = eased;
        }
    }

    #[test]
    fn time_outside_the_motion_is_held_at_its_ends() {
        assert_eq!(tokens::EASING_OUT_STRONG.ease(-1.), 0.);
        assert_eq!(tokens::EASING_OUT_STRONG.ease(2.), 1.);
    }

    #[test]
    fn an_instant_change_takes_no_time() {
        assert_eq!(Timing::MOVE.unless(true), Timing::NONE);
        assert_eq!(Timing::MOVE.unless(false), Timing::MOVE);
    }

    const CLEAR: Rgba = Rgba {
        r: 0.,
        g: 0.,
        b: 0.,
        a: 0.,
    };
    const WHITE: Rgba = Rgba {
        r: 1.,
        g: 1.,
        b: 1.,
        a: 1.,
    };

    #[test]
    fn a_mix_starts_at_one_colour_and_ends_at_the_other() {
        let red = Rgba {
            r: 1.,
            g: 0.,
            b: 0.,
            a: 1.,
        };
        assert_eq!(mix(red, WHITE, 0.), red);
        assert_eq!(mix(red, WHITE, 1.), WHITE);
    }

    #[test]
    fn fading_in_from_clear_keeps_the_colour_and_changes_its_opacity() {
        let halfway = mix(CLEAR, WHITE, 0.5);
        assert_eq!((halfway.r, halfway.g, halfway.b), (1., 1., 1.));
        assert!((halfway.a - 0.5).abs() < 1e-6);
    }
}
