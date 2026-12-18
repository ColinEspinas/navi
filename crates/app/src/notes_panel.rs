//! The notes panel: the user's notes in a column beside the page, as
//! Vivaldi's notes panel and Arc's notes have them. It shows the list of
//! notes, the one edited last first, with a field that searches them, or
//! one note in its editor.
//!
//! The editor is plain text: the Markdown typed in it shows as typed, and
//! the list reads titles and snippets without its marks. What is typed goes
//! into the notes as it is typed ([`NotesStore`] writes them soon after).
//! A note begun and left with nothing written in it is not kept.
//!
//! The panel changes nothing of the window: it tells the shell what the
//! user asked for (open a link, close, export) with [`NotesEvent`].

use crate::{
    browser::Browser,
    notes::NotesStore,
    system,
    tab_face::{SITE_ICON, TOOL, tool},
};
use browser_core::{
    address,
    calendar::Clock,
    notes::{self, Note},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, EmptyState, EmptyStateSize, Icon,
    IconName, InputGroup, TextArea, TextAreaEvent, TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ObjectFit,
    ParentElement as _, Pixels, Render, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, StyledImage as _, Task, Window, canvas, div, img,
    prelude::FluentBuilder as _, px,
};
use std::time::Duration;

/// How long a deleted note can be put back from the list.
const UNDO_TIME: Duration = Duration::from_secs(10);
/// The head of the panel, as tall as the chat's.
const HEAD: f32 = 44.;
/// The icon of a site in a row of the list.
const ROW_ICON: f32 = 12.;
/// The room kept under the editor's text.
const EDITOR_FOOT: f32 = tokens::SPACE_3;
/// The most links the editor lists under the note.
const LINKS: usize = 6;

pub enum NotesEvent {
    /// Opens this address in a new tab, or in a peek over the tab in view.
    Open { url: String, peek: bool },
    /// Puts the panel away.
    Close,
    /// The user pressed in the panel: the keys are its own.
    Pressed,
    /// Writes every note in a file in the downloads.
    Export,
}

/// What the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    List,
    /// A new note, kept once something is written in it.
    Draft,
    Note(u64),
}

pub struct NotesPanel {
    browser: Entity<Browser>,
    store: Entity<NotesStore>,
    search: Entity<TextField>,
    editor: Entity<TextArea>,
    view: View,
    /// The note deleted last, which the list offers to put back for a
    /// while.
    deleted: Option<Note>,
    forget_deleted: Option<Task<()>>,
    list_scroll: ScrollHandle,
    /// Has the keys on a list with no notes, which has no search to type
    /// in: Tab goes on to what the panel offers.
    keys: FocusHandle,
}

impl EventEmitter<NotesEvent> for NotesPanel {}

impl Focusable for NotesPanel {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match self.view {
            View::List if self.store.read(cx).notes().is_empty() => self.keys.clone(),
            View::List => self.search.focus_handle(cx),
            View::Draft | View::Note(_) => self.editor.focus_handle(cx),
        }
    }
}

impl NotesPanel {
    pub fn new(browser: Entity<Browser>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = browser.read(cx).notes().clone();
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search notes"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        let editor = cx.new(|cx| TextArea::new(window, cx).placeholder("Write a note"));
        cx.subscribe(&editor, |panel, _, event, cx| {
            if let TextAreaEvent::Changed = event {
                panel.typed(cx);
            }
        })
        .detach();
        // The notes change in other windows too, and from the pages.
        cx.observe(&store, |panel, _, cx| panel.follow_store(cx))
            .detach();
        Self {
            browser,
            store,
            search,
            editor,
            view: View::List,
            deleted: None,
            forget_deleted: None,
            list_scroll: ScrollHandle::new(),
            keys: cx.focus_handle(),
        }
    }

    /// The note in the editor, if one is: what is added from a page goes
    /// at its end.
    pub fn note_open(&self) -> Option<u64> {
        match self.view {
            View::Note(id) => Some(id),
            View::List | View::Draft => None,
        }
    }

