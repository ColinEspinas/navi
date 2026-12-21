//! Two fingers swiped sideways on the sidebar go to the space before or
//! after the one shown, as the pages of a book.
//!
//! The tabs follow the fingers while they move, and fade as they go: the
//! list of the next space is not drawn beside them, so the one shown is
//! gone by the time the fingers are halfway to it. The mark of the space
//! they head to lights up as they get there. Let go, the list settles on a
//! spring that takes the fingers' speed: on the space they head to when
//! they went halfway, or would have with their speed, and back where it
//! was otherwise. On the way to another space, the space changes as the
//! list crosses the middle, where neither list shows, and the tabs of the
//! new one come on from the side the fingers went to. Fingers that touch
//! again while the list settles catch it where it is.
//!
//! Sideways means more sideways than down at the start: a swipe takes the
//! direction its first few points show, and a scroll that starts down the
//! list stays a scroll whatever it does after. Past the first and the last
//! space the list gives a little and comes back, as a scroll does at its
//! end.
//!
//! What the fingers do, the list does: it moves with them whichever way the
//! user's scrolling goes, as pages do when two fingers swipe between them.
//! A user who turned off two-finger swipes between pages keeps sideways
//! scrolls for scrolling. Under reduced motion the list does not move: it
//! fades as the fingers go, and the new space's tabs fade in.
//!
//! The scroll's stages come from macOS, which GPUI passes on only in part:
//! see [`system::scroll_being_handled`]. With them a swipe knows when the
//! fingers lift, when what follows is the system's coasting rather than
//! fingers, and when the system took the gesture back. Elsewhere GPUI's own
//! phases stand in for them.

use crate::{
    shell::{Intent, IntentHandler},
    space_bar::Spaces,
    system::{self, ScrollFacts, Stage},
};
use browser_core::SpaceId;
use fndn::{ActiveTheme as _, motion::Spring, tokens};
use gpui::{
    AnyElement, App, DispatchPhase, HitboxBehavior, IntoElement, MouseDownEvent, Pixels,
    ScrollEvent, Styled as _, TouchPhase, Window, WindowId, canvas,
};
use std::{
    cell::RefCell,
    cmp::Ordering,
    collections::{HashMap, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

/// How far the fingers go before the swipe knows which way they go: the
/// first points of a scroll waver.
const LOCK_TRAVEL: f32 = 4.;
/// The fingers' speed is how far they went in this last stretch of time.
const SPEED_SPAN: Duration = Duration::from_millis(80);
/// How long the fingers' speed at release counts for: where the list lands
/// is decided as though it had gone on that long at that speed. A flick
/// goes to the next space; fingers that slowed to a stop do not.
const PROJECTION: f32 = 0.15;
/// How stiff the give past the first and the last space is: iOS's.
const RUBBER: f32 = 0.55;
/// How fast a key throws the list toward a space that is not there, in
/// pixels a second: it goes some 16 points, and comes back.
const BUMP: f32 = 960.;
/// The fastest a list is let go, in pixels a second: a hard flick lands
/// as fast as a brisk one.
const TOP_SPEED: f32 = 4000.;
/// How far the fingers go for a whole page where the list is narrower: in
/// the rail, as in the narrowest sidebar.
pub const LEAST_PAGE: f32 = crate::sidebar::LEAST_WIDTH - 2. * crate::sidebar::PADDING;

/// The stage of a scroll, as a swipe reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Fingers touched the trackpad.
    Began,
    /// They moved.
    Changed,
    /// They lifted.
    Ended,
    /// The system took the gesture: it is as if it never happened.
    Cancelled,
    /// The system's coasting after the fingers lifted.
    Momentum,
    /// A mouse's wheel, or anything else without stages.
    Wheel,
}

/// The stage of a scroll: from what macOS says of it when it says
/// something, from GPUI's phase otherwise.
pub fn phase_of(touch: TouchPhase, precise: bool, facts: Option<ScrollFacts>) -> Phase {
    match facts {
        Some(facts) if facts.momentum != Stage::None => Phase::Momentum,
        Some(facts) => match facts.fingers {
            Stage::MayBegin | Stage::Began => Phase::Began,
            Stage::Changed | Stage::Stationary => Phase::Changed,
            Stage::Ended => Phase::Ended,
            Stage::Cancelled => Phase::Cancelled,
            Stage::None => Phase::Wheel,
        },
        None if !precise => Phase::Wheel,
        None => match touch {
            TouchPhase::Started => Phase::Began,
            TouchPhase::Moved => Phase::Changed,
            TouchPhase::Ended => Phase::Ended,
            TouchPhase::Cancelled => Phase::Cancelled,
        },
    }
}

/// How far the fingers went sideways, to the right, for a scroll of `dx`.
/// The system turns the scroll around for a user whose content goes
/// against the fingers: a swipe turns it back, for the list to go with the
/// fingers either way.
pub fn across(dx: f32, natural: bool) -> f32 {
    if natural { dx } else { -dx }
}

/// One step of a scroll.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    pub phase: Phase,
    /// How far the fingers went to the right: see [`across`].
    pub across: f32,
    /// How far they went along the list, either way.
    pub along: f32,
    pub at: Instant,
}

/// What a swipe has room for from the space shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    /// How far the fingers go for a whole page: from one space's place to
    /// the next.
    pub page: f32,
    /// There is a space before it, which the fingers going right show.
    pub before: bool,
    /// There is a space after it, which the fingers going left show.
    pub after: bool,
}

/// Where a list let go lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    /// Back where it was.
    Back,
    /// On the space before the one shown.
    Before,
    /// On the space after it.
    After,
}

