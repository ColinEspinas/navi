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
    passwords::{self, LegacyState, Passwords, State},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    passwords::{
        LoginOrigin,
        legacy::Unreadable,
        manager::{Entry, ManagerId, Problem},
    },
};
use connecting::{Connecting, ConnectingEvent};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState,
    EmptyStateSize, Icon, IconName, InputGroup, PageHeader, Shape, Spinner, Switch, TextField,
    TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The height of a login's row in the list: a table's row.
const ROW_HEIGHT: f32 = 35.;
const SITE_ICON: f32 = 16.;
/// The most logins the list shows at once: a search finds the rest.
const SHOWN_AT_MOST: usize = 200;

/// What the user is asked to confirm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    /// Deleting the logins of older versions without moving them.
    DeleteLegacy,
    /// Deleting the copies older versions set aside.
    DeleteCopies,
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
                    },
                    window,
                    cx,
                );
            }));
        let account = match id {
            ManagerId::Bitwarden => passwords
                .bitwarden_account()
                .and_then(|account| account.email.clone()),
            ManagerId::OnePassword => None,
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
                    ManagerId::Bitwarden => with_account(logins(side.entries.len())),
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

    /// The logins of older versions, to move into a manager, and the copies
    /// they set aside.
    fn legacy(&self, view: &WeakEntity<Self>, cx: &App) -> Option<AnyElement> {
        let passwords = self.passwords.read(cx);
        let legacy = passwords.legacy();
        let count = legacy.count();
        let mut rows = Vec::new();
        let moved = legacy.moved.as_ref().map(|(to, moved)| {
            let mut said = format!("Moved {} to {}.", logins(moved.moved), to.name());
            if moved.there_already > 0 {
                said.push_str(&format!(" {} were there already.", moved.there_already));
            }
            (said, moved, *to)
        });
        match &legacy.state {
            LegacyState::None => {}
            LegacyState::Unread | LegacyState::Reading => rows.push(SettingRow::new(
                "Logins from an older version",
                "Reading…",
                spinner("legacy-reading"),
            )),
            LegacyState::Readable => {
                let ready: Vec<ManagerId> = ManagerId::ALL
                    .into_iter()
                    .filter(|id| {
                        passwords.is_connected(*id) && passwords.side(*id).state == State::Ready
                    })
                    .collect();
                let hint = if ready.is_empty() {
                    format!(
                        "{} are stored on this computer. Connect and unlock a password manager to move them.",
                        logins(count)
                    )
                } else {
                    format!(
                        "{} are stored on this computer. Move them to your password manager to delete this copy.",
                        logins(count)
                    )
                };
                let problem = moved
                    .as_ref()
                    .filter(|(_, moved, _)| !moved.failed.is_empty())
                    .map(|(said, moved, to)| {
                        let (site, problem) = &moved.failed[0];
                        format!(
                            "{said} {} failed, {site} first: {}",
                            moved.failed.len(),
                            passwords::told(*to, problem)
                        )
                    });
                let buttons = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .children(ready.into_iter().map(|id| {
                        small_button(
                            ("move-legacy", id as usize),
                            format!("Move to {}", id.name()),
                        )
                        .variant(ButtonVariant::Primary)
                        .on_click(Self::on(view, move |view, _, cx| {
                            view.passwords
                                .update(cx, |passwords, cx| passwords.move_legacy(id, cx));
                        }))
                    }))
                    .child(
                        small_button("delete-legacy", "Delete without moving")
                            .variant(ButtonVariant::DangerOutline)
                            .on_click(Self::on(view, |view, _, cx| {
                                view.confirming = Some(Confirm::DeleteLegacy);
                                cx.notify();
                            })),
                    );
                rows.push(
                    SettingRow::new("Logins from an older version", hint, buttons)
                        .problem(problem)
                        .tall(),
                );
            }
            LegacyState::Unreadable(why) => rows.push(
                SettingRow::new(
                    "Logins from an older version",
                    unreadable(*why),
                    small_button("delete-unreadable-legacy", "Delete")
                        .variant(ButtonVariant::DangerOutline)
                        .on_click(Self::on(view, |view, _, cx| {
                            view.confirming = Some(Confirm::DeleteLegacy);
                            cx.notify();
                        })),
                )
                .tall(),
            ),
            LegacyState::Moving(to) => rows.push(SettingRow::new(
                "Logins from an older version",
                format!("Moving {} to {}…", logins(count), to.name()),
                spinner("legacy-moving"),
            )),
            LegacyState::Deleted => rows.push(SettingRow::named(
                match &moved {
                    Some((said, _, _)) => format!("{said} The copy on this computer is deleted."),
                    None => "The logins from an older version are deleted.".to_string(),
                },
                div(),
            )),
        }
        if !legacy.set_aside.is_empty() {
            let copies = match legacy.set_aside.len() {
                1 => "1 unreadable copy".to_string(),
                count => format!("{count} unreadable copies"),
            };
            rows.push(SettingRow::new(
                copies,
                "Older versions kept these files when they couldn't read your logins.",
                small_button("delete-copies", "Delete")
                    .variant(ButtonVariant::DangerOutline)
                    .on_click(Self::on(view, |view, _, cx| {
                        view.confirming = Some(Confirm::DeleteCopies);
                        cx.notify();
                    })),
            ));
        }
        (!rows.is_empty()).then(|| card(Card::new().title("Move your logins"), rows))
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
            return if connected.is_empty() {
                empty(
                    "No password manager connected",
                    "Connect 1Password or Bitwarden to fill and save logins.",
                )
            } else if any(|side| side.state == State::Busy) {
                empty(
                    "No logins to show yet",
                    "Waiting for your password manager…",
                )
            } else if any(|side| side.state == State::Waiting || side.is_locked()) {
                empty(
                    "No logins to show",
                    "Unlock your password manager to see them.",
                )
            } else if any(|side| side.state == State::Ready) {
                empty(
                    "No logins yet",
                    "Logins you save in your password manager show here.",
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
                let open = {
                    let view = view.clone();
                    let entry = entry.clone();
                    move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                        let _ = view.update(cx, |view, cx| view.open(&entry, window, cx));
                    }
                };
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
                    .when(place + 1 < shown, |row| {
                        row.border_b_1().border_color(colors.line_soft)
                    })
                    .when(place + 1 == shown, |row| {
                        row.rounded_b(px(tokens::RADIUS_CARD))
                    })
                    .on_click(open)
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
                    .child(
                        Icon::new(IconName::ArrowSquareOut)
                            .size(px(14.))
                            .color(colors.ink_3),
                    )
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
            "Asks when you sign in, and saves to your password manager. Private windows never ask.",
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
        let (title, description, action) = match self.confirming {
            Some(Confirm::DeleteCopies) => (
                "Delete unreadable copies?",
                "These files can't be read, so their logins are lost either way.",
                "Delete",
            ),
            _ => (
                "Delete old logins?",
                "This deletes the logins stored on this computer without moving them. You can't undo this.",
                "Delete",
            ),
        };
        let confirm = {
            let view = view.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    match view.confirming.take() {
                        Some(Confirm::DeleteLegacy) => view
                            .passwords
                            .update(cx, |passwords, cx| passwords.delete_legacy(cx)),
                        Some(Confirm::DeleteCopies) => view
                            .passwords
                            .update(cx, |passwords, cx| passwords.delete_set_aside(cx)),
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
                passwords.read_legacy(cx);
            });
        }
        let view = cx.weak_entity();
        let header = PageHeader::new("Passwords")
            .description("Your logins stay in your password manager.".to_string());
        let mut managers = self.manager(ManagerId::OnePassword, &view, cx);
        managers.extend(self.manager(ManagerId::Bitwarden, &view, cx));
        let mut children = vec![header.into_any_element()];
        children.extend(self.legacy(&view, cx));
        children.push(card(Card::new().title("Password managers"), managers));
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

/// Why the logins of older versions cannot be read, for the user.
fn unreadable(why: Unreadable) -> &'static str {
    match why {
        Unreadable::NoKey => "These logins can't be read on this computer: their key is gone.",
        Unreadable::Damaged => "These logins can't be read: the file changed or its key did.",
        Unreadable::NotAStore => "This file of logins can't be read.",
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

    #[test]
    fn no_text_of_the_page_has_the_browser_as_its_subject() {
        for why in [
            Unreadable::NoKey,
            Unreadable::Damaged,
            Unreadable::NotAStore,
        ] {
            assert!(!unreadable(why).contains("Navi"));
        }
    }
}
