//! What the user puts aside from a window and brings back: tabs saved as a
//! session, and what was closed.
//!
//! "Save tabs as session…" opens a card that names the session (the name
//! of the space and the day, to keep or type over) and says which tabs it
//! keeps: those of the space shown, or of every space of the window, and
//! whether they close once saved. "Open session…" opens a card that lists
//! the sessions, to open one in a new space or in the space shown, or to
//! delete one; the page `about:sessions` lists them too. Deleting one asks
//! first. See [`browser_core::saved_sessions`].
//!
//! Reopening what was closed reopens whichever closed last: the window's own
//! last closed tab, or the last normal window closed while the browser ran
//! on: see [`browser_core::closed_window`]. The history page and the
//! command bar list them all, to reopen any of them.

use super::{NOTICE_TIME, Shell};
use crate::{
    browser::Browser,
    history_page::{ClosedRow, Reopen as Listed},
    sessions_page::{self, SessionsAsk, SessionsPage},
};
use browser_core::{
    BuiltIn, Command,
    closed_window::{ClosedWindow, Reopen, next_to_reopen},
    saved_sessions::{self, OpenInto, SaveScope, SavedSessionId, tab_count_words, tabs_to_save},
    store,
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Checkbox, Dialog, EmptyState,
    EmptyStateSize, Field, IconName, InputGroup, SegmentedControl, Shape, TextField, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

/// How many closed tabs the history page lists.
const CLOSED_LISTED: usize = 5;
/// How tall the list of sessions in the card that opens one grows before
/// it scrolls.
const LIST_HEIGHT: f32 = 320.;
/// How wide the choices of the cards are.
const SEGMENT: f32 = 104.;

/// The cards that save and open sessions, and the question before one is
/// deleted.
pub(super) struct PutAsideUi {
    /// The name the session is saved under.
    name: Entity<TextField>,
    /// The name offered for it, while the user changed nothing of it.
    offered: String,
    scope: SaveScope,
    close_after: bool,
    /// The card that saves is up. It stays drawn as it fades.
    saving: bool,
    /// The card that opens a session is up.
    opening: bool,
    open_into: OpenInto,
    /// The session the user is asked whether to delete, and whether the
    /// card that opens one asked it, to go back to.
    deleting: Option<(SavedSessionId, bool)>,
    /// The words of that question: they stay while it fades.
    deleting_words: (String, String),
    /// The session being named anew in its card of `about:sessions`.
    renaming: Option<SavedSessionId>,
    /// The field it is named in.
    rename_field: Entity<TextField>,
}

impl PutAsideUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        Self {
            name: cx.new(|cx| TextField::new(window, cx).placeholder("Name")),
            offered: String::new(),
            scope: SaveScope::default(),
            close_after: false,
            saving: false,
            opening: false,
            open_into: OpenInto::default(),
            deleting: None,
            deleting_words: (String::new(), String::new()),
            renaming: None,
            rename_field: cx.new(|cx| TextField::new(window, cx).placeholder("Name")),
        }
    }

    /// Whether one of its cards or its question is up, or a session is
    /// being named anew: it has the keys, and the pages have no pointer.
    pub(super) fn is_open(&self) -> bool {
        self.saving || self.opening || self.deleting.is_some() || self.renaming.is_some()
    }

    /// Gives the keys to the field a session is named anew in. The cards
    /// and the question take them themselves as they open.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        if self.renaming.is_some() {
            let focus = self.rename_field.focus_handle(cx);
            if !focus.is_focused(window) {
                window.focus(&focus, cx);
            }
        }
    }
}

impl Shell {
    /// Runs a command about saved sessions.
    pub(super) fn run_put_aside(&mut self, command: Command, cx: &mut Context<Self>) {
        self.bar = None;
        match command {
            Command::SaveSession => self.open_save_card(cx),
            Command::OpenSession => {
                self.put_aside.opening = true;
                if self.session.is_private() {
                    self.put_aside.open_into = OpenInto::ShownSpace;
                }
            }
            Command::ShowSessions => self.show(BuiltIn::Sessions),
            _ => {}
        }
    }

