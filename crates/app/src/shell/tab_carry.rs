//! A tab carried out of its window by the pointer. The system gives the
//! window the pointer for as long as the button is held, wherever it goes,
//! so the window it was taken in follows it out: over another window of its
//! kind, that window shows where the tab would land, as it does for links,
//! and takes it there when it is let go; over no window of the browser, it
//! opens in a new window, with the tab under the pointer as it was in its
//! list. Let go over a window that does not take it, or Escape, and it is
//! back where it was.
//!
//! Only the window's own tabs leave it: a pinned tab or a favorite is in
//! every window already, and going to it in another brings its page there.

use super::Shell;
use crate::{
    browser::{Browser, MoveTo},
    link_drop::LinksOver,
    screen::{OnScreen, Spot, window_under},
    tab_drag, window_placement,
};
use browser_core::{Tab, TabId, windows::WindowKey};
use gpui::{
    AnyElement, App, Context, DispatchPhase, IntoElement as _, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Styled as _, Window, WindowHandle, canvas, point, px,
};

/// A tab of this window carried past its edge.
pub(super) struct CarriedOut {
    tab: TabId,
    /// The window it is carried over that would take it, shown where.
    over: Option<WindowHandle<Shell>>,
}

/// Where a tab carried out of its window goes when it is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Destination {
    /// Back where it was: over a window that does not take it.
    Back,
    /// Into this window, which takes it.
    Window(WindowKey),
    /// Into a new window: over no window of the browser.
    NewWindow,
}

/// Where a tab let go over the window `under` goes, `takers` being the
/// windows that take the tabs of the one it left.
fn destination(under: Option<WindowKey>, takers: &[WindowKey]) -> Destination {
    match under {
        None => Destination::NewWindow,
        Some(key) if takers.contains(&key) => Destination::Window(key),
        Some(_) => Destination::Back,
    }
}

/// Whether `tab` may leave its window: one of the window's own, not a
/// pinned tab nor a favorite.
fn leaves(tab: &Tab) -> bool {
    tab.pinned_address().is_none()
}

/// Where the pointer is, and what is under it.
struct Under {
    /// The point of the screen it is at.
    at: OnScreen,
    /// The window of the browser it is over.
    window: Option<WindowKey>,
    /// The windows that take the tabs of this one.
    takers: Vec<(WindowKey, WindowHandle<Shell>)>,
}

impl Under {
    fn destination(&self) -> Destination {
        let keys: Vec<WindowKey> = self.takers.iter().map(|(key, _)| *key).collect();
        destination(self.window, &keys)
    }

    fn taker(&self, key: WindowKey) -> Option<WindowHandle<Shell>> {
        self.takers
            .iter()
            .find(|(taker, _)| *taker == key)
            .map(|(_, handle)| *handle)
    }
}

