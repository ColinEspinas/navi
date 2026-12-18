//! The passwords page: the password managers the user connects, 1Password
//! and Bitwarden, where each stands, the logins they keep (without their
//! passwords) to open in the manager, whether the browser offers to save a
//! password and the sites it never offers for, and the logins older
//! versions kept, to move into a manager.
//!
//! The page shows no password and changes none: that is the manager's.
//! Opening the page asks nothing of 1Password, whose app would ask the user
//! to approve the browser: the user unlocks it with a button. Connecting a
//! manager, signing in to it and unlocking it happen in a dialog (see
//! [`connecting`]).
//!
//! The page outlives the tab it is shown in: the shell starts it over when
//! it is opened anew.

mod connecting;

use crate::{
    built_in_page::{self, card},
    passwords::{self, Passwords, State},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    passwords::{
        LoginOrigin,
        manager::{Entry, ManagerId, Problem},
    },
};
use connecting::{Connecting, ConnectingEvent};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, CardFooter,
    EmptyState, EmptyStateSize, Icon, IconName, InputGroup, PageHeader, Shape, Spinner, Switch,
    TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The height of a login's row in the list: a table's row.
const ROW_HEIGHT: f32 = 35.;
const SITE_ICON: f32 = 16.;
/// The most logins the list shows at once: a search finds the rest.
const SHOWN_AT_MOST: usize = 200;

/// A login on this device, open to see and change its password.
struct Editing {
    entry: Entry,
    username: String,
    password: Entity<TextField>,
    /// Whether the password is shown rather than hidden.
    shown: bool,
    /// Why the last change was not saved.
    problem: Option<String>,
}

/// The width of the names of the fields of a login.
const LABEL_WIDTH: f32 = 96.;

/// What the user is asked to confirm.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirm {
    /// Deleting the copies of the file of the logins on this device set
    /// aside.
    DeleteCopies,
    /// Deleting a login kept on this device.
    DeleteLogin(Entry),
}

pub struct PasswordsPage {
    passwords: Entity<Passwords>,
    /// Where the icons of sites are kept, for the rows of logins.
    browser: gpui::WeakEntity<crate::browser::Browser>,
    /// The settings, as the page was last drawn with them.
    settings: Settings,
    on_intent: Option<IntentHandler>,
    search: Entity<TextField>,
    /// The dialog that connects a manager, or unlocks it.
    connecting: Entity<Connecting>,
    confirming: Option<Confirm>,
    /// What the last import came to.
    imported: Option<String>,
    /// The login on this device being looked at or changed.
    editing: Option<Editing>,
    /// The managers were checked since the page was opened.
    checked: bool,
}

impl PasswordsPage {
    pub fn new(
        passwords: Entity<Passwords>,
        browser: gpui::WeakEntity<crate::browser::Browser>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search logins"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        let connecting = cx.new(|cx| Connecting::new(passwords.clone(), window, cx));
        cx.subscribe_in(&connecting, window, Self::connecting_said)
            .detach();
        cx.observe(&passwords, |_, _, cx| cx.notify()).detach();
        Self {
            passwords,
            browser,
            settings: Settings::default(),
            on_intent: None,
            search,
            connecting,
            confirming: None,
            imported: None,
            editing: None,
            checked: false,
        }
    }

    /// What the page is drawn with this time: the settings and how to
    /// change them.
    pub fn follow(&mut self, settings: &Settings, on_intent: IntentHandler) {
        if self.settings != *settings {
            self.settings = settings.clone();
        }
        self.on_intent = Some(on_intent);
    }

