//! The chats of a window: one shown beside the page, the others kept going
//! behind it, each with its own agent, conversation and choices. The header
//! names the chat shown, in a menu that switches to another or closes it;
//! **New chat** starts another, and the one before keeps running.
//!
//! A chat picks its own way (see [`Chat`]): two chats of a window can talk
//! to two agents at once, as two windows can.

use super::panel::{Chat, ChatEvent, Here, Way};
use crate::{browser::Browser, shell::Shell};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, IconName, Menu, MenuItem, Shape, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Render, SharedString,
    Styled as _, Window, WindowHandle, div, px,
};

pub struct Chats {
    browser: Entity<Browser>,
    window: WindowHandle<Shell>,
    /// In the order they were started.
    chats: Vec<Entity<Chat>>,
    /// The one shown.
    shown: usize,
    here: Here,
}

impl EventEmitter<ChatEvent> for Chats {}

impl Focusable for Chats {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.chats[self.shown].read(cx).focus_handle(cx)
    }
}

impl Chats {
    pub fn new(
        browser: Entity<Browser>,
        handle: WindowHandle<Shell>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut chats = Self {
            browser,
            window: handle,
            chats: Vec::new(),
            shown: 0,
            here: Here::default(),
        };
        chats.add(None, window, cx);
        chats
    }

    /// Starts another chat, going `way` or the default, and shows it.
    fn add(&mut self, way: Option<Way>, window: &mut Window, cx: &mut Context<Self>) {
        let (browser, handle, here) = (self.browser.clone(), self.window, self.here.clone());
        let chat = cx.new(|cx| {
            let mut chat = Chat::new(browser, handle, window, cx);
            chat.start_with(way);
            chat.follow(here);
            chat
        });
        cx.subscribe_in(&chat, window, Self::chat_said).detach();
        // The header names what the chat shown says.
        cx.observe(&chat, |_, _, cx| cx.notify()).detach();
        self.chats.push(chat.clone());
        self.shown = self.chats.len() - 1;
        chat.update(cx, |chat, cx| chat.refresh(cx));
        let field = chat.read(cx).focus_handle(cx);
        window.focus(&field, cx);
        cx.notify();
    }

    /// Takes in what the window says of its tabs now, for every chat.
    pub fn follow(&mut self, here: Here, cx: &mut Context<Self>) {
        if here == self.here {
            return;
        }
        self.here = here.clone();
        for chat in &self.chats {
            chat.update(cx, |chat, _| chat.follow(here.clone()));
        }
    }

    /// The chat is shown again: the ways set up are looked for again.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let chat = self.chats[self.shown].clone();
        chat.update(cx, |chat, cx| chat.refresh(cx));
    }

    /// **New chat**: another chat, unless the one shown is still empty.
    fn new_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chats[self.shown].read(cx).is_empty() {
            let field = self.chats[self.shown].read(cx).focus_handle(cx);
            window.focus(&field, cx);
            return;
        }
        self.add(None, window, cx);
    }

    fn show(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if at < self.chats.len() {
            self.shown = at;
            let chat = self.chats[at].clone();
            chat.update(cx, |chat, cx| chat.refresh(cx));
            let field = chat.read(cx).focus_handle(cx);
            window.focus(&field, cx);
            cx.notify();
        }
    }

    /// Closes the chat shown: its agent ends with it. The last one closed,
    /// a new one takes its place.
    fn close_shown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chats.remove(self.shown);
        if self.chats.is_empty() {
            self.add(None, window, cx);
        } else {
            self.show(self.shown.min(self.chats.len() - 1), window, cx);
        }
    }

    fn chat_said(
        &mut self,
        _: &Entity<Chat>,
        event: &ChatEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChatEvent::NewChat(way) => self.add(Some(*way), window, cx),
            event => cx.emit(event.clone()),
        }
    }

    /// The chat shown, named in a menu of the window's chats.
    fn chat_menu(&self, cx: &Context<Self>) -> AnyElement {
        let shown = self.chats[self.shown].read(cx);
        let mut menu = Menu::new(
            "chat-chats",
            Button::new("chat-chats-button")
                .label(shown.title())
                .icon(IconName::ChatCircle)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .caret(true)
                .shrinks()
                .tooltip("Chats", None::<SharedString>),
        )
        .label("Chats");
        for (at, chat) in self.chats.iter().enumerate() {
            let chat = chat.read(cx);
            let with = if chat.is_busy() {
                format!("{} · working", chat.talking_to(cx))
            } else {
                chat.talking_to(cx).to_string()
            };
            menu = menu.item(
                MenuItem::new(chat.title())
                    .radio(at == self.shown)
                    .keys(Some(with)),
            );
        }
        let count = self.chats.len();
        let chats = cx.weak_entity();
        menu.separator()
            .item(MenuItem::new("Close this chat").icon(Some(IconName::X)))
            .on_choose(move |action, window, cx| {
                let _ = chats.update(cx, |chats, cx| {
                    if action < count {
                        chats.show(action, window, cx);
                    } else {
                        chats.close_shown(window, cx);
                    }
                });
            })
            .into_any_element()
    }
}

impl Render for Chats {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shown = self.chats[self.shown].clone();
        // Scrolled, the conversation passes under the header: a hairline
        // parts them.
        let ruled = shown.read(cx).is_scrolled();
        let header = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_1))
            .h(px(44.))
            .border_b_1()
            .border_color(if ruled {
                colors.line.into()
            } else {
                gpui::transparent_black()
            })
            .pl(px(6.))
            .pr(px(tokens::SPACE_2))
            .child(div().flex().min_w_0().flex_1().child(self.chat_menu(cx)))
            .child(
                Button::new("chat-new")
                    .icon(IconName::NotePencil)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .muted()
                    .tooltip("New chat", None::<SharedString>)
                    .on_click(cx.listener(|chats, _, window, cx| chats.new_chat(window, cx))),
            )
            .child(
                Button::new("chat-close")
                    .icon(IconName::X)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .muted()
                    .tooltip("Close", None::<SharedString>)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Close))),
            );
        div()
            .id("chats")
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .overflow_hidden()
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.emit(ChatEvent::Pressed)),
            )
            .child(header)
            .child(div().flex().flex_col().flex_1().min_h_0().child(shown))
    }
}
