//! The passwords section of the settings: the saved logins, to find, see,
//! copy, change and delete; the sites never to offer saving on; importing
//! from another browser or manager and exporting; and the password
//! managers the browser reads.
//!
//! What shows a password, puts it on the clipboard or writes every one of
//! them to a file first has the system check that the user is who they
//! say: see [`user_check`]. Deleting asks first, as forgetting does
//! elsewhere in the settings.

use super::{card, group::Group};
use crate::{
    passwords::{
        Passwords,
        managers::Standing,
        user_check::{self, Checked},
    },
    setting_row::SettingRow,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Settings,
    passwords::{LoginId, LoginOrigin, Opening, Secret, source::SourceId},
};
use fndn::{
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Column, EmptyState,
    EmptyStateSize, Icon, IconName, InputGroup, PasswordInput, Shape, Switch, Table, TextField,
    TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, IntoElement,
    ParentElement as _, PathPromptOptions, Render, SharedString, Styled as _, WeakEntity, Window,
    div, prelude::FluentBuilder as _, px,
};
use std::{collections::HashSet, rc::Rc};

const PASSWORD_WIDTH: f32 = 200.;
/// The height of a row of fndn's table, and of its header.
const TABLE_ROW: f32 = 35.;
/// How many rows the table shows before it scrolls.
const ROWS_SHOWN: usize = 10;
/// How a password is shown while it is hidden.
const HIDDEN: &str = "••••••••";

/// What has to be checked with the system before it is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Guarded {
    Reveal(LoginId),
    Copy(LoginId),
    Edit(LoginId),
    Export,
}

impl Guarded {
    /// Why the system is asked, in the words it shows.
    fn reason(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Navi wants to show a saved password.",
            Guarded::Copy(_) => "Navi wants to copy a saved password.",
            Guarded::Edit(_) => "Navi wants to show a saved password to change it.",
            Guarded::Export => "Navi wants to export your saved passwords.",
        }
    }

    /// What the browser's own dialog asks when the system cannot.
    fn question(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Show the password?",
            Guarded::Copy(_) => "Copy the password?",
            Guarded::Edit(_) => "Change the login?",
            Guarded::Export => "Export every password?",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Show",
            Guarded::Copy(_) => "Copy",
            Guarded::Edit(_) => "Change",
            Guarded::Export => "Export",
        }
    }
}

/// A login as a row of the table shows it.
struct Row {
    id: LoginId,
    site: SharedString,
    username: SharedString,
    /// Its password, when the user had it shown.
    shown: Option<SharedString>,
}

/// A login being changed.
struct Editing {
    id: LoginId,
    site: SharedString,
    username: Entity<TextField>,
    password: Entity<TextField>,
}

pub struct PasswordsSettings {
    passwords: Entity<Passwords>,
    /// The settings, as the page was last drawn with them.
    settings: Settings,
    on_intent: Option<IntentHandler>,
    search: Entity<TextField>,
    /// The session of Bitwarden the user pastes.
    session: Entity<TextField>,
    /// The logins whose passwords the user had shown.
    shown: HashSet<LoginId>,
    /// The login the user asked to delete, while they are asked whether to.
    deleting: Option<(LoginId, SharedString)>,
    editing: Option<Editing>,
    /// The user is told that an export is not encrypted, before it is made.
    warning_export: bool,
    /// The system cannot check the user: the browser asks in its own
    /// dialog, saying why.
    asking_instead: Option<(Guarded, String)>,
    /// What the last import, export or change came to.
    said: Option<SharedString>,
}