    /// Starts over, for a page opened anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.confirming = None;
        self.checked = false;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.connecting
            .update(cx, |connecting, cx| connecting.close(cx));
        cx.notify();
    }

    fn intend(&self, intent: Intent, window: &mut Window, cx: &mut App) {
        if let Some(on_intent) = &self.on_intent {
            on_intent(intent, window, cx);
        }
    }

    fn change_settings(&self, edit: impl FnOnce(&mut Settings), window: &mut Window, cx: &mut App) {
        let mut changed = self.settings.clone();
        edit(&mut changed);
        self.intend(Intent::ChangeSettings(changed), window, cx);
    }

    /// The dialog connected a manager, or asks for a tab.
    fn connecting_said(
        &mut self,
        _: &Entity<Connecting>,
        event: &ConnectingEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ConnectingEvent::Connected(ManagerId::Bitwarden, _) => self.change_settings(
                |settings| settings.password_managers.bitwarden = true,
                window,
                cx,
            ),
            ConnectingEvent::Connected(ManagerId::Local, _) => {}
            ConnectingEvent::Connected(ManagerId::OnePassword, place) => {
                let place = place.clone();
                self.change_settings(
                    |settings| settings.password_managers.one_password = place,
                    window,
                    cx,
                );
            }
            ConnectingEvent::Open(link) => {
                self.intend(Intent::OpenInNewTab(link.clone()), window, cx)
            }
        }
    }

    /// A handler of a press that changes the page.
    fn on(
        view: &WeakEntity<Self>,
        act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let view = view.clone();
        move |_, window, cx| {
            let _ = view.update(cx, |view, cx| act(view, window, cx));
        }
    }

    /// Opens `entry` in its manager, in a new tab.
    /// Opens `entry`, a login on this device, to see and change.
    fn edit(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let revealing = self
            .passwords
            .update(cx, |passwords, cx| passwords.reveal(&entry, cx));
        cx.spawn_in(window, async move |view, cx| {
            let revealed = revealing.await;
            let _ = view.update_in(cx, |view, window, cx| {
                let revealed = match revealed {
                    Ok(revealed) => revealed,
                    Err(problem) => {
                        log::error!("a login on this device was not revealed: {problem}");
                        return;
                    }
                };
                let password = cx.new(|cx| {
                    let mut field = TextField::new(window, cx).masked(true);
                    field.set_text(revealed.password.expose().to_string(), cx);
                    field
                });
                view.editing = Some(Editing {
                    entry,
                    username: revealed.username,
                    password,
                    shown: false,
                    problem: None,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// Saves the password typed in the login open.
    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_mut() else {
            return;
        };
        let password = editing.password.read(cx).text().to_string();
        if password.is_empty() {
            editing.problem = Some("Type a password.".into());
            cx.notify();
            return;
        }
        let entry = editing.entry.clone();
        let saving = self.passwords.update(cx, |passwords, cx| {
            passwords.update(&entry, browser_core::passwords::Secret::new(password), cx)
        });
        cx.spawn(async move |view, cx| {
            let saved = saving.await;
            let _ = view.update(cx, |view, cx| {
                match saved {
                    Ok(()) => view.editing = None,
                    Err(problem) => {
                        if let Some(editing) = view.editing.as_mut() {
                            editing.problem = Some(passwords::told(ManagerId::Local, &problem));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The login open: its name, its password, hidden until asked, and
    /// what can be done with it.
    fn editor(&self, editing: &Editing, view: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        let label = |text: &'static str| {
            div()
                .w(px(LABEL_WIDTH))
                .flex_none()
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2)
                .child(text)
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_3))
                .min_h(px(32.))
        };
        let username = if editing.username.is_empty() {
            div().text_color(colors.ink_3).child("No username")
        } else {
            div().text_color(colors.ink).child(editing.username.clone())
        };
        let shown = editing.shown;
        let show = small_button("show-password", if shown { "Hide" } else { "Show" })
            .variant(ButtonVariant::Ghost)
            .on_click(Self::on(view, move |view, _, cx| {
                if let Some(editing) = view.editing.as_mut() {
                    editing.shown = !shown;
                    editing
                        .password
                        .update(cx, |field, cx| field.set_masked(shown, cx));
                }
                cx.notify();
            }));
        let entry = editing.entry.clone();
        Card::new()
            .title(editing.entry.site())
            .child(
                CardBody::new().child(
                    row().child(label("Username")).child(
                        username
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::TEXT_SM)),
                    ),
                ),
            )
            .child(
                CardBody::new().divided(true).child(
                    row()
                        .child(label("Password"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(InputGroup::new("login-password", editing.password.clone())),
                        )
                        .child(show),
                ),
            )
            .children(editing.problem.clone().map(|problem| {
                CardBody::new().divided(true).child(
                    div()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.red)
                        .child(problem),
                )
            }))
            .child(
                CardFooter::new()
                    .child(
                        small_button("delete-login", "Delete")
                            .variant(ButtonVariant::DangerOutline)
                            .on_click(Self::on(view, move |view, _, cx| {
                                view.confirming = Some(Confirm::DeleteLogin(entry.clone()));
                                cx.notify();
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        small_button("cancel-login", "Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_click(Self::on(view, |view, _, cx| {
                                view.editing = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        small_button("save-login", "Save")
                            .variant(ButtonVariant::Primary)
                            .on_click(Self::on(view, |view, _, cx| view.save_edit(cx))),
                    ),
            )
            .into_any_element()
    }

    fn open(&self, entry: &Entry, window: &mut Window, cx: &mut App) {
        if let Some(link) = self.passwords.read(cx).link(entry) {
            self.intend(Intent::OpenInNewTab(link), window, cx);
        }
    }

    /// Opens the dialog that connects `id`, or unlocks it.
    fn connect(&mut self, id: ManagerId, cx: &mut Context<Self>) {
        self.connecting
            .update(cx, |connecting, cx| connecting.open(id, cx));
    }

    /// The row of the manager `id`, and the steps to set it up under it
    /// when its tool is missing.
    fn manager(&self, id: ManagerId, view: &WeakEntity<Self>, cx: &App) -> Vec<SettingRow> {
        let name = id.name();
        let passwords = self.passwords.read(cx);
        let side = passwords.side(id);
        let pitch = format!("Fill and save logins from {name}.");
        let button = |label: &'static str, act: fn(&mut Self, ManagerId, &mut Context<Self>)| {
            small_button((label, id as usize), label)
                .on_click(Self::on(view, move |view, _, cx| act(view, id, cx)))
                .into_any_element()
        };
        let connect = |view: &mut Self, id, cx: &mut Context<Self>| view.connect(id, cx);
        let ask = |view: &mut Self, id, cx: &mut Context<Self>| {
            view.passwords
                .update(cx, |passwords, cx| passwords.ask(id, cx));
        };
        if !passwords.is_connected(id) {
            if passwords.installed(id) == Some(false) {
                return vec![
                    SettingRow::new(name, pitch, div())
                        .problem(Some(passwords::told(id, &Problem::NotInstalled))),
                    setup(id, view),
                ];
            }
            return vec![SettingRow::new(name, pitch, button("Connect", connect))];
        }
        let disconnect = small_button(("disconnect", id as usize), "Disconnect")
            .variant(ButtonVariant::Ghost)
            .on_click(Self::on(view, move |view, window, cx| {
                view.change_settings(
                    |settings| match id {
                        ManagerId::OnePassword => settings.password_managers.one_password = None,
                        ManagerId::Bitwarden => settings.password_managers.bitwarden = false,
                        ManagerId::Local => {}
                    },
                    window,
                    cx,
                );
            }));
        let account = match id {
            ManagerId::Bitwarden => passwords
                .bitwarden_account()
                .and_then(|account| account.email.clone()),
            ManagerId::OnePassword | ManagerId::Local => None,
        };
        let with_account = |what: String| match &account {
            Some(email) => format!("{what} · {email}"),
            None => what,
        };
        let (hint, problem, action) = match &side.state {
            State::Off | State::Waiting => (
                "Connected. Unlock to see your logins.".to_string(),
                None,
                Some(button("Unlock", connect)),
            ),
            State::Busy => (
                format!("Waiting for {name}…"),
                None,
                Some(spinner(("manager-busy", id as usize))),
            ),
            State::Ready => {
                let hint = match id {
                    ManagerId::OnePassword => format!(
                        "{} · saves to {}",
                        logins(side.entries.len()),
                        passwords.destination(id)
                    ),
                    ManagerId::Bitwarden | ManagerId::Local => {
                        with_account(logins(side.entries.len()))
                    }
                };
                let lock = (id == ManagerId::Bitwarden).then(|| {
                    button("Lock", |view, _, cx| {
                        view.passwords
                            .update(cx, |passwords, cx| passwords.lock_bitwarden(cx));
                    })
                });
                (hint, None, lock)
            }
            State::Problem(Problem::Locked) => (
                with_account("Locked".into()),
                None,
                Some(button("Unlock", connect)),
            ),
            State::Problem(problem @ (Problem::SignedOut | Problem::NotSetUp)) => (
                "Connected".into(),
                Some(passwords::told(id, problem)),
                Some(button("Sign in", connect)),
            ),
            State::Problem(Problem::NotInstalled) => (
                pitch,
                Some(passwords::told(id, &Problem::NotInstalled)),
                None,
            ),
            State::Problem(problem) => (
                "Connected".into(),
                Some(passwords::told(id, problem)),
                Some(button("Retry", ask)),
            ),
        };
        let mut rows =
            vec![SettingRow::new(name, hint, controls(action, disconnect)).problem(problem)];
        if side.state == State::Problem(Problem::NotInstalled) {
            rows.push(setup(id, view));
        }
        rows
    }

    /// The row of the logins kept on this device.
    fn local(&self, view: &WeakEntity<Self>, cx: &App) -> SettingRow {
        let id = ManagerId::Local;
        let side = self.passwords.read(cx).side(id);
        let (hint, problem, action) = match &side.state {
            State::Ready => (
                self.imported.clone().unwrap_or_else(|| {
                    format!(
                        "{} · encrypted on this computer",
                        logins(side.entries.len())
                    )
                }),
                None,
                Some(
                    small_button("import-logins", "Import…")
                        .on_click(Self::on(view, |view, _, cx| view.import(cx)))
                        .into_any_element(),
                ),
            ),
            State::Problem(problem) => (
                "Encrypted on this computer".to_string(),
                Some(passwords::told(id, problem)),
                Some(
                    small_button("retry-local", "Retry")
                        .on_click(Self::on(view, move |view, _, cx| {
                            view.passwords
                                .update(cx, |passwords, cx| passwords.ask(id, cx));
                        }))
                        .into_any_element(),
                ),
            ),
            State::Off | State::Waiting | State::Busy => {
                ("Opening…".to_string(), None, Some(spinner("local-busy")))
            }
        };
        SettingRow::new(id.name(), hint, div().children(action)).problem(problem)
    }

    /// Asks for a file of logins another browser or password manager
    /// exported, and adds them to those on this device.
    fn import(&mut self, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let read = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { std::fs::read_to_string(path).map(zeroize::Zeroizing::new) }
                })
                .await;
            let said = match read {
                Ok(csv) => {
                    let Ok(importing) = view.update(cx, |view, cx| {
                        view.passwords
                            .update(cx, |passwords, cx| passwords.import_local(csv, cx))
                    }) else {
                        return;
                    };
                    match importing.await {
                        Ok(imported) => format!(
                            "{} Delete the file now: anyone can read it.",
                            imported.says()
                        ),
                        Err(error) => format!("Nothing was imported: {error:#}"),
                    }
                }
                Err(error) => format!("Couldn't read {}: {error}", path.display()),
            };
            let _ = view.update(cx, |view, cx| {
                view.imported = Some(said);
                cx.notify();
            });
        })
        .detach();
    }

    /// The copies of the file of the logins on this device set aside, as it
    /// could not be read, for the user to delete.
    fn set_aside(&self, view: &WeakEntity<Self>, cx: &App) -> Option<SettingRow> {
        let set_aside = self.passwords.read(cx).set_aside().len();
        (set_aside > 0).then(|| {
            let copies = match set_aside {
                1 => "1 unreadable copy".to_string(),
                count => format!("{count} unreadable copies"),
            };
            SettingRow::new(
                copies,
                "Kept when your logins on this computer couldn't be read.",
                small_button("delete-copies", "Delete")
                    .variant(ButtonVariant::DangerOutline)
                    .on_click(Self::on(view, |view, _, cx| {
                        view.confirming = Some(Confirm::DeleteCopies);
                        cx.notify();
                    })),
            )
        })
    }

    /// The logins the managers listed, that match what the user typed.
    fn list(&self, view: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let passwords = self.passwords.read(cx);
        let entries = passwords.entries();
        let query = self.search.read(cx).text().trim().to_lowercase();
        let matching: Vec<&Entry> = entries
            .iter()
            .copied()
            .filter(|entry| {
                query.is_empty()
                    || entry.site().to_lowercase().contains(&query)
                    || entry.username.to_lowercase().contains(&query)
                    || entry.title.to_lowercase().contains(&query)
            })
            .collect();
        let empty = |title: &str, hint: &str| {
            Card::new()
                .child(
                    CardBody::new().child(
                        EmptyState::new(title.to_string())
                            .hint(hint.to_string())
                            .icon(IconName::Lock)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element()
        };
        if matching.is_empty() {
            if !entries.is_empty() {
                return empty("No logins match", "Try another word.");
            }
            let connected: Vec<&passwords::Side> = ManagerId::ALL
                .into_iter()
                .filter(|id| passwords.is_connected(*id))
                .map(|id| passwords.side(id))
                .collect();
            let any = |at: fn(&passwords::Side) -> bool| connected.iter().any(|side| at(side));
            return if any(|side| side.state == State::Busy) {
                empty("No logins to show yet", "Opening your logins…")
            } else if any(|side| side.state == State::Waiting || side.is_locked()) {
                empty(
                    "No logins to show",
                    "Unlock your password manager to see them.",
                )
            } else if any(|side| side.state == State::Ready) {
                empty(
                    "No logins yet",
                    "Logins you save show here. To bring them from another browser, export them \
                     to a file there and import it here.",
                )
            } else {
                empty("No logins to show", "Set up your password manager above.")
            };
        }
        let colors = cx.theme().colors();
        let browser = self.browser.upgrade();
        let total = matching.len();
        let shown = total.min(SHOWN_AT_MOST);
        let rows = matching
            .into_iter()
            .take(shown)
            .enumerate()
            .map(|(place, entry)| {
                let username = if entry.username.is_empty() {
                    div().text_color(colors.ink_3).child("No username")
                } else {
                    div().text_color(colors.ink_2).child(entry.username.clone())
                };
                // A login on this device has no app to open it in: it opens
                // here.
                let local = entry.manager == ManagerId::Local;
                let open = {
                    let view = view.clone();
                    let entry = entry.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = view.update(cx, |view, cx| {
                            if local {
                                view.edit(entry.clone(), window, cx);
                            } else {
                                view.open(&entry, window, cx);
                            }
                        });
                    }
                };
                let trailing = Icon::new(if local {
                    IconName::CaretRight
                } else {
                    IconName::ArrowSquareOut
                })
                .size(px(14.))
                .color(colors.ink_3);
                div()
                    .id(("manager-login", place))
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .min_h(px(ROW_HEIGHT))
                    .px(px(tokens::SPACE_3))
                    .text_size(px(tokens::TEXT_SM))
                    .cursor_pointer()
                    .hover(|row| row.bg(colors.hover))
                    .on_click(open)
                    .when(place + 1 < shown, |row| {
                        row.border_b_1().border_color(colors.line_soft)
                    })
                    .when(place + 1 == shown, |row| {
                        row.rounded_b(px(tokens::RADIUS_CARD))
                    })
                    .child({
                        let favicon = browser.as_ref().and_then(|browser| {
                            browser.read(cx).icons().get(&entry.site()).cloned()
                        });
                        crate::site_icons::mark(favicon, SITE_ICON, cx)
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .child(entry.site()),
                    )
                    .child(
                        username
                            .flex_shrink(1.)
                            .min_w_0()
                            .max_w(px(220.))
                            .truncate(),
                    )
                    .child(
                        div()
                            .flex_none()
                            .w(px(72.))
                            .text_color(colors.ink_3)
                            .child(entry.manager.name()),
                    )
                    .child(trailing)
            });
        let title = if total > shown {
            format!("Logins · {shown} of {total}, search to find the rest")
        } else {
            "Logins".to_string()
        };
        Card::new().title(title).children(rows).into_any_element()
    }

    /// Whether the browser offers to save passwords, and the sites it never
    /// offers for.
    fn saving(&self, view: &WeakEntity<Self>) -> AnyElement {
        let offer = {
            let view = view.clone();
            Switch::new(
                "offer-saving-passwords",
                self.settings.offer_saving_passwords,
            )
            .on_change(move |on, window, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.change_settings(
                        |settings| settings.offer_saving_passwords = on,
                        window,
                        cx,
                    )
                });
            })
        };
        let never: Vec<LoginOrigin> = self.settings.never_saved_on().cloned().collect();
        let mut rows = vec![SettingRow::new(
            "Offer to save passwords",
            "Asks when you sign in, and where to save. Private windows never ask.",
            offer,
        )];
        rows.extend(never.into_iter().enumerate().map(|(place, origin)| {
            let view = view.clone();
            SettingRow::new(
                origin.site(),
                "Never saved",
                small_button(("never-saved-remove", place), "Remove").on_click(
                    move |_, window, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.change_settings(
                                |settings| settings.set_never_saves_on(&origin, false),
                                window,
                                cx,
                            )
                        });
                    },
                ),
            )
        }));
        card(Card::new().title("Saving"), rows)
    }

    fn dialog(&self, view: &WeakEntity<Self>) -> AlertDialog {
        let (title, description, action) = match &self.confirming {
            Some(Confirm::DeleteCopies) => (
                "Delete unreadable copies?",
                "These files can't be read, so their logins are lost either way.",
                "Delete",
            ),
            Some(Confirm::DeleteLogin(_)) => (
                "Delete this login?",
                "It's deleted from this computer. You can't undo this.",
                "Delete",
            ),
            None => ("", "", "Delete"),
        };
        let confirm = {
            let view = view.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    match view.confirming.take() {
                        Some(Confirm::DeleteCopies) => view
                            .passwords
                            .update(cx, |passwords, cx| passwords.delete_set_aside(cx)),
                        Some(Confirm::DeleteLogin(entry)) => {
                            view.editing = None;
                            view.passwords
                                .update(cx, |passwords, cx| passwords.delete_local(&entry, cx));
                        }
                        None => {}
                    }
                    cx.notify();
                });
            }
        };
        let cancel = {
            let view = view.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    view.confirming = None;
                    cx.notify();
                });
            }
        };
        AlertDialog::new("confirm-passwords", self.confirming.is_some())
            .title(title)
            .description(description)
            .action(action)
            .danger()
            .on_cancel(cancel)
            .on_action(confirm)
    }
}

