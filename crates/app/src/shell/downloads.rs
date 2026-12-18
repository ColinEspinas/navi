//! The downloads as the window holds them beside the page: the panel that
//! "Downloads" (`Ctrl+J`) opens and puts away, in the place of a web panel
//! and as wide. What it draws is a [`DownloadsPage`] made for a panel: the
//! list the card under the downloads button and the page at
//! `about:downloads` show too.
//!
//! Where a page has the whole window, there is no room beside it: the
//! command shows the page instead. A mini window leaves the command to the
//! window in front.
//!
//! The panel takes the keys as it opens from a key, so that `Tab` goes
//! through its controls; Escape gives them back to the page, and the panel
//! stays.

use super::{Keyboard, Shell, side_band::Dragged};
use crate::downloads_page::DownloadsPage;
use browser_core::Command;
use gpui::{
    AnyElement, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement,
    KeyDownEvent, MouseButton, ParentElement as _, Styled as _, Window, div,
};

/// What GPUI's drag carries while the panel's edge is dragged.
#[derive(Default)]
pub(super) struct DownloadsEdge;

/// What the window keeps of the panel of the downloads.
#[derive(Default)]
pub(super) struct DownloadsUi {
    /// Made the first time the panel opens, and kept while the window is:
    /// what was typed to narrow the list is there when it opens again.
    view: Option<Entity<DownloadsPage>>,
    open: bool,
    /// The keys are the panel's, until the user presses elsewhere.
    has_keys: bool,
    /// The width its edge is dragged to.
    dragged: Option<f32>,
}

impl DownloadsUi {
    pub(super) fn has_keys(&self) -> bool {
        self.open && self.has_keys
    }

    /// The user pressed elsewhere: the keys are no longer the panel's.
    pub(super) fn let_go_of_keys(&mut self) {
        self.has_keys = false;
    }
}

impl Shell {
    /// Whether there is room for the panel beside the page: not while a
    /// page has the whole window.
    fn room_for_downloads(&self) -> bool {
        !self.mini.is_on()
            && !self.screen_given
            && !(self.full_screen.is_some() && self.full_screen == self.session.in_view_id())
    }

    /// Opens the downloads beside the page with the keys, or puts them
    /// away: "Downloads" and its key.
    pub(super) fn toggle_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.downloads_ui.open {
            self.put_downloads_away();
        } else {
            self.open_downloads(true, window, cx);
        }
    }

    /// Opens the downloads beside the page, in place of a web panel or the
    /// notes, the keys given to it when asked `with_keys`; or the page of
    /// the downloads, where there is no room beside the page.
    pub(super) fn open_downloads(
        &mut self,
        with_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The list says which files are gone since it was last looked at.
        self.browser
            .update(cx, |browser, cx| browser.look_for_downloads(cx));
        if !self.room_for_downloads() {
            return self.run(Command::ShowAllDownloads, window, cx);
        }
        if self.downloads_ui.view.is_none() {
            self.downloads_ui.view = Some(cx.new(|cx| DownloadsPage::panel(window, cx)));
        }
        // One panel at a time beside the page.
        self.hide_web_panel(cx);
        self.put_notes_away(cx);
        self.downloads_ui.open = true;
        if with_keys {
            self.downloads_ui.has_keys = true;
            self.chat_ui.let_go_of_keys();
            self.notes_ui.let_go_of_keys();
            // The keys go where they now belong.
            self.keyboard = None;
        }
    }

    /// Puts the panel away: what was typed in it is kept.
    pub(super) fn put_downloads_away(&mut self) {
        if !self.downloads_ui.open {
            return;
        }
        self.downloads_ui.open = false;
        self.downloads_ui.has_keys = false;
        self.keyboard = None;
    }

    /// Gives the keys to the panel: to the control of it that had them, or
    /// to the panel itself, from which `Tab` goes to its first control.
    pub(super) fn give_downloads_keys(&self, window: &mut Window, cx: &mut gpui::App) {
        if !self.downloads_focus.contains_focused(window, cx) {
            window.focus(&self.downloads_focus, cx);
        }
    }

    /// Escape, while the panel has the keys, gives them back to the page;
    /// the panel stays. `false` for any other key.
    pub(super) fn downloads_key(&mut self, event: &KeyDownEvent) -> bool {
        let keystroke = &event.keystroke;
        if self.keyboard != Some(Keyboard::Downloads)
            || keystroke.key != "escape"
            || keystroke.modifiers.modified()
        {
            return false;
        }
        self.downloads_ui.has_keys = false;
        self.keyboard = None;
        true
    }

    /// The panel as it stands beside the page, when it is open and `drawn`:
    /// no panel is beside a page that has the whole window.
    pub(super) fn downloads_column(
        &mut self,
        drawn: bool,
        on_intent: super::IntentHandler,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.downloads_ui.open || !drawn || !self.room_for_downloads() {
            return None;
        }
        let view = self.downloads_ui.view.clone()?;
        let shortcut = crate::navigation::shortcut(self.keymap(cx), Command::ShowDownloads);
        self.browser.update(cx, |browser, cx| {
            view.update(cx, |view, cx| {
                view.show(browser.downloads(), shortcut, on_intent, cx)
            });
        });
        // A press in it gives it the keys, until the user presses elsewhere.
        let content = div()
            .size_full()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, window, cx| {
                    if !shell.downloads_ui.has_keys {
                        shell.downloads_ui.has_keys = true;
                        shell.chat_ui.let_go_of_keys();
                        shell.notes_ui.let_go_of_keys();
                        shell.keyboard = None;
                        shell.settle(window, cx);
                    }
                }),
            )
            .child(view)
            .into_any_element();
        let focus = self.downloads_focus.clone();
        let dragged: Dragged = |shell| &mut shell.downloads_ui.dragged;
        Some(self.side_band::<DownloadsEdge>(
            "downloads-edge",
            dragged,
            &focus,
            content,
            window,
            cx,
        ))
    }
}
