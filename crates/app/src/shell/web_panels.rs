//! Web panels as a window holds them: a narrow strip of site icons on the
//! right of the page, and beside the page the panel the user opened, as
//! Vivaldi's and Edge's sidebars have it. The list of panels and the
//! column's width are the profile's ([`browser_core::web_panels`]); the
//! pages are each window's.
//!
//! A panel's page is no tab's: the session knows nothing of it, and the
//! engine shows it at a place of the page area of its own (see
//! [`PANEL_PLACE`]). Put away, it stays loaded, and sleeps as a tab does
//! when it has been out of sight for as long, unless it plays sound. A
//! panel set to ask for sites' mobile versions has its page say it is a
//! phone's before it loads anything.
//!
//! What its page opens in a new tab or window opens as a tab of the window.
//! What it asks the user is refused: a panel has no room for prompts. A
//! private window and a mini window show no panels.

use super::{About, GUTTER, Menu, NOTICE_TIME, Shell, sleeping};
use crate::{
    context_menu::{self, Action, Item},
    keys, navigation,
    page_area::{AreaHandler, Content, PageArea},
    page_calls,
    pages::{self, PANEL_PLACE},
    site_icons,
    tab_face::{SITE_ICON, TOOL, tool},
};
use browser_core::{
    Command, Invocation, Placement, TabId, address,
    web_panels::{LEAST_WIDTH, MOST_WIDTH, WebPanel},
};
use engine::{DialogAnswer, KeyPress, PageEvent, PermissionAnswer, Sound};
use fndn::{ActiveTheme as _, IconName, Tooltip, motion, tokens};
use gpui::{
    AnyElement, AppContext as _, Context, DragMoveEvent, Empty, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Point, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, div, prelude::FluentBuilder as _,
    px,
};
use serde_json::json;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::Instant,
};

/// What a mobile panel's page starts on, before it says it is a phone's.
const BLANK: &str = "about:blank";
/// The band at the column's edge that is dragged to resize it.
const EDGE: f32 = GUTTER;
/// The head of the column holds buttons of the working size, 4px in from
/// its edges, as the browser's other bars do.
const HEAD: f32 = TOOL + 2. * INSET;
const INSET: f32 = 4.;
/// How wide the strip of the panels' icons is: one button, and the gutter
/// that keeps it off the page.
const STRIP: f32 = TOOL + GUTTER;

/// What GPUI's drag carries while the column's edge is dragged.
pub(super) struct PanelEdge;

/// What the window keeps of the web panels.
#[derive(Default)]
pub(super) struct WebPanelsUi {
    /// The panel shown beside the page, by its id in the list.
    open: Option<u64>,
    /// The page of each panel that has one, by the panel's id.
    pages: HashMap<u64, PanelPage>,
    /// The width the column's edge is dragged to.
    dragged: Option<f32>,
    /// When the window looks for a panel to put to sleep, and what it does
    /// then.
    look: Option<(Instant, Task<()>)>,
}

/// The page of a panel, as the window knows it from what it reported.
struct PanelPage {
    page: TabId,
    /// It was made asking for sites' mobile versions.
    mobile: bool,
    title: String,
    url: String,
    loading: bool,
    progress: Option<f32>,
    can_go_back: bool,
    /// It has a document of its own to show: until then it is covered.
    started: bool,
    /// Its last load failed: the shell says so in its place.
    failed: bool,
    /// Where it goes once it says it is a phone's: a mobile panel's page
    /// starts on nothing, and loads its address after.
    then: Option<String>,
    /// It went there, and the nothing it started on is to be forgotten
    /// once it is: going back does not lead to it.
    arriving: bool,
    /// Since when it is out of sight, while it is.
    hidden_since: Option<Instant>,
    /// It was asked whether it plays sound, to sleep.
    listening: bool,
}

