//! A mini window: a small window on one page, for a link another program
//! handed over, as Arc's Little Arc has it. It is a shell like the others,
//! whose session holds that one tab and is kept nowhere.
//!
//! Its bar names the page and has two things to do with it: open it in
//! the window in front, as a tab of the space shown there, or close the window
//! (Escape does, when the page makes nothing of it). Opened in that
//! window, the page goes as it is where pages can move from one window to
//! another; elsewhere its address is opened there.
//!
//! What a mini window has no room for goes to the window in front: a link the
//! page opens in a new tab, and the commands about tabs and about the
//! browser's own pages.

use super::{Closing, GUTTER, Shell, installed_app::AppWindow};
use crate::{
    browser::{self, WindowKind},
    pages::Released,
    tab_face::{SITE_ICON, TOOL, TabFace},
    window_controls::{self, window_controls},
};
use browser_core::{BuiltIn, Command, Placement, Tab, TabId, address};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Shape, tokens};
use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::time::Duration;

/// How tall the bar of a mini window is: the one row of the layouts that
/// have one, room for a button of the working size.
const BAR: f32 = 40.;
/// How long a mini window whose page went to the window in front stays, empty,
/// before it closes: the engine moves the page out of it first. Closed
/// sooner, the page would go with it.
const LEAVING: Duration = Duration::from_millis(300);

/// What a window keeps of being a mini window.
#[derive(Default)]
pub(super) struct Mini {
    on: bool,
    /// The installed app the window is of, when it is an app's.
    app: Option<AppWindow>,
    /// The tab the window is on: any other is the window in front's.
    tab: Option<TabId>,
    /// Its page went to the window in front: it closes, and nothing else of it
    /// is done.
    leaving: bool,
}

impl Mini {
    pub(super) fn new(kind: WindowKind, app: Option<AppWindow>) -> Self {
        Self {
            on: matches!(kind, WindowKind::Mini | WindowKind::App(_)),
            app,
            ..Self::default()
        }
    }

    pub(super) fn is_on(&self) -> bool {
        self.on
    }

    /// The installed app the window is of.
    pub(super) fn app(&self) -> Option<&AppWindow> {
        self.app.as_ref()
    }

    /// Whether the window is to close once its tab is gone: a mini window
    /// whose page did not go to the window in front.
    pub(super) fn closes_without_tab(&self) -> bool {
        self.on && !self.leaving
    }
}

/// What a mini window does with a command it is asked to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    /// Runs it, about its page, as any window does.
    Here,
    /// Has the window in front run it, and come forward: it is about tabs, or
    /// about the browser's own pages.
    Front,
    /// Nothing: it is about the tab as one of a list, which the window has
    /// none of.
    Nothing,
    /// Closes the window.
    Close,
    /// Opens its page in the window in front.
    OpenInSpace,
}

