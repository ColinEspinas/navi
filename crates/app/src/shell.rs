//! The shell: the browser's window and everything in it but the pages.
//!
//! The shell holds what is true (the session, the history) and makes the rest
//! follow. Everything the user can do arrives here in one of three forms: a
//! [`Command`], run by a key or a button; an [`Intent`] from a view; an event
//! from a page. Each changes the session, and [`Shell::settle`] then brings
//! the pages, the keyboard and the saved profile in line with it.
//!
//! A tab is on a site, whose page the engine draws, or on a built-in page
//! (the new tab page, the settings), which the shell draws in the same place.
//!
//! The shell also knows whether the user last used the keyboard or the
//! pointer. What a key does is drawn at once; what the pointer does may take
//! the time of a transition (see [`fndn::motion`]).

use crate::{
    appearance,
    blocking::{Blocking, Guard},
    command_bar::{CommandBar, CommandBarEvent, Listing},
    history_page::{HistoryPage, HistoryPageEvent},
    keys,
    new_tab_page::{self, NewTabPage},
    page_area::{AreaHandler, Content, PageArea},
    pages::{self, Pages},
    profile::Profile,
    settings_page::{BlockingReport, SettingsPage},
    sidebar::Sidebar,
    system,
    window_controls::window_controls,
};
use browser_core::{
    BuiltIn, Command, History, Keymap, Placement, Session, Settings, TabId, address,
    calendar::Clock,
    session::PageUpdate,
    settings::Layout,
    suggest::{self, Sources, Suggestion},
};
use engine::{Engine, FetchError, FetchId, HostWindow, PageEvent, PageId, Zoom};
use fndn::{ActiveTheme as _, tokens};
use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Image, ImageFormat,
    InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render, Styled as _,
    Window, WindowControlArea, div, prelude::FluentBuilder as _, px,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

/// How many site icons are kept before those of closed sites are let go.
const ICONS_KEPT: usize = 256;
/// How many places to go the command bar offers.
const SUGGESTIONS: usize = 7;
/// How long changes wait before they are written to the profile, so that a
/// burst of them is written once.
const SAVE_DELAY: Duration = Duration::from_secs(2);
const TITLE_BAR_HEIGHT: f32 = 32.;
/// The space kept around the page.
const GUTTER: f32 = 8.;
const WINDOW_TITLE: &str = "Browser";

/// What a view asks of the shell.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Run(Command),
    Activate(TabId),
    Close(TabId),
    /// Go to this address, in the active tab.
    Go(String),
    /// Make these the settings.
    ChangeSettings(Settings),
    ClearHistory,
}

pub type IntentHandler = Rc<dyn Fn(Intent, &mut Window, &mut App)>;

/// Who the keys go to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Keyboard {
    Bar,
    Page(TabId),
    /// No page of a site to give them to: the shell keeps them, for its
    /// commands.
    Shell,
}

pub struct Shell {
    session: Session,
    history: History,
    keymap: Keymap,
    settings: Settings,
    pages: Pages,
    profile: Profile,
    /// The icons of sites, as their pages reported them, by site. Kept by
    /// site and not by tab: a page brought back by Back does not report its
    /// icon again.
    icons: HashMap<String, Arc<Image>>,
    command_bar: Entity<CommandBar>,
    history_page: Entity<HistoryPage>,
    blocking: Entity<Blocking>,
    /// Counts the changes to what the history page shows: the history and
    /// the icons of its sites.
    visits_revision: u64,
    /// What the command bar lists, while it is open.
    bar: Option<Listing>,
    focus_handle: FocusHandle,
    keyboard: Option<Keyboard>,
    sidebar_folded: bool,
    /// The user last pressed a key, in the shell or in a page, and did not
    /// use the pointer since.
    by_keyboard: bool,
    window_title: String,
    save_scheduled: bool,
    history_unsaved: bool,
}

