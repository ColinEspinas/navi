//! The tabs the user picked out together, and what is done to all of them
//! at once: see [`browser_core::TabSelection`].
//!
//! The selection is the window's, of the space it shows, and is not kept.
//! A click with `Ctrl` (`Cmd` on a Mac) or `Shift` held on a tab of the
//! sidebar or the strip picks it; a plain click, or Escape, leaves the
//! selection. On a tab picked with others:
//!
//! - its menu is the one of all of them ([`crate::tab_menu::picked_groups`]);
//! - a key's command about one tab acts on all of them (see
//!   [`crate::aimed_tab::spread`]): the tab the key is aimed at, or the
//!   active tab, is among them;
//! - they are put in a new group together, or in a new folder when they
//!   are pinned, from their menu or with the command;
//! - dragged, it carries the others along: they stand together where it is
//!   let go, in their order, of its kind (see [`Session::gather`]), go to
//!   the space whose mark it is let go on, become favorites, or make a
//!   split of their own over the page area.
//!
//! Only the dragged tab is carried by GPUI's drag: what it carries along is
//! told here, from the selection, when it is let go ([`Shell::carried_with`]).

use super::{About, Menu, Shell, split};
use crate::favorites_grid::FavoriteAsk;
use crate::{browser::MoveTo, context_menu::Action};
use browser_core::{Command, JoinRefusal, Pick, Session, TabId, session::MOST_TABS};
use gpui::{App, ClipboardItem, Context, Pixels, Point, Window};

/// What is told when tabs picked together are more than a split holds.
const TOO_MANY: &str = "Split view holds four tabs at most";

impl Shell {
    /// The tabs a selection is made among: those the list of the space
    /// shown has, in its order, the favorites left out.
    pub(super) fn pickable(&self) -> Vec<TabId> {
        pickable(&self.session)
    }

    /// A tab of the list was clicked with the keys `pick` says held.
    pub(super) fn pick_tab(
        &mut self,
        tab: TabId,
        pick: Pick,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let order = self.pickable();
        let active = self.session.active_id();
        let space = self.session.shown_space_id();
        self.selection.pick(tab, pick, &order, active, space);
        self.selection_by_keys = false;
        match pick {
            // A plain click goes to the tab, as it always did.
            Pick::Only => self.handle(super::Intent::Activate(tab), window, cx),
            Pick::Toggle | Pick::Range | Pick::AddRange => {
                self.sidebar_keys_follow(tab, cx);
                self.settle(window, cx);
            }
        }
    }