/// What a page says it is when it asks sites for their mobile version:
/// `agent`, the engine's own, as a phone's of the same engine would have
/// it.
fn mobile_agent(agent: &str) -> String {
    let platform = match (agent.find('('), agent.find(')')) {
        (Some(from), Some(to)) if from < to => Some((from, to)),
        _ => None,
    };
    let agent = match platform {
        Some((from, to)) => format!(
            "{}(Linux; Android 10; K){}",
            &agent[..from],
            &agent[to + 1..]
        ),
        None => agent.to_string(),
    };
    match agent.contains("Mobile Safari/") {
        true => agent,
        false => agent.replacen(" Safari/", " Mobile Safari/", 1),
    }
}

impl Shell {
    /// Whether the window shows web panels: a normal window does.
    fn shows_web_panels(&self) -> bool {
        !self.session.is_private() && !self.mini.is_on()
    }

    /// Opens the panel `id` beside the page, or puts it away if it is the
    /// one open.
    pub(super) fn toggle_web_panel(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.web_panels.open == Some(id) {
            self.hide_web_panel(cx);
        } else {
            self.show_web_panel(id, cx);
        }
        cx.notify();
    }

    fn show_web_panel(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(panel) = self.browser.read(cx).settings().web_panels.get(id).cloned() else {
            return;
        };
        self.hide_web_panel(cx);
        // One panel at a time beside the page.
        self.put_notes_away(cx);
        self.put_downloads_away();
        let page = match self.web_panels.pages.get_mut(&id) {
            Some(page) => {
                page.hidden_since = None;
                page.page
            }
            None => self.open_panel_page(&panel, cx),
        };
        self.web_panels.open = Some(id);
        self.pages.show_panel(Some(page));
        self.look_for_panel_sleep(cx);
    }

    /// Puts the panel that is open away: its page stays, out of sight.
    pub(super) fn hide_web_panel(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.web_panels.open.take()
            && let Some(page) = self.web_panels.pages.get_mut(&open)
        {
            page.hidden_since = Some(Instant::now());
        }
        self.pages.show_panel(None);
        self.look_for_panel_sleep(cx);
    }

    /// Makes the page of `panel`, out of sight.
    fn open_panel_page(&mut self, panel: &WebPanel, cx: &mut Context<Self>) -> TabId {
        let page = self.browser.read(cx).tab_ids().draw();
        // A mobile panel's page asks for the mobile version from its first
        // load: it starts on nothing, and goes once it said so.
        let (url, then) = match panel.mobile {
            true => (BLANK, Some(panel.url.clone())),
            false => (panel.url.as_str(), None),
        };
        self.pages.open_panel(page, url);
        self.web_panels.pages.insert(
            panel.id,
            PanelPage {
                page,
                mobile: panel.mobile,
                title: panel.name().to_string(),
                url: panel.url.clone(),
                loading: true,
                progress: None,
                can_go_back: false,
                started: false,
                failed: false,
                then,
                arriving: false,
                hidden_since: None,
                listening: false,
            },
        );
        page
    }

    /// Closes the page of the panel `id`: it is made again when the panel
    /// opens.
    fn close_panel_page(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(page) = self.web_panels.pages.remove(&id) {
            self.pages.close_panel(page.page);
        }
        if self.web_panels.open == Some(id) {
            self.web_panels.open = None;
        }
        self.look_for_panel_sleep(cx);
    }

    /// Closes the pages of the panels no longer in the list, as another
    /// window may have left it, and those made for what a panel asks of
    /// sites no longer.
    fn forget_gone_web_panels(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<u64> = {
            let panels = &self.browser.read(cx).settings().web_panels;
            self.web_panels
                .pages
                .iter()
                .filter(|(id, page)| {
                    panels
                        .get(**id)
                        .is_none_or(|panel| panel.mobile != page.mobile)
                })
                .map(|(id, _)| *id)
                .collect()
        };
        for id in gone {
            let open = self.web_panels.open == Some(id);
            self.close_panel_page(id, cx);
            // One that asks otherwise now opens again as it asks.
            if open {
                self.show_web_panel(id, cx);
            }
        }
        if let Some(open) = self.web_panels.open
            && self
                .browser
                .read(cx)
                .settings()
                .web_panels
                .get(open)
                .is_none()
        {
            self.web_panels.open = None;
            self.pages.show_panel(None);
        }
    }