impl Shell {
    pub fn new(
        engine: Rc<Engine>,
        host: HostWindow,
        profile: Profile,
        settings: Settings,
        guard: Arc<Guard>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let keymap = Keymap::standard();
        engine.reserve_keys(keymap.chords().map(keys::press_of_chord));

        let shortcuts = Command::LISTED
            .iter()
            .filter_map(|command| Some((*command, keymap.chord_for(*command)?.to_string().into())))
            .collect();
        let command_bar = cx.new(|cx| CommandBar::new(shortcuts, window, cx));
        cx.subscribe_in(&command_bar, window, Self::bar_event)
            .detach();
        let blocking =
            cx.new(|cx| Blocking::new(guard, profile.blocker_directory(), engine.clone(), cx));
        // What the settings say of blocking changes as lists arrive.
        cx.observe(&blocking, |_, _, cx| cx.notify()).detach();
        let history_page = cx.new(|cx| HistoryPage::new(clock(), window, cx));
        cx.subscribe_in(
            &history_page,
            window,
            |shell, _, event, window, cx| match event {
                HistoryPageEvent::Open(url) => shell.handle(Intent::Go(url.clone()), window, cx),
                HistoryPageEvent::Clear => shell.handle(Intent::ClearHistory, window, cx),
            },
        )
        .detach();
        // Windows gives the keyboard to the window itself when it comes back
        // to the front: hand it on to who had it.
        cx.observe_window_activation(window, |shell, window, cx| {
            if window.is_window_active() {
                shell.give_keyboard(window, cx);
            }
        })
        .detach();
        // The system went light or dark: the settings say whether to follow.
        cx.observe_window_appearance(window, |shell, window, cx| {
            shell.apply_appearance(window, cx);
        })
        .detach();
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            // Nothing is lost if the shell is already gone.
            let _ = shell.update(cx, |shell, _| shell.save());
            true
        });

        let mut shell = Self {
            session: if settings.restore_tabs {
                profile.load_session()
            } else {
                Session::new()
            },
            history: profile.load_history(),
            keymap,
            settings,
            pages: Pages::new(engine, host),
            profile,
            icons: HashMap::new(),
            command_bar,
            history_page,
            blocking,
            visits_revision: 0,
            bar: None,
            focus_handle: cx.focus_handle(),
            keyboard: None,
            sidebar_folded: false,
            by_keyboard: false,
            window_title: String::new(),
            save_scheduled: false,
            history_unsaved: false,
        };
        if shell.session.tabs().is_empty() {
            // Nothing to come back to: ready to go somewhere.
            shell.open_bar(Listing::Places, window, cx);
        } else {
            shell.settle(window, cx);
        }
        shell
    }

    /// Runs a command, whatever asked for it.
    pub fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("running {command:?}");
        let active = self.session.active_id();
        match command {
            Command::NewTab => {
                // A tab that went nowhere yet is used again, rather than
                // leaving one more of them behind.
                match self.tab_on(BuiltIn::NewTab) {
                    Some(tab) => self.session.activate(tab),
                    None => {
                        self.session
                            .open(BuiltIn::NewTab.url(), Placement::End, true);
                    }
                }
                return self.open_bar(Listing::Places, window, cx);
            }
            Command::EditAddress => return self.open_bar(Listing::Places, window, cx),
            Command::ShowCommands => return self.open_bar(Listing::Commands, window, cx),
            Command::OpenSettings => self.show(BuiltIn::Settings),
            Command::ShowHistory => {
                if self.tab_on(BuiltIn::History).is_none() {
                    self.history_page.update(cx, HistoryPage::reset);
                }
                self.show(BuiltIn::History);
            }
            Command::CloseTab => match active {
                Some(tab) => self.session.close(tab),
                None => self.bar = None,
            },
            Command::ReopenClosedTab => {
                self.session.reopen_closed();
            }
            Command::NextTab => self.session.activate_next(),
            Command::PreviousTab => self.session.activate_previous(),
            Command::SelectTab(position) => self.session.activate_position(usize::from(position)),
            Command::SelectLastTab => self.session.activate_last(),
            Command::ToggleSidebar => self.sidebar_folded = !self.sidebar_folded,
            Command::Back => self.with_page(Pages::go_back),
            Command::Forward => self.with_page(Pages::go_forward),
            Command::Reload => self.with_page(|pages, tab| pages.reload(tab, false)),
            Command::ReloadFresh => self.with_page(|pages, tab| pages.reload(tab, true)),
            Command::ZoomIn => self.with_page(|pages, tab| pages.zoom(tab, Zoom::In)),
            Command::ZoomOut => self.with_page(|pages, tab| pages.zoom(tab, Zoom::Out)),
            Command::ResetZoom => self.with_page(|pages, tab| pages.zoom(tab, Zoom::Reset)),
            Command::OpenDevTools => self.with_page(Pages::open_dev_tools),
            Command::ToggleBlocking => {
                let page = self.session.active().filter(|tab| tab.has_page());
                if let Some(url) = page.map(|tab| tab.url().to_string()) {
                    let mut settings = self.settings.clone();
                    settings.set_exempt(&url, !settings.exempts(&url));
                    self.change_settings(settings, window, cx);
                    // What the page already loaded stays as it is: it is
                    // loaded again, under the new rule.
                    self.with_page(|pages, tab| pages.reload(tab, false));
                }
                self.bar = None;
            }
        }
        self.settle(window, cx);
    }

    /// Does what a view asked for.
    pub fn handle(&mut self, intent: Intent, window: &mut Window, cx: &mut Context<Self>) {
        // Views report what was clicked.
        self.by_keyboard = false;
        match intent {
            Intent::Run(command) => return self.run(command, window, cx),
            Intent::Activate(tab) => self.session.activate(tab),
            Intent::Close(tab) => self.session.close(tab),
            Intent::Go(url) => self.go(&url),
            Intent::ChangeSettings(settings) => self.change_settings(settings, window, cx),
            Intent::ClearHistory => {
                self.history.clear();
                self.history_changed();
            }
        }
        self.settle(window, cx);
    }

    /// Makes `settings` the settings: kept, saved and followed at once.
    fn change_settings(&mut self, settings: Settings, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings == settings {
            return;
        }
        self.settings = settings;
        self.profile.save_settings(&self.settings);
        self.apply_appearance(window, cx);
        let settings = &self.settings;
        self.blocking
            .update(cx, |blocking, cx| blocking.follow(settings, cx));
    }

    /// Takes in what the engine fetched for the browser itself.
    pub fn fetched(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
        cx: &mut Context<Self>,
    ) {
        // Filter lists are all that is fetched so far.
        self.blocking
            .update(cx, |blocking, cx| blocking.fetched(fetch, result, cx));
    }

    /// Takes in what a page reports.
    pub fn page_event(
        &mut self,
        page: PageId,
        event: PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let tab = pages::tab_of(page);
        // The last words of a page whose tab was closed, or went to a
        // built-in page, are not heard.
        let Some(url) = self
            .session
            .tab(tab)
            .filter(|tab| tab.built_in().is_none())
            .map(|tab| tab.url().to_string())
        else {
            return;
        };
        self.pages.mark_started(tab);
        match event {
            PageEvent::Title(title) => {
                self.history.record_title(&url, &title);
                self.history_changed();
                self.session.update(tab, PageUpdate::Title(title));
            }
            PageEvent::Url(new_url) => {
                self.history.record_visit(&new_url, now());
                self.history_changed();
                self.session.update(tab, PageUpdate::Url(new_url));
            }
            PageEvent::Load {
                loading,
                can_go_back,
                can_go_forward,
            } => self.session.update(
                tab,
                PageUpdate::Load {
                    loading,
                    can_go_back,
                    can_go_forward,
                },
            ),
            PageEvent::Progress(progress) => {
                self.session.update(tab, PageUpdate::Progress(progress))
            }
            PageEvent::Icon(png) => self.remember_icon(address::site_of(&url), png, cx),
            PageEvent::Background(background) => self.pages.remember_background(tab, background),
            PageEvent::KeyPressed(press) => {
                self.by_keyboard = true;
                if let Some(command) = self.keymap.command_for(&keys::chord_of_press(&press)) {
                    return self.run(command, window, cx);
                }
            }
            PageEvent::OpenRequested { url, background } => {
                // A link clicked in the page.
                self.by_keyboard = false;
                self.session
                    .open(url, Placement::OpenedBy(tab), !background);
            }
        }
        self.settle(window, cx);
    }

    /// Writes the session and the history to the profile.
    pub fn save(&mut self) {
        self.profile.save_session(&self.session);
        if std::mem::take(&mut self.history_unsaved) {
            self.profile.save_history(&self.history);
        }
    }

    /// The tab that is on a built-in page, if one is.
    /// Shows a built-in page that is open once: in its tab if it has one.
    /// A tab that went nowhere yet becomes it, rather than being left behind.
    fn show(&mut self, page: BuiltIn) {
        let blank = self
            .session
            .active()
            .filter(|tab| tab.built_in() == Some(BuiltIn::NewTab))
            .map(|tab| tab.id());
        match (self.tab_on(page), blank) {
            (Some(tab), _) => self.session.activate(tab),
            (None, Some(tab)) => self.session.navigate(tab, page.url()),
            (None, None) => {
                self.session.open(page.url(), Placement::End, true);
            }
        }
        self.bar = None;
    }

    /// The history is not what was saved, nor what its page shows.
    fn history_changed(&mut self) {
        self.history_unsaved = true;
        self.visits_revision += 1;
    }

    fn tab_on(&self, page: BuiltIn) -> Option<TabId> {
        self.session
            .tabs()
            .iter()
            .find(|tab| tab.built_in() == Some(page))
            .map(|tab| tab.id())
    }

    /// Makes the shell and the pages look as the settings ask.
    fn apply_appearance(&self, window: &Window, cx: &mut App) {
        appearance::apply(&self.settings, window.appearance(), cx);
        self.pages
            .set_look(appearance::page_look(&self.settings, cx));
        self.sync_backdrop(cx);
    }

    /// Chooses what shows where the active tab's page has drawn nothing yet,
    /// as happens for a few frames while it is resized: the page's own
    /// background, so that the strip it has not reached reads as more of it.
    fn sync_backdrop(&self, cx: &App) {
        let backdrop = self
            .session
            .active_id()
            .and_then(|tab| self.pages.background(tab))
            .unwrap_or_else(|| appearance::empty_page_color(cx));
        system::set_page_backdrop(backdrop);
    }

    /// Acts on the page of the active tab, when the engine holds one for it.
    fn with_page(&self, act: impl FnOnce(&Pages, TabId)) {
        if let Some(tab) = self.session.active_id()
            && self.pages.has_page(tab)
        {
            act(&self.pages, tab);
        }
    }

    /// Brings everything in line with the session after it changed: the
    /// engine's pages, who has the keyboard, the window's title, what is
    /// drawn and, a little later, what is saved.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pages.sync(&self.session);
        self.pages.set_inert(self.bar.is_some());
        self.sync_backdrop(cx);

        if self.keyboard != Some(self.keyboard_owner()) {
            self.give_keyboard(window, cx);
        }

        let title = self
            .session
            .active()
            .map_or(WINDOW_TITLE, |tab| tab.title());
        if self.window_title != title {
            self.window_title = title.to_string();
            window.set_window_title(title);
        }

        self.schedule_save(cx);
        cx.notify();
    }

    fn keyboard_owner(&self) -> Keyboard {
        match (self.bar, self.session.active()) {
            (Some(_), _) => Keyboard::Bar,
            (None, Some(tab)) if tab.has_page() => Keyboard::Page(tab.id()),
            (None, _) => Keyboard::Shell,
        }
    }

    fn give_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.keyboard_owner();
        match owner {
            Keyboard::Bar => {
                self.pages.take_keyboard();
                let bar = self.command_bar.focus_handle(cx);
                window.focus(&bar, cx);
            }
            Keyboard::Page(tab) => {
                window.focus(&self.focus_handle, cx);
                self.pages.give_keyboard(tab);
            }
            Keyboard::Shell => {
                self.pages.take_keyboard();
                window.focus(&self.focus_handle, cx);
            }
        }
        self.keyboard = Some(owner);
    }

    fn remember_icon(&mut self, site: &str, png: Vec<u8>, cx: &mut App) {
        // Each tab of a site reports its icon. The same picture is kept as
        // it is: replacing it would blink while the new one is decoded.
        if self
            .icons
            .get(site)
            .is_some_and(|known| known.bytes() == png)
        {
            return;
        }
        self.visits_revision += 1;
        let icon = Arc::new(Image::from_bytes(ImageFormat::Png, png));
        let mut dropped: Vec<Arc<Image>> = self
            .icons
            .insert(site.to_string(), icon)
            .into_iter()
            .collect();
        if self.icons.len() > ICONS_KEPT {
            // Keep those of the sites still open in a tab.
            let open: HashSet<&str> = self
                .session
                .tabs()
                .iter()
                .map(|tab| address::site_of(tab.url()))
                .collect();
            let (kept, forgotten) = std::mem::take(&mut self.icons)
                .into_iter()
                .partition(|(site, _)| open.contains(site.as_str()));
            self.icons = kept;
            dropped.extend(HashMap::into_values(forgotten));
        }
        for icon in dropped {
            // The toolkit keeps the decoded image until told to let go of it.
            icon.remove_asset(cx);
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.save_scheduled, true) {
            return;
        }
        cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // The shell is gone when its window closed, which saves too.
            let _ = shell.update(cx, |shell, _| {
                shell.save_scheduled = false;
                shell.save();
            });
        })
        .detach();
    }

    /// Opens the command bar: on the address of the active tab, to go
    /// somewhere else, or on the commands.
    fn open_bar(&mut self, listing: Listing, window: &mut Window, cx: &mut Context<Self>) {
        let text = match (listing, self.session.active()) {
            // A new tab page is nowhere yet: there is no address to edit.
            (Listing::Places, Some(tab)) if tab.built_in() != Some(BuiltIn::NewTab) => tab.url(),
            _ => "",
        }
        .to_string();
        self.bar = Some(listing);
        self.command_bar
            .update(cx, |bar, cx| bar.reset(listing, &text, cx));
        self.offer_suggestions(cx);
        self.settle(window, cx);
    }

    fn offer_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(listing) = self.bar else {
            return;
        };
        let text = self.command_bar.read(cx).text(cx);
        let rows = match listing {
            Listing::Places => {
                let sources = Sources {
                    session: &self.session,
                    history: &self.history,
                    search: self.settings.search_engine(),
                    now: now(),
                };
                suggest::suggestions(&text, &sources, SUGGESTIONS)
            }
            // All of them: the list scrolls.
            Listing::Commands => suggest::commands(&text, usize::MAX),
        };
        self.command_bar.update(cx, |bar, cx| bar.offer(rows, cx));
    }

    fn bar_event(
        &mut self,
        _: &Entity<CommandBar>,
        event: &CommandBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bar.is_none() {
            return;
        }
        self.by_keyboard = window.last_input_was_keyboard();
        match event {
            CommandBarEvent::Edited => return self.offer_suggestions(cx),
            CommandBarEvent::Dismissed => {}
            CommandBarEvent::Chosen(Suggestion::SwitchToTab { tab, .. }) => {
                self.session.activate(*tab)
            }
            CommandBarEvent::Chosen(Suggestion::Go(destination)) => self.go(&destination.url()),
            CommandBarEvent::Chosen(Suggestion::Visited { url, .. }) => self.go(url),
            CommandBarEvent::Chosen(Suggestion::Run(command)) => {
                // The command may open the bar again, for something else.
                self.bar = None;
                return self.run(*command, window, cx);
            }
        }
        self.bar = None;
        self.settle(window, cx);
    }

    /// Sends the active tab to `url`, or opens a tab on it when there is none.
    fn go(&mut self, url: &str) {
        match self.session.active_id() {
            Some(tab) => {
                self.session.navigate(tab, url);
                self.pages.navigate(tab, url);
            }
            None => {
                self.session.open(url, Placement::End, true);
            }
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let command = keys::chord_of_keystroke(&event.keystroke)
            .and_then(|chord| self.keymap.command_for(&chord));
        if let Some(command) = command {
            cx.stop_propagation();
            self.by_keyboard = true;
            self.run(command, window, cx);
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();

        let shell = cx.weak_entity();
        let on_intent: IntentHandler = Rc::new({
            let shell = shell.clone();
            move |intent, window, cx| {
                // A view cannot outlive the shell that drew it.
                let _ = shell.update(cx, |shell, cx| shell.handle(intent, window, cx));
            }
        });
        let on_area: AreaHandler = Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell, _| shell.pages.set_area(bounds, scale));
        });

        let active = self.session.active();
        let content = match active.map(|tab| (tab, tab.built_in())) {
            Some((tab, None)) => Content::Page {
                tab: tab.id(),
                pending: !self.pages.has_started(tab.id()),
                progress: tab.is_loading().then(|| tab.progress()),
            },
            Some((_, Some(BuiltIn::Settings))) => Content::BuiltIn(
                SettingsPage::new(
                    &self.settings,
                    self.history.len(),
                    BlockingReport::of(self.blocking.read(cx), &clock()),
                    &self.keymap,
                    on_intent.clone(),
                )
                .into_any_element(),
            ),
            Some((_, Some(BuiltIn::History))) => {
                let (history, icons, revision) = (&self.history, &self.icons, self.visits_revision);
                self.history_page.update(cx, |page, cx| {
                    page.show(history, icons, revision, clock(), cx);
                });
                Content::BuiltIn(self.history_page.clone().into_any_element())
            }
            // With no tab open, the window shows where a new one would start.
            Some((_, Some(BuiltIn::NewTab))) | None => Content::BuiltIn(
                NewTabPage::new(
                    &self.history,
                    &self.icons,
                    &self.keymap,
                    now(),
                    on_intent.clone(),
                )
                .into_any_element(),
            ),
        };

        let title_bar = div()
            .flex()
            .flex_none()
            .h(px(TITLE_BAR_HEIGHT))
            .bg(colors.canvas)
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(window_controls(window, cx));

        let sidebar = Sidebar::new(
            &self.session,
            &self.settings,
            &self.icons,
            &self.keymap,
            self.sidebar_folded,
            self.by_keyboard,
            on_intent.clone(),
        );
        // The page keeps a gutter on the sides the sidebar is not on.
        let sidebar_first = self.settings.layout == Layout::SidebarLeft;
        let gutter = div().flex_none().w(px(GUTTER)).h_full().bg(colors.canvas);
        let page = PageArea::new(content, on_area).into_any_element();
        let page_row = div().flex().flex_1().min_h_0();
        let page_row = if sidebar_first {
            page_row.child(page).child(gutter)
        } else {
            page_row.child(gutter).child(page)
        };
        let page_column = |title_bar: Option<gpui::Div>| {
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .children(title_bar)
                .child(page_row)
                .child(div().flex_none().h(px(GUTTER)).bg(colors.canvas))
        };
        // The window's buttons are at its top right corner. A sidebar on the
        // left stands beside the title bar; one on the right stands under it.
        let layout = if sidebar_first {
            div()
                .flex()
                .size_full()
                .child(sidebar)
                .child(page_column(Some(title_bar)))
        } else {
            div().flex().flex_col().size_full().child(title_bar).child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(page_column(None))
                    .child(sidebar),
            )
        };

        // No background of its own: where the page shows, nothing is drawn.
        div()
            .id("shell")
            .relative()
            .size_full()
            .font_family(cx.theme().font_family())
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key_down))
            .child(layout)
            // The command bar is there at once and gone at once, from the
            // pointer too: it is used many times a day. The window dims
            // behind it.
            .when(self.bar.is_some(), |shell| {
                // The bar opens over the page, where the new tab page has its
                // field: on that page it takes the field's place.
                let page_height = window.viewport_size().height - px(TITLE_BAR_HEIGHT + GUTTER);
                let from_top = px(TITLE_BAR_HEIGHT) + page_height * new_tab_page::FIELD_FROM_TOP;
                let beside_sidebar = px(tokens::SPACE_4);
                let beside_gutter = px(tokens::SPACE_4 + GUTTER);
                let over_sidebar = div().flex_none().w(px(Sidebar::width(self.sidebar_folded)));
                let over_page = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .pt(from_top)
                    .child(self.command_bar.clone());
                let scrim = div().absolute().inset_0().flex().bg(colors.scrim).occlude();
                shell.child(if sidebar_first {
                    scrim
                        .child(over_sidebar)
                        .child(over_page.pl(beside_sidebar).pr(beside_gutter))
                } else {
                    scrim
                        .child(over_page.pl(beside_gutter).pr(beside_sidebar))
                        .child(over_sidebar)
                })
            })
    }
}

/// The time it is where the user is.
fn clock() -> Clock {
    Clock {
        now: now(),
        utc_offset: system::utc_offset(),
    }
}

/// The time, as the history counts it.
fn now() -> u64 {
    system::now()
}
