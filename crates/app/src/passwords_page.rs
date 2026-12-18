//! The passwords page: the password managers the user connects, 1Password
//! and Bitwarden, where each stands, the logins they keep (without their
//! passwords) to open in the manager, whether the browser offers to save a
//! password and the sites it never offers for, and the logins older
//! versions kept, to move into a manager.
//!
//! The page shows no password and changes none: that is the manager's.
//! Opening the page asks nothing of 1Password, whose app would ask the user
//! to approve the browser: the user unlocks it with a button.
//!
//! The page outlives the tab it is shown in: the shell starts it over when
//! it is opened anew.

use crate::{
    built_in_page::{self, card},
    passwords::{self, LegacyState, Loading, Passwords, State},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    passwords::{
        LoginOrigin, Secret,
        legacy::Unreadable,
        manager::{Entry, ManagerId, Problem},
    },
    settings::OnePasswordPlace,
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState,
    EmptyStateSize, Icon, IconName, InputGroup, PageHeader, PasswordInput, Select, Shape, Spinner,
    Switch, TextField, TextFieldEvent, tokens,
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
/// The width of the 1Password pickers and of the fields of Bitwarden.
const PICKER_WIDTH: f32 = 220.;

/// Where 1Password's tool and its setup are documented.
const ONE_PASSWORD_SETUP: &str = "https://developer.1password.com/docs/cli/get-started/";
/// Where Bitwarden's tool is documented.
const BITWARDEN_SETUP: &str = "https://bitwarden.com/help/cli/";

/// What the user is asked to confirm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    /// Deleting the logins of older versions without moving them.
    DeleteLegacy,
    /// Deleting the copies older versions set aside.
    DeleteCopies,
}

/// The user is choosing where the browser works in 1Password.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Picking {
    account: usize,
    vault: usize,
}

pub struct PasswordsPage {
    passwords: Entity<Passwords>,
    /// The settings, as the page was last drawn with them.
    settings: Settings,
    on_intent: Option<IntentHandler>,
    search: Entity<TextField>,
    /// Bitwarden's email and master password, as the user types them.
    email: Entity<TextField>,
    master_password: Entity<TextField>,
    picking: Option<Picking>,
    confirming: Option<Confirm>,
    /// Bitwarden was checked since the page was opened.
    checked: bool,
}

