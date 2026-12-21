//! The keys going from one part of the window to the next, and through the
//! controls of the part they are in.
//!
//! F6 goes from the page to the sidebar, from the sidebar to the bar at the
//! top, from there to the address and back to the page, as in other
//! browsers; Shift+F6 goes the other way. A part the window does not show is
//! passed over.
//!
//! In the sidebar the keys go over its rows (see [`crate::sidebar_keys`]),
//! and Tab through its buttons. In the bar at the top, Tab goes through its
//! tabs and its buttons, and Escape gives the keys back to the page. In a page the shell draws, a built-in page
//! or what it says in place of a page, Tab goes through its controls.

use super::{Intent, Keyboard, Shell};
use crate::{
    sidebar_folders::FolderAsk,
    sidebar_keys::{self, Act, Kind, Line, Spot},
    sidebar_live::LiveAsk,
    tab_name::TabNameAsk,
};
use browser_core::{
    Command, OutlineRow,
    layouts::{Hidden, Native, Placed},
    settings::Top,
};
use gpui::{Context, KeyDownEvent, Pixels, Point, Window, point, px};

/// The parts of the window the keys go between.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Page,
    Sidebar,
    Controls(Controls),
    Address,
}

/// The parts of the window that are a row of controls Tab goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Controls {
    /// The bar at the top: its tabs and its buttons.
    TopBar,
    /// The strip of the web panels beside the page: the notes' button, a
    /// button for each panel, and the one that adds one.
    PanelStrip,
}

/// How far into the row a menu asked for with the keys hangs from.
const MENU_INSET: f32 = 24.;

impl Shell {
    /// Whether a panel that drops from a button by the address is open
    /// over the page in view: it has the keys.
    pub(super) fn panel_open(&self) -> bool {
        self.blocking_panel.is_some()
            || self.site_panel.is_some()
            || self.extensions.lists()
            // What a mod opened over the page: a popover or a dialog.
            || self.layout_views.overlay.is_some()
            || self.downloads_open
            || self.translation_panel_open()
    }

    /// What holds the controls of `area`.
    pub(super) fn controls_focus(&self, area: Controls) -> &gpui::FocusHandle {
        match area {
            Controls::TopBar => &self.top_bar_focus,
            Controls::PanelStrip => &self.strip_focus,
        }
    }

    /// Whether the window has a bar at the top with something of the
    /// browser's in it: tabs, the address, its buttons. An app's window
    /// and one that gives the screen to the page have none.
    fn has_top_bar(&self, cx: &gpui::App) -> bool {
        let whole = self.screen_given
            || (self.full_screen.is_some() && self.full_screen == self.session.in_view_id());
        !self.mini.is_on() && !whole && self.browser.read(cx).layout().frame.top != Top::Bare
    }

    /// Whether the window shows a sidebar the keys can go to: one beside
    /// the page, or one that hides until it is brought.
    fn has_sidebar(&self, cx: &gpui::App) -> bool {
        let whole = self.screen_given
            || (self.full_screen.is_some() && self.full_screen == self.session.in_view_id());
        !self.mini.is_on() && !whole && self.browser.read(cx).layout().frame.sidebar.is_some()
    }

