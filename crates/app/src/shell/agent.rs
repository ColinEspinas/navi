//! A normal window as AI tools reach it: its tabs and spaces, which the
//! tools of [`crate::agent`] act on, and, in the window in front, the
//! question the user is asked before a client acts the first time and the
//! bar that shows that one acts.
//!
//! Only normal windows are reached, and of them no private tab: what is
//! private is never listed, read or acted on.

use super::Shell;
use crate::{
    agent::{AgentTab, AgentWindow, Step},
    browser::{Browser, MoveTo},
    pages::{self, Over},
};
use browser_core::{Command, Session, SpaceId, Tab, TabId, session::Placement, windows::WindowKey};
use engine::PageId;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Dialog, Elevated as _, Shape, elevation,
    tokens,
};
use gpui::{
    App, Bounds, Context, FontWeight, InteractiveElement as _, IntoElement, ParentElement as _,
    Pixels, SharedString, Styled as _, Window, canvas, div, px,
};

/// What the shell keeps of the AI tools between frames.
#[derive(Default)]
pub(super) struct AgentUi {
    /// The client last asked about: the question keeps its words while it
    /// fades.
    asked: SharedString,
    /// The question is up: the pages leave the pointer to the shell.
    asking: bool,
}

/// How far over the bottom of the window the bar stands.
const BAR_MARGIN: f32 = 16.;

/// The tabs of `session` that tools may see: all but the private ones.
fn listed(session: &Session) -> impl Iterator<Item = &Tab> {
    session.all_tabs().filter(|tab| !tab.is_private())
}

/// The tab of `id` that tools may reach: listed, not private.
fn reachable(session: &Session, id: u64) -> Result<&Tab, String> {
    listed(session)
        .find(|tab| tab.id().as_u64() == id)
        .ok_or_else(|| format!("There is no tab {id}. Call list_tabs for the tabs there are."))
}

/// The id of `tab`, or of the active tab, when tools may reach it.
fn target(session: &Session, tab: Option<u64>) -> Result<u64, String> {
    match tab {
        Some(id) => reachable(session, id).map(|tab| tab.id().as_u64()),
        None => {
            let active = session
                .active()
                .ok_or("No tab is open. Open one with open_tab.")?;
            if active.is_private() {
                return Err(
                    "The tab in view is private: it can't be reached. Name another tab.".into(),
                );
            }
            Ok(active.id().as_u64())
        }
    }
}

impl Shell {
    /// Whether this is the window AI tools reach.
    fn is_agents_window(&self, cx: &App) -> bool {
        self.browser.read(cx).front_window() == Some(self.handle)
    }

    fn agent_reachable(&self, id: u64) -> Result<&Tab, String> {
        reachable(&self.session, id)
    }

    fn agent_target(&self, tab: Option<u64>) -> Result<u64, String> {
        target(&self.session, tab)
    }

    fn agent_listed(&self, tab: &Tab) -> AgentTab {
        let space = self
            .session
            .space_of(tab.id())
            .and_then(|space| self.session.space(space))
            .map(|space| space.name().to_string())
            .unwrap_or_default();
        AgentTab {
            id: tab.id().as_u64(),
            title: tab.title().to_string(),
            url: tab.url().to_string(),
            in_view: self.session.active_id() == Some(tab.id()),
            space,
            pinned: tab.is_pinned(),
            asleep: !tab.is_awake(),
            loading: tab.is_loading(),
            shared: tab.pinned_address().is_some(),
        }
    }

    /// The tabs of the window that tools may reach.
    pub fn agent_tabs(&self) -> Vec<AgentTab> {
        listed(&self.session)
            .map(|tab| self.agent_listed(tab))
            .collect()
    }

    /// Whether `tab` is one of the window's own tabs that tools may reach:
    /// not a pinned tab nor a favorite, which every window has.
    pub fn agent_has_own(&self, tab: u64) -> bool {
        self.agent_reachable(tab)
            .is_ok_and(|tab| tab.pinned_address().is_none())
    }

    /// The window as `list_windows` gives it.
    pub fn agent_window(&self) -> AgentWindow {
        AgentWindow {
            space: self.session.shown_space().name().to_string(),
            active: self
                .session
                .active()
                .filter(|tab| !tab.is_private())
                .map(|tab| (tab.id().as_u64(), tab.label().to_string())),
            tabs: listed(&self.session)
                .filter(|tab| tab.pinned_address().is_none())
                .count(),
        }
    }

