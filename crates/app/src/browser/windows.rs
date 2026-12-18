//! The normal windows together: the part of the session they share, which
//! of them holds the page of each pinned tab and favorite, the order they
//! were last in front, and what each last gave of itself to be saved.
//!
//! Each window keeps its own session, with a copy of the shared part. As a
//! window settles, it claims the pinned tabs and favorites it has awake
//! (the window that held their pages gives them up, and the pages come
//! over), then publishes its copy when it differs from the browser's: every
//! other normal window follows it at once. A window that follows, or gives
//! a page up, neither claims nor publishes as it settles: it has the
//! browser's copy already. See `docs/architecture.md`.

use super::{Browser, Restored, WindowKind};
use crate::shell::{GivenUp, Moving, Shell};
use browser_core::{
    Session, SpaceId, TabId,
    session::{SessionSnapshot, Shared, WindowPlacement, WindowSnapshot},
    windows::{Holders, WindowKey},
};
use gpui::{App, Entity, Pixels, Point, TaskExt as _, WindowHandle, WindowId};
use std::collections::HashMap;

/// What the browser keeps of the normal windows together.
#[derive(Default)]
pub(super) struct Together {
    /// The shared part in force: `None` until a normal window opened.
    shared: Option<Shared>,
    /// Which window holds the page of each pinned tab and favorite.
    holders: Holders,
    /// What each normal window last gave of itself to be saved, with when
    /// it was last in front. As the browser quits, the windows closed
    /// already are kept here, to be saved as open.
    given: HashMap<WindowId, (u64, WindowSnapshot)>,
    /// Counts the windows coming to the front: the one with the highest
    /// count is the one in front.
    fronts: u64,
    /// A window publishes, or claims: the windows it has follow or give up
    /// their pages, and neither claim nor publish themselves meanwhile.
    busy: bool,
    /// The windows saved as the browser was left were opened: past this,
    /// a normal window asked for is one more beside them.
    opened_saved: bool,
}

impl Together {
    /// The count of the window coming to the front now.
    pub(super) fn next_front(&mut self) -> u64 {
        self.fronts += 1;
        self.fronts
    }

    /// The tabs a window holds the page of.
    pub(super) fn held(&self) -> impl Iterator<Item = TabId> + '_ {
        self.holders.held()
    }
}

/// The key the holders know a window by.
fn key_of(window: WindowId) -> WindowKey {
    WindowKey(window.as_u64())
}

impl Browser {
    /// The shared part in force, once a normal window opened.
    pub fn shared(&self) -> Option<&Shared> {
        self.together.shared.as_ref()
    }

    /// Whether a window publishes or claims: see [`Together::busy`].
    pub fn is_sharing_busy(&self) -> bool {
        self.together.busy
    }

    /// Whether the windows saved as the browser was left were opened.
    pub fn opened_saved_windows(&self) -> bool {
        self.together.opened_saved
    }

    /// The window `handle` came to the front.
    pub fn window_came_forward(&mut self, handle: WindowHandle<Shell>) {
        let front = self.together.next_front();
        if let Some(open) = self.windows.iter_mut().find(|open| open.handle == handle) {
            open.front = front;
        }
    }

    /// The normal windows open, the one last in front first.
    pub fn normal_windows(&self) -> Vec<WindowHandle<Shell>> {
        let mut normal: Vec<_> = self
            .windows
            .iter()
            .filter(|open| open.kind == WindowKind::Normal)
            .collect();
        normal.sort_by_key(|open| std::cmp::Reverse(open.front));
        normal.iter().map(|open| open.handle).collect()
    }

    /// The normal window last in front, while one is open: the window the
    /// user is in, of those with tabs. What has no window of its own goes
    /// there: links from other programs, the pages a mini window lets go
    /// of, the AI tools' calls that name none.
    pub fn front_window(&self) -> Option<WindowHandle<Shell>> {
        self.normal_windows().first().copied()
    }

    /// The window `handle` gives what is saved of it, at `placement` on the
    /// screen, and the session is written with it.
    pub fn window_saved(
        &mut self,
        handle: WindowHandle<Shell>,
        mut snapshot: WindowSnapshot,
        placement: Option<WindowPlacement>,
    ) {
        snapshot.window = placement;
        let front = self
            .windows
            .iter()
            .find(|open| open.handle == handle)
            .map_or(0, |open| open.front);
        self.together
            .given
            .insert(handle.window_id(), (front, snapshot));
        self.write_session();
    }