impl PasswordsPage {
    pub fn new(passwords: Entity<Passwords>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search logins"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        let email = cx.new(|cx| TextField::new(window, cx).placeholder("Email"));
        let master_password = cx.new(|cx| {
            TextField::new(window, cx)
                .placeholder("Master password")
                .masked(true)
        });
        cx.observe(&passwords, |_, _, cx| cx.notify()).detach();
        Self {
            passwords,
            settings: Settings::default(),
            on_intent: None,
            search,
            email,
            master_password,
            picking: None,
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
        self.picking = None;
        self.confirming = None;
        self.checked = false;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.master_password
            .update(cx, |field, cx| field.set_text("", cx));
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

    /// Takes the master password the user typed, and clears the field.
    fn take_master_password(&mut self, cx: &mut Context<Self>) -> Secret {
        let password = Secret::new(self.master_password.read(cx).text());
        self.master_password
            .update(cx, |field, cx| field.set_text("", cx));
        password
    }

    fn unlock_bitwarden(&mut self, sign_in: bool, cx: &mut Context<Self>) {
        let password = self.take_master_password(cx);
        if password.is_empty() {
            return;
        }
        let email = sign_in.then(|| self.email.read(cx).text().trim().to_string());
        self.passwords.update(cx, |passwords, cx| {
            passwords.unlock_bitwarden(email, password, cx)
        });
    }

    /// Starts choosing an account and a vault of 1Password.
    fn pick_one_password(&mut self, cx: &mut Context<Self>) {
        self.picking = Some(Picking::default());
        self.passwords
            .update(cx, |passwords, cx| passwords.load_accounts(cx));
        cx.notify();
    }

    /// The account of 1Password picked, and loads its vaults.
    fn pick_account(&mut self, account: usize, cx: &mut Context<Self>) {
        self.picking = Some(Picking { account, vault: 0 });
        let id = match self.passwords.read(cx).accounts() {
            Loading::Ready(accounts) => accounts.get(account).map(|account| account.id.clone()),
            _ => None,
        };
        if let Some(id) = id {
            self.passwords
                .update(cx, |passwords, cx| passwords.load_vaults(&id, cx));
        }
        cx.notify();
    }

    /// Where the user picked to work in 1Password, once it is known.
    fn picked(&self, cx: &App) -> Option<OnePasswordPlace> {
        let picking = self.picking?;
        let passwords = self.passwords.read(cx);
        let Loading::Ready(accounts) = passwords.accounts() else {
            return None;
        };
        let account = accounts.get(picking.account)?;
        let Loading::Ready(vaults) = passwords.vaults(&account.id) else {
            return None;
        };
        let vault = vaults.get(picking.vault)?;
        Some(OnePasswordPlace {
            account: account.id.clone(),
            vault: vault.id.clone(),
        })
    }

    /// The row of 1Password, and what goes under it.
    fn one_password(&self, view: &WeakEntity<Self>, cx: &App) -> Vec<SettingRow> {
        let id = ManagerId::OnePassword;
        let passwords = self.passwords.read(cx);
        let side = passwords.side(id);
        if !passwords.is_connected(id) {
            let Some(picking) = self.picking else {
                return vec![SettingRow::new(
                    id.name(),
                    "Fill and save logins from 1Password.",
                    small_button("connect-1password", "Connect")
                        .on_click(Self::on(view, |view, _, cx| view.pick_one_password(cx))),
                )];
            };
            return self.one_password_picker(picking, view, cx);
        }
        let destination = passwords.destination(id);
        let (hint, problem, action): (String, Option<String>, Option<AnyElement>) =
            match &side.state {
                State::Off => (String::new(), None, None),
                State::Waiting => (
                    "Connected. Unlock to see your logins.".into(),
                    None,
                    Some(
                        small_button("unlock-1password", "Unlock")
                            .on_click(Self::on(view, move |view, _, cx| {
                                view.passwords
                                    .update(cx, |passwords, cx| passwords.ask(id, cx));
                            }))
                            .into_any_element(),
                    ),
                ),
                State::Busy => (
                    "Waiting for 1Password…".into(),
                    None,
                    Some(spinner("1password-busy")),
                ),
                State::Ready => (
                    format!("{} · saves to {destination}", logins(side.entries.len())),
                    None,
                    None,
                ),
                State::Problem(problem @ (Problem::NotInstalled | Problem::NotSetUp)) => (
                    "Fill and save logins from 1Password.".into(),
                    Some(passwords::told(id, problem)),
                    None,
                ),
                State::Problem(problem) => (
                    "Connected".into(),
                    Some(passwords::told(id, problem)),
                    Some(
                        small_button(
                            "retry-1password",
                            if *problem == Problem::Locked {
                                "Unlock"
                            } else {
                                "Retry"
                            },
                        )
                        .on_click(Self::on(view, move |view, _, cx| {
                            view.passwords
                                .update(cx, |passwords, cx| passwords.ask(id, cx));
                        }))
                        .into_any_element(),
                    ),
                ),
            };
        let disconnect = small_button("disconnect-1password", "Disconnect")
            .variant(ButtonVariant::Ghost)
            .on_click(Self::on(view, |view, window, cx| {
                view.change_settings(
                    |settings| settings.password_managers.one_password = None,
                    window,
                    cx,
                );
            }));
        let mut rows = vec![
            SettingRow::new(id.name(), hint, controls(action, disconnect)).problem(problem.clone()),
        ];
        if let State::Problem(Problem::NotInstalled | Problem::NotSetUp) = &side.state {
            rows.push(setup(id, view));
        }
        rows
    }

    /// The pickers of 1Password's account and vault, or what stands in
    /// their place.
    fn one_password_picker(
        &self,
        picking: Picking,
        view: &WeakEntity<Self>,
        cx: &App,
    ) -> Vec<SettingRow> {
        let id = ManagerId::OnePassword;
        let passwords = self.passwords.read(cx);
        let cancel = small_button("cancel-1password", "Cancel")
            .variant(ButtonVariant::Ghost)
            .on_click(Self::on(view, |view, _, cx| {
                view.picking = None;
                cx.notify();
            }));
        let accounts = match passwords.accounts() {
            Loading::NotAsked | Loading::Asking => {
                return vec![SettingRow::new(
                    id.name(),
                    "Looking for 1Password…",
                    controls(Some(spinner("1password-accounts")), cancel),
                )];
            }
            Loading::Failed(problem) => {
                let retry = small_button("retry-1password-accounts", "Retry")
                    .on_click(Self::on(view, |view, _, cx| view.pick_one_password(cx)));
                let set_up = matches!(problem, Problem::NotInstalled | Problem::NotSetUp);
                let mut rows = vec![
                    SettingRow::new(
                        id.name(),
                        "Fill and save logins from 1Password.",
                        controls((!set_up).then(|| retry.into_any_element()), cancel),
                    )
                    .problem(Some(passwords::told(id, problem))),
                ];
                if set_up {
                    rows.push(setup(id, view));
                }
                return rows;
            }
            Loading::Ready(accounts) => accounts,
        };
        let account = accounts.get(picking.account);
        let account_select = accounts.iter().fold(
            Select::new("1password-account", picking.account, px(PICKER_WIDTH)),
            |select, account| select.option(account.email.clone()),
        );
        let account_select = {
            let view = view.clone();
            account_select.on_change(move |index, _, cx| {
                let _ = view.update(cx, |view, cx| view.pick_account(index, cx));
            })
        };
        let vaults = account.map(|account| passwords.vaults(&account.id));
        let vault_control: AnyElement = match vaults {
            None | Some(Loading::NotAsked) => small_button("load-vaults", "Choose a vault")
                .on_click(Self::on(view, move |view, _, cx| {
                    view.pick_account(picking.account, cx)
                }))
                .into_any_element(),
            Some(Loading::Asking) => spinner("1password-vaults"),
            Some(Loading::Failed(problem)) => div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(cx.theme().colors().red)
                .child(passwords::told(id, problem))
                .into_any_element(),
            Some(Loading::Ready(vaults)) => {
                let view = view.clone();
                vaults
                    .iter()
                    .fold(
                        Select::new("1password-vault", picking.vault, px(PICKER_WIDTH)),
                        |select, vault| select.option(vault.name.clone()),
                    )
                    .on_change(move |index, _, cx| {
                        let _ = view.update(cx, |view, cx| {
                            if let Some(picking) = &mut view.picking {
                                picking.vault = index;
                            }
                            cx.notify();
                        });
                    })
                    .into_any_element()
            }
        };
        let picked = self.picked(cx);
        let connect = small_button("connect-1password-vault", "Connect")
            .variant(ButtonVariant::Primary)
            .disabled(picked.is_none())
            .on_click(Self::on(view, move |view, window, cx| {
                let Some(place) = view.picked(cx) else {
                    return;
                };
                view.picking = None;
                view.change_settings(
                    |settings| settings.password_managers.one_password = Some(place),
                    window,
                    cx,
                );
            }));
        vec![
            SettingRow::new(
                id.name(),
                "Choose the account to use.",
                account_select.into_any_element(),
            ),
            SettingRow::new("Vault", "New logins are saved here.", vault_control),
            SettingRow::named("", controls(Some(cancel.into_any_element()), connect)),
        ]
    }

    /// The row of Bitwarden, and what goes under it.
    fn bitwarden(&self, view: &WeakEntity<Self>, cx: &App) -> Vec<SettingRow> {
        let id = ManagerId::Bitwarden;
        let passwords = self.passwords.read(cx);
        let side = passwords.side(id);
        let connect = |connected: bool| {
            Self::on(view, move |view, window, cx| {
                view.change_settings(
                    |settings| settings.password_managers.bitwarden = connected,
                    window,
                    cx,
                );
            })
        };
        if !passwords.is_connected(id) {
            return vec![SettingRow::new(
                id.name(),
                "Fill and save logins from Bitwarden.",
                small_button("connect-bitwarden", "Connect").on_click(connect(true)),
            )];
        }
        let account = passwords
            .bitwarden_account()
            .and_then(|account| account.email.clone());
        let disconnect = small_button("disconnect-bitwarden", "Disconnect")
            .variant(ButtonVariant::Ghost)
            .on_click(connect(false));
        let retry = || {
            small_button("retry-bitwarden", "Retry")
                .on_click(Self::on(view, move |view, _, cx| {
                    view.passwords
                        .update(cx, |passwords, cx| passwords.ask(id, cx));
                }))
                .into_any_element()
        };
        let signed_in_as = |what: &str| match &account {
            Some(email) => format!("{what} · {email}"),
            None => what.to_string(),
        };
        let mut rows = Vec::new();
        match &side.state {
            State::Off => {}
            State::Waiting | State::Busy => rows.push(SettingRow::new(
                id.name(),
                "Waiting for Bitwarden…",
                controls(Some(spinner("bitwarden-busy")), disconnect),
            )),
            State::Ready => {
                let lock = small_button("lock-bitwarden", "Lock").on_click(Self::on(
                    view,
                    |view, _, cx| {
                        view.passwords
                            .update(cx, |passwords, cx| passwords.lock_bitwarden(cx));
                    },
                ));
                rows.push(SettingRow::new(
                    id.name(),
                    signed_in_as(&logins(side.entries.len())),
                    controls(Some(lock.into_any_element()), disconnect),
                ));
            }
            State::Problem(problem @ (Problem::Locked | Problem::WrongPassword)) => {
                rows.push(
                    SettingRow::new(id.name(), signed_in_as("Locked"), disconnect).problem(
                        (*problem == Problem::WrongPassword).then(|| passwords::told(id, problem)),
                    ),
                );
                rows.push(self.master_password_row(false, view));
            }
            State::Problem(problem @ (Problem::SignedOut | Problem::NeedsTerminal)) => {
                let said = (*problem == Problem::NeedsTerminal).then(|| {
                    "Finish signing in with bw login in a terminal, then retry.".to_string()
                });
                let control = if said.is_some() {
                    controls(Some(retry()), disconnect)
                } else {
                    disconnect.into_any_element()
                };
                rows.push(
                    SettingRow::new(id.name(), "Sign in to your Bitwarden account.", control)
                        .problem(said),
                );
                rows.push(SettingRow::named(
                    "Email",
                    div()
                        .w(px(PICKER_WIDTH))
                        .child(InputGroup::new("bitwarden-email", self.email.clone())),
                ));
                rows.push(self.master_password_row(true, view));
            }
            State::Problem(problem) => {
                rows.push(
                    SettingRow::new(
                        id.name(),
                        if *problem == Problem::NotInstalled {
                            "Fill and save logins from Bitwarden."
                        } else {
                            "Connected"
                        },
                        controls((*problem != Problem::NotInstalled).then(retry), disconnect),
                    )
                    .problem(Some(passwords::told(id, problem))),
                );
                if *problem == Problem::NotInstalled {
                    rows.push(setup(id, view));
                }
            }
        }
        rows
    }

    /// The master password of Bitwarden, and the button that unlocks with
    /// it, or signs in.
    fn master_password_row(&self, sign_in: bool, view: &WeakEntity<Self>) -> SettingRow {
        let unlock = small_button(
            "unlock-bitwarden",
            if sign_in { "Sign in" } else { "Unlock" },
        )
        .variant(ButtonVariant::Primary)
        .on_click(Self::on(view, move |view, _, cx| {
            view.unlock_bitwarden(sign_in, cx)
        }));
        SettingRow::new(
            "Master password",
            "Kept in memory until you lock Bitwarden or quit.",
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(
                    div().w(px(PICKER_WIDTH)).child(
                        PasswordInput::new(
                            "bitwarden-master-password",
                            self.master_password.clone(),
                        )
                        .shape(Shape::Rounded),
                    ),
                )
                .child(unlock),
        )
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
            return if !self.settings.password_managers.any() {
                empty(
                    "No password manager connected",
                    "Connect 1Password or Bitwarden to fill and save logins.",
                )
            } else if entries.is_empty() {
                empty(
                    "No logins to show",
                    "Unlock your password manager to see them.",
                )
            } else {
                empty("No logins match", "Try another word.")
            };
        }
        let colors = cx.theme().colors();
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
                    .child(
                        Icon::new(IconName::Globe)
                            .size(px(SITE_ICON))
                            .color(colors.ink_3),
                    )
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
        if !self.checked {
            self.checked = true;
            self.passwords.update(cx, |passwords, cx| {
                if passwords.side(ManagerId::Bitwarden).state == State::Waiting {
                    passwords.ask(ManagerId::Bitwarden, cx);
                }
                passwords.read_legacy(cx);
            });
        }
        let view = cx.weak_entity();
        let header = PageHeader::new("Passwords")
            .description("Your logins stay in your password manager.".to_string());
        let mut managers = self.one_password(&view, cx);
        managers.extend(self.bitwarden(&view, cx));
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

fn spinner(id: &'static str) -> AnyElement {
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
    let (steps, link): (&[&str], &str) = match id {
        ManagerId::OnePassword => (
            &[
                "1. Install the 1Password app and 1Password CLI.",
                "2. In 1Password, open Settings › Developer and turn on Integrate with 1Password CLI.",
                "3. Retry.",
            ],
            ONE_PASSWORD_SETUP,
        ),
        ManagerId::Bitwarden => (
            &["1. Install the Bitwarden CLI.", "2. Retry."],
            BITWARDEN_SETUP,
        ),
    };
    let open = PasswordsPage::on(view, move |view, window, cx| {
        view.intend(Intent::OpenInNewTab(link.to_string()), window, cx);
    });
    let retry = PasswordsPage::on(view, move |view, _, cx| {
        if id == ManagerId::OnePassword && !view.passwords.read(cx).is_connected(id) {
            view.pick_one_password(cx);
        } else {
            view.passwords
                .update(cx, |passwords, cx| passwords.ask(id, cx));
        }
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