impl Landing {
    /// Where the list of the space shown is when the list has landed.
    fn place(self, page: f32) -> f32 {
        match self {
            Landing::Back => 0.,
            Landing::Before => page,
            Landing::After => -page,
        }
    }
}

/// Whether a step is the swipe's: if it is, nothing else scrolls with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Pass,
    Hold,
}

/// Where the list is drawn while a swipe moves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// How far to the right of its place it is.
    pub shift: f32,
    /// How much of it shows, from 0 to 1.
    pub fade: f32,
}

impl Look {
    /// A list at rest on its space.
    pub const STILL: Look = Look {
        shift: 0.,
        fade: 1.,
    };
}

/// A swipe between the spaces of one list.
#[derive(Debug, Default)]
pub struct Swipe {
    state: State,
    /// What the system coasts on after a swipe is the swipe's too, until
    /// the fingers touch again: it scrolls nothing.
    coasting: bool,
    /// The fingers still down are those of a swipe broken off: what they
    /// do is still the swipe's, and scrolls nothing, until they lift.
    spent: bool,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Idle,
    /// Fingers are down and have not gone far enough to say which way.
    /// `from` is where they caught the list, if it was moving.
    Pending {
        from: f32,
        moved: (f32, f32),
        room: Room,
    },
    /// The fingers scroll the list: nothing more of theirs is the swipe's.
    Declined,
    /// The list follows the fingers, from where they caught it.
    Tracking {
        from: f32,
        fingers: f32,
        /// Where the fingers were, and when, for their speed.
        trail: VecDeque<(Instant, f32)>,
        room: Room,
    },
    /// Let go, the list settles.
    Settling {
        spring: Spring,
        landing: Landing,
        room: Room,
        /// The space it lands on was asked for, the list being this far
        /// from that space's place then: from then on the list is that
        /// space's, and it shows more the nearer it is.
        asked: Option<f32>,
    },
}

impl Swipe {
    /// Takes one step of a scroll, with the `room` the space shown leaves.
    /// The fingers that touch start a swipe only if `may_begin`: over the
    /// sidebar, with swipes between pages on.
    pub fn step(&mut self, step: Step, room: Room, may_begin: bool) -> Answer {
        if self.spent {
            match step.phase {
                Phase::Changed => return Answer::Hold,
                Phase::Ended | Phase::Cancelled => {
                    self.spent = false;
                    self.coasting = step.phase == Phase::Ended;
                    return Answer::Hold;
                }
                _ => self.spent = false,
            }
        }
        let state = std::mem::take(&mut self.state);
        let (state, answer) = match (state, step.phase) {
            (state, Phase::Began) => {
                self.coasting = false;
                // Fingers that touch catch a list on its way.
                let from = Self::shift_of(&state, step.at);
                if !may_begin && from == 0. {
                    (State::Idle, Answer::Pass)
                } else {
                    // The fingers may have moved already as they began.
                    let pending = State::Pending {
                        from,
                        moved: (step.across, step.along),
                        room,
                    };
                    (pending, Self::hold_if(from != 0.))
                }
            }
            (
                State::Pending {
                    from,
                    moved: (x, y),
                    room,
                },
                Phase::Changed,
            ) => {
                let moved = (x + step.across, y + step.along);
                if moved.0.hypot(moved.1) < LOCK_TRAVEL {
                    (
                        State::Pending { from, moved, room },
                        Self::hold_if(from != 0.),
                    )
                } else if moved.0.abs() > moved.1.abs() {
                    let tracking = State::Tracking {
                        from,
                        fingers: moved.0,
                        trail: VecDeque::from([(step.at, moved.0)]),
                        room,
                    };
                    (tracking, Answer::Hold)
                } else if from != 0. {
                    // A list caught on its way and then scrolled goes on
                    // to its place.
                    (
                        Self::settle(from, 0., Landing::Back, room, step.at),
                        Answer::Pass,
                    )
                } else {
                    (State::Declined, Answer::Pass)
                }
            }
            (
                State::Tracking {
                    from,
                    fingers,
                    mut trail,
                    room,
                },
                Phase::Changed,
            ) => {
                let fingers = fingers + step.across;
                trail.push_back((step.at, fingers));
                // Enough is kept to know the speed over its span.
                while trail.len() > 2
                    && trail
                        .get(1)
                        .is_some_and(|(at, _)| step.at.duration_since(*at) > SPEED_SPAN)
                {
                    trail.pop_front();
                }
                let tracking = State::Tracking {
                    from,
                    fingers,
                    trail,
                    room,
                };
                (tracking, Answer::Hold)
            }
            (
                State::Tracking {
                    from,
                    fingers,
                    trail,
                    room,
                },
                phase @ (Phase::Ended | Phase::Cancelled),
            ) => {
                let raw = from + fingers;
                let (landing, speed) = match phase {
                    Phase::Ended => {
                        let speed = speed(&trail, step.at);
                        (decide(raw, speed, room), speed)
                    }
                    _ => (Landing::Back, 0.),
                };
                let at = rubber(raw, room);
                // Past the ends the list was held back: it leaves from
                // where it shows, still.
                let speed = if at == raw { speed } else { 0. };
                self.coasting = phase == Phase::Ended;
                (
                    Self::settle(at, speed, landing, room, step.at),
                    Answer::Hold,
                )
            }
            // Caught and let go without moving: it goes on to where it is
            // nearer.
            (State::Pending { from, room, .. }, Phase::Ended | Phase::Cancelled) if from != 0. => {
                let landing = decide(from, 0., room);
                (Self::settle(from, 0., landing, room, step.at), Answer::Hold)
            }
            (State::Pending { .. } | State::Declined, Phase::Ended | Phase::Cancelled) => {
                (State::Idle, Answer::Pass)
            }
            // The fingers lifted: what coasts after them is the swipe's.
            (state, Phase::Momentum) => (state, Self::hold_if(self.coasting)),
            // Anything else is not the swipe's, and changes nothing of it.
            (state, _) => (state, Answer::Pass),
        };
        self.state = state;
        answer
    }