impl Render for PasswordsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Bitwarden's tool says where it stands without asking the user:
        // it is asked as the page opens. 1Password waits for its button.
        // Whether each tool is installed is looked for, to say so before
        // the user tries to connect.
        if !self.checked {
            self.checked = true;
            self.passwords.update(cx, |passwords, cx| {
                passwords.look_for_tools(cx);
                if passwords.side(ManagerId::Bitwarden).state == State::Waiting {
                    passwords.ask(ManagerId::Bitwarden, cx);
                }
                passwords.wake(cx);
            });
        }
        let view = cx.weak_entity();
        let header = PageHeader::new("Passwords")
            .description("Kept on this computer, or in your password manager.".to_string());
        let mut places = vec![self.local(&view, cx)];
        places.extend(self.set_aside(&view, cx));
        places.extend(self.manager(ManagerId::OnePassword, &view, cx));
        places.extend(self.manager(ManagerId::Bitwarden, &view, cx));
        let mut children = vec![header.into_any_element()];
        if let Some(editing) = &self.editing {
            children.push(self.editor(editing, &view, cx));
            children.push(self.dialog(&view).into_any_element());
            return built_in_page::column(window, cx, "passwords-page", children);
        }
        children.push(card(Card::new().title("Where logins are kept"), places));
        if !self.passwords.read(cx).entries().is_empty() {
            children.push(
                InputGroup::new("passwords-search", self.search.clone())
                    .start(IconName::MagnifyingGlass)
                    .into_any_element(),
            );
        }
        children.push(self.list(&view, cx));
        children.push(self.saving(&view));
        children.push(self.dialog(&view).into_any_element());
        children.push(self.connecting.clone().into_any_element());
        built_in_page::column(window, cx, "passwords-page", children)
    }
}