    /// Opens the card that saves the tabs as a session, on the space shown
    /// unless the window has nothing to save there.
    fn open_save_card(&mut self, cx: &mut Context<Self>) {
        if self.session.is_private() {
            return self.tell_put_aside("Private tabs aren't saved", cx);
        }
        let shown =
            !saved_sessions::spaces_to_save(&self.session, SaveScope::ShownSpace).is_empty();
        let all = !saved_sessions::spaces_to_save(&self.session, SaveScope::AllSpaces).is_empty();
        let scope = match (shown, all) {
            (true, _) => SaveScope::ShownSpace,
            (false, true) => SaveScope::AllSpaces,
            (false, false) => return self.tell_put_aside("No tabs to save", cx),
        };
        let ui = &mut self.put_aside;
        ui.scope = scope;
        ui.close_after = false;
        ui.saving = true;
        self.offer_name(true, cx);
    }

    /// Puts in the field the name offered for what is saved, when the user
    /// has not typed one of their own, or `anew`.
    fn offer_name(&mut self, anew: bool, cx: &mut Context<Self>) {
        let offered =
            saved_sessions::offered_name(&self.session, self.put_aside.scope, &super::clock());
        let field = self.put_aside.name.clone();
        let typed = field.read(cx).text().to_string();
        if anew || typed == self.put_aside.offered {
            field.update(cx, |field, cx| {
                field.set_text(offered.clone(), cx);
                field.select_all(cx);
            });
        }
        self.put_aside.offered = offered;
    }