    /// Writes the session: every normal window open, the one last in front
    /// first, with the shared part, and the windows closed. Nothing is
    /// written before a normal window gave itself: the browser started for
    /// an app has none.
    pub(super) fn write_session(&self) {
        let Some(shared) = &self.together.shared else {
            return;
        };
        // When each was last in front: an open one says it now.
        let front_of = |window: &WindowId, kept: u64| {
            self.windows
                .iter()
                .find(|open| open.handle.window_id() == *window)
                .map_or(kept, |open| open.front)
        };
        let mut given: Vec<(u64, &WindowSnapshot)> = self
            .together
            .given
            .iter()
            .map(|(window, (front, snapshot))| (front_of(window, *front), snapshot))
            .collect();
        given.sort_by_key(|(front, _)| std::cmp::Reverse(*front));
        let windows: Vec<WindowSnapshot> = given
            .into_iter()
            .map(|(_, window)| window.clone())
            .collect();
        let closed = self.closed_windows_saved();
        if windows.is_empty() && closed.is_empty() {
            return;
        }
        let snapshot = SessionSnapshot::of_windows(shared, &windows, closed);
        self.profile.save_session_snapshot(&snapshot);
    }

    /// The normal window `window` closed while others stay: it holds no
    /// page any more, and is saved no more.
    pub(super) fn forget_window(&mut self, window: WindowId) {
        self.together.given.remove(&window);
        self.together.holders.release_window(key_of(window));
    }

    /// The browser does not quit after all: the windows that closed as it
    /// was quitting are saved no more.
    pub(super) fn forget_closed_windows(&mut self) {
        let open: Vec<WindowId> = self
            .windows
            .iter()
            .map(|open| open.handle.window_id())
            .collect();
        let gone: Vec<WindowId> = self
            .together
            .given
            .keys()
            .filter(|window| !open.contains(window))
            .copied()
            .collect();
        for window in gone {
            self.forget_window(window);
        }
    }

    /// The windows the tabs of `from` may move to, the one last in front
    /// first: the other normal windows from a normal window, the other
    /// private ones from a private window, none from a mini or an app's.
    pub fn windows_to_move_to(
        &self,
        from: WindowHandle<Shell>,
    ) -> Vec<(WindowKey, WindowHandle<Shell>)> {
        let Some(kind) = self
            .windows
            .iter()
            .find(|open| open.handle == from)
            .map(|open| open.kind)
            .filter(|kind| matches!(kind, WindowKind::Normal | WindowKind::Private))
        else {
            return Vec::new();
        };
        let mut others: Vec<_> = self
            .windows
            .iter()
            .filter(|open| open.kind == kind && open.handle != from)
            .collect();
        others.sort_by_key(|open| std::cmp::Reverse(open.front));
        others
            .into_iter()
            .map(|open| (key_of(open.handle.window_id()), open.handle))
            .collect()
    }

    /// The window holding the key `key`, while it is open.
    fn window_by_key(&self, key: WindowKey) -> Option<WindowHandle<Shell>> {
        self.windows
            .iter()
            .find(|open| key_of(open.handle.window_id()) == key)
            .map(|open| open.handle)
    }

    /// Every window open, the one last in front first.
    pub fn windows_front_first(&self) -> Vec<WindowHandle<Shell>> {
        let mut open: Vec<_> = self.windows.iter().collect();
        open.sort_by_key(|open| std::cmp::Reverse(open.front));
        open.iter().map(|open| open.handle).collect()
    }

    /// Whether the tabs of the window `handle` move to other windows: those
    /// of a normal window or a private one.
    pub fn moves_tabs(&self, handle: WindowHandle<Shell>) -> bool {
        self.windows.iter().any(|open| {
            open.handle == handle && matches!(open.kind, WindowKind::Normal | WindowKind::Private)
        })
    }

    /// The key of the window `handle`: the number AI tools know it by.
    pub fn window_key(handle: WindowHandle<Shell>) -> WindowKey {
        key_of(handle.window_id())
    }