    /// Keeps the selection to the tabs still listed in the space shown.
    pub(super) fn keep_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let order = self.pickable();
        let active = self.session.active_id();
        let space = self.session.shown_space_id();
        self.selection.keep(&order, active, space);
    }

    /// Escape leaves the selection, before anything else it does, but a
    /// peek over the tab in view, which it closes first: `false` when there
    /// was none to leave.
    pub(super) fn leave_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let peeking = self.session.in_view_id() != self.session.active_id();
        if self.selection.is_empty() || peeking {
            return false;
        }
        self.selection.clear();
        // Nothing the keyboard does is animated.
        self.selection_by_keys = true;
        cx.notify();
        true
    }

    /// The tabs picked together, in the order of the list, with `tab`
    /// among them: `None` when `tab` is not picked with others.
    pub(super) fn picked_with(&self, tab: TabId) -> Option<Vec<TabId>> {
        self.selection.covering(tab, &self.pickable())
    }

    /// The tabs `tab`, carried and let go, takes along: all the tabs picked
    /// with it in the order of the list, or itself alone.
    pub(super) fn carried_with(&self, tab: TabId) -> Vec<TabId> {
        self.picked_with(tab).unwrap_or_else(|| vec![tab])
    }

    /// Lands `lead`, carried and let go among the tabs, as `land` has it,
    /// and has the tabs picked with it come to stand beside it, in the
    /// order they were in before.
    pub(super) fn land_carried<R>(
        &mut self,
        lead: TabId,
        land: impl FnOnce(&mut Session) -> R,
    ) -> R {
        let picked = self.picked_with(lead);
        let landed = land(&mut self.session);
        if let Some(tabs) = picked {
            self.session.gather(lead, &tabs);
        }
        landed
    }

    /// Opens the menu of the tabs picked with `tab`, at `at`, when it is
    /// picked with others: `false` when it is not.
    pub(super) fn open_picked_menu(&mut self, tab: TabId, at: Point<Pixels>, cx: &App) -> bool {
        let Some(tabs) = self.picked_with(tab) else {
            return false;
        };
        let running: Vec<TabId> = tabs
            .iter()
            .copied()
            .filter(|tab| self.pages.has_page(*tab))
            .collect();
        let windows = self.other_windows(cx);
        let muted = (!running.is_empty()).then(|| running.iter().all(|tab| self.is_muted(*tab)));
        self.menu = Some(Menu {
            groups: crate::tab_menu::picked_keyed(
                crate::tab_menu::picked_groups(&self.session, &tabs, muted, &windows),
                &self.session,
                tab,
                self.browser.read(cx).keymap(),
            ),
            about: About::Tabs(tabs),
            at,
            highlighted: None,
            sub: None,
        });
        true
    }

    /// Runs the command `command`, asked for with its key, on each of
    /// `tabs`, picked together.
    pub(super) fn run_on_picked(
        &mut self,
        command: Command,
        tabs: Vec<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = match command {
            Command::CloseTab => Action::CloseTab,
            Command::DuplicateTab => Action::DuplicateTab,
            Command::TogglePinned => {
                let pinned = tabs
                    .iter()
                    .all(|tab| self.session.tab(*tab).is_some_and(|tab| tab.is_pinned()));
                if pinned {
                    Action::UnpinTab
                } else {
                    Action::PinTab
                }
            }
            Command::ToggleFavorite => Action::AddToFavorites,
            Command::SplitView => Action::SplitWith,
            Command::GroupTab => Action::GroupTab,
            Command::PutTabToSleep => Action::SleepTab,
            Command::ToggleMuted => Action::ToggleMuted,
            Command::Reload => Action::ReloadTab,
            Command::ReloadFresh => {
                for tab in tabs {
                    if self.pages.has_page(tab) {
                        self.pages.reload(tab, true);
                    }
                }
                self.bar = None;
                return self.settle(window, cx);
            }
            Command::MoveTabToNewWindow => Action::MoveToNewWindow,
            Command::CopyAddress => Action::Copy {
                text: self.addresses_of(&tabs),
                told: "Links copied",
            },
            _ => return self.run(command, window, cx),
        };
        self.bar = None;
        self.take_on_picked(tabs, action, window, cx);
    }

    /// The addresses of the pages of `tabs`, one a line: a built-in page has
    /// none to give.
    fn addresses_of(&self, tabs: &[TabId]) -> String {
        tabs.iter()
            .filter_map(|tab| self.session.tab(*tab))
            .filter(|tab| tab.built_in().is_none())
            .map(|tab| tab.url())
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Takes an action of the menu of `tabs`, picked together, on each of
    /// them.
    pub(super) fn take_on_picked(
        &mut self,
        tabs: Vec<TabId>,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // An action that moves the tabs, or makes them something else, is
        // done with them: the selection is left. Reloading, muting or
        // copying keeps it, to do more with the same tabs.
        let done_with = !matches!(
            action,
            Action::ReloadTab | Action::ToggleMuted | Action::Copy { .. }
        );
        match action {
            Action::ReloadTab => {
                for tab in tabs {
                    if self.pages.has_page(tab) {
                        self.pages.reload(tab, false);
                    }
                }
            }
            Action::DuplicateTab => {
                // Each copy opens next to its tab; the first is gone to.
                let copies: Vec<TabId> = tabs
                    .iter()
                    .filter_map(|tab| {
                        let url = self
                            .session
                            .tab(*tab)
                            .filter(|tab| tab.built_in().is_none())?
                            .url()
                            .to_string();
                        Some(
                            self.session
                                .open(url, browser_core::Placement::OpenedBy(*tab), false),
                        )
                    })
                    .collect();
                if let Some(first) = copies.first() {
                    self.session.activate(*first);
                }
            }
            // Each goes after the pinned tabs already there, in order.
            Action::PinTab => {
                for tab in tabs {
                    self.session.pin(tab);
                }
            }
            // Each goes before the others: the last first, to keep their
            // order.
            Action::UnpinTab => {
                for tab in tabs.into_iter().rev() {
                    self.session.unpin(tab);
                }
            }
            Action::AddToFavorites => {
                for tab in tabs {
                    if !self.session.is_favorite(tab) {
                        self.on_favorite(FavoriteAsk::Place(tab, None));
                    }
                }
            }
            Action::ToggleMuted => {
                // All muted are heard again; otherwise all are muted.
                let running: Vec<TabId> = tabs
                    .into_iter()
                    .filter(|tab| self.pages.has_page(*tab))
                    .collect();
                let mute = !running.iter().all(|tab| self.is_muted(*tab));
                for tab in running {
                    if self.is_muted(tab) != mute {
                        self.toggle_muted(tab);
                    }
                }
            }
            Action::SleepTab => {
                // The tab in view gives its place to one that stays awake.
                if let Some(awake) = self.awake_beside(&tabs) {
                    self.session.activate(awake);
                }
                for tab in tabs {
                    if Some(tab) != self.session.active_id() {
                        self.put_tab_to_sleep(tab, cx);
                    }
                }
            }
            Action::CloseTab => {
                // The tab in view closes last, for the next one in view to
                // be one that stays.
                let active = self.session.active_id();
                let (last, first): (Vec<TabId>, Vec<TabId>) =
                    tabs.into_iter().partition(|tab| Some(*tab) == active);
                for tab in first.into_iter().chain(last) {
                    self.close_tab(tab);
                }
            }
            Action::MoveToSpace(space) => {
                for tab in tabs {
                    self.move_tab_to_space(tab, space, cx);
                }
            }
            Action::MoveToNewWindow => self.move_tabs(&tabs, MoveTo::NewWindow, window, cx),
            Action::MoveToWindow(key) => self.move_tabs(&tabs, MoveTo::Window(key), window, cx),
            Action::SplitWith => self.split_picked(&tabs, cx),
            Action::GroupTab => self.group_tabs(&tabs, cx),
            Action::Copy { text, told } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                if let Some(tab) = self.session.in_view_id() {
                    self.tell(tab, told, cx);
                }
            }
            // The menu of tabs picked together offers no other.
            _ => {}
        }
        if done_with {
            self.selection.clear();
        }
        self.settle(window, cx);
    }

    /// The tab to go to while `tabs`, among them the active one, go to
    /// sleep: the first after it that is not among them, else the last
    /// before it. `None` when the active tab is not among them, or all the
    /// tabs are.
    fn awake_beside(&self, tabs: &[TabId]) -> Option<TabId> {
        let active = self
            .session
            .active_id()
            .filter(|active| tabs.contains(active))?;
        let order = self.pickable();
        let at = order.iter().position(|tab| *tab == active)?;
        let free = |tab: &&TabId| !tabs.contains(tab);
        order[at + 1..]
            .iter()
            .find(free)
            .or_else(|| order[..at].iter().rev().find(free))
            .copied()
    }

    /// Shows `tabs`, picked together, in a split of their own, in their
    /// order, or says why they cannot be.
    pub(super) fn split_picked(&mut self, tabs: &[TabId], cx: &mut Context<Self>) {
        match self.session.split_together(tabs) {
            Ok(()) => {
                if let Some(first) = tabs.first() {
                    let shown = self
                        .session
                        .active_id()
                        .filter(|active| tabs.contains(active))
                        .unwrap_or(*first);
                    self.session.activate(shown);
                }
            }
            Err(refusal) => {
                let why = match refusal {
                    JoinRefusal::Full => Some(TOO_MANY),
                    refusal => split::refused(refusal),
                };
                if let (Some(why), Some(tab)) = (why, self.session.in_view_id()) {
                    self.tell(tab, why, cx);
                }
            }
        }
    }

    /// Whether the tabs picked with `tab`, carried over the page area, would
    /// make a split of their own there: no more than a split holds, of one
    /// kind. `None` when `tab` is not picked with others, and is carried
    /// alone.
    pub(super) fn picked_split_fits(&self, tab: TabId) -> Option<bool> {
        let tabs = self.picked_with(tab)?;
        let pinned = |tab: &TabId| self.session.tab(*tab).is_some_and(|tab| tab.is_pinned());
        let one_kind = tabs.iter().all(pinned) || !tabs.iter().any(pinned);
        Some(tabs.len() <= MOST_TABS && one_kind)
    }

    /// `tab`, carried with others picked together, was let go over the
    /// page area: they are shown in a split of their own, or the user is
    /// told why not.
    pub(super) fn drop_picked_on_page(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if let Some(tabs) = self.picked_with(tab) {
            self.split_picked(&tabs, cx);
        }
    }
}

/// The tabs a selection is made among in `session`: those its list of the
/// space shown has, in its order, the favorites left out.
fn pickable(session: &Session) -> Vec<TabId> {
    session
        .listed_tabs()
        .into_iter()
        .filter(|tab| !session.is_favorite(*tab))
        .collect()
}