    fn hold_if(hold: bool) -> Answer {
        if hold { Answer::Hold } else { Answer::Pass }
    }

    fn settle(at: f32, speed: f32, landing: Landing, room: Room, now: Instant) -> State {
        State::Settling {
            spring: Spring::new(
                at,
                speed.clamp(-TOP_SPEED, TOP_SPEED),
                landing.place(room.page),
                tokens::DURATION_ENTER,
                now,
            ),
            landing,
            room,
            asked: None,
        }
    }

    /// How far from its place the list of the space shown is in `state`,
    /// counting a space asked for as shown.
    fn shift_of(state: &State, now: Instant) -> f32 {
        match state {
            State::Idle | State::Declined => 0.,
            State::Pending { from, .. } => *from,
            State::Tracking {
                from,
                fingers,
                room,
                ..
            } => rubber(from + fingers, *room),
            State::Settling {
                spring,
                landing,
                room,
                asked,
            } => {
                let place = match asked {
                    Some(_) => landing.place(room.page),
                    None => 0.,
                };
                spring.value_at(now) - place
            }
        }
    }

    /// The space to go to, once, when the settling list crosses the middle
    /// on its way there: neither list shows then.
    pub fn ask(&mut self, now: Instant) -> Option<Landing> {
        let State::Settling {
            spring,
            landing,
            room,
            asked,
        } = &mut self.state
        else {
            return None;
        };
        if asked.is_some() || *landing == Landing::Back {
            return None;
        }
        let at = spring.value_at(now);
        let half = room.page / 2.;
        let crossed = match landing {
            Landing::Before => at >= half,
            _ => at <= -half,
        };
        if crossed || !spring.is_moving_at(now) {
            *asked = Some((at - landing.place(room.page)).abs());
            return Some(*landing);
        }
        None
    }

    /// Where the list of the space shown is drawn, while the swipe moves
    /// it: `arrived` says the space shown is the one asked for, once it is.
    pub fn look(&self, now: Instant, arrived: bool) -> Option<Look> {
        match &self.state {
            State::Idle | State::Declined => None,
            State::Pending { from, room, .. } => (*from != 0.).then(|| look_at(*from, *room)),
            State::Tracking {
                from,
                fingers,
                room,
                ..
            } => Some(look_at(rubber(from + fingers, *room), *room)),
            State::Settling {
                spring,
                landing,
                room,
                asked,
            } => {
                let at = spring.value_at(now);
                Some(match asked.filter(|_| arrived) {
                    // The new space's list comes on unseen from where it
                    // was when the space changed: from the middle, or from
                    // nearer when the fingers let go past it.
                    Some(left) => {
                        let shift = at - landing.place(room.page);
                        let fade = match left >= 1. {
                            true => (1. - shift.abs() / left).clamp(0., 1.),
                            false => 1.,
                        };
                        Look { shift, fade }
                    }
                    None => look_at(at, *room),
                })
            }
        }
    }

    /// The space the fingers head to, and how far they are there, from 0
    /// to 1 at the middle; while the list goes there, until it is asked for.
    pub fn aim(&self, now: Instant) -> Option<(Landing, f32)> {
        match &self.state {
            State::Tracking {
                from,
                fingers,
                room,
                ..
            } => {
                let at = rubber(from + fingers, *room);
                let amount = (at.abs() / (room.page / 2.)).min(1.);
                match at {
                    at if at > 0. && room.before => Some((Landing::Before, amount)),
                    at if at < 0. && room.after => Some((Landing::After, amount)),
                    _ => None,
                }
            }
            State::Settling {
                spring,
                landing,
                room,
                asked: None,
            } if *landing != Landing::Back => {
                let at = spring.value_at(now).abs();
                Some((*landing, (at / (room.page / 2.)).min(1.)))
            }
            _ => None,
        }
    }

    /// Whether the list still settles at `now`; at rest, the swipe is over.
    pub fn settles(&mut self, now: Instant) -> bool {
        let State::Settling { spring, .. } = &self.state else {
            return false;
        };
        if spring.is_moving_at(now) {
            return true;
        }
        self.state = State::Idle;
        false
    }

    /// Whether the swipe is on: the fingers move the list, or it settles.
    pub fn is_on(&self) -> bool {
        !matches!(self.state, State::Idle | State::Declined)
    }

    /// Whether the fingers down move the list.
    fn holds_fingers(&self) -> bool {
        match self.state {
            State::Pending { from, .. } => from != 0.,
            State::Tracking { .. } => true,
            _ => false,
        }
    }

    /// Breaks off the swipe of fingers that still move the list, as when
    /// a button is pressed or the window put aside: the system may say
    /// nothing more of those fingers, and the list would stay where they
    /// left it. It goes back to its place, and nothing of theirs moves it
    /// again. Whether there was such a swipe to break off.
    pub fn break_off(&mut self, now: Instant) -> bool {
        let room = match &self.state {
            State::Pending { from, room, .. } if *from != 0. => *room,
            State::Tracking { room, .. } => *room,
            // Fingers that have not moved yet were no swipe: a press with
            // two fingers down is the other button's.
            State::Pending { .. } => {
                self.state = State::Idle;
                return false;
            }
            _ => return false,
        };
        let at = Self::shift_of(&self.state, now);
        self.state = Self::settle(at, 0., Landing::Back, room, now);
        self.spent = true;
        true
    }

