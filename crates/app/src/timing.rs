//! How long the browser takes to come up, and to draw its frames, told to
//! the log for its performance to be measured: see `docs/performance.md`.
//!
//! The steps of a start are told once each, at `info`, counted from the
//! moment the program began to run. The frames of a window are counted and
//! told at `debug`, so that a window that draws while nothing changes shows
//! in the log: an idle window draws none.

use gpui::{App, IntoElement, Styled as _, Window, canvas};
use std::{
    cell::Cell,
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicU8, Ordering},
    },
    time::{Duration, Instant},
};

static STARTED: OnceLock<Instant> = OnceLock::new();

/// The steps already told, one bit each.
static REACHED: AtomicU8 = AtomicU8::new(0);

/// Counts from now: the program began to run.
pub fn begin() {
    STARTED.get_or_init(Instant::now);
}

/// How long the program has run.
pub fn since_start() -> Duration {
    STARTED.get_or_init(Instant::now).elapsed()
}

/// A step of the browser's start.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// The profile is open, and held.
    ProfileOpened,
    /// The engine runs.
    EngineStarted,
    /// The shell of the window in front was made, with its session.
    WindowOpened,
    /// The window drew its first frame.
    FirstFrame,
    /// The window drew a frame with its sidebar listing the tabs.
    SidebarReady,
    /// The page in view finished loading for the first time.
    FirstPageLoaded,
}

impl Step {
    fn told(self) -> &'static str {
        match self {
            Step::ProfileOpened => "the profile is open",
            Step::EngineStarted => "the engine started",
            Step::WindowOpened => "the window was made",
            Step::FirstFrame => "the first frame was drawn",
            Step::SidebarReady => "the sidebar listed the tabs",
            Step::FirstPageLoaded => "the page in view loaded",
        }
    }
}

/// Tells the log that `step` was reached, the first time it is.
pub fn reached(step: Step) {
    let bit = 1 << step as u8;
    if REACHED.fetch_or(bit, Ordering::Relaxed) & bit == 0 {
        log::info!(
            "start: {} after {} ms",
            step.told(),
            since_start().as_millis()
        );
    }
}

/// How long a window's frames are counted before they are told.
const TALLIED_FOR: Duration = Duration::from_secs(1);

/// The frames a window drew, told to the log at `debug` about once a
/// second while it draws: how many, and how long they took from the start
/// of the shell's render to the end of its paint. Told one by one, writing
/// to the log would cost the frames more than drawing them.
#[derive(Clone, Default)]
pub struct Frames {
    tally: Rc<Cell<Tally>>,
}

impl Frames {
    /// What to draw last in a frame begun at `began`: nothing to see, it
    /// counts the frame once everything before it was painted. `sidebar`
    /// says whether the frame lists the tabs in a sidebar.
    pub fn marker(&self, began: Instant, sidebar: bool) -> impl IntoElement + use<> {
        let tally = self.tally.clone();
        canvas(
            |_, _: &mut Window, _: &mut App| {},
            move |_, (), _: &mut Window, _: &mut App| {
                reached(Step::FirstFrame);
                if sidebar {
                    reached(Step::SidebarReady);
                }
                let now = Instant::now();
                let mut counted = tally.get();
                if let Some(told) = counted.count(now - began, now) {
                    log::debug!("{told}");
                }
                tally.set(counted);
            },
        )
        .absolute()
        .size_0()
    }
}

/// The frames counted since they were last told.
#[derive(Clone, Copy, Default)]
struct Tally {
    since: Option<Instant>,
    frames: u32,
    total: Duration,
    slowest: Duration,
}

impl Tally {
    /// Counts a frame that took `took`, drawn at `now`; gives what to tell
    /// when the frames were counted long enough, and starts again.
    fn count(&mut self, took: Duration, now: Instant) -> Option<String> {
        let since = *self.since.get_or_insert(now);
        self.frames += 1;
        self.total += took;
        self.slowest = self.slowest.max(took);
        let over = now.duration_since(since);
        if over < TALLIED_FOR {
            return None;
        }
        let milliseconds = |duration: Duration| duration.as_secs_f64() * 1000.;
        let told = format!(
            "frames: {} in {:.2} s, {:.2} ms each, the slowest {:.2} ms",
            self.frames,
            over.as_secs_f64(),
            milliseconds(self.total) / f64::from(self.frames),
            milliseconds(self.slowest),
        );
        *self = Self::default();
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_told_together_once_a_second() {
        let start = Instant::now();
        let mut tally = Tally::default();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(tally.count(Duration::from_millis(2), at(0)), None);
        assert_eq!(tally.count(Duration::from_millis(6), at(500)), None);
        assert_eq!(
            tally.count(Duration::from_millis(4), at(1000)).as_deref(),
            Some("frames: 3 in 1.00 s, 4.00 ms each, the slowest 6.00 ms")
        );
        // Counted again from the next frame.
        assert_eq!(tally.count(Duration::from_millis(1), at(5000)), None);
        assert_eq!(tally.frames, 1);
    }
}
