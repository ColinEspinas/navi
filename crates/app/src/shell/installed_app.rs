//! Installed apps, as a window shows them: the card that installs the site
//! of a tab as an app, the window of an app with its own bar, and the
//! question asked before an app is uninstalled.
//!
//! The card asks the page for its web app manifest and its icons (see
//! [`crate::web_app_install`]): the name it offers is the manifest's, or
//! the page's title, and the icon is drawn from the best of the icons the
//! page reads. Installed, the app opens in a window of its own, on the
//! address the manifest starts at.
//!
//! An app's window is a mini window of a kind (see [`super::mini`]): one
//! tab, no sidebar, and its own bar, with the app's icon and the page's
//! title, the buttons that move through the page's history, and a menu.
//! Links the user follows out of the app's site open in the browser; those
//! the page opens in a new window open in another window of the app when
//! they are within its scope, and in the browser when they are not.

use super::{About, Menu, Shell};
use crate::{
    browser,
    context_menu::{Action, Item},
    navigation::NavButtons,
    page_calls, pages,
    tab_face::{SITE_ICON, TOOL, tool},
    web_app_install::{self, Drawn, Gathered},
    window_controls::{self, window_controls},
};
use browser_core::{
    Placement, Session, StorageId, TabId, TabIds, address,
    web_apps::{self, AppId, InstalledApp, Manifest},
};
use engine::{Engine, PageId};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Checkbox, Dialog, Field,
    IconName, InputGroup, Shape, TextField, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, Focusable as _, FontWeight,
    Image, ImageFormat, IntoElement, ObjectFit, ParentElement as _, SharedString, Styled as _,
    StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px,
};
use std::{rc::Rc, sync::Arc, time::Duration};

/// How long the page has to tell its manifest and draw its icon: past it,
/// the app is installed with what is known.
const ASKING: Duration = Duration::from_secs(8);
/// How large the icon is shown in the card.
const PREVIEW: f32 = 64.;
/// How tall the bar of an app's window is: as a mini window's.
const BAR: f32 = 40.;

/// The card that installs an app, and the question before one is
/// uninstalled.
#[derive(Default)]
pub(super) struct Installing {
    /// The card is up. It stays drawn as it fades.
    open: bool,
    card: Option<Card>,
    /// The app the user is asked about uninstalling.
    uninstalling: Option<AppId>,
}

/// What the card installs.
struct Card {
    /// The tab whose site it is.
    tab: TabId,
    url: String,
    name: Entity<TextField>,
    /// The name the field was given, while the user changed nothing of it.
    offered_name: String,
    manifest: Option<Manifest>,
    /// The icon as drawn, and as shown.
    drawn: Option<Drawn>,
    icon: Option<Arc<Image>>,
    /// Its own cookies and site data, apart from the browser's.
    separate: bool,
    /// The page is being asked for its manifest and its icon.
    asking: bool,
}

impl Installing {
    pub(super) fn is_open(&self) -> bool {
        self.open || self.uninstalling.is_some()
    }

    /// The dialogs take the keys themselves as they open.
    pub(super) fn take_keys(&self, _window: &mut Window, _cx: &mut App) {}

    pub(super) fn ask_to_uninstall(&mut self, id: AppId) {
        self.uninstalling = Some(id);
    }
}

/// What a window keeps of being an app's.
pub(super) struct AppWindow {
    pub(super) id: AppId,
    pub(super) name: String,
    icon: Option<Arc<Image>>,
    /// The page its links are handed out of, and the engine that hands
    /// them: the window lets go of it as it closes.
    engine: Rc<Engine>,
    page: Option<PageId>,
    app: InstalledApp,
}

impl AppWindow {
    /// Whether `url` is within the app's scope.
    pub(super) fn holds(&self, url: &str) -> bool {
        self.app.holds(url)
    }
}

impl Drop for AppWindow {
    fn drop(&mut self) {
        if let Some(page) = self.page {
            self.engine.hand_out_links(page, None);
        }
    }
}

