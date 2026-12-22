//! The passwords page: the logins on this device and those the connected
//! password managers list (1Password and Bitwarden, without their
//! passwords), where each manager stands, and whether the browser offers to
//! save a password.
//!
//! The logins kept on this device are the browser's own. The page opens one
//! to see and change it ([`login`]), adds one by hand, says what is wrong
//! with their passwords ([`health`]), brings back one deleted, imports
//! logins from the file another program exported ([`importing`]), exports
//! them all, and moves one to a manager.
//!
//! A password on this device is shown, copied or exported only once the
//! system confirmed the user (see [`user_check`]), which then holds for a
//! few minutes, but for an export.
//!
//! The page shows no password of a manager and changes none: that is the
//! manager's. Opening it asks nothing of 1Password, whose app would ask the
//! user to approve the browser: the user unlocks it with a button.
//! Connecting a manager, signing in to it and unlocking it happen in a
//! dialog (see [`connecting`]).
//!
//! The page outlives the tab it is shown in: the shell starts it over when
//! it is opened anew.

mod connecting;
mod health;
mod importing;
mod listing;
mod login;

use crate::{
    built_in_page::{self, card},
    passwords::{self, Passwords, State},
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
    user_check::{self, Checked},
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
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, Dialog,
    EmptyState, EmptyStateSize, Icon, IconName, InputGroup, PageHeader, Select, Shape, Spinner,
    Switch, TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, Task, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};
use listing::Order;
use login::Editing;

/// The height of a login's row in the list: a table's row.
const ROW_HEIGHT: f32 = 35.;
const SITE_ICON: f32 = 16.;
/// The most logins the list shows at once: a search finds the rest.
const SHOWN_AT_MOST: usize = 200;
/// The width of the choice of the list's order.
const ORDER_WIDTH: f32 = 128.;

/// The height of the longest guide to an export, on the lines it wraps to.
const STEPS_HEIGHT: f32 = 136.;

/// What the page shows.
enum View {
    List,
    Login(Box<Editing>),
    Health,
    Deleted,
}

/// What is done only once the system confirmed the user.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Guarded {
    /// Opening a login on this device.
    Open(Entry),
    /// Opening a password made and not saved yet, by the id of its draft.
    OpenDraft(String),
    Show,
    CopyPassword,
    CopyCode,
    /// The earlier password at this place.
    ShowEarlier(usize),
    CopyEarlier(usize),
    /// Every login on this device, to a file.
    Export,
}

impl Guarded {
    /// Why the system is asked, in the words it shows.
    fn reason(&self) -> &'static str {
        match self {
            Guarded::Open(_) | Guarded::OpenDraft(_) => "Confirm it's you to open a login.",
            Guarded::Show | Guarded::ShowEarlier(_) => "Confirm it's you to show a password.",
            Guarded::CopyPassword | Guarded::CopyEarlier(_) => {
                "Confirm it's you to copy a password."
            }
            Guarded::CopyCode => "Confirm it's you to copy a code.",
            Guarded::Export => "Confirm it's you to export your passwords.",
        }
    }

    /// What the browser's own dialog asks when the system cannot, and its
    /// button.
    fn question(&self) -> (&'static str, &'static str) {
        match self {
            Guarded::Open(_) | Guarded::OpenDraft(_) => ("Open this login?", "Open"),
            Guarded::Show | Guarded::ShowEarlier(_) => ("Show the password?", "Show"),
            Guarded::CopyPassword | Guarded::CopyEarlier(_) => ("Copy the password?", "Copy"),
            Guarded::CopyCode => ("Copy the code?", "Copy"),
            Guarded::Export => ("Export your passwords?", "Export…"),
        }
    }

    /// Whether a confirmation given lately is enough: never for a file of
    /// every password.
    fn takes_a_late_one(&self) -> bool {
        !matches!(self, Guarded::Export)
    }
}

/// What the user is asked to confirm.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Confirm {
    /// Deleting the copies of the file of the logins on this device set
    /// aside.
    DeleteCopies,
    /// Deleting a login kept on this device.
    DeleteLogin(Entry),
    /// Deleting for good every login deleted lately.
    EmptyTrash,
    /// Writing every login on this device, passwords in the clear, to a
    /// file.
    Export,
    /// Moving a login on this device to a manager.
    Move(Entry, ManagerId),
}