impl PasswordsSettings {
    pub fn new(passwords: Entity<Passwords>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search passwords"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        let session = cx.new(|cx| {
            TextField::new(window, cx)
                .placeholder("Session from bw unlock")
                .masked(true)
        });
        cx.observe(&passwords, |_, _, cx| cx.notify()).detach();
        Self {
            passwords,
            settings: Settings::default(),
            on_intent: None,
            search,
            session,
            shown: HashSet::new(),
            deleting: None,
            editing: None,
            warning_export: false,
            asking_instead: None,
            said: None,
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

    fn change_settings(&self, edit: impl Fn(&mut Settings), window: &mut Window, cx: &mut App) {
        let mut changed = self.settings.clone();
        edit(&mut changed);
        if let Some(on_intent) = &self.on_intent {
            on_intent(Intent::ChangeSettings(changed), window, cx);
        }
    }

    /// Has the system check the user, then does `guarded`.
    fn check_then(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        let answer = user_check::check(window, guarded.reason());
        cx.spawn_in(window, async move |view, cx| {
            let Ok(checked) = answer.await else { return };
            let _ = view.update_in(cx, |view, window, cx| match checked {
                Checked::Confirmed => view.carry_out(guarded, window, cx),
                Checked::Refused => {}
                Checked::CannotAsk(why) => {
                    log::info!(
                        "the system cannot check the user ({why}): the browser asks instead"
                    );
                    view.asking_instead = Some((guarded, why));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn password_of(&self, id: LoginId, cx: &App) -> Option<(SavedView, Secret)> {
        let passwords = self.passwords.read(cx);
        let login = passwords.store().get(id)?;
        Some((
            SavedView {
                site: login.origin.site().into(),
                username: login.username.clone(),
            },
            login.password.clone(),
        ))
    }

    fn carry_out(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        match guarded {
            Guarded::Reveal(id) => {
                self.shown.insert(id);
            }
            Guarded::Copy(id) => {
                if let Some((_, password)) = self.password_of(id, cx) {
                    cx.write_to_clipboard(ClipboardItem::new_string(password.expose().to_string()));
                    self.said = Some("The password was copied.".into());
                }
            }
            Guarded::Edit(id) => {
                if let Some((saved, password)) = self.password_of(id, cx) {
                    let username = cx.new(|cx| {
                        let mut field = TextField::new(window, cx);
                        field.set_text(saved.username, cx);
                        field
                    });
                    let field = cx.new(|cx| {
                        let mut field = TextField::new(window, cx).masked(true);
                        field.set_text(password.expose().to_string(), cx);
                        field
                    });
                    self.editing = Some(Editing {
                        id,
                        site: saved.site,
                        username,
                        password: field,
                    });
                }
            }
            Guarded::Export => self.export(window, cx),
        }
        cx.notify();
    }

    fn export(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let exported = match self.passwords.read(cx).store().export() {
            Ok(exported) => exported,
            Err(error) => {
                self.said = Some(format!("The passwords could not be exported: {error:#}").into());
                return;
            }
        };
        let count = self.passwords.read(cx).store().len();
        let folder = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let path = cx.prompt_for_new_path(&folder, Some("Navi passwords.csv"));
        cx.spawn(async move |view, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let written = std::fs::write(&path, exported.as_bytes());
            let _ = view.update(cx, |view, cx| {
                view.said = Some(match written {
                    Ok(()) => format!(
                        "{count} passwords were exported to {}. The file is not encrypted: delete \
                         it once you are done with it.",
                        path.display()
                    )
                    .into(),
                    Err(error) => format!("The passwords could not be written: {error}").into(),
                });
                cx.notify();
            });
        })
        .detach();
    }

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
            let read = std::fs::read_to_string(&path);
            let _ = view.update(cx, |view, cx| {
                let said = match read {
                    Ok(text) => {
                        let text = zeroize::Zeroizing::new(text);
                        match view
                            .passwords
                            .update(cx, |passwords, cx| passwords.import(&text, cx))
                        {
                            Ok(imported) => imported.says(),
                            Err(error) => format!("Nothing was imported: {error:#}"),
                        }
                    }
                    Err(error) => format!("{} could not be read: {error}", path.display()),
                };
                view.said = Some(said.into());
                cx.notify();
            });
        })
        .detach();
    }

    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        let username = editing.username.read(cx).text().trim().to_string();
        let password = Secret::new(editing.password.read(cx).text());
        if password.is_empty() {
            self.said = Some("A login needs a password.".into());
            self.editing = Some(editing);
            cx.notify();
            return;
        }
        let changed = self.passwords.update(cx, |passwords, cx| {
            passwords.update(editing.id, &username, password, cx)
        });
        self.said = match changed {
            Ok(_) => None,
            Err(error) => Some(format!("The login was not changed: {error:#}").into()),
        };
        cx.notify();
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let query = self.search.read(cx).text().to_string();
        let store = self.passwords.read(cx).store();
        store
            .search(&query)
            .into_iter()
            .map(|login| Row {
                id: login.id,
                site: login.origin.site().into(),
                username: login.username.clone().into(),
                shown: self
                    .shown
                    .contains(&login.id)
                    .then(|| login.password.expose().to_string().into()),
            })
            .collect()
    }

    fn saved_logins(&self, view: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let passwords = self.passwords.read(cx);
        let store = passwords.store();
        let description: SharedString = match passwords.opening() {
            Opening::Opened => "Kept on this computer, encrypted with a key the system keeps for \
                                your account. Showing, copying and exporting a password asks the \
                                system that it is you."
                .into(),
            Opening::SetAside { kept_at, .. } => format!(
                "The saved passwords could not be read, so a new store was started. The old file \
                 was kept at {}.",
                kept_at.display()
            )
            .into(),
            Opening::Unavailable(why) => {
                format!("Passwords cannot be saved now: {why}. Nothing was changed.").into()
            }
        };
        let rows = self.rows(cx);
        let list = if rows.is_empty() {
            let (title, hint) = if store.is_empty() {
                (
                    "No saved passwords",
                    "Sign in to a site and Navi offers to save the password.",
                )
            } else {
                ("No passwords match", "Try another word.")
            };
            EmptyState::new(title)
                .hint(hint)
                .icon(IconName::Lock)
                .size(EmptyStateSize::Block)
                .into_any_element()
        } else {
            let height = (rows.len().min(ROWS_SHOWN) + 1) as f32 * TABLE_ROW + 2.;
            let rows: Rc<[Row]> = rows.into();
            let view = view.clone();
            div()
                .h(px(height))
                .child(
                    Table::new("passwords-table")
                        .column(Column::new("Site"))
                        .column(Column::new("User name"))
                        .column(Column::new("Password").width(px(PASSWORD_WIDTH)))
                        .column(Column::actions())
                        .rows(rows.len(), move |range, _, cx| {
                            rows[range.clone()]
                                .iter()
                                .map(|row| row.cells(view.clone(), cx))
                                .collect()
                        }),
                )
                .into_any_element()
        };
        Group::new()
            .title("Saved passwords")
            .description(description)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(tokens::SPACE_3))
                    .pt(px(tokens::SPACE_3))
                    .child(
                        InputGroup::new("passwords-search", self.search.clone())
                            .start(IconName::MagnifyingGlass),
                    )
                    .children(
                        self.editing
                            .as_ref()
                            .map(|editing| self.editor(editing, view)),
                    )
                    .child(list),
            )
            .into_any_element()
    }

    fn editor(&self, editing: &Editing, view: &WeakEntity<Self>) -> AnyElement {
        let label = |text: &'static str| {
            div()
                .w(px(96.))
                .flex_none()
                .text_size(px(tokens::TEXT_SM))
                .child(text)
        };
        let save = {
            let view = view.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.save_edit(cx));
            }
        };
        let cancel = {
            let view = view.clone();
            move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    view.editing = None;
                    cx.notify();
                });
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .p(px(tokens::SPACE_3))
            .child(
                div()
                    .text_size(px(tokens::TEXT_SM))
                    .child(format!("Change the login for {}", editing.site)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(label("User name"))
                    .child(
                        div()
                            .flex_1()
                            .child(InputGroup::new("edit-username", editing.username.clone())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .child(label("Password"))
                    .child(
                        div().flex_1().child(
                            PasswordInput::new("edit-password", editing.password.clone())
                                .shape(Shape::Rounded),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(tokens::SPACE_2))
                    .child(
                        Button::new("edit-cancel")
                            .label("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(cancel),
                    )
                    .child(
                        Button::new("edit-save")
                            .label("Save")
                            .variant(ButtonVariant::Primary)
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .on_click(save),
                    ),
            )
            .into_any_element()
    }

    fn saving(&self, cx: &mut Context<Self>) -> AnyElement {
        let view = cx.weak_entity();
        let offer = Switch::new(
            "offer-saving-passwords",
            self.settings.offer_saving_passwords,
        )
        .on_change(move |on, window, cx| {
            let _ = view.update(cx, |view, cx| {
                view.change_settings(|settings| settings.offer_saving_passwords = on, window, cx)
            });
        });
        let never: Vec<LoginOrigin> = self
            .passwords
            .read(cx)
            .store()
            .never_saved()
            .cloned()
            .collect();
        let mut rows = vec![SettingRow::new(
            "Offer to save passwords",
            "When you sign in to a site, Navi asks whether to save the password. Private tabs and \
             windows never ask.",
            offer,
        )];
        rows.extend(never.into_iter().enumerate().map(|(place, origin)| {
            let passwords = self.passwords.clone();
            let site = origin.site();
            SettingRow::new(
                site,
                format!("Never saved for {}", origin.as_str()),
                Button::new(("never-saved-remove", place))
                    .label("Remove")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, _, cx| {
                        let removed = passwords.update(cx, |passwords, cx| {
                            passwords.set_never_saved(&origin, false, cx)
                        });
                        if let Err(error) = removed {
                            log::error!("a site could not be taken off the list: {error:#}");
                        }
                    }),
            )
        }));
        card(
            Group::new()
                .title("Saving")
                .description("The sites listed here are never offered to save a password."),
            rows,
        )
    }

    fn exchange(&self, cx: &mut Context<Self>) -> AnyElement {
        let import = cx.listener(|view, _: &gpui::ClickEvent, _, cx| view.import(cx));
        let export = cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
            view.warning_export = true;
            cx.notify();
        });
        let none = self.passwords.read(cx).store().is_empty();
        card(
            Group::new()
                .title("Import and export")
                .description("To move your passwords from another browser or manager, or to one."),
            vec![
                SettingRow::new(
                    "Import passwords",
                    "From a CSV file exported by Chrome, Edge, Brave, Helium, Firefox, Safari, \
                     Bitwarden, 1Password or Proton Pass. A password Navi has already is kept.",
                    Button::new("import-passwords")
                        .label("Import")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .on_click(import),
                ),
                SettingRow::new(
                    "Export passwords",
                    "To a CSV file other browsers and managers read. The file is not encrypted.",
                    Button::new("export-passwords")
                        .label("Export")
                        .size(ButtonSize::Sm)
                        .shape(Shape::Rounded)
                        .disabled(none)
                        .on_click(export),
                ),
            ],
        )
    }

    fn managers(&self, cx: &mut Context<Self>) -> AnyElement {
        let passwords = self.passwords.read(cx);
        let mut rows = Vec::new();
        for id in [SourceId::Bitwarden, SourceId::OnePassword] {
            let Some(manager) = passwords.manager(id) else {
                continue;
            };
            let on = match id {
                SourceId::Bitwarden => self.settings.password_managers.bitwarden,
                _ => self.settings.password_managers.one_password,
            };
            let tool = if id == SourceId::Bitwarden {
                "bw"
            } else {
                "op"
            };
            let standing: String = match &manager.standing {
                Standing::NotInstalled => {
                    format!("Its command-line tool, {tool}, is not installed on this computer.")
                }
                Standing::Off => format!("Offer its logins with Navi's, read through {tool}."),
                Standing::Reading => "Reading…".into(),
                Standing::SignedOut => format!("Sign in to it with {tool} login first."),
                Standing::Locked if id == SourceId::Bitwarden => {
                    "Locked. Run bw unlock and paste the session it prints below.".into()
                }
                Standing::Locked => "Locked. Unlock it in the 1Password app.".into(),
                Standing::Read(count) => format!("{count} logins of sites are offered."),
                Standing::Failed(why) => format!("It could not be read: {why}"),
            };
            let view = cx.weak_entity();
            let switch = Switch::new(("password-manager", id as usize), on)
                .disabled(!manager.is_installed())
                .on_change(move |on, window, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.change_settings(
                            |settings| match id {
                                SourceId::Bitwarden => settings.password_managers.bitwarden = on,
                                _ => settings.password_managers.one_password = on,
                            },
                            window,
                            cx,
                        )
                    });
                });
            let passwords = self.passwords.clone();
            let control = div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_3))
                .when(on && manager.is_installed(), |control| {
                    control.child(
                        Button::new(("read-manager", id as usize))
                            .label("Read again")
                            .size(ButtonSize::Sm)
                            .shape(Shape::Rounded)
                            .disabled(manager.standing == Standing::Reading)
                            .on_click(move |_, _, cx| {
                                passwords.update(cx, |passwords, cx| passwords.read(id, cx))
                            }),
                    )
                })
                .child(switch);
            rows.push(SettingRow::new(id.name(), standing, control));
            if id == SourceId::Bitwarden && on && manager.standing == Standing::Locked {
                let unlock = cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
                    let session = Secret::new(view.session.read(cx).text());
                    view.session.update(cx, |field, cx| field.set_text("", cx));
                    view.passwords.update(cx, |passwords, cx| {
                        passwords.set_bitwarden_session(session, cx)
                    });
                });
                rows.push(
                    SettingRow::new(
                        "Bitwarden session",
                        "Kept in memory until Navi quits, never saved. Navi never sees your master \
                         password.",
                        div()
                            .flex()
                            .items_center()
                            .gap(px(tokens::SPACE_2))
                            .child(
                                div().w(px(220.)).child(
                                    PasswordInput::new("bitwarden-session", self.session.clone())
                                        .shape(Shape::Rounded),
                                ),
                            )
                            .child(
                                Button::new("bitwarden-unlock")
                                    .label("Use")
                                    .size(ButtonSize::Sm)
                                    .shape(Shape::Rounded)
                                    .on_click(unlock),
                            ),
                    )
                    .tall(),
                );
            }
        }
        card(
            Group::new().title("Password managers").description(
                "Logins from a manager you use are offered with Navi's own, through its \
                 command-line tool. You sign in and unlock it yourself.",
            ),
            rows,
        )
    }
}

