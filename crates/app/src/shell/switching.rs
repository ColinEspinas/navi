//! Going from tab to tab in the order they were last used, as Ctrl+Tab
//! does in Helium, Vivaldi and Firefox.
//!
//! The window remembers the order its tabs were used in (see
//! [`RecentTabs`]). A press of Ctrl+Tab starts a [`Cycle`] through the tabs
//! of the space shown and the favorites, in that order; each Tab while
//! Ctrl is held goes one further, Shift+Tab one back, and letting go of
//! Ctrl goes to the tab reached. A quick press goes to the tab the user was on before and shows
//! nothing; held longer than [`SHOW_AFTER`], the list of the tabs comes, in
//! the middle of the window, at once: it answers the keys.
//!
//! The keys come to the shell for as long as Ctrl is held, from the page
//! too: Escape then puts the list away and stays where the user is, Enter
//! goes at once, and the arrows move as Tab does. Whether Ctrl is still
//! held is asked of the system every few milliseconds, whoever has the
//! keys: a page that had them when Ctrl was let go would keep that to
//! itself.
//!
//! The settings may have Ctrl+Tab go to the next tab of the list instead,
//! as Chrome has it.

use super::Shell;
use crate::{pages::Over, system, tab_face::TabFace, tab_switcher::TabSwitcher};
use browser_core::{
    TabId,
    recent_tabs::{CtrlTab, Cycle, RecentTabs},
};
use gpui::{AnyElement, Context, IntoElement as _, KeyDownEvent, Task, Window, px};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

/// How long Ctrl+Tab is held before the list shows: a quick press goes to
/// the tab used before without it.
const SHOW_AFTER: Duration = Duration::from_millis(150);
/// How often the system is asked whether Ctrl is still held.
const LOOK_EVERY: Duration = Duration::from_millis(15);

/// What the window keeps for going through its tabs by their use.
#[derive(Default)]
pub(super) struct Switching {
    recent: RecentTabs,
    cycle: Option<Going>,
}

/// One cycle, while Ctrl is held.
struct Going {
    cycle: Cycle,
    /// The modifiers held when it began: letting go of all of them ends it.
    held: system::Held,
    began: Instant,
    /// The list is on show.
    shown: bool,
    /// Asks the system about the keys until the cycle ends.
    _looking: Task<()>,
}

impl Switching {
    /// The keys are the shell's while a cycle goes on.
    pub(super) fn takes_keys(&self) -> bool {
        self.cycle.is_some()
    }
}

impl Shell {
    /// Ctrl+Tab, or Ctrl+Shift+Tab when `back`.
    pub(super) fn recent_tab(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.browser.read(cx).settings().ctrl_tab == CtrlTab::NextInList {
            match back {
                true => self.session.activate_previous(),
                false => self.session.activate_next(),
            }
            return;
        }
        if let Some(going) = &mut self.switching.cycle {
            going.cycle.step(!back);
            cx.notify();
            return;
        }
        self.bar = None;
        let tabs = self.session.tabs_at_hand();
        let all: Vec<TabId> = self.session.all_tabs().map(|tab| tab.id()).collect();
        self.switching.recent.keep_only(all);
        let active = self.session.active_id();
        let Some(cycle) = Cycle::start(self.switching.recent.order(&tabs), active, back) else {
            return;
        };
        // Run from the command bar, or from a key with no modifier the
        // user gave it: nothing is held to let go of, it goes at once.
        let held = system::modifiers_held().unwrap_or_else(|| held_by(window));
        if !held.any() {
            return self.go_to_recent(cycle.reached());
        }
        let looking = cx.spawn_in(window, async move |shell, cx| {
            loop {
                cx.background_executor().timer(LOOK_EVERY).await;
                let going_on =
                    shell.update_in(cx, |shell, window, cx| shell.look_at_the_keys(window, cx));
                if !matches!(going_on, Ok(true)) {
                    break;
                }
            }
        });
        self.switching.cycle = Some(Going {
            cycle,
            held,
            began: Instant::now(),
            shown: false,
            _looking: looking,
        });
        // The keys come here, from a page too: Ctrl let go over it would
        // be the page's to hear.
        self.give_keyboard(window, cx);
    }