    /// Goes to the space on the side of `landing` as a swipe let go there
    /// would, from where the list is and at the speed it has: a space was
    /// asked for, by its mark, a key or a menu. The space changes as the list crosses the middle,
    /// as for the fingers. Fingers still down on a list move it no more.
    pub fn go(&mut self, landing: Landing, room: Room, now: Instant) {
        let speed = match &self.state {
            State::Settling { spring, .. } => spring.speed_at(now),
            _ => 0.,
        };
        let at = Self::shift_of(&self.state, now);
        self.spent = self.holds_fingers();
        self.state = Self::settle(at, speed, landing, room, now);
    }

    /// Gives a little toward `landing` and comes back, from where the list
    /// is: a key asked for a space where there is none. Fingers down on the
    /// list keep it.
    pub fn bump(&mut self, landing: Landing, room: Room, now: Instant) {
        if self.holds_fingers() {
            return;
        }
        let kick = match landing {
            Landing::Before => BUMP,
            Landing::After => -BUMP,
            Landing::Back => return,
        };
        let speed = match &self.state {
            State::Settling { spring, .. } => spring.speed_at(now),
            _ => 0.,
        };
        let at = Self::shift_of(&self.state, now);
        self.state = Self::settle(at, speed + kick, Landing::Back, room, now);
    }

    /// Ends the swipe at once, the list in its place: the space shown
    /// changed by other means, and what the swipe was doing is moot.
    pub fn drop_now(&mut self) {
        self.spent = self.holds_fingers();
        self.state = State::Idle;
    }
}

/// How the list looks `shift` from its place: it fades out by the middle
/// the way there is a space, and only gives the other way.
fn look_at(shift: f32, room: Room) -> Look {
    let toward = (shift > 0. && room.before) || (shift < 0. && room.after);
    let fade = match toward {
        true => (1. - shift.abs() / (room.page / 2.)).clamp(0., 1.),
        false => 1.,
    };
    Look { shift, fade }
}

/// Where the list is with the fingers `raw` from its place: with them as
/// far as the next space, and held back past it, or past the first or the
/// last space, more the further they go.
pub fn rubber(raw: f32, room: Room) -> f32 {
    let page = room.page;
    let band = |over: f32| page * (1. - 1. / (over * RUBBER / page + 1.));
    let right = if room.before { page } else { 0. };
    let left = if room.after { page } else { 0. };
    if raw > right {
        right + band(raw - right)
    } else if raw < -left {
        -left - band(-raw - left)
    } else {
        raw
    }
}

/// Where a list let go `raw` from its place, with the fingers going at
/// `speed` pixels a second, lands: on the space the fingers went toward
/// when they went halfway to it, or would have with their speed; back
/// otherwise. Fingers that turn back hard take it back.
pub fn decide(raw: f32, speed: f32, room: Room) -> Landing {
    let projected = raw + speed * PROJECTION;
    let half = room.page / 2.;
    if raw > 0. && projected >= half && room.before {
        Landing::Before
    } else if raw < 0. && projected <= -half && room.after {
        Landing::After
    } else {
        Landing::Back
    }
}

/// How fast the fingers went at `now`, in pixels a second, over the last
/// [`SPEED_SPAN`] of their `trail`: nothing when they had stopped.
pub fn speed(trail: &VecDeque<(Instant, f32)>, now: Instant) -> f32 {
    let Some(&(_, last)) = trail.back() else {
        return 0.;
    };
    // From the last point before the span, or the first one there is.
    let start = now.checked_sub(SPEED_SPAN);
    let base = trail
        .iter()
        .rev()
        .find(|(at, _)| start.is_some_and(|start| *at <= start))
        .or(trail.front());
    let Some(&(then, there)) = base else {
        return 0.;
    };
    let span = now.saturating_duration_since(then).as_secs_f32();
    if span < 0.001 {
        return 0.;
    }
    (last - there) / span
}

/// What the sidebar keeps of a swipe.
#[derive(Default)]
struct Kept {
    swipe: Swipe,
    /// The space the swipe asked for.
    target: Option<SpaceId>,
    /// The space shown when the sidebar was last drawn.
    shown: Option<SpaceId>,
    /// The space whose mark was clicked, which the list goes to in place
    /// of the one beside, until fingers take it.
    goal: Option<SpaceId>,
}

/// What a swipe does to the sidebar in this frame.
pub struct Swiping {
    /// Where the tabs are drawn while a swipe moves them.
    pub look: Option<Look>,
    /// The mark of the space the fingers head to, and how far they are.
    pub aimed: Option<(SpaceId, f32)>,
    /// What takes the scrolls: to put over the whole sidebar, last.
    pub catcher: AnyElement,
    /// Goes to a space as a swipe let go would: for its mark, clicked.
    pub reach: Reach,
}

/// How the sidebar drawn goes to another space, or gives at its ends: for
/// whatever asks for a space but the fingers, a mark clicked, a key, a
/// menu.
#[derive(Clone)]
pub struct Reach {
    kept: gpui::Entity<Kept>,
    room: Room,
    /// The spaces, in their order.
    places: Rc<[SpaceId]>,
    /// The place of the space shown.
    shown: usize,
}

impl Reach {
    /// Goes to `space` as a swipe let go there would: the space changes as
    /// the list crosses the middle. Whether it does: a space the list does
    /// not know is the caller's to show.
    pub fn go(&self, space: SpaceId, cx: &mut App) -> bool {
        let Some(to) = self.places.iter().position(|id| *id == space) else {
            return false;
        };
        let landing = match to.cmp(&self.shown) {
            Ordering::Less => Landing::Before,
            Ordering::Greater => Landing::After,
            Ordering::Equal => return true,
        };
        let room = self.room;
        self.kept.update(cx, |kept, cx| {
            kept.swipe.go(landing, room, Instant::now());
            kept.goal = Some(space);
            kept.target = None;
            cx.notify();
        });
        true
    }