    /// Keeps the site of the page in view as a panel, and opens it.
    pub(super) fn add_web_panel_in_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.in_view_id() else {
            return;
        };
        self.add_web_panel_of(tab, window, cx);
    }

    /// Keeps the site of `tab` as a panel, and opens it.
    pub(super) fn add_web_panel_of(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.shows_web_panels() {
            let said = "Panels aren't available in private windows";
            self.tell_for(Some(tab), said, None, None, NOTICE_TIME, cx);
            return;
        }
        let Some((url, title)) = self
            .session
            .tab(tab)
            .filter(|tab| !tab.is_private())
            .map(|tab| (tab.url().to_string(), tab.title().to_string()))
        else {
            return;
        };
        let mut settings = self.browser.read(cx).settings().clone();
        let Some(id) = settings.web_panels.add(&url, &title) else {
            self.tell_for(
                Some(tab),
                "This page can't be a panel",
                None,
                None,
                NOTICE_TIME,
                cx,
            );
            return;
        };
        self.change_settings(settings, cx);
        if self.web_panels.open != Some(id) {
            self.show_web_panel(id, cx);
        }
        self.settle(window, cx);
    }

    /// Takes in what the page of a panel reports. `false` when `page` is
    /// not a panel's.
    pub(super) fn web_panel_event(
        &mut self,
        page: TabId,
        event: &PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self
            .web_panels
            .pages
            .iter()
            .find(|(_, panel)| panel.page == page)
            .map(|(id, _)| *id)
        else {
            return false;
        };
        let Some(panel) = self.web_panels.pages.get_mut(&id) else {
            return false;
        };
        match event {
            PageEvent::Title(title) => panel.title = title.clone(),
            // What a mobile panel's page starts on is not its own.
            PageEvent::Url(url) if url.as_str() == BLANK => {}
            PageEvent::Url(url) => {
                panel.url = url.clone();
                panel.started = true;
            }
            PageEvent::NewDocument => panel.failed = false,
            PageEvent::Load {
                loading,
                can_go_back,
                ..
            } => {
                panel.loading = *loading;
                panel.can_go_back = *can_go_back;
                if !loading {
                    panel.progress = None;
                }
                // The page is there: it says it is a phone's, then goes.
                if let Some(url) = panel.then.take() {
                    panel.arriving = true;
                    self.ask_for_mobile(page, url, cx);
                } else if panel.arriving && !loading && panel.started {
                    panel.arriving = false;
                    panel.can_go_back = false;
                    let forget = page_calls::call(
                        &self.engine,
                        pages::page_of(page),
                        "Page.resetNavigationHistory",
                        &json!({}),
                    );
                    cx.spawn(async move |_, _| {
                        if let Err(error) = forget.await {
                            log::debug!("a web panel keeps the page it started on: {error}");
                        }
                    })
                    .detach();
                }
            }
            PageEvent::Progress(progress) => panel.progress = Some(*progress),
            PageEvent::LoadFailed { .. } => panel.failed = true,
            PageEvent::Icon(png) => {
                let site = address::site_of(&panel.url).to_string();
                let open: HashSet<&str> = self
                    .session
                    .all_tabs()
                    .map(|tab| address::site_of(tab.url()))
                    .chain([site.as_str()])
                    .collect();
                let (url, png) = (panel.url.clone(), png.clone());
                self.browser.update(cx, |browser, cx| {
                    browser.remember_icon(&url, png, false, open, cx);
                    cx.notify();
                });
            }
            PageEvent::Background(background) => self.pages.remember_background(page, *background),
            // A link meant for a new tab or window opens as a tab of the
            // window: the panel keeps its page.
            PageEvent::OpenRequested { url, background } => {
                self.session.open(url, Placement::End, !background);
                return self.handled_by_panel(window, cx);
            }
            // A link followed with Shift held is peeked at, as from a tab:
            // over the tab in view, beside the panel.
            PageEvent::WindowRequested { url } => {
                match self.session.active_id() {
                    Some(active) => self.peek(active, url),
                    None => {
                        self.session.open(url, Placement::End, true);
                    }
                }
                return self.handled_by_panel(window, cx);
            }
            // A panel has no room to ask the user anything.
            PageEvent::PermissionRequested { request, .. } => self
                .pages
                .answer_permission(*request, PermissionAnswer::NotNow),
            PageEvent::SignInAsked { request, .. } => self.pages.answer_sign_in(*request, None),
            PageEvent::DialogAsked { request, .. } => {
                self.pages.answer_dialog(*request, DialogAnswer::Dismiss)
            }
            PageEvent::KeyPressed(press) => {
                let press = press.clone();
                return self.web_panel_key(id, &press, window, cx);
            }
            PageEvent::Sound(sound) => {
                let sound = *sound;
                self.web_panel_heard(id, sound, cx);
            }
            // Closed by itself, as a script may close its page: it is made
            // again when the panel opens.
            PageEvent::Closed => {
                self.web_panels.pages.remove(&id);
                if self.web_panels.open == Some(id) {
                    self.web_panels.open = None;
                    self.pages.show_panel(None);
                }
            }
            _ => {}
        }
        cx.notify();
        true
    }

    fn handled_by_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.bar = None;
        self.settle(window, cx);
        true
    }

    /// Has the page of a panel say it is a phone's, then go to `url`.
    fn ask_for_mobile(&self, page: TabId, url: String, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        let id = pages::page_of(page);
        cx.spawn(async move |_, _| {
            let agent = page_calls::evaluate(&engine, id, "navigator.userAgent").await;
            match agent.ok().as_ref().and_then(|agent| agent.as_str()) {
                Some(agent) => {
                    let params = json!({
                        "userAgent": mobile_agent(agent),
                        "userAgentMetadata": {
                            "platform": "Android",
                            "platformVersion": "10.0.0",
                            "architecture": "",
                            "model": "K",
                            "mobile": true,
                        },
                    });
                    let set =
                        page_calls::call(&engine, id, "Emulation.setUserAgentOverride", &params);
                    if let Err(error) = set.await {
                        log::warn!("a web panel could not ask for mobile versions: {error}");
                    }
                }
                None => log::warn!("a web panel could not read what it says it is"),
            }
            engine.navigate(id, &url);
        })
        .detach();
    }

    /// A key the page of a panel did not keep: going back and loading
    /// again are the panel's, and the rest is the window's.
    fn web_panel_key(
        &mut self,
        id: u64,
        press: &KeyPress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let contexts = self.key_contexts(true);
        let invocation = self
            .keymap(cx)
            .action_for(&keys::chord_of_press(press), &contexts)
            .cloned();
        let Some(page) = self.web_panels.pages.get(&id).map(|panel| panel.page) else {
            return true;
        };
        match invocation {
            Some(Invocation::Command(Command::Back)) => self.pages.go_back(page),
            Some(Invocation::Command(Command::Forward)) => self.pages.go_forward(page),
            Some(Invocation::Command(Command::Reload)) => self.pages.reload(page, false),
            Some(Invocation::Command(Command::ReloadFresh)) => self.pages.reload(page, true),
            Some(Invocation::Command(Command::Stop)) => self.pages.stop(page),
            Some(invocation) => self.invoke_key(&invocation, window, cx),
            None => {}
        }
        true
    }

    /// Has the window look when the next panel out of sight is due to
    /// sleep, as the settings are now.
    fn look_for_panel_sleep(&mut self, cx: &mut Context<Self>) {
        let after = sleeping::sleep_after(self.browser.read(cx).settings());
        let next = after.and_then(|after| {
            self.web_panels
                .pages
                .values()
                .filter(|page| !page.listening)
                .filter_map(|page| page.hidden_since)
                .min()
                .map(|since| since + after)
        });
        if self.web_panels.look.as_ref().map(|(at, _)| *at) == next {
            return;
        }
        let handle = self.handle;
        self.web_panels.look = next.map(|at| {
            let wait = at.saturating_duration_since(Instant::now());
            let look = cx.spawn(async move |_, cx| {
                cx.background_executor().timer(wait).await;
                let _ = handle.update(cx, |shell, _, cx| shell.look_for_sleeping_panels(cx));
            });
            (at, look)
        });
    }

    /// Asks the pages of the panels out of sight for long enough whether
    /// they play sound: those that play nothing sleep.
    fn look_for_sleeping_panels(&mut self, cx: &mut Context<Self>) {
        self.web_panels.look = None;
        let Some(after) = sleeping::sleep_after(self.browser.read(cx).settings()) else {
            return;
        };
        let now = Instant::now();
        for page in self.web_panels.pages.values_mut() {
            let due = page
                .hidden_since
                .is_some_and(|since| now.saturating_duration_since(since) >= after);
            if due && !page.listening {
                page.listening = true;
                self.engine.listen(pages::page_of(page.page));
            }
        }
        self.look_for_panel_sleep(cx);
    }

    /// What the page of the panel `id` said of its sound: one out of sight
    /// that plays nothing sleeps, and one that plays is counted from now.
    fn web_panel_heard(&mut self, id: u64, sound: Sound, cx: &mut Context<Self>) {
        let Some(page) = self.web_panels.pages.get_mut(&id) else {
            return;
        };
        if !std::mem::take(&mut page.listening) || page.hidden_since.is_none() {
            return;
        }
        match sound {
            Sound::Silent => {
                log::debug!("the web panel {id} sleeps");
                self.close_panel_page(id, cx);
            }
            Sound::Playing | Sound::Unknown => {
                page.hidden_since = Some(Instant::now());
                self.look_for_panel_sleep(cx);
            }
        }
    }

    /// Opens the menu of the panel `id`, at `at` in the window. It settles
    /// the shell, which leaves the pages the pointer no more: the menu lies
    /// over the panel's page, which would otherwise take its clicks.
    fn open_web_panel_menu(
        &mut self,
        id: u64,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let panels = &self.browser.read(cx).settings().web_panels;
        let Some(panel) = panels.get(id) else {
            return;
        };
        let (first, last) = panels.ends(id);
        let mobile = match panel.mobile {
            true => Item::new("Use desktop version", Action::PanelMobile(false)),
            false => Item::new("Use mobile version", Action::PanelMobile(true)),
        };
        self.menu = Some(Menu {
            about: About::WebPanel(id),
            at,
            groups: vec![
                vec![
                    Item::new("Move up", Action::ShiftPanel { earlier: true }).enabled(!first),
                    Item::new("Move down", Action::ShiftPanel { earlier: false }).enabled(!last),
                ],
                vec![mobile],
                vec![Item::new("Remove panel", Action::RemovePanel)],
            ],
            highlighted: None,
            sub: None,
        });
        self.settle(window, cx);
    }

    /// Whether the menu about the panel `id` has nothing left to be about.
    pub(super) fn web_panel_gone(&self, id: u64, cx: &Context<Self>) -> bool {
        self.browser
            .read(cx)
            .settings()
            .web_panels
            .get(id)
            .is_none()
    }

    /// Takes an action of the menu of the panel `id`.
    pub(super) fn take_on_web_panel(
        &mut self,
        id: u64,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.browser.read(cx).settings().clone();
        match action {
            Action::ShiftPanel { earlier } => settings.web_panels.shift(id, earlier),
            Action::PanelMobile(mobile) => settings.web_panels.set_mobile(id, mobile),
            Action::RemovePanel => {
                settings.web_panels.remove(id);
            }
            _ => return,
        }
        self.change_settings(settings, cx);
        // Its page goes, or is made again as it now asks.
        self.forget_gone_web_panels(cx);
        self.settle(window, cx);
    }

    /// The column of the panel open beside the page, its edge on its left.
    /// `None` with no panel open, or none `drawn`: the window has no room
    /// for one while a page has the whole of it.
    pub(super) fn web_panel_column(
        &mut self,
        drawn: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.forget_gone_web_panels(cx);
        let open = self
            .web_panels
            .open
            .filter(|_| drawn && self.shows_web_panels());
        let Some((id, page)) = open.and_then(|id| Some((id, self.web_panels.pages.get(&id)?)))
        else {
            self.pages.set_area(PANEL_PLACE, None, 1.);
            return None;
        };
        // The edge was let go: the width it was dragged to is kept, for
        // every window.
        let resizing = cx.has_active_drag() && self.web_panels.dragged.is_some();
        if !resizing && let Some(width) = self.web_panels.dragged.take() {
            let mut settings = self.browser.read(cx).settings().clone();
            settings.web_panels.set_width(Some(width));
            cx.defer_in(window, move |shell, _, cx| {
                shell.change_settings(settings, cx)
            });
        }
        let width = self
            .web_panels
            .dragged
            .unwrap_or_else(|| self.browser.read(cx).settings().web_panels.width());
        let colors = cx.theme().colors();
        let shell = cx.weak_entity();
        let tab = page.page;

        let icon = self
            .browser
            .read(cx)
            .icons()
            .get(address::site_of(&page.url))
            .cloned();
        let run = |action: fn(&mut Shell, TabId, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| {
                let _ = shell.update(cx, |shell, cx| {
                    action(shell, tab, cx);
                    cx.notify();
                });
            }
        };
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(HEAD))
            .pl(px(INSET))
            .bg(crate::material::canvas(cx))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(TOOL))
                    .child(site_icons::mark(icon, SITE_ICON, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(page.title.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(navigation::GAP))
                    .child(
                        tool("web-panel-back", IconName::ArrowLeft)
                            .tooltip("Back", None::<SharedString>)
                            .disabled(!page.can_go_back)
                            .on_click(run(|shell, tab, _| shell.pages.go_back(tab))),
                    )
                    .child(
                        tool("web-panel-reload", IconName::ArrowClockwise)
                            .tooltip("Reload", None::<SharedString>)
                            .on_click(run(|shell, tab, _| shell.pages.reload(tab, false))),
                    )
                    .child(
                        tool("web-panel-open", IconName::ArrowSquareOut)
                            .tooltip("Open in new tab", None::<SharedString>)
                            .on_click({
                                let shell = shell.clone();
                                move |_, window, cx| {
                                    let _ = shell.update(cx, |shell, cx| {
                                        shell.open_web_panel_in_tab(window, cx)
                                    });
                                }
                            }),
                    )
                    .child(
                        tool("web-panel-close", IconName::X)
                            .tooltip("Close panel", None::<SharedString>)
                            .on_click(run(|shell, _, cx| shell.hide_web_panel(cx))),
                    ),
            );
        let on_area: AreaHandler = {
            let shell = shell.clone();
            Rc::new(move |bounds, window, cx| {
                let scale = window.scale_factor();
                let _ = shell.update(cx, |shell, _| {
                    shell.pages.set_area(PANEL_PLACE, Some(bounds), scale)
                });
            })
        };
        let content = match page.failed {
            true => Content::Message {
                tab,
                message: div()
                    .text_size(px(tokens::TEXT_SM))
                    .text_color(colors.ink_2)
                    .child("This page didn't load.")
                    .into_any_element(),
                notice: None,
            },
            false => Content::Page {
                tab,
                view: self.pages.view(tab),
                inert: self.pages.is_inert(),
                pending: !page.started,
                progress: page.loading.then_some(page.progress.unwrap_or(0.)),
                notice: None,
                floating: None,
                asking: None,
                waited: None,
            },
        };
        let body = PageArea::new(content, on_area);
        let edge = self.web_panel_edge(resizing, window, cx);
        // Short of room, it narrows: the page keeps its own (see the page
        // row in the shell).
        Some(
            div()
                .flex()
                .flex_shrink(1.)
                .min_w_0()
                .h_full()
                .when(resizing, |column| column.cursor_col_resize())
                // The edge follows the pointer, wherever it goes while it is
                // dragged.
                .on_drag_move::<PanelEdge>(cx.listener(
                    move |shell, event: &DragMoveEvent<PanelEdge>, _, cx| {
                        let reach = event.bounds.right() - event.event.position.x;
                        let width = (f32::from(reach) - EDGE / 2.).clamp(LEAST_WIDTH, MOST_WIDTH);
                        shell.web_panels.dragged = Some(width);
                        cx.notify();
                    },
                ))
                .child(edge)
                .child(
                    div()
                        .id(("web-panel", id))
                        .flex()
                        .flex_col()
                        .flex_shrink(1.)
                        .min_w_0()
                        .overflow_hidden()
                        .w(px(width))
                        .h_full()
                        .child(head)
                        .child(div().flex().flex_1().min_h_0().child(body)),
                )
                .into_any_element(),
        )
    }

    /// The band at the column's left that is dragged to resize it: twice
    /// pressed, the column is as wide as it first was.
    fn web_panel_edge(
        &self,
        resizing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (hovered, on_hover) =
            motion::hover_after("web-panel-edge", fndn::SplitterHandle::REST, window, cx);
        let grip = fndn::SplitterHandle::upright(hovered, resizing);
        div()
            .id("web-panel-edge")
            .flex_none()
            .w(px(EDGE))
            .h_full()
            .relative()
            .bg(crate::material::canvas(cx))
            .cursor_col_resize()
            .on_hover(on_hover)
            .child(grip)
            .on_drag(PanelEdge, |_, _, _, cx| cx.new(|_| Empty))
            .on_click(cx.listener(|shell, event: &gpui::ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    let mut settings = shell.browser.read(cx).settings().clone();
                    settings.web_panels.set_width(None);
                    shell.change_settings(settings, cx);
                }
            }))
            .into_any_element()
    }

    /// Opens where the panel that is open is at as a tab of the window.
    fn open_web_panel_in_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self
            .web_panels
            .open
            .and_then(|id| self.web_panels.pages.get(&id))
            .map(|page| page.url.clone());
        if let Some(url) = url {
            self.session.open(url, Placement::End, true);
            self.bar = None;
            self.settle(window, cx);
        }
    }

    /// The strip of the panels' icons, on the right of the page: the
    /// notes', one to open each panel, and one that adds the site in view.
    /// `None` with neither panels nor notes to show.
    /// `ends_window` when it is the last thing of the window on its right:
    /// it then holds the gutter after it.
    pub(super) fn web_panel_strip(
        &mut self,
        ends_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let strip = self.strip_of_panels(ends_window, window, cx);
        // `F6` goes to it while it is there.
        self.strip_drawn = strip.is_some();
        strip
    }

    fn strip_of_panels(
        &mut self,
        ends_window: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let with_panels =
            !self.browser.read(cx).settings().web_panels.is_empty() && self.shows_web_panels();
        let notes = self.notes_tile(with_panels, window, cx);
        if !with_panels {
            return notes
                .map(|notes| self.panel_strip(Some(notes), Vec::new(), None, ends_window, cx));
        }
        let shared = self.browser.read(cx);
        let panels = &shared.settings().web_panels;
        let colors = cx.theme().colors();
        let shell = cx.weak_entity();
        let under_menu = self.menu.is_some();
        let icons = shared.icons();
        let marks: Vec<_> = panels
            .iter()
            .map(|panel| {
                (
                    panel.id,
                    panel.name().to_string(),
                    site_icons::mark(icons.get(panel.site()).cloned(), SITE_ICON, cx),
                )
            })
            .collect();
        let tiles: Vec<AnyElement> = marks
            .into_iter()
            .map(|(id, name, icon)| {
                let open = self.web_panels.open == Some(id);
                // From the keyboard, Tab reaches it in the strip, and Enter
                // or Space open or close its panel.
                let key = gpui::ElementId::from(("web-panel-tile", id as usize));
                let tile = fndn::focus::control(
                    div().id(key.clone()),
                    &key,
                    tokens::RADIUS_CONTROL,
                    window,
                    cx,
                )
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(TOOL))
                .rounded(px(tokens::RADIUS_CONTROL))
                .cursor_pointer()
                .when(open, |tile| tile.bg(colors.hover_2))
                .when(!open, |tile| tile.hover(|tile| tile.bg(colors.inset)))
                .child(icon)
                .when(!under_menu, |tile| {
                    tile.tooltip(move |_, cx| Tooltip::build(name.clone(), None, cx))
                })
                .on_click({
                    let shell = shell.clone();
                    move |_, _, cx| {
                        let _ = shell.update(cx, |shell, cx| shell.toggle_web_panel(id, cx));
                    }
                });
                let shell = shell.clone();
                context_menu::asking(tile, under_menu, move |at, window, cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.open_web_panel_menu(id, at, window, cx)
                    });
                })
                .into_any_element()
            })
            .collect();
        let addable = self.session.in_view().is_some_and(|tab| {
            !tab.is_private() && browser_core::web_panels::can_be_panel(tab.url())
        });
        let add = tool("web-panel-add", IconName::Plus)
            .tooltip(Command::AddWebPanel.label(), None::<SharedString>)
            .disabled(!addable)
            .on_click(move |_, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.run(Command::AddWebPanel, window, cx));
            });
        Some(self.panel_strip(notes, tiles, Some(add.into_any_element()), ends_window, cx))
    }

    /// The strip itself: the notes' button, then the panels', then the one
    /// that adds a panel.
    ///
    /// The focus ring of a button reaches past it, and what is drawn after
    /// the strip with a fill of its own (the gutter at the window's edge, a
    /// sidebar on the right) would cover it: the strip holds that room
    /// itself, under its buttons. At the window's edge it is the gutter,
    /// which the window then leaves out; beside a sidebar, the ring's own
    /// room, inside the strip's width.
    fn panel_strip(
        &self,
        notes: Option<AnyElement>,
        tiles: Vec<AnyElement>,
        add: Option<AnyElement>,
        ends_window: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (width, after) = if ends_window {
            (STRIP + GUTTER, GUTTER)
        } else {
            (STRIP, fndn::focus::RING_REACH)
        };
        div()
            .track_focus(&self.strip_focus)
            .flex()
            .flex_col()
            .flex_none()
            .items_end()
            .gap(px(INSET))
            .w(px(width))
            .pr(px(after))
            .h_full()
            .bg(crate::material::canvas(cx))
            .children(notes)
            .children(tiles)
            .children(add)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mobile_panel_says_it_is_a_phone_of_the_same_engine() {
        let desktop = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                       (KHTML, like Gecko) Chrome/142.0.0.0 Safari/537.36";
        assert_eq!(
            mobile_agent(desktop),
            "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/142.0.0.0 Mobile Safari/537.36"
        );
        // Said twice, it says the same.
        assert_eq!(mobile_agent(&mobile_agent(desktop)), mobile_agent(desktop));
    }
}