    /// The normal window of the key `key`, while it is open.
    pub fn normal_window_by_key(&self, key: WindowKey) -> Option<WindowHandle<Shell>> {
        self.windows
            .iter()
            .find(|open| open.kind == WindowKind::Normal && key_of(open.handle.window_id()) == key)
            .map(|open| open.handle)
    }

    /// The window that holds the page of the pinned tab or favorite `tab`.
    pub fn holder_of(&self, tab: TabId) -> Option<WindowHandle<Shell>> {
        self.window_by_key(self.together.holders.holder_of(tab)?)
    }
}

/// Opens the windows saved as the browser was left, the one in front last
/// so that it ends in front, each where it was. The one in front opens on
/// `launch`, and welcomes a new profile.
pub fn open_saved_windows(browser: &Entity<Browser>, launch: Vec<String>, cx: &mut App) {
    browser.update(cx, |browser, _| browser.together.opened_saved = true);
    let (windows, closed) = {
        let browser = browser.read(cx);
        let restore = browser.settings().restore_tabs;
        browser.profile().load_windows(restore, browser.tab_ids())
    };
    browser.update(cx, |browser, _| browser.take_up_closed_windows(closed));
    let count = windows.len();
    let mut launch = Some(launch);
    for (at, (session, placement)) in windows.into_iter().enumerate().rev() {
        let front = at == 0;
        let restored = Restored {
            session,
            placement,
            greets: front,
        };
        let launch = match front {
            true => launch.take().unwrap_or_default(),
            false => Vec::new(),
        };
        super::open_window_with(browser, WindowKind::Normal, launch, Some(restored), cx)
            .detach_and_log_err(cx);
    }
    if count > 1 {
        log::info!("{count} windows opened as they were left");
    }
}

/// Opens a normal window beside the others, with no tab of its own: on the
/// space and at the place `beside` says, or else beside the window in
/// front, on its space. Its command bar is open to say what its first tab
/// shows. With no normal window open since the start, the windows as they
/// were left open instead.
pub fn open_new_window(
    browser: &Entity<Browser>,
    beside: Option<(SpaceId, WindowPlacement)>,
    cx: &mut App,
) {
    let Some(shared) = browser.read(cx).shared().cloned() else {
        return super::open_normal_window(browser, Vec::new(), cx);
    };
    let beside = beside.or_else(|| {
        let front = browser.read(cx).front_window()?;
        front
            .update(cx, |shell, window, cx| {
                let placement = crate::window_placement::new_beside(window, cx);
                (shell.shown_space_id(), placement)
            })
            .ok()
    });
    let mut session = Session::sharing(&shared, browser.read(cx).tab_ids());
    let placement = beside.map(|(space, placement)| {
        session.show_space(space);
        placement
    });
    let restored = Restored {
        session,
        placement,
        greets: false,
    };
    super::open_window_with(browser, WindowKind::Normal, Vec::new(), Some(restored), cx)
        .detach_and_log_err(cx);
}

/// The window `handle` wants the pages of `wanted`, the pinned tabs and
/// favorites it has awake: those another window holds are given up there,
/// and handed back with what that window knew of them, for this one to
/// take in. A page that was not handed back, not having started or pages
/// not moving here, is made again in this window.
pub fn claim(
    browser: &Entity<Browser>,
    handle: WindowHandle<Shell>,
    wanted: &[TabId],
    cx: &mut App,
) -> Vec<GivenUp> {
    let key = key_of(handle.window_id());
    let taken = browser.update(cx, |browser, _| {
        let taken = browser.together.holders.claim(key, wanted);
        taken
            .into_iter()
            .filter_map(|(tab, from)| Some((tab, browser.window_by_key(from)?)))
            .collect::<Vec<_>>()
    });
    if taken.is_empty() {
        return Vec::new();
    }
    browser.update(cx, |browser, _| browser.together.busy = true);
    let mut released = Vec::new();
    for (tab, from) in taken {
        let given = from.update(cx, |shell, window, cx| shell.give_up_page(tab, window, cx));
        released.extend(given.ok().flatten());
    }
    browser.update(cx, |browser, _| browser.together.busy = false);
    released
}