/// The session of an app's window: one tab, on where the app starts, in
/// a space that keeps what sites store where the app keeps it. Links the
/// user follows out of the app's site from its page go to the browser.
pub(super) fn app_session(
    app: Option<&InstalledApp>,
    icon: Option<Arc<Image>>,
    ids: TabIds,
    engine: &Rc<Engine>,
) -> (Session, Option<AppWindow>) {
    let mut session = Session::drawing_from(ids);
    let Some(app) = app else {
        session.open(browser_core::BuiltIn::NewTab.url(), Placement::End, true);
        return (session, None);
    };
    let space = session.shown_space_id();
    session.set_storage(space, app.storage);
    let tab = session.open(app.start_url.clone(), Placement::End, true);
    let page = pages::page_of(tab);
    let kept = app.clone();
    engine.hand_out_links(page, Some(Rc::new(move |url: &str| kept.hands_out(url))));
    let window = AppWindow {
        id: app.id,
        name: app.name.clone(),
        icon,
        engine: engine.clone(),
        page: Some(page),
        app: app.clone(),
    };
    (session, Some(window))
}

/// Why the site of a tab at `url` cannot be installed, if it cannot.
fn cannot_install(url: &str, private: bool) -> Option<&'static str> {
    if private {
        Some("Private tabs can't be installed")
    } else if !web_apps::can_be_app(url) {
        Some("Only websites can be installed")
    } else {
        None
    }
}

impl Shell {
    /// Opens the card that installs the site of `tab` as an app, and asks
    /// its page for its manifest and its icon.
    pub(super) fn offer_install(
        &mut self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(found) = self.session.tab(tab) else {
            return;
        };
        let url = found.url().to_string();
        if let Some(why) = cannot_install(&url, found.is_private()) {
            self.tell(tab, why, cx);
            return self.settle(window, cx);
        }
        self.bar = None;
        self.menu = None;
        let title = found.title().to_string();
        let offered_name = web_apps::name_for(None, &title, &url);
        let name = cx.new(|cx| {
            let mut field = TextField::new(window, cx);
            field.set_text(offered_name.clone(), cx);
            field.select_all(cx);
            field
        });
        // Until the page answers, the icon the browser has of the site.
        let favicon = self
            .browser
            .read(cx)
            .icons()
            .get(address::site_of(&url))
            .cloned();
        let has_page = self.pages.has_started(tab);
        self.installing.card = Some(Card {
            tab,
            url: url.clone(),
            name,
            offered_name,
            manifest: Manifest::of_page(&url),
            drawn: favicon
                .as_ref()
                .and_then(|icon| Drawn::of_png(icon.bytes.clone())),
            icon: favicon.clone(),
            separate: false,
            asking: has_page,
        });
        self.installing.open = true;
        if has_page {
            self.ask_page_for_app(tab, url, title, favicon, window, cx);
        }
        self.settle(window, cx);
    }

    /// Asks the page of `tab` for its manifest, then for its icon drawn at
    /// the sizes kept: the card fills in as they come.
    fn ask_page_for_app(
        &mut self,
        tab: TabId,
        url: String,
        title: String,
        favicon: Option<Arc<Image>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let engine = self.engine.clone();
        let page = pages::page_of(tab);
        let timer = cx.background_executor().clone();
        cx.spawn_in(window, async move |shell, cx| {
            let told = within(
                &timer,
                page_calls::evaluate(&engine, page, web_app_install::GATHER),
            )
            .await
            .unwrap_or_default();
            let gathered = web_app_install::gathered(told, &url);
            let name = web_apps::name_for(
                gathered
                    .manifest
                    .as_ref()
                    .and_then(|manifest| manifest.name.as_deref()),
                if gathered.title.is_empty() {
                    &title
                } else {
                    &gathered.title
                },
                &url,
            );
            let mut sources: Vec<String> =
                gathered.icons.iter().map(|icon| icon.url.clone()).collect();
            if let Some(favicon) = &favicon {
                sources.push(format!(
                    "data:image/png;base64,{}",
                    web_app_install::base64_encode(&favicon.bytes)
                ));
            }
            let script = web_app_install::draw(&sources, &name);
            let gathered_name = name.clone();
            let Gathered { manifest, .. } = gathered;
            let asked = shell.update(cx, |shell, cx| {
                shell.app_gathered(tab, gathered_name, manifest, cx)
            });
            if !matches!(asked, Ok(true)) {
                return;
            }
            let drawn = within(&timer, page_calls::evaluate(&engine, page, &script))
                .await
                .and_then(|told| web_app_install::drawn(&told));
            shell
                .update(cx, |shell, cx| shell.app_icon_drawn(tab, drawn, cx))
                .ok();
        })
        .detach();
    }