    /// The rows of the sidebar the keys go over, in the order they are
    /// drawn: the favorites, the live folders, the pinned tabs and their
    /// folders, the other tabs, and the row that opens a tab.
    fn sidebar_lines(&self, cx: &gpui::App) -> Vec<Line<Spot>> {
        let session = &self.session;
        let mut lines: Vec<Line<Spot>> = session
            .favorites()
            .iter()
            .map(|tab| Line::new(Spot::Favorite(tab.id()), 0, Kind::Tab))
            .collect();
        // A private window shows no live folder.
        if !session.is_private() {
            for folder in session.live_folders() {
                let open = folder.is_open();
                lines.push(Line::new(
                    Spot::LiveFolder(folder.id()),
                    0,
                    Kind::Folder { open },
                ));
                if open {
                    lines.extend(folder.items().iter().map(|item| {
                        Line::new(
                            Spot::LiveItem(folder.id(), item.id.clone()),
                            1,
                            Kind::Opened,
                        )
                    }));
                }
            }
        }
        // The pinned tabs as their outline has them, then the others as
        // theirs has them, a tab that a closed folder or group holds left
        // out.
        let line = |row| match row {
            OutlineRow::Tab { id, depth } => Line::new(Spot::Tab(id), depth, Kind::Tab),
            OutlineRow::Folder { folder, depth, .. } => Line::new(
                Spot::Folder(folder.id()),
                depth,
                Kind::Folder {
                    open: folder.is_open(),
                },
            ),
        };
        lines.extend(session.pinned_rows().into_iter().map(line));
        lines.extend(session.group_rows().into_iter().map(line));
        // The row that opens a tab, where the layout puts it: after the
        // tabs, or before them.
        let placed = &self.browser.read(cx).layout().sidebar;
        let at = |native| {
            placed
                .iter()
                .position(|place| *place == Placed::Native(native))
        };
        match (at(Native::NewTab), at(Native::Tabs)) {
            (Some(new_tab), Some(tabs)) if new_tab < tabs => {
                lines.insert(0, Line::new(Spot::NewTab, 0, Kind::Opened));
            }
            (Some(_), _) => lines.push(Line::new(Spot::NewTab, 0, Kind::Opened)),
            (None, _) => {}
        }
        lines
    }

    /// Gives the keys to the next part of the window, or the one before.
    pub(super) fn focus_area(
        &mut self,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut areas = vec![Area::Page];
        if self.has_sidebar(cx) {
            areas.push(Area::Sidebar);
        }
        if self.has_top_bar(cx) {
            areas.push(Area::Controls(Controls::TopBar));
        }
        // An app's window has no address to edit.
        if !(self.mini.is_on() && self.mini.app().is_some()) {
            areas.push(Area::Address);
        }
        if self.strip_drawn {
            areas.push(Area::Controls(Controls::PanelStrip));
        }
        let now = match self.keyboard {
            Some(Keyboard::Bar) => Area::Address,
            Some(Keyboard::Sidebar) => Area::Sidebar,
            Some(Keyboard::Controls(area)) => Area::Controls(area),
            _ => Area::Page,
        };
        let at = areas.iter().position(|area| *area == now).unwrap_or(0);
        let count = areas.len();
        let next = if forward {
            areas[(at + 1) % count]
        } else {
            areas[(at + count - 1) % count]
        };
        match next {
            Area::Address => {
                self.sidebar_keys = None;
                self.controls_keys = None;
                self.run(Command::EditAddress, window, cx);
            }
            Area::Sidebar => {
                self.controls_keys = None;
                self.focus_sidebar(window, cx);
                self.settle(window, cx);
            }
            Area::Controls(area) => {
                self.bar = None;
                self.sidebar_keys = None;
                self.leave_side_keys();
                self.controls_keys = Some(area);
                // A bar that hides comes out for them, and stays while they
                // are in it.
                let hides = self.browser.read(cx).layout().frame.hidden() == Some(Hidden::Top);
                if area == Controls::TopBar && hides && !self.compact.is_shown() {
                    self.toggle_hidden(true);
                }
                // They are given anew, to its first control.
                self.keyboard = None;
                self.settle(window, cx);
            }
            Area::Page => {
                self.bar = None;
                self.sidebar_keys = None;
                self.controls_keys = None;
                self.leave_side_keys();
                self.settle(window, cx);
            }
        }
    }

    /// The chat, the notes and the downloads let go of the keys, for the
    /// page.
    fn leave_side_keys(&mut self) {
        self.chat_ui.let_go_of_keys();
        self.notes_ui.let_go_of_keys();
        self.downloads_ui.let_go_of_keys();
    }