    /// Shows the note `id` in the editor.
    pub fn open_note(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.view == View::Note(id) {
            return;
        }
        self.leave_note(cx);
        let Some(text) = self
            .store
            .read(cx)
            .notes()
            .get(id)
            .map(|note| note.text.clone())
        else {
            return;
        };
        self.editor
            .update(cx, |editor, cx| editor.set_text(text, cx));
        self.view = View::Note(id);
        cx.notify();
    }

    /// Shows a new note in the editor, with nothing written in it.
    pub fn new_note(&mut self, cx: &mut Context<Self>) {
        self.leave_note(cx);
        self.editor.update(cx, |editor, cx| editor.set_text("", cx));
        self.view = View::Draft;
        cx.notify();
    }

    /// Goes back to the list of the notes.
    pub fn show_list(&mut self, cx: &mut Context<Self>) {
        self.leave_note(cx);
        self.view = View::List;
        cx.notify();
    }

    /// The panel is put away: a note left blank is not kept.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        if let View::Note(id) = self.view
            && self.is_blank(id, cx)
        {
            self.show_list(cx);
        }
    }

    /// Gives the keys to the field the user writes in: the editor's, or
    /// the search's on the list.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let field = self.focus_handle(cx);
        if !field.is_focused(window) {
            window.focus(&field, cx);
        }
    }

    fn is_blank(&self, id: u64, cx: &App) -> bool {
        self.store
            .read(cx)
            .notes()
            .get(id)
            .is_some_and(Note::is_blank)
    }

    /// Leaves the note in the editor: one with nothing written in it goes.
    fn leave_note(&mut self, cx: &mut Context<Self>) {
        if let View::Note(id) = self.view
            && self.is_blank(id, cx)
        {
            self.store.update(cx, |store, cx| {
                store.change(|notes, _| notes.remove(id), cx);
            });
        }
    }

    /// What is typed goes into the note: a new one is kept from its first
    /// letter.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().to_string();
        match self.view {
            View::Draft if !text.trim().is_empty() => {
                let id = self.store.update(cx, |store, cx| {
                    store.change(|notes, now| notes.add(&text, None, now), cx)
                });
                self.view = View::Note(id);
            }
            View::Note(id) => {
                let changed = self
                    .store
                    .read(cx)
                    .notes()
                    .get(id)
                    .is_some_and(|note| note.text != text);
                if changed {
                    self.store.update(cx, |store, cx| {
                        store.change(|notes, now| notes.set_text(id, &text, now), cx);
                    });
                }
            }
            View::Draft | View::List => {}
        }
        cx.notify();
    }

    /// The notes changed: the note in the editor shows what it now holds,
    /// as another window or a page added to it, and is left once it is
    /// gone.
    fn follow_store(&mut self, cx: &mut Context<Self>) {
        if let View::Note(id) = self.view {
            let text = self
                .store
                .read(cx)
                .notes()
                .get(id)
                .map(|note| note.text.clone());
            match text {
                None => self.view = View::List,
                Some(text) => {
                    let editor = self.editor.read(cx);
                    if editor.text() != text && !editor.is_composing() {
                        self.editor
                            .update(cx, |editor, cx| editor.set_text(text, cx));
                    }
                }
            }
        }
        cx.notify();
    }

    /// Deletes the note `id`: the list offers to put it back for a while.
    fn delete(&mut self, id: u64, cx: &mut Context<Self>) {
        let removed = self.store.update(cx, |store, cx| {
            store.change(|notes, _| notes.remove(id), cx)
        });
        if self.view == View::Note(id) {
            self.view = View::List;
        }
        // A blank note is not worth putting back.
        self.deleted = removed.filter(|note| !note.is_blank());
        self.forget_deleted = self.deleted.is_some().then(|| {
            cx.spawn(async move |panel, cx| {
                cx.background_executor().timer(UNDO_TIME).await;
                let _ = panel.update(cx, |panel, cx| {
                    panel.deleted = None;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    /// Puts back the note deleted last.
    fn undo_delete(&mut self, cx: &mut Context<Self>) {
        if let Some(note) = self.deleted.take() {
            self.forget_deleted = None;
            self.store.update(cx, |store, cx| {
                store.change(|notes, _| notes.restore(note), cx)
            });
        }
        cx.notify();
    }

    /// A press in the editor: with Ctrl held (Cmd on a Mac), the link under
    /// it opens in a new tab, or in a peek with Shift held too.
    fn pressed_in_editor(
        &mut self,
        event: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.modifiers.secondary(cx) {
            return;
        }
        let editor = self.editor.read(cx);
        let offset = editor.offset_at(event.position);
        if let Some(url) = notes::link_at(editor.text(), offset) {
            cx.emit(NotesEvent::Open {
                url,
                peek: event.modifiers.shift,
            });
        }
    }

    /// Makes the editor as tall as the room it was given, in lines: `height`
    /// is that of its box, with the room kept under it.
    fn fit_editor(&mut self, height: Pixels, line_height: Pixels, cx: &mut Context<Self>) {
        if line_height <= px(0.) {
            return;
        }
        let room = height - px(EDITOR_FOOT);
        let lines = (room / line_height).floor().max(1.) as usize;
        self.editor
            .update(cx, |editor, cx| editor.set_most_lines(lines, cx));
    }

    fn site_icon(&self, site: &str, size: f32, cx: &App) -> AnyElement {
        match self.browser.read(cx).icons().get(site).cloned() {
            Some(icon) => img(icon)
                .flex_none()
                .size(px(size))
                .rounded(px(3.))
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => Icon::new(IconName::Globe)
                .size(px(size))
                .color(cx.theme().colors().ink_3)
                .into_any_element(),
        }
    }

    fn head(&self, window: &mut Window, cx: &mut Context<Self>) -> gpui::Div {
        let colors = cx.theme().colors();
        let close = tool("notes-close", IconName::X)
            .tooltip("Close", None::<SharedString>)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(NotesEvent::Close)));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(tokens::SPACE_1))
            .h(px(HEAD))
            .pl(px(tokens::SPACE_3))
            .pr(px(tokens::SPACE_2));
        match self.view {
            View::List => head
                .child(
                    Icon::new(IconName::Notepad)
                        .size(px(15.))
                        .color(colors.ink_2),
                )
                .child(
                    div()
                        .flex_1()
                        .pl(px(tokens::SPACE_1))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Notes"),
                )
                .child(
                    tool("notes-export", IconName::UploadSimple)
                        .tooltip("Export to Downloads", None::<SharedString>)
                        .disabled(self.store.read(cx).notes().is_empty())
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(NotesEvent::Export))),
                )
                .child(
                    tool("notes-new", IconName::NotePencil)
                        .tooltip("New note", None::<SharedString>)
                        .on_click(cx.listener(|panel, _, window, cx| {
                            panel.new_note(cx);
                            panel.take_keys(window, cx);
                        })),
                )
                .child(close),
            View::Draft | View::Note(_) => {
                let note = match self.view {
                    View::Note(id) => self.store.read(cx).notes().get(id).cloned(),
                    _ => None,
                };
                let source = note.as_ref().and_then(|note| note.source.clone());
                let taken_on = source.map(|source| {
                    let url = source.url.clone();
                    div()
                        .id("notes-source")
                        .map(|chip| {
                            fndn::focus::pressable(
                                chip,
                                &"notes-source".into(),
                                tokens::RADIUS_CONTROL,
                                window,
                                cx,
                            )
                        })
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .px(px(6.))
                        .h(px(TOOL))
                        .rounded(px(tokens::RADIUS_CONTROL))
                        .cursor_pointer()
                        .hover(|chip| chip.bg(colors.hover))
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(self.site_icon(source.site(), SITE_ICON - 2., cx))
                        .child(div().min_w_0().truncate().child(source.name().to_string()))
                        .tooltip({
                            let title = match source.title.trim() {
                                "" => source.url.clone(),
                                title => title.to_string(),
                            };
                            move |_, cx| fndn::Tooltip::build(title.clone(), None, cx)
                        })
                        .on_click(cx.listener(move |_, event: &gpui::ClickEvent, _, cx| {
                            cx.emit(NotesEvent::Open {
                                url: url.clone(),
                                peek: event.modifiers().shift,
                            });
                        }))
                });
                let delete = note.map(|note| {
                    let id = note.id;
                    tool("notes-delete", IconName::Trash)
                        .tooltip("Delete note", None::<SharedString>)
                        .on_click(cx.listener(move |panel, _, window, cx| {
                            panel.delete(id, cx);
                            panel.take_keys(window, cx);
                        }))
                });
                head.pl(px(tokens::SPACE_2))
                    .child(
                        tool("notes-back", IconName::ArrowLeft)
                            .tooltip("All notes", None::<SharedString>)
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.show_list(cx);
                                panel.take_keys(window, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .justify_center()
                            .children(taken_on),
                    )
                    .children(delete)
                    .child(close)
            }
        }
    }

    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let store = self.store.read(cx);
        let query = self.search.read(cx).text().to_string();
        let found: Vec<Note> = store
            .notes()
            .matching(&query)
            .into_iter()
            .cloned()
            .collect();
        let any = !store.notes().is_empty();
        let clock = Clock {
            now: system::now(),
            utc_offset: system::utc_offset(),
        };
        let undo = self.deleted.as_ref().map(|_| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .mx(px(tokens::SPACE_2))
                .mb(px(tokens::SPACE_2))
                .h(px(36.))
                .pl(px(tokens::SPACE_3))
                .pr(px(4.))
                .rounded(px(tokens::RADIUS_CONTROL))
                .bg(colors.inset)
                .child(
                    div()
                        .flex_1()
                        .text_color(colors.ink_2)
                        .child("Note deleted"),
                )
                .child(
                    Button::new("notes-undo")
                        .label("Undo")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .on_click(cx.listener(|panel, _, _, cx| panel.undo_delete(cx))),
                )
        });
        let search = div()
            .flex_none()
            .px(px(tokens::SPACE_2))
            .pb(px(tokens::SPACE_2))
            .child(
                InputGroup::new("notes-search", self.search.clone())
                    .start(IconName::MagnifyingGlass),
            );
        let body = if found.is_empty() {
            let empty = if any {
                EmptyState::new("No notes match").hint("Try other words.")
            } else {
                EmptyState::new("No notes yet")
                    .hint("Write one, or select text on a page and choose Add to notes.")
                    .action(
                        Button::new("notes-first")
                            .label("New note")
                            .icon(IconName::NotePencil)
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Sm)
                            .on_click(cx.listener(|panel, _, window, cx| {
                                panel.new_note(cx);
                                panel.take_keys(window, cx);
                            })),
                    )
            };
            div()
                .flex()
                .flex_col()
                .flex_1()
                .justify_center()
                .px(px(tokens::SPACE_4))
                .pb(px(HEAD))
                .child(empty.icon(IconName::Notepad).size(EmptyStateSize::Block))
                .into_any_element()
        } else {
            let rows: Vec<AnyElement> = found
                .iter()
                .map(|note| self.row(note, &clock, window, cx))
                .collect();
            div()
                .id("notes-list")
                .flex()
                .flex_col()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&self.list_scroll)
                .px(px(tokens::SPACE_1))
                .pb(px(tokens::SPACE_2))
                .children(rows)
                .into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .when(any, |list| list.child(search))
            .children(undo)
            .child(body)
            .into_any_element()
    }

    /// A row of the list: the note's title, a snippet of what follows, the
    /// site it was taken on and when it was edited.
    fn row(
        &self,
        note: &Note,
        clock: &Clock,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = cx.theme().colors();
        let id = note.id;
        let snippet = note.snippet();
        let site = note
            .source
            .as_ref()
            .map(|source| (source.site().to_string(), source.name().to_string()));
        let when = clock.when(note.edited / 1000);
        let meta = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .min_w_0()
            .text_size(px(tokens::TEXT_XS))
            .text_color(colors.ink_3)
            .when_some(site, |meta, (site, name)| {
                meta.child(self.site_icon(&site, ROW_ICON, cx))
                    .child(div().min_w_0().truncate().child(name))
                    .child("·")
            })
            .child(div().flex_none().child(when));
        div()
            .id(("note", id))
            .map(|row| {
                fndn::focus::pressable(
                    row,
                    &("note", id as usize).into(),
                    tokens::RADIUS_CONTROL,
                    window,
                    cx,
                )
            })
            .flex()
            .flex_col()
            .gap(px(2.))
            .px(px(tokens::SPACE_2 + 2.))
            .py(px(tokens::SPACE_2))
            .rounded(px(tokens::RADIUS_CONTROL))
            .cursor_pointer()
            .hover(|row| row.bg(colors.hover))
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(colors.ink)
                    .child(note.title()),
            )
            .when(!snippet.is_empty(), |row| {
                row.child(div().truncate().text_color(colors.ink_2).child(snippet))
            })
            .child(meta)
            .on_click(cx.listener(move |panel, _, window, cx| {
                panel.open_note(id, cx);
                panel.take_keys(window, cx);
            }))
            .into_any_element()
    }

    fn editor_view(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let panel = cx.weak_entity();
        let text = self.editor.read(cx).text().to_string();
        let mut links: Vec<String> = Vec::new();
        for (at, _) in text.match_indices("http") {
            if let Some(url) = notes::link_at(&text, at)
                && !links.contains(&url)
            {
                links.push(url);
            }
        }
        let more = links.len().saturating_sub(LINKS);
        let chips: Vec<AnyElement> = links
            .iter()
            .take(LINKS)
            .enumerate()
            .map(|(at, url)| {
                let site = address::site_of(url).to_string();
                let url = url.clone();
                div()
                    .id(("note-link", at))
                    .map(|chip| {
                        fndn::focus::pressable(
                            chip,
                            &("note-link", at).into(),
                            tokens::RADIUS_CHIP,
                            window,
                            cx,
                        )
                    })
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .max_w_full()
                    .h(px(24.))
                    .px(px(tokens::SPACE_2))
                    .rounded(px(tokens::RADIUS_CHIP))
                    .bg(colors.inset)
                    .cursor_pointer()
                    .hover(|chip| chip.bg(colors.hover_2))
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink_2)
                    .child(self.site_icon(&site, ROW_ICON, cx))
                    .child(div().min_w_0().truncate().child(site))
                    .tooltip({
                        let url = url.clone();
                        move |_, cx| fndn::Tooltip::build(url.clone(), None, cx)
                    })
                    .on_click(cx.listener(move |_, event: &gpui::ClickEvent, _, cx| {
                        cx.emit(NotesEvent::Open {
                            url: url.clone(),
                            peek: event.modifiers().shift,
                        });
                    }))
                    .into_any_element()
            })
            .collect();
        let links = (!chips.is_empty()).then(|| {
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .gap(px(6.))
                .px(px(tokens::SPACE_3))
                .py(px(tokens::SPACE_2))
                .border_t_1()
                .border_color(colors.line_soft)
                .children(chips)
                .when(more > 0, |row| {
                    row.child(
                        div()
                            .flex()
                            .items_center()
                            .h(px(24.))
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_3)
                            .child(format!("+{more}")),
                    )
                })
        });
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id("note-editor")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .px(px(tokens::SPACE_4))
                    .pb(px(EDITOR_FOOT))
                    .text_size(px(tokens::TEXT_MD))
                    .cursor_text()
                    .child(
                        canvas(
                            move |bounds, window, cx| {
                                let line_height = window.line_height();
                                let _ = panel.update(cx, |panel, cx| {
                                    panel.fit_editor(bounds.size.height, line_height, cx)
                                });
                            },
                            |_, (), _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full(),
                    )
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed_in_editor))
                            .child(self.editor.clone()),
                    ),
            )
            .children(links)
            .into_any_element()
    }
}

impl Render for NotesPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let body = match self.view {
            View::List => self.list(window, cx),
            View::Draft | View::Note(_) => self.editor_view(window, cx),
        };
        div()
            .id("notes")
            .track_focus(&self.keys)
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
                cx.listener(|panel, _, window, cx| {
                    // A press on what takes no keys leaves them in the
                    // panel's field, not with the window.
                    if !window.default_prevented() {
                        panel.take_keys(window, cx);
                        window.prevent_default();
                    }
                    cx.emit(NotesEvent::Pressed);
                }),
            )
            .child(self.head(window, cx))
            .child(body)
    }
}
