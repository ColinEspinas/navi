//! The notes as the window holds them: their panel beside the page, in the
//! place of a web panel and as wide, opened from the strip of the panels,
//! the command bar or a key; and what a page adds to them. The panel itself
//! is [`crate::notes_panel`], the notes [`crate::notes`].
//!
//! The notes are the profile's: a private window shows them too, and what
//! the user adds to them there, from a private tab, is kept as anything
//! written in them is. Nothing goes in by itself: only what the user
//! chose to add. A mini window shows no panel; what is added from it goes
//! in a new note.

use super::{GUTTER, NOTICE_TIME, Shell, clock};
use crate::{
    navigation,
    notes_panel::{NotesEvent, NotesPanel},
    tab_face::TOOL,
};
use browser_core::{
    Command, Placement, TabId,
    notes::Source,
    web_panels::{LEAST_WIDTH, MOST_WIDTH},
};
use fndn::{ActiveTheme as _, Icon, IconName, Tooltip, motion};
use gpui::{
    AnyElement, AppContext as _, Context, DragMoveEvent, Empty, Entity, InteractiveElement as _,
    IntoElement, ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The band at the column's edge that is dragged to resize it.
const EDGE: f32 = GUTTER;

/// What GPUI's drag carries while the column's edge is dragged.
pub(super) struct NotesEdge;

/// What the window keeps of the notes.
#[derive(Default)]
pub(super) struct NotesUi {
    /// Made the first time the notes are opened, and kept while the window
    /// is: put away, the note the user was in is there when they open again.
    panel: Option<Entity<NotesPanel>>,
    open: bool,
    /// The keys are the panel's, until the user presses elsewhere.
    has_keys: bool,
    /// The width its edge is dragged to.
    dragged: Option<f32>,
}

impl NotesUi {
    pub(super) fn has_keys(&self) -> bool {
        self.open && self.has_keys
    }

    /// The user pressed elsewhere: the keys are no longer the panel's.
    pub(super) fn let_go_of_keys(&mut self) {
        self.has_keys = false;
    }
}

impl Shell {
    /// Whether the window shows the notes: all but a mini window do.
    fn shows_notes(&self) -> bool {
        !self.mini.is_on()
    }

    /// Opens the notes beside the page, their field ready to be typed in,
    /// or puts them away.
    pub(super) fn toggle_notes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.notes_ui.open {
            self.put_notes_away(cx);
        } else {
            self.open_notes(true, window, cx);
        }
        cx.notify();
    }

    /// Opens the notes on a new note, ready to be typed in.
    pub(super) fn new_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let panel = self.open_notes(true, window, cx);
        panel.update(cx, |panel, cx| panel.new_note(cx));
        cx.notify();
    }

    /// Opens the panel, in place of a web panel, and gives it the keys
    /// when asked `with_keys`.
    fn open_notes(
        &mut self,
        with_keys: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<NotesPanel> {
        let panel = match &self.notes_ui.panel {
            Some(panel) => panel.clone(),
            None => {
                let browser = self.browser.clone();
                let panel = cx.new(|cx| NotesPanel::new(browser, window, cx));
                cx.subscribe_in(&panel, window, Self::notes_said).detach();
                self.notes_ui.panel = Some(panel.clone());
                panel
            }
        };
        // One panel at a time beside the page.
        self.hide_web_panel(cx);
        self.notes_ui.open = true;
        if with_keys {
            self.notes_ui.has_keys = true;
            self.chat_ui.let_go_of_keys();
            // The keys go where they now belong.
            self.keyboard = None;
        }
        panel
    }

    /// Puts the panel away: what is written in it is kept.
    pub(super) fn put_notes_away(&mut self, cx: &mut Context<Self>) {
        if !self.notes_ui.open {
            return;
        }
        self.notes_ui.open = false;
        self.notes_ui.has_keys = false;
        self.keyboard = None;
        if let Some(panel) = &self.notes_ui.panel {
            panel.update(cx, |panel, cx| panel.put_away(cx));
        }
    }

    /// Adds `quote`, text the user selected in the page of `tab`, to the
    /// note open, or to a new note, with a link to the page; or, with no
    /// quote, a link to the page alone. The panel opens on that note, the
    /// keys left where they are.
    pub(super) fn add_to_notes(
        &mut self,
        tab: TabId,
        quote: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.session.tab(tab).filter(|tab| tab.has_page()) else {
            let said = "Only pages of the web can be added to notes";
            self.tell_for(Some(tab), said, None, None, NOTICE_TIME, cx);
            return;
        };
        let page = Source::new(page.url(), page.title());
        let into = match (&self.notes_ui.panel, self.notes_ui.open) {
            (Some(panel), true) => panel.read(cx).note_open(),
            _ => None,
        };
        let store = self.browser.read(cx).notes().clone();
        let id = store.update(cx, |store, cx| {
            store.change(
                |notes, now| match quote.as_deref().filter(|quote| !quote.trim().is_empty()) {
                    Some(quote) => notes.add_quote(into, quote, &page, now),
                    None => notes.add_page(into, &page, now),
                },
                cx,
            )
        });
        if self.shows_notes() {
            let panel = self.open_notes(false, window, cx);
            panel.update(cx, |panel, cx| panel.open_note(id, cx));
        } else {
            self.tell_for(Some(tab), "Added to notes", None, None, NOTICE_TIME, cx);
        }
        self.settle(window, cx);
    }

    /// Writes every note in one Markdown file in the downloads folder,
    /// listed with the downloads.
    pub(super) fn export_notes(&mut self, cx: &mut Context<Self>) {
        let tab = self.session.in_view_id();
        let clock = clock();
        let document = {
            let store = self.browser.read(cx).notes().read(cx);
            (!store.notes().is_empty()).then(|| store.notes().to_markdown(&clock))
        };
        let Some(document) = document else {
            self.tell_for(
                tab,
                "There are no notes to export",
                None,
                None,
                NOTICE_TIME,
                cx,
            );
            return;
        };
        let name = format!("Notes {}.md", clock.stamp(clock.now));
        let path = self.browser.read(cx).place_saved_file(&name);
        let size = document.len() as u64;
        let writing = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                if let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                // Never over a file that is there: a name taken since it
                // was chosen is not written.
                let mut file = std::fs::File::create_new(&path)?;
                std::io::Write::write_all(&mut file, document.as_bytes())?;
                file.sync_all()
            }
        });
        cx.spawn(async move |shell, cx| {
            let written = writing.await;
            // Fails only when the window is closing.
            let _ = shell.update(cx, |shell, cx| {
                let said = match written {
                    Ok(()) => {
                        shell.browser.update(cx, |browser, cx| {
                            browser.add_saved_file(path, size, cx);
                        });
                        "Notes exported to Downloads"
                    }
                    Err(error) => {
                        log::error!("the notes could not be exported: {error}");
                        "Couldn't export the notes"
                    }
                };
                shell.tell_for(tab, said, None, None, NOTICE_TIME, cx);
            });
        })
        .detach();
    }

    fn notes_said(
        &mut self,
        _: &Entity<NotesPanel>,
        event: &NotesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            NotesEvent::Open { url, peek } => {
                match self.session.active_id().filter(|_| *peek) {
                    Some(active) => self.peek(active, url),
                    None => {
                        self.session.open(url.clone(), Placement::End, true);
                    }
                }
                self.notes_ui.has_keys = false;
                self.keyboard = None;
                self.bar = None;
                self.settle(window, cx);
            }
            NotesEvent::Close => self.put_notes_away(cx),
            NotesEvent::Pressed => {
                if !self.notes_ui.has_keys {
                    self.notes_ui.has_keys = true;
                    self.chat_ui.let_go_of_keys();
                    self.keyboard = None;
                }
            }
            NotesEvent::Export => self.export_notes(cx),
        }
        cx.notify();
    }

    /// Gives the keys to the panel's field.
    pub(super) fn give_notes_keys(&self, window: &mut Window, cx: &mut gpui::App) {
        if let Some(panel) = &self.notes_ui.panel {
            panel.update(cx, |panel, cx| panel.take_keys(window, cx));
        }
    }

    /// The panel as it stands beside the page, its edge on its left, when
    /// it is open and `drawn`: no panel is beside a page that has the whole
    /// window.
    pub(super) fn notes_column(
        &mut self,
        drawn: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.notes_ui.open || !drawn || !self.shows_notes() {
            return None;
        }
        let panel = self.notes_ui.panel.clone()?;
        // The edge was let go: the width it was dragged to is kept, for
        // every window and for the web panels too.
        let resizing = cx.has_active_drag() && self.notes_ui.dragged.is_some();
        if !resizing && let Some(width) = self.notes_ui.dragged.take() {
            let mut settings = self.browser.read(cx).settings().clone();
            settings.web_panels.set_width(Some(width));
            cx.defer_in(window, move |shell, _, cx| {
                shell.change_settings(settings, cx)
            });
        }
        let width = self
            .notes_ui
            .dragged
            .unwrap_or_else(|| self.browser.read(cx).settings().web_panels.width());
        let colors = cx.theme().colors();
        let (hovered, on_hover) = motion::hover("notes-edge", window, cx);
        let rule = if resizing {
            Some(colors.accent)
        } else if hovered > 0. {
            Some(colors.ink_3)
        } else {
            None
        };
        let edge = div()
            .id("notes-edge")
            .flex_none()
            .w(px(EDGE))
            .h_full()
            .relative()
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
            .on_drag(NotesEdge, |_, _, _, cx| cx.new(|_| Empty))
            .on_click(cx.listener(|shell, event: &gpui::ClickEvent, _, cx| {
                // Twice, it is as wide as it first was.
                if event.click_count() == 2 {
                    let mut settings = shell.browser.read(cx).settings().clone();
                    settings.web_panels.set_width(None);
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
                .on_drag_move::<NotesEdge>(cx.listener(
                    move |shell, event: &DragMoveEvent<NotesEdge>, _, cx| {
                        let reach = event.bounds.right() - event.event.position.x;
                        let width = (f32::from(reach) - EDGE / 2.).clamp(LEAST_WIDTH, MOST_WIDTH);
                        shell.notes_ui.dragged = Some(width);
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
                        // the canvas, the panel's rounded corners would show
                        // what is behind the pages, the colour of the page
                        // in view.
                        .bg(crate::material::canvas(cx))
                        .track_focus(&self.notes_focus)
                        .child(panel),
                )
                .into_any_element(),
        )
    }

    /// The button of the notes in the strip of the panels: there with the
    /// strip, which shows for the notes once there are some, or they are
    /// open. `None` when it is not.
    pub(super) fn notes_tile(
        &self,
        with_panels: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.shows_notes() {
            return None;
        }
        let any = !self.browser.read(cx).notes().read(cx).notes().is_empty();
        if !(with_panels || any || self.notes_ui.open) {
            return None;
        }
        let colors = cx.theme().colors();
        let open = self.notes_ui.open;
        let under_menu = self.menu.is_some();
        let keys = navigation::shortcut(self.keymap(cx), Command::ToggleNotes);
        Some(
            div()
                .id("notes-tile")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(TOOL))
                .rounded(px(fndn::tokens::RADIUS_CONTROL))
                .cursor_pointer()
                .when(open, |tile| tile.bg(colors.hover_2))
                .when(!open, |tile| tile.hover(|tile| tile.bg(colors.inset)))
                .child(Icon::new(IconName::Notepad).size(px(16.)).color(if open {
                    colors.ink
                } else {
                    colors.ink_2
                }))
                .when(!under_menu, |tile| {
                    tile.tooltip(move |_, cx| {
                        Tooltip::build(Command::ToggleNotes.label(), keys.clone(), cx)
                    })
                })
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.toggle_notes(window, cx);
                    shell.settle(window, cx);
                }))
                .into_any_element(),
        )
    }
}