    /// Gives the keys to the rows of the sidebar, on the row of the tab in
    /// view. A sidebar that hides comes out for them, and stays while they
    /// are in it.
    pub(super) fn focus_sidebar(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.has_sidebar(cx) {
            return;
        }
        self.bar = None;
        self.leave_side_keys();
        let hides = matches!(
            self.browser.read(cx).layout().frame.hidden(),
            Some(Hidden::Sidebar(_))
        );
        if hides && !self.compact.is_shown() {
            self.toggle_hidden(true);
        }
        let lines = self.sidebar_lines(cx);
        let active = self.session.active_id();
        let at = lines
            .iter()
            .position(|line| match line.spot {
                Spot::Favorite(tab) | Spot::Tab(tab) => Some(tab) == active,
                _ => false,
            })
            .or_else(|| (!lines.is_empty()).then_some(0));
        self.sidebar_keys = at.map(|at| (lines[at].spot.clone(), at));
        self.keys_lead(window);
        fndn::focus::reveal();
        // They are given anew, from wherever they are.
        self.keyboard = None;
    }

    /// The row the keys are on follows the rows as they change: a tab that
    /// closed leaves them on the row in its place. They leave a sidebar
    /// that is no longer shown.
    pub(super) fn keep_sidebar_keys(&mut self, cx: &gpui::App) {
        let Some((spot, at)) = self.sidebar_keys.take() else {
            return;
        };
        if !self.has_sidebar(cx) {
            return;
        }
        let lines = self.sidebar_lines(cx);
        self.sidebar_keys = sidebar_keys::kept(&lines, &spot, at).map(|spot| {
            let at = lines
                .iter()
                .position(|line| line.spot == spot)
                .unwrap_or(at);
            (spot, at)
        });
    }

    /// The row the keys are on now: the one of `tab`, which was chosen
    /// with the pointer.
    pub(super) fn sidebar_keys_follow(&mut self, tab: browser_core::TabId, cx: &gpui::App) {
        if self.sidebar_keys.is_none() {
            return;
        }
        let lines = self.sidebar_lines(cx);
        if let Some(at) = lines.iter().position(|line| match line.spot {
            Spot::Favorite(listed) | Spot::Tab(listed) => listed == tab,
            _ => false,
        }) {
            self.sidebar_keys = Some((lines[at].spot.clone(), at));
        }
    }

    /// The row the keys are on, to be drawn with the ring: only while they
    /// came from the keyboard and are on the rows, not on a button, and
    /// lead: the pointer has not moved since they last went over the rows.
    /// A key that is not the rows' own (a command's) does not bring the
    /// ring back, so the ring always shows what a key's command about one
    /// tab acts on (see [`crate::aimed_tab`]).
    pub(super) fn keyed_row(&self, window: &Window) -> Option<&Spot> {
        let (spot, _) = self.sidebar_keys.as_ref()?;
        (self.keyboard == Some(Keyboard::Sidebar)
            && self.focus_handle.is_focused(window)
            && window.last_input_was_keyboard()
            && self.keys_led_at == Some(window.mouse_position()))
        .then_some(spot)
    }

    /// The sidebar's keys moved over its rows: they lead until the pointer
    /// moves.
    fn keys_lead(&mut self, window: &Window) {
        self.keys_led_at = Some(window.mouse_position());
    }