    /// Saves what the card says, and closes the tabs saved when it says so.
    fn save_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.put_aside.saving {
            return;
        }
        let scope = self.put_aside.scope;
        let spaces = saved_sessions::spaces_to_save(&self.session, scope);
        let closing: Vec<_> = self
            .session
            .spaces()
            .iter()
            .filter(|space| {
                scope == SaveScope::AllSpaces || space.id() == self.session.shown_space_id()
            })
            .flat_map(|space| tabs_to_save(&self.session, space.id()))
            .collect();
        let typed = self.put_aside.name.read(cx).text().to_string();
        let offered = self.put_aside.offered.clone();
        let saved = self.browser.update(cx, |browser, cx| {
            browser.change_saved_sessions(
                |sessions| {
                    let id = sessions.save(&typed, &offered, spaces, store::seconds_now())?;
                    sessions.get(id).map(|saved| saved.name.clone())
                },
                cx,
            )
        });
        self.put_aside.saving = false;
        let Some(name) = saved else {
            return self.settle(window, cx);
        };
        if self.put_aside.close_after {
            for tab in &closing {
                self.close_tab(*tab);
            }
        }
        let text = match self.put_aside.close_after {
            true => format!("Saved and closed {}", tab_count_words(closing.len())),
            false => format!("Saved “{name}”"),
        };
        self.tell_put_aside(text, cx);
        self.settle(window, cx);
    }

    fn close_save_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_aside.saving = false;
        self.settle(window, cx);
    }

    fn close_open_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_aside.opening = false;
        self.settle(window, cx);
    }

    /// Does what the page or the card that opens a session asked.
    pub(super) fn on_put_aside(&mut self, asked: SessionsAsk, cx: &mut Context<Self>) {
        match asked {
            SessionsAsk::Open(id, into) => {
                let saved = self.browser.read(cx).saved_sessions().get(id).cloned();
                if let Some(saved) = saved {
                    saved_sessions::open(&mut self.session, &saved, into);
                }
                self.put_aside.opening = false;
                self.bar = None;
            }
            SessionsAsk::Delete(id) => {
                let Some(saved) = self.browser.read(cx).saved_sessions().get(id) else {
                    return;
                };
                self.put_aside.deleting_words = (
                    format!("Delete “{}”?", saved.name),
                    format!(
                        "This deletes its {}. You can't undo this.",
                        tab_count_words(saved.tab_count())
                    ),
                );
                let from_card = std::mem::take(&mut self.put_aside.opening);
                self.put_aside.deleting = Some((id, from_card));
            }
            SessionsAsk::Rename(id) => {
                let Some(name) = self
                    .browser
                    .read(cx)
                    .saved_sessions()
                    .get(id)
                    .map(|saved| saved.name.clone())
                else {
                    return;
                };
                self.put_aside.renaming = Some(id);
                self.put_aside.rename_field.update(cx, |field, cx| {
                    field.set_text(name, cx);
                    field.select_all(cx);
                });
            }
            SessionsAsk::Renamed { keep } => {
                let Some(id) = self.put_aside.renaming.take() else {
                    return;
                };
                if keep {
                    let typed = self.put_aside.rename_field.read(cx).text().to_string();
                    self.browser.update(cx, |browser, cx| {
                        browser.change_saved_sessions(|sessions| sessions.rename(id, &typed), cx)
                    });
                }
            }
        }
    }

    /// Leaves the name of the session being named anew as it was once its
    /// page is no longer in view, or the session is gone: the keys are not
    /// to stay in a field no one sees.
    pub(super) fn forget_renaming_out_of_view(&mut self, cx: &App) {
        let Some(id) = self.put_aside.renaming else {
            return;
        };
        let shown =
            self.session.in_view().and_then(|tab| tab.built_in()) == Some(BuiltIn::Sessions);
        if !shown || self.browser.read(cx).saved_sessions().get(id).is_none() {
            self.put_aside.renaming = None;
        }
    }

    /// The user answered whether to delete the session they were asked
    /// about. Asked from the card that opens one, they are back there.
    fn answered_deleting(&mut self, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((id, from_card)) = self.put_aside.deleting.take() {
            if delete {
                self.browser
                    .update(cx, |browser, cx| browser.delete_saved_session(id, cx));
            }
            self.put_aside.opening = from_card;
        }
        self.settle(window, cx);
    }

    /// Tells `text` over what is in view, for a moment.
    fn tell_put_aside(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let tab = self.session.in_view_id();
        self.tell_for(tab, text, None, None, NOTICE_TIME, cx);
    }

    /// Reopens what was closed last: the window's own last closed tab, or
    /// the last normal window closed while the browser ran on, whichever
    /// closed last.
    pub(super) fn reopen_closed(&mut self, cx: &mut Context<Self>) {
        let now = store::seconds_now();
        let window_closed_at = self
            .browser
            .read(cx)
            .closed_window()
            .map(|closed| closed.closed_at);
        let tab_closed_at = self.session.last_closed_at(now);
        match next_to_reopen(tab_closed_at, window_closed_at) {
            Reopen::Tab => {
                self.session.reopen_closed();
            }
            Reopen::Window => {
                let browser = self.browser.clone();
                cx.defer(move |cx| {
                    let _ = Browser::reopen_closed_window(&browser, 0, Vec::new(), cx);
                });
            }
            Reopen::Nothing => {}
        }
    }

    /// Reopens what the history page's list of the closed names.
    pub(super) fn reopen_listed(
        &mut self,
        which: Listed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match which {
            Listed::Tab(back) => {
                self.session.reopen_closed_at(back);
            }
            Listed::Window(back) => {
                let browser = self.browser.clone();
                cx.defer(move |cx| {
                    let _ = Browser::reopen_closed_window(&browser, back, Vec::new(), cx);
                });
            }
        }
        self.settle(window, cx);
    }

    /// What the history page lists of what was closed: the normal windows
    /// closed while the browser ran, the last closed first, then the
    /// window's own tabs.
    pub(super) fn closed_rows(&self, cx: &App) -> Vec<ClosedRow> {
        let browser = self.browser.read(cx);
        let windows =
            browser
                .closed_windows()
                .enumerate()
                .map(|(back, closed)| ClosedRow::Window {
                    back,
                    label: closed.label(),
                    spaces: closed.spaces(),
                });
        let tabs = self
            .session
            .recently_closed(CLOSED_LISTED)
            .into_iter()
            .map(|tab| ClosedRow::Tab {
                back: tab.back,
                label: tab.label().to_string(),
                url: tab.url,
            });
        windows.chain(tabs).collect()
    }

    /// A normal window closes while the browser runs on: it is kept to be
    /// reopened whole, where it was on the screen. A private window, a mini
    /// window and an app's are never kept, nor a window the browser quits
    /// with, which is saved as open.
    pub(super) fn keep_closed_window(&mut self, cx: &mut Context<Self>) {
        if !self.shares() || self.closing_ends_browser(cx) {
            return;
        }
        let placement = self.placement.clone();
        if let Some(closed) = ClosedWindow::of(&self.session, placement, store::seconds_now()) {
            self.browser
                .update(cx, |browser, cx| browser.keep_closed_window(closed, cx));
        }
    }

    /// The page of the saved sessions.
    pub(super) fn sessions_page(&self, on_intent: super::IntentHandler, cx: &App) -> SessionsPage {
        let shared = self.browser.read(cx);
        let faces = sessions_page::faces(shared.saved_sessions().listed(), |site| {
            shared.icons().get(site).cloned()
        });
        SessionsPage::new(faces, super::clock(), !self.session.is_private(), on_intent).renaming(
            self.put_aside
                .renaming
                .map(|id| (id, self.put_aside.rename_field.clone())),
        )
    }

    /// The cards of the saved sessions and the question before one is
    /// deleted, drawn over everything while they are up and while they
    /// fade.
    pub(super) fn put_aside_dialogs(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        vec![
            self.save_card(cx).into_any_element(),
            self.open_card(cx).into_any_element(),
            self.deleting_dialog(cx).into_any_element(),
        ]
    }

    fn save_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let ui = &self.put_aside;
        let shell = cx.weak_entity();
        let with_shell = move |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| act(shell, window, cx)).ok();
            }
        };
        let close = with_shell(Shell::close_save_card);
        let save = with_shell(Shell::save_session);
        let name_focus = ui.name.read(cx).focus_handle(cx);
        let spaces = saved_sessions::spaces_to_save(&self.session, ui.scope);
        let count: usize = spaces.iter().map(|space| space.tabs.len()).sum();
        let description = match (ui.scope, spaces.as_slice()) {
            (SaveScope::ShownSpace, [space]) => {
                format!("{} of “{}”", tab_count_words(count), space.name)
            }
            (_, spaces) => format!("{} in {} spaces", tab_count_words(count), spaces.len()),
        };
        let name = Field::new(
            "save-session-name-label",
            "Name",
            InputGroup::new("save-session-name", ui.name.clone()),
        )
        .focus(&name_focus);
        let several = self.session.spaces().len() > 1;
        let scope = several.then(|| {
            let shell = cx.weak_entity();
            let control = SegmentedControl::new(
                "save-session-scope",
                match ui.scope {
                    SaveScope::ShownSpace => 0,
                    SaveScope::AllSpaces => 1,
                },
            )
            .shape(Shape::Rounded)
            .segment_width(px(SEGMENT))
            .option("This space")
            .option("All spaces")
            .on_change(move |at, _, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.put_aside.scope = match at {
                            0 => SaveScope::ShownSpace,
                            _ => SaveScope::AllSpaces,
                        };
                        shell.offer_name(false, cx);
                        cx.notify();
                    })
                    .ok();
            });
            Field::new("save-session-scope-label", "Tabs", hugging(control))
        });
        let close_after = Checkbox::new("save-session-close", ui.close_after)
            .label("Close tabs after saving")
            .on_change({
                let shell = cx.weak_entity();
                move |on, _, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.put_aside.close_after = on;
                            cx.notify();
                        })
                        .ok();
                }
            });
        let ready = count > 0;
        Dialog::new("save-session", ui.saving)
            .title("Save tabs as session")
            .description(description)
            .first_focus(&name_focus)
            .on_dismiss(close.clone())
            .on_submit({
                let save = save.clone();
                move |window, cx| {
                    if ready {
                        save(window, cx)
                    }
                }
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_4))
                    .child(name)
                    .children(scope)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SPACE_1))
                            .child(close_after)
                            .child(
                                div()
                                    .pl(px(24.))
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child("Pinned tabs and favorites stay"),
                            ),
                    ),
            )
            .action(
                Button::new("save-session-cancel")
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .action(
                Button::new("save-session-save")
                    .label("Save")
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .disabled(!ready)
                    .on_click(move |_, window, cx| save(window, cx)),
            )
    }

    fn open_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let ui = &self.put_aside;
        let shell = cx.weak_entity();
        let close = {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| shell.close_open_card(window, cx))
                    .ok();
            }
        };
        let ask = {
            let shell = shell.clone();
            move |asked: SessionsAsk| {
                let shell = shell.clone();
                move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.on_put_aside(asked, cx);
                            shell.settle(window, cx);
                        })
                        .ok();
                }
            }
        };
        let browser = self.browser.read(cx);
        let clock = super::clock();
        let into = ui.open_into;
        let sessions = browser.saved_sessions().listed();
        let rows: Vec<AnyElement> = sessions
            .iter()
            .enumerate()
            .map(|(place, saved)| {
                let id = saved.id.as_u64() as usize;
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .py(px(tokens::SPACE_2))
                    .when(place > 0, |row| row.border_t_1().border_color(colors.line))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .id(("open-session-name", id))
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .cursor_pointer()
                                    .hover(|name| name.underline())
                                    .on_click(ask(SessionsAsk::Open(saved.id, into)))
                                    .child(SharedString::from(saved.name.clone())),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(format!(
                                        "{} · {}",
                                        saved.summary(),
                                        clock.when(saved.saved_at)
                                    )),
                            ),
                    )
                    .child(
                        Button::new(("open-session-open", id))
                            .label("Open")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(ask(SessionsAsk::Open(saved.id, into))),
                    )
                    .child(
                        Button::new(("open-session-delete", id))
                            .icon(IconName::Trash)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .muted()
                            .tooltip("Delete", None::<SharedString>)
                            .on_click(ask(SessionsAsk::Delete(saved.id))),
                    )
                    .into_any_element()
            })
            .collect();
        let list = match rows.is_empty() {
            true => EmptyState::new("No saved sessions")
                .hint("Save the tabs of a space to open them again later.")
                .icon(IconName::BookmarkSimple)
                .size(EmptyStateSize::Block)
                .into_any_element(),
            false => div()
                .id("open-session-list")
                .flex()
                .flex_col()
                .max_h(px(LIST_HEIGHT))
                .overflow_y_scroll()
                .children(rows)
                .into_any_element(),
        };
        let place = (!self.session.is_private() && !sessions.is_empty()).then(|| {
            let shell = shell.clone();
            let control = SegmentedControl::new(
                "open-session-into",
                match into {
                    OpenInto::NewSpace => 0,
                    OpenInto::ShownSpace => 1,
                },
            )
            .shape(Shape::Rounded)
            .segment_width(px(SEGMENT))
            .option("New space")
            .option("This space")
            .on_change(move |at, _, cx| {
                shell
                    .update(cx, |shell, cx| {
                        shell.put_aside.open_into = match at {
                            0 => OpenInto::NewSpace,
                            _ => OpenInto::ShownSpace,
                        };
                        cx.notify();
                    })
                    .ok();
            });
            Field::new("open-session-into-label", "Open in", hugging(control))
        });
        let show_all = {
            let shell = shell.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.put_aside.opening = false;
                        shell.run(Command::ShowSessions, window, cx);
                    })
                    .ok();
            }
        };
        Dialog::new("open-session", ui.opening)
            .title("Open session")
            .on_dismiss(close.clone())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_4))
                    .children(place)
                    .child(list),
            )
            .action(
                Button::new("open-session-show-all")
                    .label("Show all")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(show_all),
            )
            .action(
                Button::new("open-session-close")
                    .label("Close")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
    }

    /// The question asked before a saved session is deleted.
    fn deleting_dialog(&self, cx: &mut Context<Self>) -> AlertDialog {
        let shell = cx.weak_entity();
        let answer = move |delete: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| shell.answered_deleting(delete, window, cx))
                    .ok();
            }
        };
        let (title, description) = &self.put_aside.deleting_words;
        AlertDialog::new("delete-session", self.put_aside.deleting.is_some())
            .title(title.clone())
            .description(description.clone())
            .action("Delete session")
            .danger()
            .on_cancel(answer(false))
            .on_action(answer(true))
    }
}

/// `control` as wide as its choices, not as the card.
fn hugging(control: SegmentedControl) -> gpui::Div {
    div().flex().child(control)
}