/// A small button of a row.
fn small_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Button {
    Button::new(id)
        .label(label)
        .size(ButtonSize::Sm)
        .shape(Shape::Rounded)
}

fn spinner(id: impl Into<gpui::ElementId>) -> AnyElement {
    Spinner::new(id).size(px(16.)).into_any_element()
}

/// `action`, then `last`, side by side.
fn controls(action: Option<AnyElement>, last: impl IntoElement) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_2))
        .children(action)
        .child(last)
        .into_any_element()
}

/// `count` logins, in words.
fn logins(count: usize) -> String {
    match count {
        1 => "1 login".to_string(),
        count => format!("{count} logins"),
    }
}

/// The steps to install the tool of `id` and set it up, and a retry.
fn setup(id: ManagerId, view: &WeakEntity<PasswordsPage>) -> SettingRow {
    let steps: &[&str] = match id {
        ManagerId::OnePassword => &[
            "1. Install 1Password CLI.",
            "2. To approve with the 1Password app instead of typing your password, turn on Settings › Developer › Integrate with 1Password CLI in the app.",
            "3. Retry.",
        ],
        ManagerId::Bitwarden => &["1. Install the Bitwarden CLI.", "2. Retry."],
        ManagerId::Local => &[],
    };
    let link = connecting::setup_guide(id);
    let open = PasswordsPage::on(view, move |view, window, cx| {
        view.intend(Intent::OpenInNewTab(link.to_string()), window, cx);
    });
    let retry = PasswordsPage::on(view, move |view, _, cx| {
        view.passwords.update(cx, |passwords, cx| {
            if passwords.is_connected(id) {
                passwords.ask(id, cx);
            } else {
                passwords.look_for_tools(cx);
            }
        });
    });
    SettingRow::new(
        format!("Set up {}", id.name()),
        steps.join(
            "
",
        ),
        controls(
            Some(
                small_button(("setup-guide", id as usize), "Setup guide")
                    .variant(ButtonVariant::Ghost)
                    .icon(IconName::ArrowSquareOut)
                    .on_click(open)
                    .into_any_element(),
            ),
            small_button(("setup-retry", id as usize), "Retry").on_click(retry),
        ),
    )
    .tall()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logins_are_counted_in_words() {
        assert_eq!(logins(1), "1 login");
        assert_eq!(logins(0), "0 logins");
        assert_eq!(logins(12), "12 logins");
    }
}