    /// Does what a key asks of the sidebar while its rows have the keys:
    /// `false` for a key that is not the sidebar's.
    pub(super) fn sidebar_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.keyboard != Some(Keyboard::Sidebar) {
            return false;
        }
        let keystroke = &event.keystroke;
        let held = keystroke.modifiers;
        if held.control || held.alt || held.platform || held.function {
            return false;
        }
        let lines = self.sidebar_lines(cx);
        let at = self.sidebar_keys.as_ref().map(|(spot, _)| spot);
        let Some(act) = sidebar_keys::act(&keystroke.key, held.shift, &lines, at) else {
            return false;
        };
        // From a button of the sidebar, the keys come back to the rows, and
        // lead.
        window.focus(&self.focus_handle, cx);
        self.keys_lead(window);
        let place = |spot: &Spot| lines.iter().position(|line| line.spot == *spot);
        match act {
            Act::Go(spot) => {
                let at = place(&spot).unwrap_or(0);
                self.sidebar_keys = Some((spot, at));
                // A row out of sight scrolls into view.
                fndn::focus::reveal();
                cx.notify();
            }
            // Escape leaves the tabs picked together first, and the rows
            // after.
            Act::Leave if self.leave_selection(cx) => {}
            Act::Leave => {
                self.sidebar_keys = None;
                self.settle(window, cx);
            }
            Act::Show(spot) => self.open_spot(spot, false, window, cx),
            Act::Open(spot) => self.open_spot(spot, true, window, cx),
            Act::Toggle(Spot::Folder(folder)) => {
                self.handle(Intent::Folder(FolderAsk::Toggle(folder)), window, cx);
            }
            Act::Toggle(Spot::LiveFolder(folder)) => {
                self.handle(Intent::Live(LiveAsk::Toggle(folder)), window, cx);
            }
            Act::Close(Spot::Tab(tab) | Spot::Favorite(tab)) => {
                self.handle(Intent::Close(tab), window, cx);
            }
            Act::Rename(Spot::Tab(tab) | Spot::Favorite(tab)) => {
                self.handle(Intent::TabName(TabNameAsk::Rename(tab, None)), window, cx);
            }
            Act::Rename(Spot::Folder(folder)) => {
                self.rename_folder(folder, cx);
                self.settle(window, cx);
            }
            Act::Rename(Spot::LiveFolder(folder)) => {
                self.edit_live_folder(folder, cx);
                self.settle(window, cx);
            }
            Act::Menu(spot) => {
                let at = self.menu_place();
                match spot {
                    Spot::Tab(tab) | Spot::Favorite(tab) => {
                        self.handle(Intent::OpenTabMenu(tab, at), window, cx);
                    }
                    Spot::Folder(folder) => {
                        self.handle(Intent::Folder(FolderAsk::Menu(folder, at)), window, cx);
                    }
                    Spot::LiveFolder(folder) => {
                        self.handle(Intent::Live(LiveAsk::Menu(folder, at)), window, cx);
                    }
                    Spot::LiveItem(..) | Spot::NewTab => {}
                }
                // Asked for with the keys, it opens on its first action.
                if let Some(menu) = &mut self.menu {
                    menu.highlighted = crate::context_menu::first(&menu.groups);
                }
                cx.notify();
            }
            // What the key does not apply to: nothing.
            Act::Toggle(_) | Act::Close(_) | Act::Rename(_) => {}
        }
        true
    }

    /// Opens what the row `spot` is. With `go`, the keys go to its page;
    /// otherwise they stay on the row.
    fn open_spot(&mut self, spot: Spot, go: bool, window: &mut Window, cx: &mut Context<Self>) {
        if go {
            self.sidebar_keys = None;
        }
        match spot {
            Spot::Tab(tab) | Spot::Favorite(tab) => self.handle(Intent::Activate(tab), window, cx),
            Spot::LiveItem(folder, item) => {
                self.handle(
                    Intent::Live(LiveAsk::Open {
                        folder,
                        item,
                        go: true,
                    }),
                    window,
                    cx,
                );
            }
            Spot::NewTab => self.run(Command::NewTab, window, cx),
            Spot::Folder(_) | Spot::LiveFolder(_) => {}
        }
    }

    /// Where a menu or a card asked for with the keys opens: under the
    /// start of the row they are on, as a menu of the pointer hangs from it.
    pub(super) fn menu_place(&self) -> Point<Pixels> {
        sidebar_keys::drawn().map_or_else(Point::default, |row| {
            point(row.left() + px(MENU_INSET), row.bottom())
        })
    }

    /// Tab and Shift+Tab, heard by the shell: through the controls of the
    /// page it draws, or through the sidebar's buttons. `false` when the
    /// keys are elsewhere.
    pub(super) fn tab_through(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(forward) = fndn::focus::tabbed(event) else {
            return false;
        };
        let scope = match self.keyboard {
            Some(Keyboard::Shell) => self.page_focus.clone(),
            Some(Keyboard::Sidebar) => self.sidebar_focus.clone(),
            Some(Keyboard::Controls(area)) => self.controls_focus(area).clone(),
            Some(Keyboard::Notes) => self.notes_focus.clone(),
            Some(Keyboard::Downloads) => self.downloads_focus.clone(),
            Some(Keyboard::Chat) => self.chat_focus.clone(),
            _ => return false,
        };
        fndn::focus::cycle(&scope, forward, window, cx);
        cx.notify();
        true
    }
}