/// A saved login, as the editor starts from.
struct SavedView {
    site: SharedString,
    username: String,
}

impl Row {
    fn cells(&self, view: WeakEntity<PasswordsSettings>, cx: &App) -> Vec<AnyElement> {
        let colors = cx.theme().colors();
        let id = self.id;
        let act = |guarded: Guarded| {
            let view = view.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.check_then(guarded, window, cx));
            }
        };
        let small = |name: (&'static str, u64), icon: IconName, tip: &'static str| {
            Button::new(name)
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip(tip, None::<SharedString>)
        };
        let reveal = match &self.shown {
            Some(_) => small(("hide-password", id.0), IconName::EyeSlash, "Hide password")
                .on_click({
                    let view = view.clone();
                    move |_, _, cx| {
                        let _ = view.update(cx, |view, cx| {
                            view.shown.remove(&id);
                            cx.notify();
                        });
                    }
                }),
            None => small(("show-password", id.0), IconName::Eye, "Show password")
                .on_click(act(Guarded::Reveal(id))),
        };
        let password = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_1))
            .min_w_0()
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(self.shown.clone().unwrap_or(HIDDEN.into())),
            )
            .child(reveal)
            .child(
                small(("copy-password", id.0), IconName::Copy, "Copy password")
                    .on_click(act(Guarded::Copy(id))),
            )
            .child(
                small(("edit-login", id.0), IconName::PencilSimple, "Change")
                    .on_click(act(Guarded::Edit(id))),
            );
        let delete = small(("delete-login", id.0), IconName::Trash, "Delete").on_click({
            let (view, site, username) = (view.clone(), self.site.clone(), self.username.clone());
            move |_, _, cx| {
                let _ = view.update(cx, |view, cx| {
                    let who = if username.is_empty() {
                        format!("the password for {site}")
                    } else {
                        format!("the password of {username} for {site}")
                    };
                    view.deleting = Some((id, who.into()));
                    cx.notify();
                });
            }
        });
        let site = div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .min_w_0()
            .child(Icon::new(IconName::Globe).size(px(16.)).color(colors.ink_3))
            .child(div().min_w_0().truncate().child(self.site.clone()));
        let username: SharedString = if self.username.is_empty() {
            "No user name".into()
        } else {
            self.username.clone()
        };
        vec![
            site.into_any_element(),
            div()
                .min_w_0()
                .truncate()
                .when(self.username.is_empty(), |cell| {
                    cell.text_color(colors.ink_3)
                })
                .child(username)
                .into_any_element(),
            password.into_any_element(),
            delete.into_any_element(),
        ]
    }
}