    /// The page told its manifest: the card offers its name, and goes on
    /// to draw the icon while it is still up for this tab.
    fn app_gathered(
        &mut self,
        tab: TabId,
        name: String,
        manifest: Option<Manifest>,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(card) = self.installing.card.as_mut().filter(|card| card.tab == tab) else {
            return false;
        };
        if !self.installing.open {
            return false;
        }
        if manifest.is_some() {
            card.manifest = manifest;
        }
        let unchanged = card.name.read(cx).text() == card.offered_name;
        if unchanged && name != card.offered_name {
            card.offered_name = name.clone();
            card.name.update(cx, |field, cx| {
                field.set_text(name, cx);
                field.select_all(cx);
            });
        }
        cx.notify();
        true
    }

    fn app_icon_drawn(&mut self, tab: TabId, drawn: Option<Drawn>, cx: &mut Context<Self>) {
        let Some(card) = self.installing.card.as_mut().filter(|card| card.tab == tab) else {
            return;
        };
        card.asking = false;
        if let Some(drawn) = drawn {
            card.icon = drawn
                .largest()
                .map(|png| Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())));
            card.drawn = Some(drawn);
        }
        cx.notify();
    }

    fn close_install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.installing.open = false;
        self.settle(window, cx);
    }

    /// Installs the app the card shows, and opens its window.
    fn install(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = self
            .installing
            .card
            .as_ref()
            .filter(|_| self.installing.open)
        else {
            return;
        };
        let Some(manifest) = card.manifest.clone() else {
            return;
        };
        let typed = card.name.read(cx).text().trim().to_string();
        let name = if typed.is_empty() {
            card.offered_name.clone()
        } else {
            typed
        };
        let app = InstalledApp {
            id: AppId::new(),
            name: name.clone(),
            start_url: manifest.start_url,
            scope: manifest.scope,
            storage: card.separate.then(StorageId::new),
            shortcut: None,
        };
        let id = app.id;
        let drawn = card.drawn.clone().unwrap_or(Drawn { pngs: Vec::new() });
        let tab = card.tab;
        self.installing.open = false;
        let placed = self
            .browser
            .update(cx, |browser, cx| browser.install_app(app, &drawn, cx));
        let told = match placed {
            Ok(()) if cfg!(windows) => format!("Installed {name}. It's in the Start menu."),
            Ok(()) if cfg!(target_os = "macos") => {
                format!("Installed {name}. It's in Applications.")
            }
            Ok(()) => format!("Installed {name}"),
            Err(error) => {
                log::warn!("an app is not a program of the system: {error}");
                format!("Installed {name}. Couldn't add it to the system's apps.")
            }
        };
        self.tell(tab, told, cx);
        let browser = self.browser.clone();
        cx.defer(move |cx| browser::open_app(&browser, id, None, cx));
        self.settle(window, cx);
    }

    /// The user answered whether to uninstall the app they were asked
    /// about.
    fn answered_uninstall(&mut self, uninstall: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.installing.uninstalling.take() else {
            return;
        };
        if uninstall {
            let browser = self.browser.clone();
            // Its windows close, this one too when it is one of them: once
            // nothing of this window is being done.
            cx.defer(move |cx| {
                browser::close_app_windows(&browser, id, cx);
                browser.update(cx, |browser, cx| browser.uninstall_app(id, cx));
            });
        }
        self.settle(window, cx);
    }

    /// Opens the window of the installed app `id`, or brings it forward.
    pub(super) fn open_app(&mut self, id: AppId, cx: &mut Context<Self>) {
        let browser = self.browser.clone();
        cx.defer(move |cx| browser::open_app(&browser, id, None, cx));
    }

    /// Closes this window, an app's that is uninstalled.
    pub fn close_app_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_asked(window, cx) == super::Closing::Closed {
            window.remove_window();
        }
    }

    /// Takes the action chosen in the menu of an app's window.
    pub(super) fn take_on_app(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.mini.app().map(|app| app.id) else {
            return;
        };
        match action {
            Action::OpenAppInBrowser => self.open_app_page_in_browser(cx),
            Action::Run(command) => return self.run(command, window, cx),
            Action::UninstallApp => self.installing.uninstalling = Some(id),
            _ => {}
        }
        self.settle(window, cx);
    }

    /// Opens the address of the page of an app's window in a tab of the
    /// window in front. The app's window stays as it is.
    pub(super) fn open_app_page_in_browser(&mut self, cx: &mut Context<Self>) {
        let urls: Vec<String> = self
            .session
            .active()
            .filter(|tab| tab.built_in().is_none())
            .map(|tab| vec![tab.url().to_string()])
            .unwrap_or_default();
        let browser = self.browser.clone();
        cx.defer(move |cx| browser::open_in_front_window(&browser, urls, cx));
    }

    /// Opens the menu of an app's window, at `at`. It settles the shell,
    /// which leaves the page the pointer no more: the menu lies over it.
    fn open_app_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let has_page = self
            .session
            .active()
            .is_some_and(|tab| tab.built_in().is_none());
        let keymap = self.keymap(cx);
        self.menu = Some(Menu {
            about: About::App,
            at,
            groups: vec![
                vec![
                    // What the command that opens a mini window's page in a
                    // space does in an app's window.
                    Item::new("Open in browser", Action::OpenAppInBrowser)
                        .shortcut(keymap, browser_core::Command::OpenInSpace)
                        .enabled(has_page),
                    Item::new("App settings", Action::Run(browser_core::Command::ShowApps))
                        .shortcut(keymap, browser_core::Command::ShowApps),
                ],
                vec![Item::new("Uninstall…", Action::UninstallApp)],
            ],
            highlighted: None,
            sub: None,
        });
        self.settle(window, cx);
    }

    /// The bar of an app's window: the app's icon and the page's title,
    /// which move the window as a title bar does, the site when the page
    /// is out of the app's scope, the buttons that move through the page's
    /// history, the app's menu, and the window's own buttons.
    pub(super) fn app_bar(
        &self,
        app: &AppWindow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = crate::material::frame_colors(cx);
        let shared = self.browser.read(cx);
        let in_view = self.session.active();
        let title = in_view
            .map(|tab| tab.title().to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| app.name.clone());
        // Out of its scope, the site the page is on is said.
        let away = in_view
            .filter(|tab| tab.built_in().is_none() && !app.holds(tab.url()))
            .map(|tab| address::site_of(tab.url()).to_string());
        let shell = cx.weak_entity();
        let on_intent: super::IntentHandler = Rc::new({
            let shell = shell.clone();
            move |intent, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.handle(intent, window, cx));
            }
        });
        let nav = NavButtons::new(in_view, shared.keymap(), on_intent);
        let menu = tool("app-menu", IconName::DotsThree)
            .tooltip("App menu", None::<SharedString>)
            .on_click(move |event: &ClickEvent, window, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.open_app_menu(event.position(), window, cx)
                });
            });
        let icon = match &app.icon {
            Some(icon) => img(icon.clone())
                .size(px(SITE_ICON))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => fndn::Icon::new(IconName::Globe)
                .size(px(SITE_ICON))
                .color(colors.ink_2)
                .into_any_element(),
        };
        let leading = window_controls::leading_room(window);
        let about = window_controls::handle()
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .pl(px(tokens::SPACE_3.max(leading)))
            .child(div().flex_none().size(px(SITE_ICON)).child(icon))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(title),
            )
            .children(away.map(|site| {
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
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(crate::navigation::GAP))
                    .h(px(TOOL))
                    .ml(px(tokens::SPACE_3))
                    .mr(px(tokens::SPACE_2))
                    .child(nav)
                    .child(menu),
            )
            .child(window_controls(window, cx))
            .when(cfg!(target_os = "macos"), |bar| bar.pr(px(tokens::SPACE_2)))
            .into_any_element()
    }

    /// The card that installs an app and the question before one is
    /// uninstalled, drawn over everything while they are up and while they
    /// fade.
    pub(super) fn install_dialogs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut dialogs = Vec::new();
        if let Some(card) = &self.installing.card {
            dialogs.push(self.install_card(card, cx).into_any_element());
        }
        let shell = cx.weak_entity();
        let answer = move |uninstall: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_uninstall(uninstall, window, cx)
                    })
                    .ok();
            }
        };
        let asked = self
            .installing
            .uninstalling
            .and_then(|id| self.browser.read(cx).apps().get(id).cloned());
        let (title, description) = match &asked {
            Some(app) => (
                format!("Uninstall {}?", app.name),
                if app.storage.is_some() {
                    "Its shortcut, its icon and its sign-ins are deleted."
                } else {
                    "Its shortcut and its icon are deleted. Sign-ins stay in the browser."
                },
            ),
            None => (String::new(), ""),
        };
        dialogs.push(
            AlertDialog::new("confirm-uninstall-app", asked.is_some())
                .title(title)
                .description(description)
                .action("Uninstall")
                .danger()
                .on_cancel(answer(false))
                .on_action(answer(true))
                .into_any_element(),
        );
        dialogs
    }

    fn install_card(&self, card: &Card, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let shell = cx.weak_entity();
        let with_shell = move |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| act(shell, window, cx)).ok();
            }
        };
        let close = with_shell(Shell::close_install);
        let install = with_shell(Shell::install);
        let site = address::site_of(&card.url).to_string();
        let name_focus = card.name.read(cx).focus_handle(cx);
        let preview = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(PREVIEW))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.inset)
            .child(match &card.icon {
                Some(icon) => img(icon.clone())
                    .size(px(PREVIEW))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element(),
                None => fndn::Icon::new(IconName::Globe)
                    .size(px(28.))
                    .color(colors.ink_2)
                    .into_any_element(),
            });
        let name = Field::new(
            "install-app-name-label",
            "Name",
            InputGroup::new("install-app-name", card.name.clone()),
        )
        .focus(&name_focus);
        let separate = Checkbox::new("install-app-separate", card.separate)
            .label("Separate sign-ins")
            .on_change({
                let shell = cx.weak_entity();
                move |on, _, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            if let Some(card) = &mut shell.installing.card {
                                card.separate = on;
                            }
                            cx.notify();
                        })
                        .ok();
                }
            });
        let ready = card.manifest.is_some();
        Dialog::new("install-app", self.installing.open)
            .title("Install as app")
            .description(format!("{site} opens in its own window."))
            .first_focus(&name_focus)
            .on_dismiss(close.clone())
            .on_submit({
                let install = install.clone();
                move |window, cx| {
                    if ready {
                        install(window, cx)
                    }
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_4))
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(tokens::SPACE_4))
                            .child(preview)
                            .child(div().flex_1().min_w_0().child(name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SPACE_1))
                            .child(separate)
                            .child(
                                div()
                                    .pl(px(24.))
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child("Cookies and site data of its own"),
                            ),
                    ),
            )
            .action(
                Button::new("install-app-cancel")
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .action(
                Button::new("install-app-install")
                    .label("Install")
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .disabled(!ready)
                    .on_click(move |_, window, cx| install(window, cx)),
            )
    }
}

/// `future`'s answer, or `None` when it takes longer than [`ASKING`].
async fn within<T>(
    timer: &gpui::BackgroundExecutor,
    future: impl std::future::Future<Output = Result<T, String>>,
) -> Option<T> {
    use futures::FutureExt as _;
    let late = timer.timer(ASKING).fuse();
    let future = future.fuse();
    futures::pin_mut!(late, future);
    futures::select! {
        answer = future => answer.map_err(|error| log::info!("the page did not answer: {error}")).ok(),
        _ = late => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_sites_of_tabs_that_are_not_private_are_installed() {
        assert_eq!(cannot_install("https://chat.example/", false), None);
        assert!(cannot_install("https://chat.example/", true).is_some());
        assert!(cannot_install("about:settings", false).is_some());
        assert!(cannot_install("file:///C:/notes.html", false).is_some());
    }
}