    /// Whether the cycle goes on: it ends once the modifiers it began with
    /// are let go, and its list shows once they have been held a moment.
    fn look_at_the_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(going) = &mut self.switching.cycle else {
            return false;
        };
        let now = system::modifiers_held().unwrap_or_else(|| held_by(window));
        if !going.held.still(now) {
            self.end_cycle(true, window, cx);
            return false;
        }
        if !going.shown && going.began.elapsed() >= SHOW_AFTER {
            going.shown = true;
            cx.notify();
        }
        true
    }

    /// Ends the cycle: on the tab reached when `go`, where the user was
    /// otherwise.
    pub(super) fn end_cycle(&mut self, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(going) = self.switching.cycle.take() else {
            return;
        };
        self.pages.set_overlay(Over::TabSwitcher, None, 1.);
        let open = self.session.tabs_at_hand();
        if let (true, Some(cycle)) = (go, going.cycle.keep_only(&open)) {
            self.go_to_recent(cycle.reached());
        }
        self.settle(window, cx);
    }

    /// The window's tabs, the one the user was last on first.
    pub(super) fn tabs_by_use(&self) -> Vec<TabId> {
        let all: Vec<TabId> = self.session.all_tabs().map(|tab| tab.id()).collect();
        self.switching.recent.order(&all)
    }

    fn go_to_recent(&mut self, tab: TabId) {
        self.session.activate(tab);
        self.switching.recent.saw(tab);
    }

    /// Notes the tab the user is on, as the window is drawn: whatever made
    /// it the active one, it is the one last used.
    pub(super) fn note_tab_in_use(&mut self) {
        if self.switching.cycle.is_none()
            && let Some(active) = self.session.active_id()
        {
            self.switching.recent.saw(active);
        }
    }

    /// The keys a cycle hears before anything else: they are about the
    /// list. `true` when one was.
    pub(super) fn switching_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(going) = &mut self.switching.cycle else {
            return false;
        };
        match event.keystroke.key.as_str() {
            "escape" => self.end_cycle(false, window, cx),
            "enter" => self.end_cycle(true, window, cx),
            "down" | "right" => {
                going.cycle.step(true);
                cx.notify();
            }
            "up" | "left" => {
                going.cycle.step(false);
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// The list of the tabs, while it is on show.
    pub(super) fn tab_switcher(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.session.tabs_at_hand();
        // A tab closed meanwhile leaves the list; with none left, the
        // cycle is over.
        let going = self.switching.cycle.as_mut()?;
        match going.cycle.clone().keep_only(&open) {
            Some(cycle) => going.cycle = cycle,
            None => {
                self.switching.cycle = None;
                return None;
            }
        }
        if !going.shown {
            return None;
        }
        let (order, at) = going.cycle.tabs();
        let icons = self.browser.read(cx).icons();
        let faces: Vec<TabFace> = order
            .iter()
            .filter_map(|tab| self.session.tab(*tab))
            .map(|tab| TabFace::of(tab, self.session.active_id(), icons))
            .collect();
        let shell = cx.weak_entity();
        let on_point = Rc::new({
            let shell = shell.clone();
            move |tab: TabId, _: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |shell, cx| {
                    if let Some(going) = &mut shell.switching.cycle {
                        going.cycle.point_at(tab);
                        cx.notify();
                    }
                });
            }
        });
        let on_choose = Rc::new({
            let shell = shell.clone();
            move |tab: TabId, window: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |shell, cx| {
                    if let Some(going) = &mut shell.switching.cycle {
                        going.cycle.point_at(tab);
                    }
                    shell.end_cycle(true, window, cx);
                });
            }
        });
        let on_bounds = Rc::new(move |bounds, window: &mut Window, cx: &mut gpui::App| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell, _| {
                if shell.switching.cycle.is_some() {
                    let overlay = Some((bounds, px(crate::tab_switcher::RADIUS)));
                    shell.pages.set_overlay(Over::TabSwitcher, overlay, scale);
                }
            });
        });
        Some(TabSwitcher::new(faces, at, on_point, on_choose, on_bounds).into_any_element())
    }
}

/// The modifiers the window last heard held, for a system that cannot be
/// asked.
fn held_by(window: &Window) -> system::Held {
    let modifiers = window.modifiers();
    system::Held {
        ctrl: modifiers.control,
        alt: modifiers.alt,
        platform: modifiers.platform,
    }
}