    /// Moves `tab`, one of the window's own, to `to`, as "Move to" of the
    /// tab menu does, and gives the key of this window.
    pub fn agent_move(
        &mut self,
        tab: u64,
        to: MoveTo,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<WindowKey, String> {
        let found = self.agent_reachable(tab)?;
        if found.pinned_address().is_some() {
            return Err(format!(
                "Tab {tab} is pinned or a favorite: every window has it already. Call activate_tab in the window to show it there."
            ));
        }
        let here = Browser::window_key(self.handle);
        if to == MoveTo::Window(here) {
            return Err(format!("Tab {tab} is in window {} already.", here.0));
        }
        self.move_tabs(&[TabId::from_u64(tab)], to, window, cx);
        Ok(here)
    }

    /// The tab `tab`, or the active one.
    pub fn agent_tab(&self, tab: Option<u64>) -> Result<AgentTab, String> {
        let id = self.agent_target(tab)?;
        self.agent_reachable(id).map(|tab| self.agent_listed(tab))
    }

    /// The page of `tab`, or of the active tab, when it has one to read
    /// and act on.
    pub fn agent_page(&self, tab: Option<u64>) -> Result<(u64, PageId), String> {
        let id = self.agent_target(tab)?;
        let found = self.agent_reachable(id)?;
        if found.built_in().is_some() {
            return Err(format!(
                "Tab {id} shows one of the browser's own pages ({}), which tools can't read or act on.",
                found.url()
            ));
        }
        if !found.is_awake() {
            return Err(format!(
                "Tab {id} is asleep. Call activate_tab to wake it first."
            ));
        }
        let tab = TabId::from_u64(id);
        if !self.pages.has_page(tab) || !found.has_working_page() {
            return Err(format!(
                "Tab {id} has no working page yet. Wait a moment, or reload it."
            ));
        }
        Ok((id, pages::page_of(tab)))
    }

    /// Whether `tab` is shown in the window now.
    pub fn agent_in_view(&self, tab: u64) -> bool {
        self.session.in_view_id().map(TabId::as_u64) == Some(tab)
            || self.session.active_id().is_some_and(|active| {
                active.as_u64() == tab && self.session.peek_over(active).is_none()
            })
    }

    pub fn agent_open(
        &mut self,
        url: &str,
        background: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        let tab = self.session.open(url, Placement::End, !background);
        self.settle(window, cx);
        tab.as_u64()
    }

    pub fn agent_activate(
        &mut self,
        tab: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.agent_reachable(tab)?;
        self.session.activate(TabId::from_u64(tab));
        self.settle(window, cx);
        Ok(())
    }

    pub fn agent_close(
        &mut self,
        tab: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.agent_reachable(tab)?;
        self.close_tab(TabId::from_u64(tab));
        self.settle(window, cx);
        Ok(())
    }

    pub fn agent_navigate(
        &mut self,
        tab: Option<u64>,
        url: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        let id = self.agent_target(tab)?;
        let tab = TabId::from_u64(id);
        self.session.navigate(tab, url);
        if self.pages.has_page(tab) {
            self.pages.navigate(tab, url);
        }
        self.settle(window, cx);
        Ok(id)
    }

    pub fn agent_step(
        &mut self,
        tab: Option<u64>,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        let (id, _) = self.agent_page(tab)?;
        let tab = TabId::from_u64(id);
        let found = self.agent_reachable(id)?;
        match step {
            Step::Back if !found.can_go_back() => {
                return Err(format!("Tab {id} has no page before this one."));
            }
            Step::Forward if !found.can_go_forward() => {
                return Err(format!("Tab {id} has no page after this one."));
            }
            Step::Back => self.pages.go_back(tab),
            Step::Forward => self.pages.go_forward(tab),
            Step::Reload => self.pages.reload(tab, false),
        }
        self.settle(window, cx);
        Ok(id)
    }

    /// Runs `command`, as the user would from the command bar. Not while a
    /// private tab is in view: what it does would be done there.
    pub fn agent_run(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if self.session.in_view().is_some_and(Tab::is_private) {
            return Err(
                "A private tab is in view: commands can't run there. Activate another tab first."
                    .into(),
            );
        }
        self.run(command, window, cx);
        Ok(())
    }

    /// The spaces of the window: id, name, whether shown, how many tabs.
    pub fn agent_spaces(&self) -> Vec<(u64, String, bool, usize)> {
        let shown = self.session.shown_space_id();
        self.session
            .spaces()
            .iter()
            .map(|space| {
                let tabs = space.tabs().iter().filter(|tab| !tab.is_private()).count();
                (
                    space.id().as_u64(),
                    space.name().to_string(),
                    space.id() == shown,
                    tabs,
                )
            })
            .collect()
    }

    pub fn agent_show_space(
        &mut self,
        space: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let id = self
            .session
            .spaces()
            .iter()
            .map(|space| space.id())
            .find(|id| id.as_u64() == space)
            .ok_or_else(|| {
                format!("There is no space {space}. Call list_spaces for the spaces there are.")
            })?;
        let id: SpaceId = id;
        self.session.show_space(id);
        self.settle(window, cx);
        Ok(())
    }

    /// Whether the user is asked about a client now, in this window: the
    /// pages are inert while they are.
    pub(super) fn agent_asking(&self) -> bool {
        self.agent_ui.asking
    }

    /// The question the user is asked before a client acts the first time.
    pub(super) fn agent_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Dialog {
        let asked = self
            .is_agents_window(cx)
            .then(|| self.browser.read(cx).agent().asking())
            .flatten();
        let asking = asked.is_some();
        if let Some(asked) = asked {
            self.agent_ui.asked = asked.into();
        }
        if self.agent_ui.asking != asking {
            self.agent_ui.asking = asking;
            // The page leaves the pointer to the question, and has it back,
            // once the window is drawn.
            cx.defer_in(window, |shell, window, cx| shell.settle(window, cx));
        }
        let browser = self.browser.downgrade();
        let answer = move |allow: bool| {
            let browser = browser.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = browser.update(cx, |browser, cx| browser.answer_agent(allow, cx));
            }
        };
        let (refuse, allow) = (answer(false), answer(true));
        Dialog::new("agent-consent", asking)
            .title(format!("{} wants to control the browser", self.agent_ui.asked))
            .description(
                "It can open tabs, read pages, click and type in this window. Private tabs stay out of its reach. You can stop it at any time.",
            )
            .closable(false)
            .dismissed_outside(false)
            .on_dismiss(refuse.clone())
            .action(
                Button::new("agent-consent-refuse")
                    .label("Don't allow")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| refuse(window, cx)),
            )
            .action(
                Button::new("agent-consent-allow")
                    .label("Allow")
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| allow(window, cx)),
            )
    }

    /// The bar at the bottom of the window while a client acts: who, and
    /// the button that stops it.
    pub(super) fn agent_bar(&mut self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let acting = self
            .is_agents_window(cx)
            .then(|| self.browser.read(cx).agent().acting())
            .flatten();
        let Some(actor) = acting else {
            self.pages.set_overlay(Over::AgentBar, None, 1.);
            return None;
        };
        let colors = cx.theme().colors();
        let browser = self.browser.downgrade();
        let shell = cx.weak_entity();
        let on_bounds = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell, _| {
                // The pill's own rounding: half its height.
                let overlay = Some((bounds, bounds.size.height / 2.));
                shell.pages.set_overlay(Over::AgentBar, overlay, scale);
            });
        };
        // fndn's pill toolbar: 36px round 28px controls at a 4px inset.
        let pill = div()
            .id("agent-bar")
            .occlude()
            .relative()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(36.))
            .pl(px(14.))
            .pr(px(4.))
            .rounded(px(tokens::RADIUS_PILL))
            .bg(colors.surface)
            .elevated_around(
                px(tokens::RADIUS_PILL),
                elevation(cx.theme().shadows().overlay),
            )
            .child(
                div()
                    .flex_none()
                    .size(px(8.))
                    .rounded(px(4.))
                    .bg(colors.accent),
            )
            .child(
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .whitespace_nowrap()
                    .child(format!("{actor} is using the browser")),
            )
            .child(
                Button::new("agent-bar-stop")
                    .label("Stop")
                    .size(ButtonSize::Sm)
                    .on_click(move |_, _, cx| {
                        let _ = browser.update(cx, |browser, cx| browser.stop_agents(cx));
                    }),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                // From the pill's corner, not from inside its padding.
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            );
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(BAR_MARGIN))
                .flex()
                .justify_center()
                .child(pill),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_tabs_are_never_listed_nor_reached() {
        let mut session = Session::new();
        let kept = session.open("https://a.example/", Placement::End, true);
        let private = session.open_private("https://secret.example/", Placement::End, false);
        let ids: Vec<u64> = listed(&session).map(|tab| tab.id().as_u64()).collect();
        assert_eq!(ids, vec![kept.as_u64()]);
        assert!(reachable(&session, kept.as_u64()).is_ok());
        assert!(reachable(&session, private.as_u64()).is_err());
        assert_eq!(target(&session, None), Ok(kept.as_u64()));
        assert!(target(&session, Some(private.as_u64())).is_err());
        // The private tab in view is not taken for the tab to act on.
        session.activate(private);
        assert!(target(&session, None).is_err());
        assert_eq!(target(&session, Some(kept.as_u64())), Ok(kept.as_u64()));
    }

    #[test]
    fn a_tab_that_is_not_there_is_refused() {
        let session = Session::new();
        assert!(target(&session, None).is_err());
        assert!(reachable(&session, 42).is_err());
    }
}