/// What a mini window does with `command`, with a peek over its page or
/// not.
fn fate(command: Command, peeking: bool, app: bool) -> Fate {
    match command {
        // An app's window has no address to edit, and is the app's own.
        // Nor anything but its page to give the keys to.
        Command::EditAddress
        | Command::InstallSiteAsApp
        | Command::FocusNextArea
        | Command::FocusPreviousArea
            if app =>
        {
            Fate::Nothing
        }| Command::InstallSiteAsApp if app => Fate::Nothing,
        // With a peek open, closing and keeping are the peek's.
        Command::CloseTab | Command::ClosePeek | Command::KeepPeek if peeking => Fate::Here,
        Command::CloseTab => Fate::Close,
        // Escape closes what is over the page first, then the window.
        Command::ClosePeek => Fate::Here,
        // As a peek is kept as a tab, so is the page of a mini window.
        Command::KeepPeek | Command::OpenInSpace => Fate::OpenInSpace,
        Command::Back
        | Command::Forward
        | Command::Reload
        | Command::ReloadFresh
        | Command::Stop
        | Command::ZoomIn
        | Command::ZoomOut
        | Command::ResetZoom
        | Command::OpenDevTools
        | Command::CopyAddress
        | Command::Print
        | Command::FindInPage
        | Command::FindNext
        | Command::FindPrevious
        | Command::ShowBlocking
        | Command::ToggleBlocking
        | Command::GoToPrompt
        | Command::ToggleFullScreen
        | Command::EditAddress
        // A mini window has its page and its bar: the keys go from one
        // to the other.
        | Command::FocusNextArea
        | Command::FocusPreviousArea
        | Command::ShowCommands
        | Command::PictureInPicture
        | Command::ToggleMuted
        | Command::FillPassword
        | Command::ReaderView
        | Command::RestyleSite
        | Command::ForgetSite
        | Command::CapturePage
        | Command::ShareQrCode
        | Command::NewWindow
        | Command::NewPrivateWindow
        | Command::NewMiniWindow
        | Command::RestartInSafeMode
        | Command::Quit
        | Command::InstallSiteAsApp
        | Command::KeepSiteAwake
        | Command::SummarizePeek
        // What is added goes in a new note: the window shows no notes.
        | Command::AddPageToNotes
        | Command::ExportNotes => Fate::Here,
        Command::DuplicateTab
        | Command::TogglePinned
        // Its page is no tab of a list to group.
        | Command::GroupTab
        | Command::ToggleFavorite
        | Command::PutTabToSleep
        | Command::MoveTabEarlier
        | Command::MoveTabLater
        | Command::SplitView
        | Command::UnsplitView
        | Command::ToggleSidebar
        | Command::FocusSidebar
        | Command::ViewSource
        | Command::AddWebPanel
        | Command::RenameTab
        // The site settings and translating drop from the address field,
        // which it has not.
        | Command::ShowSiteSettings
        | Command::TranslatePage
        | Command::NextTab
        | Command::PreviousTab
        | Command::RecentTab
        | Command::RecentTabBack
        | Command::SelectTab(_)
        | Command::SelectLastTab => Fate::Nothing,
        Command::NewTab
        | Command::NewPrivateTab
        | Command::ReopenClosedTab
        | Command::OpenSettings
        | Command::ShowHistory
        | Command::ShowArchive
        | Command::ShowDownloads
        | Command::ShowAllDownloads
        | Command::ShowPasswords
        | Command::ShowAutofill
        | Command::ShowMods
        | Command::AddMod
        | Command::ShowPrivacyReport
        | Command::ToggleChat
        | Command::NextSpace
        | Command::PreviousSpace
        | Command::NewSpace
        | Command::RenameSpace
        | Command::DeleteSpace
        | Command::NewFolder
        | Command::NewLiveFolder
        | Command::ImportFromBrowser
        | Command::ClearBrowsingData
        | Command::ShowApps
        | Command::ShowWelcome
        | Command::ShowWhatsNew
        // A mini window has no space of its own to save or open into.
        | Command::SaveSession
        | Command::OpenSession
        | Command::ShowSessions
        | Command::ToggleNotes
        | Command::NewNote => Fate::Front,
    }
}

impl Shell {
    /// Whether `command`, asked of a mini window, is taken care of here:
    /// sent to the window in front, dropped, or about the window itself. What
    /// is left is run as in any window.
    pub(super) fn mini_runs(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.mini.on {
            return false;
        }
        let app = self.mini.app.is_some();
        match fate(command, self.peek_in_view().is_some(), app) {
            Fate::Here => false,
            Fate::Nothing => true,
            Fate::Front => {
                self.bar = None;
                let browser = self.browser.clone();
                cx.defer(move |cx| browser::run_in_front_window(&browser, command, cx));
                self.settle(window, cx);
                true
            }
            Fate::Close => {
                self.close_mini(window, cx);
                true
            }
            // An app's window stays: its page opens in the browser too.
            Fate::OpenInSpace if app => {
                self.open_app_page_in_browser(cx);
                self.settle(window, cx);
                true
            }
            Fate::OpenInSpace => {
                self.open_in_space(window, cx);
                true
            }
        }
    }

    /// Escape with nothing left over the page of a mini window: it closes.
    pub(super) fn mini_escaped(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.mini.on || self.mini.app.is_some() {
            return false;
        }
        self.close_mini(window, cx);
        true
    }

    /// Closes the mini window, its page asked first as when any window
    /// closes.
    fn close_mini(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.mini.leaving {
            return;
        }
        if self.close_asked(window, cx) == Closing::Closed {
            window.remove_window();
        }
    }

    /// The tab a mini window is on.
    fn mini_tab(&self) -> Option<TabId> {
        self.mini
            .tab
            .filter(|tab| self.session.tab(*tab).is_some())
            .or_else(|| self.session.tabs().first().map(Tab::id))
    }