pub struct PasswordsPage {
    passwords: Entity<Passwords>,
    /// Where the icons of sites are kept, for the rows of logins, and the
    /// engine that asks the web.
    browser: WeakEntity<crate::browser::Browser>,
    /// The settings, as the page was last drawn with them.
    settings: Settings,
    on_intent: Option<IntentHandler>,
    view: View,
    search: Entity<TextField>,
    order: Order,
    /// The dialog that connects a manager, or unlocks it.
    connecting: Entity<Connecting>,
    confirming: Option<Confirm>,
    /// What waits for the browser's own dialog, as the system cannot
    /// confirm the user.
    asking_instead: Option<Guarded>,
    /// The dialog that says how to export logins elsewhere is open, on the
    /// source at this place.
    importing: Option<usize>,
    /// What the last import or export came to, until the user moves on.
    notice: Option<String>,
    /// The login whose site is asked where it changes passwords.
    finding_page: Option<String>,
    /// Follows the login open each second.
    ticking: Option<Task<()>>,
    /// The managers were checked since the page was opened.
    checked: bool,
    /// The passwords on this device were looked at since then: they may
    /// still have been opening as the page did.
    looked: bool,
}

impl PasswordsPage {
    pub fn new(
        passwords: Entity<Passwords>,
        browser: WeakEntity<crate::browser::Browser>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search logins"));
        cx.subscribe(&search, |view, _, event, cx| match event {
            TextFieldEvent::Changed => {
                view.notice = None;
                cx.notify();
            }
        })
        .detach();
        let connecting = cx.new(|cx| Connecting::new(passwords.clone(), window, cx));
        cx.subscribe_in(&connecting, window, Self::connecting_said)
            .detach();
        cx.observe(&passwords, |_, _, cx| cx.notify()).detach();
        // The window goes: whoever opens the next one is asked again.
        cx.on_release(|view, cx| {
            view.passwords
                .update(cx, |passwords, _| passwords.forget_presence());
        })
        .detach();
        Self {
            passwords,
            browser,
            settings: Settings::default(),
            on_intent: None,
            view: View::List,
            search,
            order: Order::default(),
            connecting,
            confirming: None,
            asking_instead: None,
            importing: None,
            notice: None,
            finding_page: None,
            ticking: None,
            checked: false,
            looked: false,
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

    /// The page is not in sight any more: what the last import came to was
    /// read.
    pub fn left(&mut self) {
        self.notice = None;
    }

    /// Starts over, for a page opened anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.confirming = None;
        self.asking_instead = None;
        self.importing = None;
        self.checked = false;
        self.looked = false;
        self.passwords
            .update(cx, |passwords, _| passwords.forget_presence());
        self.search.update(cx, |search, cx| search.set_text("", cx));
        self.connecting
            .update(cx, |connecting, cx| connecting.close(cx));
        self.go(View::List, cx);
    }

    /// Shows `view`: what the last import came to is read by then.
    fn go(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.ticking = None;
        self.notice = None;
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

    /// Has the system confirm the user, unless it did lately, then does
    /// `guarded`.
    fn guarded(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        if guarded.takes_a_late_one() && self.passwords.read(cx).is_present() {
            self.carry_out(guarded, window, cx);
            return;
        }
        let answer = user_check::check(window, guarded.reason());
        cx.spawn_in(window, async move |view, cx| {
            let Ok(checked) = answer.await else { return };
            let _ = view.update_in(cx, |view, window, cx| match checked {
                Checked::Confirmed => view.confirmed(guarded, window, cx),
                Checked::Refused => {}
                Checked::CannotAsk(why) => {
                    log::info!(
                        "the system cannot check the user ({why}): the browser asks instead"
                    );
                    view.asking_instead = Some(guarded);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The user was confirmed, by the system or in the browser's dialog.
    fn confirmed(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        self.passwords
            .update(cx, |passwords, _| passwords.confirm_presence());
        self.carry_out(guarded, window, cx);
    }

    fn carry_out(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        match guarded {
            Guarded::Open(entry) => self.open_login(entry, window, cx),
            Guarded::OpenDraft(id) => self.open_draft(&id, window, cx),
            Guarded::Export => self.export(cx),
            in_login => self.carry_out_in_login(&in_login, cx),
        }
    }

    /// Asks the service of breaches, when the user lets it.
    fn ask_breaches(&self, cx: &mut Context<Self>) {
        let Some(browser) = self.browser.upgrade() else {
            return;
        };
        let engine = browser.read(cx).engine().clone();
        self.passwords
            .update(cx, |passwords, cx| passwords.ask_breaches(engine, cx));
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

    /// The row of the manager `id`: where it stands, and the one thing to
    /// do next. Setting up a missing tool happens in the connect dialog.
    fn manager(&self, id: ManagerId, view: &WeakEntity<Self>, cx: &App) -> SettingRow {
        let name = id.name();
        let passwords = self.passwords.read(cx);
        let side = passwords.side(id);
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
            return if passwords.installed(id) == Some(false) {
                SettingRow::new(name, "Not set up", button("Set up", connect))
            } else {
                SettingRow::new(name, "Not connected", button("Connect", connect))
            };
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
            State::Problem(Problem::NotInstalled) => {
                ("Not set up".into(), None, Some(button("Set up", connect)))
            }
            State::Problem(problem) => (
                "Connected".into(),
                Some(passwords::told(id, problem)),
                Some(button("Retry", ask)),
            ),
        };
        SettingRow::new(name, hint, controls(action, Some(disconnect))).problem(problem)
    }

    /// The row of the logins kept on this device.
    fn local(&self, view: &WeakEntity<Self>, cx: &App) -> SettingRow {
        let id = ManagerId::Local;
        let side = self.passwords.read(cx).side(id);
        let (hint, problem, action) = match &side.state {
            State::Ready => (
                self.notice.clone().unwrap_or_else(|| {
                    format!(
                        "{} · encrypted here, and not synced to your other devices",
                        logins(side.entries.len())
                    )
                }),
                None,
                Some(controls(
                    Some(
                        small_button("import-logins", "Import…")
                            .on_click(Self::on(view, |view, _, cx| {
                                view.notice = None;
                                view.importing = Some(0);
                                cx.notify();
                            }))
                            .into_any_element(),
                    ),
                    (!side.entries.is_empty()).then(|| {
                        small_button("export-logins", "Export…").on_click(Self::on(
                            view,
                            |view, _, cx| {
                                view.notice = None;
                                view.confirming = Some(Confirm::Export);
                                cx.notify();
                            },
                        ))
                    }),
                )),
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
        let source = self.importing.take().and_then(importing::named);
        cx.notify();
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
                            source.map_or_else(
                                || imported.says(),
                                |source| imported.says_from(source)
                            )
                        ),
                        Err(error) => format!("Nothing was imported: {error:#}"),
                    }
                }
                Err(error) => format!("Couldn't read {}: {error}", path.display()),
            };
            let _ = view.update(cx, |view, cx| {
                view.notice = Some(said);
                // Those that came are asked about as the others were.
                if view.settings.check_breached_passwords {
                    view.ask_breaches(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks where to write every login on this device, and writes them
    /// there, in the file other browsers and password managers import.
    fn export(&mut self, cx: &mut Context<Self>) {
        // The user's own folder, on a profile for trying too: its downloads
        // go inside the profile, which goes away with it.
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&folder, Some("Passwords.csv"));
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let Ok(Some((file, count))) = view.update(cx, |view, cx| {
                let passwords = view.passwords.read(cx);
                let count = passwords.side(ManagerId::Local).entries.len();
                Some((passwords.export_local()?, count))
            }) else {
                return;
            };
            let written = cx
                .background_executor()
                .spawn({
                    let path = path.clone();
                    async move { write_private(&path, file.as_bytes()) }
                })
                .await;
            let said = match written {
                Ok(()) => format!(
                    "Exported {} to {}. Delete the file once you're done: anyone can read it.",
                    logins(count),
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default()
                ),
                Err(error) => {
                    log::error!("the logins on this device were not exported: {error}");
                    format!("Couldn't export: {error}")
                }
            };
            let _ = view.update(cx, |view, cx| {
                view.notice = Some(said);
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

    /// The icon of the site of `entry`.
    fn icon(&self, entry: &Entry, cx: &App) -> AnyElement {
        let icon = self
            .browser
            .upgrade()
            .and_then(|browser| browser.read(cx).icons().get(&entry.site()).cloned());
        crate::site_icons::mark(icon, SITE_ICON, cx)
    }

    /// The search and the order of the list.
    fn finder(&self, view: &WeakEntity<Self>) -> AnyElement {
        let chosen = Order::ALL
            .iter()
            .position(|order| *order == self.order)
            .unwrap_or(0);
        let view = view.clone();
        let order = Order::ALL
            .iter()
            .fold(
                Select::new("passwords-order", chosen, px(ORDER_WIDTH)),
                |select, order| select.option(order.name()),
            )
            .on_change(move |choice, _, cx| {
                let _ = view.update(cx, |view, cx| {
                    view.order = Order::ALL.get(choice).copied().unwrap_or_default();
                    cx.notify();
                });
            });
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .child(
                div().flex_1().min_w_0().child(
                    InputGroup::new("passwords-search", self.search.clone())
                        .start(IconName::MagnifyingGlass),
                ),
            )
            .child(order)
            .into_any_element()
    }

    /// The logins on this device and those the managers listed, that match
    /// what the user typed.
    fn list(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let passwords = self.passwords.read(cx);
        let entries = passwords.entries();
        let any_login = !entries.is_empty();
        let query = self.search.read(cx).text();
        let used = match self.order {
            Order::LastUsed => passwords.used_local(),
            Order::BySite => Default::default(),
        };
        let (rows, total) = listing::arrange(entries, query, self.order, &used, SHOWN_AT_MOST);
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
        if rows.is_empty() {
            if any_login {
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
            } else {
                empty(
                    "No logins yet",
                    "Logins you save show here. Bring them from another browser with Import.",
                )
            };
        }
        let colors = cx.theme().colors().clone();
        let shown = rows.len();
        let mut elements = Vec::with_capacity(shown);
        for (place, row) in rows.into_iter().enumerate() {
            let entry = row.entry;
            let username = if entry.username.is_empty() {
                div().text_color(colors.ink_3).child("No username")
            } else {
                div().text_color(colors.ink_2).child(entry.username.clone())
            };
            // The rows of one site stand together, its name said once.
            let (icon, name) = if row.follows {
                (
                    div().size(px(SITE_ICON)).flex_none().into_any_element(),
                    None,
                )
            } else {
                (self.icon(&entry, cx), Some(row.label))
            };
            // A login on this device has no app to open it in: it opens
            // here.
            let local = entry.manager == ManagerId::Local;
            let trailing = Icon::new(if local {
                IconName::CaretRight
            } else {
                IconName::ArrowSquareOut
            })
            .size(px(14.))
            .color(colors.ink_3);
            let manager = entry.manager.name();
            let id = ("manager-login", place);
            elements.push(
                fndn::focus::pressable(div().id(id), &id.into(), 0., window, cx)
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .min_h(px(ROW_HEIGHT))
                    .px(px(tokens::SPACE_3))
                    .text_size(px(tokens::TEXT_SM))
                    .cursor_pointer()
                    .hover(move |row| row.bg(colors.hover))
                    .on_click(cx.listener(move |view, _, window, cx| {
                        if local {
                            view.guarded(Guarded::Open(entry.clone()), window, cx);
                        } else {
                            view.open(&entry, window, cx);
                        }
                    }))
                    .when(place + 1 < shown, |row| {
                        row.border_b_1().border_color(colors.line_soft)
                    })
                    .when(place + 1 == shown, |row| {
                        row.rounded_b(px(tokens::RADIUS_CARD))
                    })
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink)
                            .children(name),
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
                            .child(manager),
                    )
                    .child(trailing),
            );
        }
        let title = if total > shown {
            format!("Logins · {shown} of {total}, search to find the rest")
        } else {
            "Logins".to_string()
        };
        Card::new()
            .title(title)
            .children(elements)
            .into_any_element()
    }

    /// The passwords made for a form and not saved with a login yet: one
    /// sent without a prompt would be lost otherwise.
    fn drafts(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let drafts = self.passwords.read(cx).drafts();
        if drafts.is_empty() {
            return None;
        }
        let rows = drafts
            .into_iter()
            .map(|draft| {
                let (save, forget) = (draft.id.clone(), draft.id.clone());
                let username = match draft.username.as_str() {
                    "" => "No username",
                    username => username,
                };
                SettingRow::new(
                    draft.origin.site(),
                    format!("{username} · password made here"),
                    controls(
                        Some(
                            small_button(
                                SharedString::from(format!("forget-draft-{}", draft.id)),
                                "Discard",
                            )
                            .variant(ButtonVariant::Ghost)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.passwords
                                    .update(cx, |passwords, cx| {
                                        passwords.forget_draft(forget.clone(), cx)
                                    })
                                    .detach();
                            }))
                            .into_any_element(),
                        ),
                        Some(
                            small_button(
                                SharedString::from(format!("save-draft-{}", draft.id)),
                                "Save…",
                            )
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    view.guarded(Guarded::OpenDraft(save.clone()), window, cx);
                                },
                            )),
                        ),
                    ),
                )
            })
            .collect();
        Some(card(
            Card::new().title("Not saved yet").description(
                "Passwords made for a site and not saved with a login. Kept for 30 days.",
            ),
            rows,
        ))
    }

    /// The row that opens the logins deleted lately, when there are some.
    fn deleted_row(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let count = self.passwords.read(cx).trash().len();
        (count > 0).then(|| {
            let show = small_button("show-deleted", "Show")
                .on_click(cx.listener(|view, _, _, cx| view.go(View::Deleted, cx)));
            card(
                Card::new(),
                vec![SettingRow::new(
                    "Recently deleted",
                    format!("{}, kept for 30 days", logins(count)),
                    show,
                )],
            )
        })
    }

    /// The logins deleted lately, to bring back.
    fn deleted(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let trash = self.passwords.read(cx).trash();
        let mut header =
            PageHeader::new("Recently deleted").description("Deleted for good after 30 days.");
        if !trash.is_empty() {
            header = header.action(
                small_button("empty-trash", "Delete all")
                    .variant(ButtonVariant::DangerOutline)
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.confirming = Some(Confirm::EmptyTrash);
                        cx.notify();
                    })),
            );
        }
        let count = trash.len();
        let rows: Vec<AnyElement> = trash
            .into_iter()
            .enumerate()
            .map(|(place, deleted)| {
                let username = match deleted.entry.username.as_str() {
                    "" => "No username",
                    username => username,
                };
                let left = match deleted.days_left {
                    0 | 1 => "1 day left".to_string(),
                    days => format!("{days} days left"),
                };
                let entry = deleted.entry.clone();
                let restore = small_button(("restore-login", place), "Restore").on_click(
                    cx.listener(move |view, _, _, cx| {
                        view.passwords
                            .update(cx, |passwords, cx| passwords.restore_local(&entry, cx))
                            .detach();
                    }),
                );
                self.two_lines(
                    &deleted.entry,
                    format!("{username} · {left}"),
                    restore,
                    place + 1 == count,
                    cx,
                )
            })
            .collect();
        let list = if rows.is_empty() {
            Card::new().child(
                CardBody::new().child(
                    EmptyState::new("Nothing deleted lately")
                        .icon(IconName::Trash)
                        .size(EmptyStateSize::Block),
                ),
            )
        } else {
            Card::new().children(rows)
        };
        vec![back(cx), header.into_any_element(), list.into_any_element()]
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
                "Delete unreadable copies?".to_string(),
                "These files can't be read, so their logins are lost either way.".to_string(),
                "Delete",
            ),
            Some(Confirm::DeleteLogin(_)) => (
                "Delete this login?".into(),
                "You can restore it from Recently deleted for 30 days.".into(),
                "Delete",
            ),
            Some(Confirm::EmptyTrash) => (
                "Delete all for good?".into(),
                "These logins can't be restored after that.".into(),
                "Delete all",
            ),
            Some(Confirm::Export) => (
                "Export your passwords?".into(),
                "The file holds every password on this device, not encrypted: \
                 anyone who can open it can read them. Delete it once you've \
                 imported it elsewhere."
                    .into(),
                "Export…",
            ),
            Some(Confirm::Move(entry, to)) => {
                let to = to.name();
                (
                    format!("Move to {to}?"),
                    format!(
                        "{} is saved in {to}, then goes to Recently deleted here. Its earlier \
                         passwords aren't moved.",
                        entry.title
                    ),
                    "Move",
                )
            }
            None => (String::new(), String::new(), "Delete"),
        };
        let harmless = matches!(self.confirming, Some(Confirm::Move(..)));
        let confirm = {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    match view.confirming.take() {
                        Some(Confirm::DeleteCopies) => view
                            .passwords
                            .update(cx, |passwords, cx| passwords.delete_set_aside(cx)),
                        Some(Confirm::DeleteLogin(entry)) => {
                            view.passwords
                                .update(cx, |passwords, cx| passwords.delete_local(&entry, cx))
                                .detach();
                            view.go(View::List, cx);
                        }
                        Some(Confirm::EmptyTrash) => {
                            view.passwords
                                .update(cx, |passwords, cx| {
                                    let all = passwords
                                        .trash()
                                        .into_iter()
                                        .map(|deleted| deleted.entry)
                                        .collect();
                                    passwords.delete_for_good(all, cx)
                                })
                                .detach();
                            view.go(View::List, cx);
                        }
                        Some(Confirm::Export) => view.guarded(Guarded::Export, window, cx),
                        Some(Confirm::Move(entry, to)) => view.move_login(entry, to, cx),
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
        let dialog = AlertDialog::new("confirm-passwords", self.confirming.is_some())
            .title(title)
            .description(description)
            .action(action)
            .on_cancel(cancel)
            .on_action(confirm);
        if harmless { dialog } else { dialog.danger() }
    }

    /// The browser's own question, where the system cannot confirm the user.
    fn instead(&self, view: &WeakEntity<Self>) -> AlertDialog {
        let (title, action) = self
            .asking_instead
            .as_ref()
            .map_or(("", ""), Guarded::question);
        let (cancel, confirm) = (view.clone(), view.clone());
        AlertDialog::new(
            "passwords-confirm-without-system",
            self.asking_instead.is_some(),
        )
        .title(title)
        .description(
            "Your system can't confirm it's you here. Anyone at this computer can answer, so \
             lock it when you leave.",
        )
        .action(action)
        .on_cancel(move |_, cx| {
            let _ = cancel.update(cx, |view, cx| {
                view.asking_instead = None;
                cx.notify();
            });
        })
        .on_action(move |window, cx| {
            let _ = confirm.update(cx, |view, cx| {
                if let Some(guarded) = view.asking_instead.take() {
                    view.confirmed(guarded, window, cx);
                }
                cx.notify();
            });
        })
    }

    /// How to export logins from where they are, then the file to take.
    fn import_dialog(&self, view: &WeakEntity<Self>, cx: &App) -> Dialog {
        let colors = cx.theme().colors();
        let chosen = self.importing.unwrap_or(0);
        let source = &importing::SOURCES[chosen.min(importing::SOURCES.len() - 1)];
        let choose = {
            let view = view.clone();
            importing::SOURCES
                .iter()
                .fold(
                    Select::new("import-source", chosen, px(ORDER_WIDTH)).fill(),
                    |select, source| select.option(source.name),
                )
                .on_change(move |choice, _, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.importing = Some(choice);
                        cx.notify();
                    });
                })
        };
        let steps = source
            .steps
            .iter()
            .copied()
            .chain([importing::LAST_STEP])
            .enumerate()
            .map(|(place, step)| {
                div()
                    .flex()
                    .gap(px(tokens::SPACE_2))
                    .child(
                        div()
                            .flex_none()
                            .w(px(16.))
                            .text_color(colors.ink_3)
                            .child(format!("{}.", place + 1)),
                    )
                    .child(div().flex_1().min_w_0().child(step))
            });
        // As tall for the longest guide as for the shortest: the buttons
        // stay where they are as the source changes.
        let steps = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .min_h(px(STEPS_HEIGHT))
            .text_size(px(tokens::TEXT_SM))
            .children(steps);
        let close = {
            let view = view.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    view.importing = None;
                    cx.notify();
                });
            }
        };
        Dialog::new("import-logins-dialog", self.importing.is_some())
            .title("Import logins")
            .description(
                "Export them to a CSV file where they are now, then choose that file here.",
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_3))
                    .child(choose)
                    .child(steps),
            )
            .action(
                small_button("cancel-import", "Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_click(Self::on(view, |view, _, cx| {
                        view.importing = None;
                        cx.notify();
                    })),
            )
            .action(
                small_button("choose-import", "Choose file…")
                    .variant(ButtonVariant::Primary)
                    .on_click(Self::on(view, |view, _, cx| view.import(cx))),
            )
            .on_dismiss(close)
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
        if !self.looked && self.passwords.read(cx).side(ManagerId::Local).state == State::Ready {
            self.looked = true;
            self.passwords
                .update(cx, |passwords, cx| passwords.look_at_health(cx));
            if self.settings.check_breached_passwords {
                self.ask_breaches(cx);
            }
        }
        let view = cx.weak_entity();
        let mut children = match &self.view {
            View::List => self.main(&view, window, cx),
            View::Login(editing) => self.login(editing, cx),
            View::Health => self.health(cx),
            View::Deleted => self.deleted(cx),
        };
        children.push(self.dialog(&view).into_any_element());
        children.push(self.instead(&view).into_any_element());
        children.push(self.import_dialog(&view, cx).into_any_element());
        children.push(self.connecting.clone().into_any_element());
        // Each view scrolls on its own.
        let id = match &self.view {
            View::List => "passwords-page",
            View::Login(_) => "passwords-login",
            View::Health => "passwords-health",
            View::Deleted => "passwords-deleted",
        };
        built_in_page::column(window, cx, id, children)
    }
}