impl Render for PasswordsSettings {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let deleting = AlertDialog::new("confirm-delete-password", self.deleting.is_some())
            .title("Delete password?")
            .description(match &self.deleting {
                Some((_, who)) => format!("Navi forgets {who}. This cannot be undone."),
                None => String::new(),
            })
            .action("Delete")
            .danger()
            .on_cancel({
                let view = view.clone();
                move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.deleting = None;
                        cx.notify();
                    });
                }
            })
            .on_action({
                let view = view.clone();
                move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        if let Some((id, _)) = view.deleting.take() {
                            view.shown.remove(&id);
                            if view
                                .editing
                                .as_ref()
                                .is_some_and(|editing| editing.id == id)
                            {
                                view.editing = None;
                            }
                            let removed = view
                                .passwords
                                .update(cx, |passwords, cx| passwords.remove(id, cx));
                            if let Err(error) = removed {
                                view.said =
                                    Some(format!("The password was not deleted: {error:#}").into());
                            }
                        }
                        cx.notify();
                    });
                }
            });
        let warning = AlertDialog::new("confirm-export-passwords", self.warning_export)
            .title("Export passwords?")
            .description(
                "The file is not encrypted: anyone who can open it can read every password in \
                 it. Keep it somewhere safe and delete it once you are done.",
            )
            .action("Export")
            .on_cancel({
                let view = view.clone();
                move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.warning_export = false;
                        cx.notify();
                    });
                }
            })
            .on_action({
                let view = view.clone();
                move |window, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.warning_export = false;
                        view.check_then(Guarded::Export, window, cx);
                    });
                }
            });
        let instead = self.asking_instead.as_ref();
        let asking_instead = AlertDialog::new("confirm-without-system", instead.is_some())
            .title(instead.map_or("", |(guarded, _)| guarded.question()))
            .description(
                "The system cannot check that it is you here, so Navi asks instead. Anyone at \
                 this computer could answer: lock it when you leave it.",
            )
            .action(instead.map_or("", |(guarded, _)| guarded.action()))
            .on_cancel({
                let view = view.clone();
                move |_, cx| {
                    let _ = view.update(cx, |view, cx| {
                        view.asking_instead = None;
                        cx.notify();
                    });
                }
            })
            .on_action({
                let view = view.clone();
                move |window, cx| {
                    let _ = view.update(cx, |view, cx| {
                        if let Some((guarded, _)) = view.asking_instead.take() {
                            view.carry_out(guarded, window, cx);
                        }
                    });
                }
            });
        let said = self.said.clone().map(|said| {
            div()
                .px(px(tokens::SPACE_3))
                .text_size(px(tokens::TEXT_SM))
                .text_color(cx.theme().colors().ink_2)
                .child(said)
        });
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_6 + tokens::SPACE_2))
            .children(said)
            .child(self.saved_logins(&view, cx))
            .child(self.saving(cx))
            .child(self.exchange(cx))
            .child(self.managers(cx))
            .child(deleting)
            .child(warning)
            .child(asking_instead)
    }
}