impl Shell {
    /// What hears the pointer while a tab taken in this window is carried,
    /// outside the window too. Nothing at other times.
    pub(super) fn carry_listeners(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let here = window.window_handle().window_id();
        tab_drag::taken(cx).filter(|taken| taken.window == here)?;
        let shell = cx.weak_entity();
        let listen = move |_, _, window: &mut Window, _: &mut App| {
            let moved = shell.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = moved.update(cx, |shell, cx| {
                        shell.tab_carried(event.position, window, cx)
                    });
                }
            });
            let up = shell.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let _ = up.update(cx, |shell, cx| shell.tab_let_go(event.position, window, cx));
                }
            });
        };
        Some(
            canvas(|_, _, _| (), listen)
                .absolute()
                .size_full()
                .into_any_element(),
        )
    }

    /// The tab carried now, when it was taken in this window and may leave
    /// it: see [`leaves`]. Not from a mini window nor an app's.
    fn tab_that_leaves(&self, window: &Window, cx: &App) -> Option<TabId> {
        let taken = tab_drag::taken(cx)?;
        let here = taken.window == window.window_handle().window_id();
        let moves = !self.mini.is_on() && self.browser.read(cx).moves_tabs(self.handle);
        let tab = self.session.tab(taken.tab()?)?;
        (here && moves && leaves(tab)).then_some(taken.tab()?)
    }

    /// Where `pointer`, a point of this window, is on the screen, and what
    /// is under it.
    fn under(&self, pointer: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> Under {
        let at = Spot::of(window).screen_point(pointer);
        let (order, takers) = {
            let browser = self.browser.read(cx);
            (
                browser.windows_front_first(),
                browser.windows_to_move_to(self.handle),
            )
        };
        let ours: Vec<(WindowKey, Spot)> = order
            .into_iter()
            .filter(|handle| *handle != self.handle)
            .filter_map(|handle| {
                let spot = handle.update(cx, |_, window, _| Spot::of(window)).ok()?;
                Some((Browser::window_key(handle), spot))
            })
            .collect();
        Under {
            at,
            window: window_under(at, &ours),
            takers,
        }
    }

    /// Follows the pointer carrying a tab of this window: past the window's
    /// edge, the window under it that would take the tab shows where it
    /// would land.
    fn tab_carried(&mut self, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab_that_leaves(window, cx) else {
            return;
        };
        if !tab_drag::past_edge(pointer, window.viewport_size()) {
            return self.carry_home(cx);
        }
        tab_drag::carried_elsewhere(true, cx);
        let under = self.under(pointer, window, cx);
        let over = match under.destination() {
            Destination::Window(key) => under.taker(key),
            Destination::Back | Destination::NewWindow => None,
        };
        let was = self
            .carried_out
            .replace(CarriedOut { tab, over })
            .and_then(|out| out.over);
        if let Some(was) = was.filter(|was| Some(*was) != over) {
            let _ = was.update(cx, |shell, window, cx| shell.tab_over(None, window, cx));
        }
        if let Some(over) = over {
            let at = under.at;
            let _ = over.update(cx, |shell, window, cx| {
                let pointer = Spot::of(window).window_point(at);
                shell.tab_over(Some(pointer), window, cx);
            });
        }
    }

    /// The tab carried out of this window is let go with the pointer at
    /// `pointer`: it goes where [`destination`] says.
    fn tab_let_go(&mut self, pointer: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let taken_at = tab_drag::taken(cx).map_or(pointer, |taken| taken.at);
        let Some(out) = self.carried_out.take() else {
            return;
        };
        if let Some(over) = out.over {
            let _ = over.update(cx, |shell, window, cx| shell.tab_over(None, window, cx));
        }
        // The list the tab was taken from hears the button after this, and
        // must still see it was carried elsewhere.
        cx.defer(|cx| tab_drag::carried_elsewhere(false, cx));
        let under = self.under(pointer, window, cx);
        match under.destination() {
            Destination::Back => {}
            Destination::Window(key) => {
                let at = under.at;
                let landing = under.taker(key).and_then(|taker| {
                    taker
                        .update(cx, |_, window, _| Spot::of(window).window_point(at))
                        .ok()
                });
                self.move_tabs_to(&[out.tab], MoveTo::Window(key), None, landing, window, cx);
            }
            Destination::NewWindow => {
                let from = window_placement::of(window, cx);
                let let_go = point(px(from.x) + pointer.x, px(from.y) + pointer.y);
                let display = window_placement::display_at(let_go, cx).or(from.display.clone());
                let placement = window_placement::dropped(&from, taken_at, pointer, display);
                self.move_tabs_to(
                    &[out.tab],
                    MoveTo::NewWindow,
                    Some(placement),
                    None,
                    window,
                    cx,
                );
            }
        }
    }

    /// Ends the carry of a tab out of this window, if there is one: the
    /// tab is back over the window, the drag was ended by Escape, or it
    /// ended unseen. The window it was over forgets it.
    pub(super) fn carry_home(&mut self, cx: &mut Context<Self>) {
        let Some(out) = self.carried_out.take() else {
            return;
        };
        if let Some(over) = out.over {
            let _ = over.update(cx, |shell, window, cx| shell.tab_over(None, window, cx));
        }
        tab_drag::carried_elsewhere(false, cx);
    }

    /// Shows where a tab carried from another window would land here, the
    /// pointer being at `pointer` in this window, as links would; `None`
    /// once it is not over the window any more.
    fn tab_over(
        &mut self,
        pointer: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match pointer {
            Some(pointer) => {
                if self.links_over.is_none() {
                    self.link_drags += 1;
                }
                self.links_over = Some(LinksOver {
                    pointer,
                    drag: self.link_drags,
                });
            }
            None => self.links_over = None,
        }
        // The window does not hear the pointer, which the other holds: it
        // is drawn as it is told.
        window.refresh();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{Session, session::Placement};

    const HOME: WindowKey = WindowKey(1);
    const OTHER: WindowKey = WindowKey(2);
    const PRIVATE: WindowKey = WindowKey(3);

    #[test]
    fn a_tab_from_another_window_lands_in_the_window_that_takes_it() {
        let takers = [OTHER];
        assert_eq!(
            destination(Some(OTHER), &takers),
            Destination::Window(OTHER)
        );
        // Over a window of another kind, or the one it left: back.
        assert_eq!(destination(Some(PRIVATE), &takers), Destination::Back);
        assert_eq!(destination(Some(HOME), &takers), Destination::Back);
        // Over no window of the browser: a new one.
        assert_eq!(destination(None, &takers), Destination::NewWindow);
        assert_eq!(destination(None, &[]), Destination::NewWindow);
    }

    #[test]
    fn a_pinned_tab_or_a_favorite_stays_in_its_window() {
        let mut session = Session::new();
        let own = session.open("https://a.example/", Placement::End, true);
        let pinned = session.open("https://b.example/", Placement::End, true);
        session.pin(pinned);
        let favorite = session.open("https://c.example/", Placement::End, true);
        assert!(session.add_favorite(favorite, None));
        let leaving = |id| session.tab(id).is_some_and(leaves);
        assert!(leaving(own));
        assert!(!leaving(pinned));
        assert!(!leaving(favorite));
    }
}