/// The window `handle` changed the shared part to `shared`: it is the one
/// in force, and every other normal window follows it.
pub fn publish(
    browser: &Entity<Browser>,
    handle: WindowHandle<Shell>,
    shared: Shared,
    cx: &mut App,
) {
    let others: Vec<WindowHandle<Shell>> = browser.update(cx, |browser, _| {
        browser.together.shared = Some(shared.clone());
        browser.together.busy = true;
        browser
            .normal_windows()
            .into_iter()
            .filter(|other| *other != handle)
            .collect()
    });
    for other in others {
        let _ = other.update(cx, |shell, window, cx| shell.follow(&shared, window, cx));
    }
    browser.update(cx, |browser, _| browser.together.busy = false);
}

/// Where tabs moved out of a window go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveTo {
    /// Another window of their kind, open.
    Window(WindowKey),
    /// A new window beside the one they leave.
    NewWindow,
    /// The normal window in front: where a mini window's page goes.
    Front,
}

/// Where tabs moved to a window arrive. In a window open: among its tabs
/// where `pointer` let them go, or else after the tabs of the space it
/// shows. In a new window: on the space they were in, at `placement`,
/// private when they are; with no space nor placement given, on the first
/// space, where a window opens.
#[derive(Default)]
pub struct Arrival {
    pub space: Option<SpaceId>,
    pub placement: Option<WindowPlacement>,
    pub private: bool,
    /// Where the pointer let them go in the window they go to.
    pub pointer: Option<Point<Pixels>>,
}

/// Takes the tabs `moving`, which the window `from` let go of, in `to`: in
/// another window, or in a new one, as `arrival` says. Should that window
/// be gone, or the new one fail to open, they go back to `from`.
pub fn move_tabs(
    browser: &Entity<Browser>,
    from: WindowHandle<Shell>,
    moving: Vec<Moving>,
    to: MoveTo,
    arrival: Arrival,
    cx: &mut App,
) {
    let count = moving.len();
    let to = match to {
        MoveTo::Window(key) => browser.read(cx).window_by_key(key),
        MoveTo::Front => browser.read(cx).front_window(),
        MoveTo::NewWindow => None,
    };
    let at = arrival;
    let mut moving = Some(moving);
    if let Some(to) = to {
        let taken = to.update(cx, |shell, window, cx| {
            if let Some(moving) = moving.take() {
                shell.take_moved(moving, at.pointer, window, cx);
            }
        });
        if taken.is_ok() {
            log::info!("{count} tabs moved to another window");
            return;
        }
    }
    let Some(moving) = moving else {
        return;
    };
    let session = match at.private {
        true => Session::private(browser.read(cx).tab_ids()),
        false => match browser.read(cx).shared() {
            Some(shared) => {
                let mut session = Session::sharing(shared, browser.read(cx).tab_ids());
                if let Some(space) = at.space {
                    session.show_space(space);
                }
                session
            }
            None => Session::drawing_from(browser.read(cx).tab_ids()),
        },
    };
    let restored = Restored {
        session,
        placement: at.placement,
        greets: false,
    };
    let kind = match at.private {
        true => WindowKind::Private,
        false => WindowKind::Normal,
    };
    let opening = super::open_window_with(browser, kind, Vec::new(), Some(restored), cx);
    cx.spawn(async move |cx| {
        let to = match opening.await {
            Ok(to) => to,
            Err(error) => {
                log::warn!("no window opened for the tabs moved out of one: {error}");
                from
            }
        };
        let taken = to.update(cx, |shell, window, cx| {
            shell.take_moved(moving, None, window, cx);
        });
        match taken {
            Ok(()) => log::info!("{count} tabs moved to a new window"),
            Err(error) => log::warn!("tabs moved out of a window were lost: {error}"),
        }
    })
    .detach();
}

/// Brings forward the window that has `tab` among its own tabs, on it.
pub fn reveal_tab(browser: &Entity<Browser>, tab: TabId, cx: &mut App) {
    for handle in browser.read(cx).windows() {
        let shown = handle
            .update(cx, |shell, window, cx| shell.reveal_tab(tab, window, cx))
            .unwrap_or(false);
        if shown {
            return;
        }
    }
}
