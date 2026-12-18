//! The chat with Claude as the window holds it: opened and put away, beside
//! the page on its right, as wide as the user made it, and told of the
//! window's tabs. The chat itself is [`crate::chat`].
//!
//! A private window has no chat: nothing of it may leave the computer.

use super::{GUTTER, Intent, NOTICE_TIME, Shell};
use crate::chat::{ActiveTab, Chat, ChatEvent, Here, TabChoice};
use browser_core::{Command, Session, Tab, session::Placement};
use fndn::{ActiveTheme as _, motion};
use gpui::{
    AnyElement, App, AppContext as _, Context, DragMoveEvent, Empty, Entity, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, StatefulInteractiveElement as _,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

/// How wide the chat is until the user makes it another width.
const WIDTH: f32 = 380.;
const LEAST_WIDTH: f32 = 300.;
const MOST_WIDTH: f32 = 640.;
/// The band at the chat's edge that is dragged to resize it.
const EDGE: f32 = GUTTER;

/// What GPUI's drag carries while the chat's edge is dragged.
pub(super) struct ChatEdge;

/// What the window keeps of the chat.
#[derive(Default)]
pub(super) struct ChatUi {
    /// Made the first time it is opened, and kept while the window is: put
    /// away, the conversation is still there when it opens again.
    chat: Option<Entity<Chat>>,
    open: bool,
    /// The keys are the chat's, until the user presses in the page.
    has_keys: bool,
    /// The width its edge is dragged to.
    dragged: Option<f32>,
}

impl ChatUi {
    pub(super) fn has_keys(&self) -> bool {
        self.open && self.has_keys
    }

    /// The user pressed in the page: the keys are the page's.
    pub(super) fn let_go_of_keys(&mut self) {
        self.has_keys = false;
    }
}

/// The width the user made the chat, `saved` in the settings, within what
/// it can be.
fn chosen_width(saved: Option<u16>) -> f32 {
    saved.map_or(WIDTH, |width| {
        f32::from(width).clamp(LEAST_WIDTH, MOST_WIDTH)
    })
}

/// The tabs of `session` the chat may name: none private, none of the
/// browser's own pages.
fn choices(session: &Session) -> Vec<TabChoice> {
    session
        .all_tabs()
        .filter(|tab| !tab.is_private() && tab.built_in().is_none())
        .map(choice)
        .collect()
}

fn choice(tab: &Tab) -> TabChoice {
    TabChoice {
        id: tab.id().as_u64(),
        title: tab.title().to_string(),
        url: tab.url().to_string(),
    }
}

/// The tab in view, as the chat may share it: a private one is named only
/// to say it can't be.
fn active(session: &Session) -> Option<ActiveTab> {
    let tab = session.active()?;
    if tab.built_in().is_some() {
        return None;
    }
    Some(ActiveTab {
        tab: choice(tab),
        why_not: tab
            .is_private()
            .then(|| "Private tabs aren't shared".to_string()),
    })
}

impl Shell {
    /// Opens the chat beside the page, its field ready to be typed in, or
    /// puts it away.
    pub(super) fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.is_private() {
            self.tell_for(
                self.session.in_view_id(),
                "The chat isn't available in private windows",
                None,
                None,
                NOTICE_TIME,
                cx,
            );
            return;
        }
        if self.chat_ui.open {
            self.close_chat();
        } else {
            let chat = match &self.chat_ui.chat {
                Some(chat) => chat.clone(),
                None => {
                    let browser = self.browser.clone();
                    let handle = self.handle;
                    let chat = cx.new(|cx| Chat::new(browser, handle, window, cx));
                    cx.subscribe_in(&chat, window, Self::chat_said).detach();
                    self.chat_ui.chat = Some(chat.clone());
                    chat
                }
            };
            chat.update(cx, |chat, _| chat.follow(self.chat_here()));
            self.chat_ui.open = true;
            self.chat_ui.has_keys = true;
            self.notes_ui.let_go_of_keys();
        }
        // The keys go where they now belong.
        self.keyboard = None;
        cx.notify();
    }

    fn close_chat(&mut self) {
        self.chat_ui.open = false;
        self.chat_ui.has_keys = false;
        self.keyboard = None;
    }

    fn chat_said(
        &mut self,
        _: &Entity<Chat>,
        event: &ChatEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChatEvent::Open(url) => {
                self.session.open(url, Placement::End, true);
                self.chat_ui.has_keys = false;
                self.keyboard = None;
                self.settle(window, cx);
            }
            ChatEvent::ShowMods => {
                self.chat_ui.has_keys = false;
                self.keyboard = None;
                self.handle(Intent::Run(Command::ShowMods), window, cx);
            }
            ChatEvent::ShowSettings => {
                self.chat_ui.has_keys = false;
                self.keyboard = None;
                self.handle(Intent::Run(Command::OpenSettings), window, cx);
            }
            ChatEvent::Close => self.close_chat(),
            ChatEvent::Pressed => {
                if !self.chat_ui.has_keys {
                    self.chat_ui.has_keys = true;
                    self.notes_ui.let_go_of_keys();
                    self.keyboard = None;
                }
            }
            ChatEvent::ReturnKeys => {
                self.chat_ui.has_keys = false;
                self.keyboard = None;
            }
        }
        cx.notify();
    }

    /// Gives the keys to the chat's field.
    pub(super) fn give_chat_keys(&self, window: &mut Window, cx: &mut App) {
        if let Some(chat) = &self.chat_ui.chat {
            let field = chat.read(cx).focus_handle(cx);
            window.focus(&field, cx);
        }
    }

    fn chat_here(&self) -> Here {
        Here {
            tabs: choices(&self.session),
            active: active(&self.session),
        }
    }

    /// The chat as it stands beside the page, its edge on its left, when it
    /// is open.
    pub(super) fn chat_column(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.chat_ui.open || self.session.is_private() {
            return None;
        }
        let chat = self.chat_ui.chat.clone()?;
        let here = self.chat_here();
        chat.update(cx, |chat, _| chat.follow(here));
        // The edge was let go: the width it was dragged to is kept, for
        // every window.
        let resizing = cx.has_active_drag() && self.chat_ui.dragged.is_some();
        if !resizing && let Some(width) = self.chat_ui.dragged.take() {
            let mut settings = self.browser.read(cx).settings().clone();
            settings.chat_width = Some(width.round() as u16);
            cx.defer_in(window, move |shell, _, cx| {
                shell.change_settings(settings, cx)
            });
        }
        let width = self
            .chat_ui
            .dragged
            .unwrap_or_else(|| chosen_width(self.browser.read(cx).settings().chat_width));
        let colors = cx.theme().colors();
        let (hovered, on_hover) = motion::hover("chat-edge", window, cx);
        let rule = if resizing {
            Some(colors.accent)
        } else if hovered > 0. {
            Some(colors.ink_3)
        } else {
            None
        };
        let edge = div()
            .id("chat-edge")
            .flex_none()
            .w(px(EDGE))
            .h_full()
            .relative()
            // As the gutters, which follow the window's material.
            .bg(crate::material::canvas(cx))
            .cursor_col_resize()
            .on_hover(on_hover)
            .children(rule.map(|rule| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px((EDGE - 1.) / 2.))
                    .w(px(1.))
                    .bg(rule)
                    .opacity(if resizing { 1. } else { hovered })
            }))
            .on_drag(ChatEdge, |_, _, _, cx| cx.new(|_| Empty))
            .on_click(cx.listener(|shell, event: &gpui::ClickEvent, _, cx| {
                // Twice, it is as wide as it first was.
                if event.click_count() == 2 {
                    let mut settings = shell.browser.read(cx).settings().clone();
                    settings.chat_width = None;
                    shell.change_settings(settings, cx);
                }
            }));
        // Short of room, it narrows: the page keeps its own (see the page
        // row in the shell).
        Some(
            div()
                .flex()
                .flex_shrink(1.)
                .min_w_0()
                .h_full()
                .when(resizing, |column| column.cursor_col_resize())
                // The edge follows the pointer, wherever it goes while it
                // is dragged.
                .on_drag_move::<ChatEdge>(cx.listener(
                    move |shell, event: &DragMoveEvent<ChatEdge>, _, cx| {
                        let reach = event.bounds.right() - event.event.position.x;
                        let width = (f32::from(reach) - EDGE / 2.).clamp(LEAST_WIDTH, MOST_WIDTH);
                        shell.chat_ui.dragged = Some(width);
                        cx.notify();
                    },
                ))
                .child(edge)
                .child(
                    div()
                        .flex_shrink(1.)
                        .min_w_0()
                        .overflow_hidden()
                        .w(px(width))
                        .h_full()
                        // The shell has no background of its own: without
                        // the canvas, the chat's rounded corners would show
                        // what is behind the pages, the colour of the page
                        // in view.
                        .bg(crate::material::canvas(cx))
                        .track_focus(&self.chat_focus)
                        .child(chat),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_tabs_are_never_offered_and_the_private_tab_in_view_says_why() {
        let mut session = Session::new();
        session.open("https://a.example/", Placement::End, true);
        let private = session.open_private("https://secret.example/", Placement::End, true);
        let offered = choices(&session);
        assert_eq!(offered.len(), 1);
        assert_eq!(offered[0].url, "https://a.example/");
        session.activate(private);
        let active = active(&session).expect("a tab is in view");
        assert_eq!(active.tab.url, "https://secret.example/");
        assert!(active.why_not.is_some());
    }

    #[test]
    fn the_width_stays_within_what_the_chat_can_be() {
        assert_eq!(chosen_width(None), WIDTH);
        assert_eq!(chosen_width(Some(100)), LEAST_WIDTH);
        assert_eq!(chosen_width(Some(2000)), MOST_WIDTH);
        assert_eq!(chosen_width(Some(420)), 420.);
    }
}