    /// Gives a little toward `landing` and comes back: a key asked for the
    /// space past the last or before the first, and there is none.
    pub fn bump(&self, landing: Landing, cx: &mut App) {
        let room = self.room;
        self.kept.update(cx, |kept, cx| {
            kept.swipe.bump(landing, room, Instant::now());
            kept.goal = None;
            kept.target = None;
            cx.notify();
        });
    }
}

thread_local! {
    /// The sidebar drawn in the last frame of each window. A window whose
    /// last frame drew none has none.
    static DRAWN: RefCell<HashMap<WindowId, Reach>> = RefCell::new(HashMap::new());
}

/// Forgets the window's sidebar: the window is drawn again, or it closed.
pub fn forget_drawn(window: &Window) {
    let id = window.window_handle().window_id();
    DRAWN.with_borrow_mut(|drawn| drawn.remove(&id));
}

/// The sidebar the window drew last, to go to another space with: none
/// where none was drawn, and the space is shown at once.
pub fn drawn(window: &Window) -> Option<Reach> {
    let id = window.window_handle().window_id();
    DRAWN.with_borrow(|drawn| drawn.get(&id).cloned())
}

/// The swipe of the list named `key`, between `spaces`, a page being
/// `page` wide: the list's breadth.
pub fn swiping(
    key: &'static str,
    spaces: &Spaces,
    page: f32,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Swiping {
    let kept = window.use_keyed_state(key, cx, |_, _| Kept::default());
    let now = Instant::now();
    let shown = spaces.shown_id();
    let room = Room {
        page: page.max(LEAST_PAGE),
        before: spaces.shown > 0,
        after: spaces.shown + 1 < spaces.faces.len(),
    };
    let neighbour = |landing: Landing| {
        let place = match landing {
            Landing::Back => return None,
            Landing::Before => spaces.shown.checked_sub(1)?,
            Landing::After => spaces.shown + 1,
        };
        spaces.faces.get(place).map(|face| face.id)
    };
    let active = window.is_window_active();
    let (ask, look, aimed, settles) = kept.update(cx, |kept, _| {
        // Another space shown than the one the swipe asked for, by a key
        // or a click, ends it where it is: the new list is simply shown.
        if shown != kept.shown && shown != kept.target && kept.swipe.is_on() {
            kept.swipe.drop_now();
            kept.target = None;
        }
        kept.shown = shown;
        // The window put aside may never hear of the fingers again.
        if !active {
            kept.swipe.break_off(now);
        }
        // The space the list heads to: the one clicked, or the one beside.
        let goal = kept.goal;
        let heads_to = |landing| goal.or_else(|| neighbour(landing));
        let ask = kept.swipe.ask(now).and_then(heads_to);
        if ask.is_some() {
            kept.target = ask;
        }
        let arrived = kept.target.is_some() && kept.target == shown;
        let look = kept.swipe.look(now, arrived);
        let aimed = kept
            .swipe
            .aim(now)
            .and_then(|(landing, amount)| Some((heads_to(landing)?, amount)));
        let settles = kept.swipe.settles(now);
        if !kept.swipe.is_on() {
            kept.target = None;
            kept.goal = None;
        }
        (ask, look, aimed, settles)
    });
    if let Some(space) = ask {
        // Not while the window is drawn: after it.
        window.defer(cx, move |window, cx| {
            on_intent(Intent::ShowSpace(space), window, cx)
        });
    }
    if settles {
        window.request_animation_frame();
    }
    // Under reduced motion, nothing travels: the list fades in place.
    let travels = !cx.theme().reduced_motion();
    let look = look.map(|look| Look {
        fade: look.fade,
        shift: if travels { look.shift } else { 0. },
    });
    let reach = Reach {
        kept: kept.clone(),
        room,
        places: spaces.faces.iter().map(|face| face.id).collect(),
        shown: spaces.shown,
    };
    // What asks for a space elsewhere, a key or a menu, goes there by it.
    let id = window.window_handle().window_id();
    DRAWN.with_borrow_mut(|drawn| drawn.insert(id, reach.clone()));
    Swiping {
        look,
        aimed,
        reach,
        // Drawn in its place, the window's hit test never counted it under
        // the pointer: something the window draws after the sidebar keeps
        // the pointer from it. Deferred, it is drawn after the rest of the
        // window and before its menus, which keep the pointer from it, and
        // so keep swipes from starting, while they are open.
        catcher: gpui::deferred(catcher(kept, room)).into_any_element(),
    }
}

/// What takes the scrolls over the sidebar before what scrolls in it: the
/// swipe's steps scroll nothing else.
fn catcher(kept: gpui::Entity<Kept>, room: Room) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            let line_height = window.line_height();
            let kept_for_presses = kept.clone();
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let step = step_of(event, line_height);
                // A swipe starts over the sidebar only, and only for a user
                // who swipes between pages with two fingers.
                let may_begin = step.phase == Phase::Began
                    && hitbox.should_handle_scroll(window)
                    && system::swipes_between_pages();
                let answer = kept.update(cx, |kept, cx| {
                    // Fingers that touch take the list from a click.
                    if step.phase == Phase::Began {
                        kept.goal = None;
                    }
                    let answer = kept.swipe.step(step, room, may_begin);
                    if answer == Answer::Hold || kept.swipe.is_on() {
                        cx.notify();
                    }
                    answer
                });
                // What a swipe makes of each scroll, for BROWSER_LOG=trace.
                log::trace!(
                    "{:?} by {:.1}, {:.1} (may begin: {may_begin}): {answer:?}",
                    step.phase,
                    step.across,
                    step.along
                );
                if answer == Answer::Hold {
                    cx.stop_propagation();
                }
            });
            // A button pressed while the fingers move the list breaks the
            // swipe off: the system may then say nothing more of them,
            // and a press of two fingers is the other button's, which
            // would ask for a menu of what moves under it. The press is
            // the swipe's, and does nothing else.
            let kept = kept_for_presses;
            window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                if phase != DispatchPhase::Capture {
                    return;
                }
                let broke = kept.update(cx, |kept, cx| {
                    let broke = kept.swipe.break_off(Instant::now());
                    if broke {
                        cx.notify();
                    }
                    broke
                });
                if broke {
                    log::trace!("broken off by a press");
                    cx.stop_propagation();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// A scroll as a swipe reads it.
fn step_of(event: &ScrollEvent, line_height: Pixels) -> Step {
    let delta = event.delta.pixel_delta(line_height);
    let (dx, dy) = (f32::from(delta.x), f32::from(delta.y));
    let precise = event.delta.precise();
    // What macOS says of it, if it is the scroll it is dispatching.
    let facts = system::scroll_being_handled().filter(|facts| precise && facts.delta == (dx, dy));
    Step {
        phase: phase_of(event.touch_phase, precise, facts),
        across: across(dx, facts.is_none_or(|facts| facts.natural)),
        along: dy,
        at: Instant::now(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: f32 = 200.;
    const BOTH: Room = Room {
        page: PAGE,
        before: true,
        after: true,
    };
    const FIRST: Room = Room {
        page: PAGE,
        before: false,
        after: true,
    };

    /// Steps of a scroll, each 8ms after the last, from `start`.
    struct Fingers {
        at: Instant,
    }

    impl Fingers {
        fn new() -> Self {
            Self { at: Instant::now() }
        }

        fn step(&mut self, phase: Phase, across: f32, along: f32) -> Step {
            self.at += Duration::from_millis(8);
            Step {
                phase,
                across,
                along,
                at: self.at,
            }
        }

        fn wait(&mut self, ms: u64) {
            self.at += Duration::from_millis(ms);
        }
    }

    fn swipe_by(swipe: &mut Swipe, fingers: &mut Fingers, room: Room, steps: &[f32]) -> Answer {
        let mut answer = swipe.step(fingers.step(Phase::Began, 0., 0.), room, true);
        for &across in steps {
            answer = swipe.step(fingers.step(Phase::Changed, across, 0.), room, true);
        }
        answer
    }

    fn shift(swipe: &Swipe, now: Instant) -> f32 {
        swipe.look(now, false).map_or(0., |look| look.shift)
    }

    #[test]
    fn sideways_fingers_take_the_swipe_and_the_list_follows_them() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        let answer = swipe_by(&mut swipe, &mut fingers, BOTH, &[3., 3., 10.]);
        assert_eq!(answer, Answer::Hold);
        assert_eq!(shift(&swipe, fingers.at), 16.);
    }

    #[test]
    fn fingers_that_start_down_the_list_scroll_it_whatever_they_do_next() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, true);
        let down = swipe.step(fingers.step(Phase::Changed, 1., 6.), BOTH, true);
        assert_eq!(down, Answer::Pass);
        let sideways = swipe.step(fingers.step(Phase::Changed, 40., 0.), BOTH, true);
        assert_eq!(sideways, Answer::Pass);
        assert!(!swipe.is_on());
    }

    #[test]
    fn the_axis_waits_for_the_first_few_points() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, true);
        // A point sideways, then the fingers go down: it is a scroll.
        let first = swipe.step(fingers.step(Phase::Changed, 2., 0.), BOTH, true);
        assert_eq!(first, Answer::Pass, "the first points still scroll");
        swipe.step(fingers.step(Phase::Changed, 0., 5.), BOTH, true);
        assert!(!swipe.is_on());
    }

    #[test]
    fn a_tie_is_a_scroll() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, true);
        swipe.step(fingers.step(Phase::Changed, 4., -4.), BOTH, true);
        assert!(!swipe.is_on());
    }

    #[test]
    fn a_swipe_does_not_start_where_it_may_not() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, false);
        let answer = swipe.step(fingers.step(Phase::Changed, 30., 0.), BOTH, true);
        assert_eq!(answer, Answer::Pass);
        assert!(!swipe.is_on());
    }

    #[test]
    fn a_short_slow_swipe_goes_back() {
        assert_eq!(decide(60., 100., BOTH), Landing::Back);
        assert_eq!(decide(-60., -100., BOTH), Landing::Back);
    }

    #[test]
    fn past_halfway_the_swipe_lands_on_the_next_space() {
        assert_eq!(decide(101., 0., BOTH), Landing::Before);
        assert_eq!(decide(-101., 0., BOTH), Landing::After);
    }

    #[test]
    fn a_flick_is_enough() {
        assert_eq!(decide(-30., -1500., BOTH), Landing::After);
        assert_eq!(decide(30., 1500., BOTH), Landing::Before);
    }

    #[test]
    fn fingers_that_turn_back_take_the_list_back() {
        assert_eq!(decide(150., -1200., BOTH), Landing::Back);
        // However hard, a flick back does not go to the other side.
        assert_eq!(decide(20., -5000., BOTH), Landing::Back);
    }

    #[test]
    fn there_is_nowhere_to_go_before_the_first_space() {
        assert_eq!(decide(180., 2000., FIRST), Landing::Back);
        assert_eq!(decide(-180., 0., FIRST), Landing::After);
    }

    #[test]
    fn past_the_first_space_the_list_gives_less_and_less() {
        let a = rubber(50., FIRST);
        let b = rubber(100., FIRST);
        assert!(a > 0. && a < 50.);
        assert!(b > a && b - a < a, "{a} then {b}");
        // Toward a space it follows the fingers, as far as that space.
        assert_eq!(rubber(-150., FIRST), -150.);
        assert!(rubber(-250., FIRST) > -250.);
    }

    #[test]
    fn the_speed_is_that_of_the_fingers_last_moves() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let trail = VecDeque::from([(ms(0), 0.), (ms(40), 10.), (ms(100), 40.), (ms(140), 80.)]);
        // From the last point before the span, at 40ms, to the last: 70
        // points in the 100ms until 140.
        let speed = speed(&trail, ms(140));
        assert!((speed - 700.).abs() < 1., "{speed}");
    }

    #[test]
    fn fingers_that_stopped_before_lifting_have_no_speed() {
        let start = Instant::now();
        let ms = |ms: u64| start + Duration::from_millis(ms);
        let trail = VecDeque::from([(ms(0), 0.), (ms(20), 40.), (ms(40), 80.)]);
        assert_eq!(speed(&trail, ms(400)), 0.);
    }

    #[test]
    fn a_flick_lands_on_the_next_space_and_asks_for_it_halfway() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[-5., -10., -15., -20.]);
        let ended = swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        assert_eq!(ended, Answer::Hold);
        assert_eq!(
            swipe.aim(fingers.at).map(|(landing, _)| landing),
            Some(Landing::After)
        );
        // Before the middle nothing is asked; past it, the space after once.
        assert_eq!(swipe.ask(fingers.at), None);
        let mut asked = Vec::new();
        for _ in 0..60 {
            fingers.wait(8);
            asked.extend(swipe.ask(fingers.at));
        }
        assert_eq!(asked, [Landing::After]);
        // The list of the new space comes on from the right, to its place.
        let look = swipe.look(fingers.at, true).expect("still settling");
        assert!(look.shift >= 0. && look.shift < 1., "{look:?}");
        fingers.wait(500);
        assert!(!swipe.settles(fingers.at));
        assert!(!swipe.is_on());
    }

    #[test]
    fn the_lists_are_unseen_when_the_space_changes() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[-30., -30., -30., -30.]);
        swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        while swipe.ask(fingers.at).is_none() {
            fingers.wait(1);
        }
        let old = swipe.look(fingers.at, false).expect("settling").fade;
        let new = swipe.look(fingers.at, true).expect("settling").fade;
        assert!(old < 0.05 && new < 0.05, "{old} and {new}");
    }

    #[test]
    fn let_go_short_it_springs_back_and_asks_for_nothing() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[5., 10., 10.]);
        fingers.wait(200);
        swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        for _ in 0..80 {
            fingers.wait(8);
            assert_eq!(swipe.ask(fingers.at), None);
        }
        assert_eq!(shift(&swipe, fingers.at), 0.);
        assert!(!swipe.settles(fingers.at));
    }

    #[test]
    fn a_gesture_the_system_takes_back_goes_back() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[-60., -60.]);
        swipe.step(fingers.step(Phase::Cancelled, 0., 0.), BOTH, true);
        fingers.wait(1000);
        assert_eq!(swipe.ask(fingers.at), None);
        assert_eq!(shift(&swipe, fingers.at), 0.);
    }

    #[test]
    fn a_press_breaks_the_swipe_off_and_the_rest_of_its_fingers_scroll_nothing() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[-40., -40.]);
        assert!(swipe.break_off(fingers.at));
        // It goes back from where the fingers left it, with no space asked
        // for, though the system says nothing more of them.
        assert_eq!(shift(&swipe, fingers.at), -80.);
        for _ in 0..80 {
            fingers.wait(8);
            assert_eq!(swipe.ask(fingers.at), None);
        }
        assert_eq!(shift(&swipe, fingers.at), 0.);
        assert!(!swipe.settles(fingers.at));
        // If it does say more of them, none of it moves or scrolls the list,
        // nor what coasts after them.
        let moved = swipe.step(fingers.step(Phase::Changed, -60., 2.), BOTH, true);
        assert_eq!(moved, Answer::Hold);
        assert!(!swipe.is_on());
        swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        let coast = swipe.step(fingers.step(Phase::Momentum, -8., 0.), BOTH, true);
        assert_eq!(coast, Answer::Hold);
        // Fingers that touch again swipe anew.
        let again = swipe_by(&mut swipe, &mut fingers, BOTH, &[-20.]);
        assert_eq!(again, Answer::Hold);
        assert_eq!(shift(&swipe, fingers.at), -20.);
    }

    #[test]
    fn a_press_with_fingers_that_have_not_moved_is_no_swipe() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, true);
        assert!(!swipe.break_off(fingers.at), "two fingers pressed: a menu");
        let scroll = swipe.step(fingers.step(Phase::Changed, 0., 20.), BOTH, true);
        assert_eq!(scroll, Answer::Pass);
        // Nor is one while nothing moves the list.
        let mut idle = Swipe::default();
        assert!(!idle.break_off(fingers.at));
    }

    #[test]
    fn a_mark_clicked_moves_the_list_as_a_swipe_let_go() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.go(Landing::After, BOTH, fingers.at);
        assert_eq!(shift(&swipe, fingers.at), 0., "it leaves from its place");
        let mut asked = 0;
        let mut last = 0.;
        for _ in 0..60 {
            fingers.wait(8);
            if swipe.ask(fingers.at).is_some() {
                asked += 1;
                // Asked for as it crosses the middle, where nothing shows.
                let look = swipe.look(fingers.at, true).expect("on its way");
                assert!(look.fade < 0.1, "unseen at the change: {look:?}");
            }
            let now = swipe.look(fingers.at, asked > 0).map_or(0., |l| l.shift);
            if asked == 0 {
                assert!(now <= last + 0.01, "it goes the fingers' way only");
                last = now;
            }
        }
        assert_eq!(asked, 1);
        assert!(!swipe.settles(fingers.at + Duration::from_millis(500)));
    }

    #[test]
    fn a_key_past_the_last_space_bumps_the_list_and_it_comes_back() {
        let last = Room {
            page: PAGE,
            before: true,
            after: false,
        };
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.bump(Landing::After, last, fingers.at);
        let mut farthest: f32 = 0.;
        for _ in 0..60 {
            fingers.wait(8);
            assert_eq!(swipe.ask(fingers.at), None, "no space is asked for");
            let look = swipe.look(fingers.at, false).expect("it bumps");
            assert_eq!(look.fade, 1., "the list stays in full");
            assert!(look.shift <= 0.01, "it goes the way of the key only");
            farthest = farthest.min(look.shift);
        }
        assert!((-20.0..-12.).contains(&farthest), "{farthest}");
        assert!(!swipe.settles(fingers.at));
    }

    #[test]
    fn a_mark_clicked_on_the_way_turns_the_list_without_a_jump() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe.go(Landing::After, BOTH, fingers.at);
        fingers.wait(40);
        let before = shift(&swipe, fingers.at);
        assert!(before < -1., "on its way: {before}");
        swipe.go(Landing::Before, BOTH, fingers.at);
        assert!((shift(&swipe, fingers.at) - before).abs() < 0.01);
        fingers.wait(8);
        // It still goes on its way for a moment, at the speed it had.
        assert!(shift(&swipe, fingers.at) < before);
    }

    #[test]
    fn another_space_shown_meanwhile_ends_the_swipe_at_once() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[50., 50.]);
        swipe.drop_now();
        assert!(!swipe.is_on());
        assert_eq!(shift(&swipe, fingers.at), 0.);
        // The fingers still down move nothing.
        let moved = swipe.step(fingers.step(Phase::Changed, 30., 0.), BOTH, true);
        assert_eq!(moved, Answer::Hold);
        assert!(!swipe.is_on());
    }

    #[test]
    fn what_coasts_after_a_swipe_scrolls_nothing_until_fingers_touch_again() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[10., 10.]);
        swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        let coast = swipe.step(fingers.step(Phase::Momentum, 8., 1.), BOTH, true);
        assert_eq!(coast, Answer::Hold);
        fingers.wait(1000);
        swipe.settles(fingers.at);
        // A scroll down the list after it is the list's, and so is what
        // coasts after that.
        swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, true);
        swipe.step(fingers.step(Phase::Changed, 0., 20.), BOTH, true);
        swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        let coast = swipe.step(fingers.step(Phase::Momentum, 0., 12.), BOTH, true);
        assert_eq!(coast, Answer::Pass);
    }

    #[test]
    fn fingers_that_touch_catch_the_list_on_its_way() {
        let (mut swipe, mut fingers) = (Swipe::default(), Fingers::new());
        swipe_by(&mut swipe, &mut fingers, BOTH, &[20., 20., 20.]);
        fingers.wait(200);
        swipe.step(fingers.step(Phase::Ended, 0., 0.), BOTH, true);
        fingers.wait(30);
        let caught_at = shift(&swipe, fingers.at);
        assert!(caught_at > 1., "still on its way back: {caught_at}");
        let caught = swipe.step(fingers.step(Phase::Began, 0., 0.), BOTH, false);
        assert_eq!(caught, Answer::Hold, "a list on its way is caught anywhere");
        let held = shift(&swipe, fingers.at + Duration::from_millis(100));
        assert!((held - caught_at).abs() < 10., "it stays under the fingers");
        swipe.step(fingers.step(Phase::Changed, 30., 0.), BOTH, true);
        assert!(shift(&swipe, fingers.at) > held);
    }

    #[test]
    fn the_list_follows_the_fingers_whichever_way_scrolling_goes() {
        // Fingers going right: with natural scrolling the content goes
        // right, and the system says so; without it, the system says the
        // content goes left. Either way the fingers went right.
        assert_eq!(across(12., true), 12.);
        assert_eq!(across(-12., false), 12.);
        // Right shows the space before.
        assert_eq!(decide(across(-120., false), 0., BOTH), Landing::Before);
        assert_eq!(decide(across(-120., true), 0., BOTH), Landing::After);
    }

    #[test]
    fn the_stages_macos_gives_are_read_before_gpui_phases() {
        let facts = |fingers, momentum| {
            Some(ScrollFacts {
                delta: (0., 0.),
                fingers,
                momentum,
                natural: true,
            })
        };
        // GPUI has momentum and a cancel as moves.
        let moved = TouchPhase::Moved;
        assert_eq!(
            phase_of(moved, true, facts(Stage::None, Stage::Changed)),
            Phase::Momentum
        );
        assert_eq!(
            phase_of(moved, true, facts(Stage::Cancelled, Stage::None)),
            Phase::Cancelled
        );
        assert_eq!(
            phase_of(moved, true, facts(Stage::None, Stage::None)),
            Phase::Wheel
        );
        let started = TouchPhase::Started;
        assert_eq!(
            phase_of(started, true, facts(Stage::MayBegin, Stage::None)),
            Phase::Began
        );
        // Without them, GPUI's phases stand; a wheel's notches have none.
        assert_eq!(phase_of(TouchPhase::Ended, true, None), Phase::Ended);
        assert_eq!(phase_of(moved, false, None), Phase::Wheel);
    }
}