impl PasswordsPage {
    /// The page as it opens.
    fn main(
        &self,
        view: &WeakEntity<Self>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut header = PageHeader::new("Passwords")
            .description("Fill and save logins on the sites you visit.");
        if self.passwords.read(cx).side(ManagerId::Local).state == State::Ready {
            header = header.action(
                small_button("add-login", "Add login")
                    .icon(IconName::Plus)
                    .on_click(cx.listener(|view, _, window, cx| view.add_login(window, cx))),
            );
        }
        let mut places = vec![self.local(view, cx)];
        places.extend(self.set_aside(view, cx));
        places.push(self.manager(ManagerId::OnePassword, view, cx));
        places.push(self.manager(ManagerId::Bitwarden, view, cx));
        let mut children = vec![header.into_any_element()];
        children.extend(self.health_row(cx));
        children.extend(self.drafts(cx));
        if !self.passwords.read(cx).entries().is_empty() {
            children.push(self.finder(view));
        }
        children.push(self.list(window, cx));
        children.push(card(
            Card::new().title("Where logins are kept").description(
                "To have your logins on all your devices, keep them in 1Password or Bitwarden.",
            ),
            places,
        ));
        children.extend(self.deleted_row(cx));
        children.push(self.saving(view));
        children
    }
}

/// The way back to the list, above the title of the views it opens.
fn back(cx: &mut Context<PasswordsPage>) -> AnyElement {
    // Its arrow stands on the edge the title does.
    div()
        .flex()
        .ml(px(-tokens::SPACE_3))
        .child(
            small_button("back-to-passwords", "Passwords")
                .variant(ButtonVariant::Ghost)
                .icon(IconName::CaretLeft)
                .on_click(cx.listener(|view, _, _, cx| view.go(View::List, cx))),
        )
        .into_any_element()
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

/// `action`, then `last`, side by side: only the gaps between two there.
fn controls<E: IntoElement>(action: Option<AnyElement>, last: Option<E>) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_2))
        .children(action)
        .children(last)
        .into_any_element()
}

/// Writes `bytes` to `path` whole, readable by the user alone where the
/// system has such a thing.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    std::io::Write::write_all(&mut file, bytes)?;
    file.sync_all()
}

/// `count` logins, in words.
fn logins(count: usize) -> String {
    match count {
        1 => "1 login".to_string(),
        count => format!("{count} logins"),
    }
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
    fn an_export_always_asks_who_it_is() {
        assert!(!Guarded::Export.takes_a_late_one());
        assert!(Guarded::Show.takes_a_late_one());
        assert!(Guarded::CopyPassword.takes_a_late_one());
    }
}