    /// Opens `url` in a mini window: in the tab it is on while that one
    /// went nowhere yet, as it did not when it opened.
    pub(super) fn mini_open(&mut self, url: String) {
        // An app's window goes there in its one tab.
        if self.mini.app.is_some()
            && let Some(tab) = self.mini_tab()
        {
            return self.session.navigate(tab, url);
        }
        let blank = self
            .mini_tab()
            .filter(|tab| self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::NewTab));
        match blank {
            Some(tab) => self.session.navigate(tab, url),
            None => {
                let tab = self.session.open(url, Placement::End, true);
                self.mini.tab = Some(tab);
            }
        }
    }

    /// Keeps a mini window on its one tab: any other the page or a command
    /// opened goes to the window in front, before a page is made for it here.
    pub(super) fn mini_keeps_one_tab(&mut self, cx: &mut Context<Self>) {
        if !self.mini.on || self.mini.leaving {
            return;
        }
        let own = self.mini_tab();
        self.mini.tab = own;
        let others: Vec<TabId> = self
            .session
            .tabs()
            .iter()
            .map(Tab::id)
            .filter(|tab| Some(*tab) != own)
            .collect();
        if others.is_empty() {
            return;
        }
        let mut urls: Vec<String> = others
            .into_iter()
            .filter_map(|tab| self.session.take_out(tab))
            .filter(|tab| tab.built_in().is_none())
            .map(|tab| tab.url().to_string())
            .collect();
        // What an app's page opens within its scope opens in another window
        // of the app.
        if let Some(app) = &self.mini.app {
            let (own, others): (Vec<String>, Vec<String>) =
                urls.into_iter().partition(|url| app.holds(url));
            urls = others;
            let (browser, id) = (self.browser.clone(), app.id);
            for url in own {
                let browser = browser.clone();
                cx.defer(move |cx| {
                    browser::open_window(&browser, WindowKind::App(id), vec![url], cx)
                });
            }
        }
        if let Some(own) = own {
            self.session.activate(own);
        }
        if !urls.is_empty() {
            let browser = self.browser.clone();
            cx.defer(move |cx| browser::open_in_front_window(&browser, urls, cx));
        }
    }

    /// Opens the page of a mini window in the window in front, as a tab of the
    /// space shown there, and closes the mini window. Where the engine can
    /// move it, the page goes as it is, with its history and what was
    /// typed in it; elsewhere, and for a page that has shown nothing yet,
    /// its address opens there.
    fn open_in_space(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.mini.on || self.mini.leaving {
            return;
        }
        let Some(id) = self.mini_tab() else {
            return;
        };
        let Some(main) = self.browser.read(cx).front_window() else {
            // No normal window to go to: one opens on the address.
            let urls = self
                .session
                .tab(id)
                .filter(|tab| tab.built_in().is_none())
                .map(|tab| vec![tab.url().to_string()])
                .unwrap_or_default();
            let browser = self.browser.clone();
            cx.defer(move |cx| browser::open_in_front_window(&browser, urls, cx));
            return self.close_mini(window, cx);
        };
        let moves = self.engine.pages_move() && self.pages.has_started(id);
        let Some(tab) = self.session.take_out(id) else {
            return;
        };
        let released = if moves { self.pages.release(id) } else { None };
        // What its page downloads goes with it, and is no longer this
        // window's to stop as it closes.
        self.downloading.retain(|_, tab| *tab != id);
        self.mini.leaving = true;
        // Its page closes here if it does not go: before the window in front
        // makes it again.
        self.settle(window, cx);
        cx.defer(move |cx| {
            let _ = main.update(cx, |shell, window, cx| {
                shell.take_tab(tab, released, window, cx)
            });
        });
        let this = self.handle;
        cx.spawn(async move |_, cx| {
            cx.background_executor().timer(LEAVING).await;
            let _ = this.update(cx, |shell, window, cx| {
                shell.closing(window, cx);
                window.remove_window();
            });
        })
        .detach();
    }

    /// Takes in the tab of a mini window, as the active tab of the space
    /// shown, with its page when the mini window let go of it, and comes
    /// forward.
    pub fn take_tab(
        &mut self,
        tab: Tab,
        released: Option<Released>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(released) = released {
            self.pages.adopt(tab.id(), released);
        }
        self.session.take_in(tab);
        self.bar = None;
        window.activate_window();
        self.settle(window, cx);
    }

    /// Whether a space of this window claims the site of `url`: a link of
    /// it another program hands over goes there.
    pub fn claims(&self, url: &str) -> bool {
        self.session.claimant(url).is_some()
    }

    /// The name of the space shown.
    pub fn shown_space_name(&self) -> &str {
        self.session.shown_space().name()
    }

    /// The space shown.
    pub fn shown_space_id(&self) -> browser_core::SpaceId {
        self.session.shown_space_id()
    }

    /// What a mini window shows: its bar, and the page under it.
    pub(super) fn mini_layout(
        &mut self,
        page: AnyElement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let canvas = crate::material::canvas(cx);
        let gutter = || div().flex_none().w(px(GUTTER)).h_full().bg(canvas);
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(match &self.mini.app {
                Some(app) => self.app_bar(app, window, cx),
                None => self.mini_bar(window, cx),
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(gutter())
                    .child(page)
                    .child(gutter()),
            )
            .child(div().flex_none().h(px(GUTTER)).bg(canvas))
            .into_any_element()
    }

    /// The bar of a mini window: the page's icon, title and site, which
    /// move the window as a title bar does, the button that opens the page
    /// in the window in front, and the window's own buttons.
    fn mini_bar(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let shared = self.browser.read(cx);
        let in_view = self.session.active();
        let face = in_view.map(|tab| TabFace::of(tab, None, shared.icons()));
        let site = in_view
            .filter(|tab| tab.built_in().is_none())
            .map(|tab| address::site_of(tab.url()).to_string());
        let space = browser::front_space_name(&self.browser, cx);
        let label = match &space {
            Some(space) => format!("Open in {space}"),
            None => "Open as tab".to_string(),
        };
        let shell = cx.weak_entity();
        let open = Button::new("mini-open-in-space")
            .label(label)
            .icon(IconName::ArrowsOutSimple)
            .variant(ButtonVariant::Secondary)
            .size(ButtonSize::Sm)
            .shape(Shape::Rounded)
            .disabled(site.is_none())
            .on_click(move |_, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.run(Command::OpenInSpace, window, cx));
            });
        let leading = window_controls::leading_room(window);
        let about = window_controls::handle()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .pl(px(tokens::SPACE_3.max(leading)))
            .children(face.map(|face| {
                div()
                    .flex_none()
                    .size(px(SITE_ICON))
                    .child(face.icon(SITE_ICON, window, cx))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .children(in_view.map(|tab| tab.title().to_string())),
            )
            .children(site.map(|site| {
                div()
                    .flex_none()
                    .max_w(px(220.))
                    .truncate()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(site)
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(BAR))
            .bg(crate::material::canvas(cx))
            .child(about)
            .child(
                div()
                    .flex_none()
                    .h(px(TOOL))
                    .ml(px(tokens::SPACE_3))
                    .mr(px(tokens::SPACE_2))
                    .child(open),
            )
            .child(window_controls(window, cx))
            .when(cfg!(target_os = "macos"), |bar| bar.pr(px(tokens::SPACE_2)))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_and_keeping_are_the_peek_s_while_there_is_one() {
        assert_eq!(fate(Command::CloseTab, true, false), Fate::Here);
        assert_eq!(fate(Command::KeepPeek, true, false), Fate::Here);
        assert_eq!(fate(Command::CloseTab, false, false), Fate::Close);
        assert_eq!(fate(Command::KeepPeek, false, false), Fate::OpenInSpace);
        assert_eq!(fate(Command::OpenInSpace, true, false), Fate::OpenInSpace);
    }

    #[test]
    fn what_is_about_the_page_is_run_here_and_what_is_about_tabs_is_not() {
        assert_eq!(fate(Command::Back, false, false), Fate::Here);
        assert_eq!(fate(Command::FindInPage, false, false), Fate::Here);
        assert_eq!(fate(Command::NextTab, false, false), Fate::Nothing);
        assert_eq!(fate(Command::SplitView, false, false), Fate::Nothing);
        assert_eq!(fate(Command::NewTab, false, false), Fate::Front);
        assert_eq!(fate(Command::OpenSettings, false, false), Fate::Front);
    }

    #[test]
    fn an_app_s_window_keeps_to_its_page() {
        assert_eq!(fate(Command::EditAddress, false, true), Fate::Nothing);
        assert_eq!(fate(Command::EditAddress, false, false), Fate::Here);
        assert_eq!(fate(Command::InstallSiteAsApp, false, true), Fate::Nothing);
        assert_eq!(fate(Command::InstallSiteAsApp, false, false), Fate::Here);
        assert_eq!(fate(Command::ShowApps, false, true), Fate::Front);
        assert_eq!(fate(Command::Back, false, true), Fate::Here);
    }
}
