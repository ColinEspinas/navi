//! The passwords page: the saved logins, to find, see, copy, change and
//! delete; importing from another browser or manager and exporting; whether
//! Navi offers to save passwords, and the sites it never offers for; and
//! the password managers the browser reads.
//!
//! The logins are listed by site. Choosing one shows it alone, in a card
//! of its own, with its password hidden until the user shows it.
//!
//! What shows a password, puts it on the clipboard, has it changed or
//! writes every one of them to a file first has the system check that the
//! user is who they say: see [`user_check`]. Deleting asks first.
//!
//! The page outlives the tab it is shown in: the shell starts it over when
//! it is opened anew.

use crate::{
    built_in_page::{self, card},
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
    ActiveTheme as _, AlertDialog, Button, ButtonSize, ButtonVariant, Card, CardBody, CardFooter,
    EmptyState, EmptyStateSize, Icon, IconName, InputGroup, PageHeader, PasswordInput, Shape,
    Switch, TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, ClipboardItem, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, PathPromptOptions, Render,
    SharedString, StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};

/// How a password is shown while it is hidden.
const HIDDEN: &str = "••••••••••";
/// The width of the names in the card of a login, before their values.
const LABEL_WIDTH: f32 = 96.;
/// The height of a login's row in the list: a table's row.
const ROW_HEIGHT: f32 = 35.;
const SITE_ICON: f32 = 16.;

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
            Guarded::Edit(_) => "Edit the login?",
            Guarded::Export => "Export all passwords?",
        }
    }

    fn action(self) -> &'static str {
        match self {
            Guarded::Reveal(_) => "Show",
            Guarded::Copy(_) => "Copy",
            Guarded::Edit(_) => "Edit",
            Guarded::Export => "Export",
        }
    }
}

/// A login as the list shows it.
struct Listed {
    id: LoginId,
    site: SharedString,
    username: SharedString,
}

/// A login being changed.
struct Editing {
    id: LoginId,
    username: Entity<TextField>,
    password: Entity<TextField>,
}

pub struct PasswordsPage {
    passwords: Entity<Passwords>,
    /// The settings, as the page was last drawn with them.
    settings: Settings,
    on_intent: Option<IntentHandler>,
    search: Entity<TextField>,
    /// The session of Bitwarden the user pastes.
    session: Entity<TextField>,
    /// The login shown alone, in place of the list.
    selected: Option<LoginId>,
    /// The login whose password the user had shown.
    revealed: Option<LoginId>,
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

impl PasswordsPage {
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
            selected: None,
            revealed: None,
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

    /// Starts over: the list, nothing typed, every password hidden. For a
    /// page opened anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.selected = None;
        self.revealed = None;
        self.deleting = None;
        self.editing = None;
        self.warning_export = false;
        self.asking_instead = None;
        self.said = None;
        self.search.update(cx, |search, cx| search.set_text("", cx));
        cx.notify();
    }

    fn change_settings(&self, edit: impl Fn(&mut Settings), window: &mut Window, cx: &mut App) {
        let mut changed = self.settings.clone();
        edit(&mut changed);
        if let Some(on_intent) = &self.on_intent {
            on_intent(Intent::ChangeSettings(changed), window, cx);
        }
    }

    /// Shows `login` alone, or the list again.
    fn select(&mut self, login: Option<LoginId>, cx: &mut Context<Self>) {
        self.selected = login;
        self.revealed = None;
        self.editing = None;
        self.said = None;
        cx.notify();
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

    /// The login's user name and password, if it is still saved.
    fn login(&self, id: LoginId, cx: &App) -> Option<(String, Secret)> {
        let login = self.passwords.read(cx).store().get(id)?;
        Some((login.username.clone(), login.password.clone()))
    }

    fn carry_out(&mut self, guarded: Guarded, window: &mut Window, cx: &mut Context<Self>) {
        match guarded {
            Guarded::Reveal(id) => self.revealed = Some(id),
            Guarded::Copy(id) => {
                if let Some((_, password)) = self.login(id, cx) {
                    cx.write_to_clipboard(ClipboardItem::new_string(password.expose().to_string()));
                    self.said = Some("Password copied".into());
                }
            }
            Guarded::Edit(id) => {
                if let Some((username, password)) = self.login(id, cx) {
                    let username = cx.new(|cx| {
                        let mut field = TextField::new(window, cx);
                        field.set_text(username, cx);
                        field
                    });
                    let field = cx.new(|cx| {
                        let mut field = TextField::new(window, cx).masked(true);
                        field.set_text(password.expose().to_string(), cx);
                        field
                    });
                    self.editing = Some(Editing {
                        id,
                        username,
                        password: field,
                    });
                    self.said = None;
                }
            }
            Guarded::Export => self.export(cx),
        }
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let exported = match self.passwords.read(cx).store().export() {
            Ok(exported) => exported,
            Err(error) => {
                self.said = Some(format!("Couldn't export your passwords: {error:#}").into());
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
                    Ok(()) => exported_to(count, &path.display().to_string()).into(),
                    Err(error) => format!("Couldn't write the file: {error}").into(),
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
                    Err(error) => format!("Couldn't read {}: {error}", path.display()),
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
            self.said = Some("Enter a password.".into());
            self.editing = Some(editing);
            cx.notify();
            return;
        }
        let changed = self.passwords.update(cx, |passwords, cx| {
            passwords.update(editing.id, &username, password, cx)
        });
        self.said = match changed {
            Ok(_) => Some("Changes saved".into()),
            Err(error) => Some(format!("Couldn't save the changes: {error:#}").into()),
        };
        cx.notify();
    }

    /// The logins that match what the user typed.
    fn listed(&self, cx: &App) -> Vec<Listed> {
        let query = self.search.read(cx).text().to_string();
        self.passwords
            .read(cx)
            .store()
            .search(&query)
            .into_iter()
            .map(|login| Listed {
                id: login.id,
                site: login.origin.site().into(),
                username: login.username.clone().into(),
            })
            .collect()
    }

    /// Where the store stands, under the page's title, and whether that is
    /// a problem.
    fn standing(&self, cx: &App) -> (SharedString, bool) {
        match self.passwords.read(cx).opening() {
            Opening::Opened => (
                "Encrypted on this computer. Your system checks it's you before a password \
                 is shown, copied or exported."
                    .into(),
                false,
            ),
            Opening::SetAside { kept_at, .. } => (
                format!(
                    "Navi couldn't read your saved passwords and started a new list. The old \
                     file is at {}.",
                    kept_at.display()
                )
                .into(),
                true,
            ),
            Opening::Unavailable(why) => (
                format!("Can't save passwords right now: {why}").into(),
                true,
            ),
        }
    }

    /// The list of the saved logins, or what stands in its place.
    fn list(&self, view: &WeakEntity<Self>, window: &mut Window, cx: &mut App) -> AnyElement {
        let store_empty = self.passwords.read(cx).store().is_empty();
        let listed = self.listed(cx);
        if listed.is_empty() {
            let (title, hint) = if store_empty {
                (
                    "No saved passwords",
                    "Offers to save the password when you sign in to a site.",
                )
            } else {
                ("No passwords match", "Try another word.")
            };
            return Card::new()
                .child(
                    CardBody::new().child(
                        EmptyState::new(title)
                            .hint(hint)
                            .icon(IconName::Lock)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element();
        }
        let colors = cx.theme().colors();
        let last = listed.len() - 1;
        let rows = listed.into_iter().enumerate().map(|(place, login)| {
            let view = view.clone();
            let id = login.id;
            let username = if login.username.is_empty() {
                div().text_color(colors.ink_3).child("No username")
            } else {
                div().text_color(colors.ink_2).child(login.username)
            };
            div()
                .id(("saved-login", id.0))
                .map(|row| {
                    fndn::focus::pressable(
                        row,
                        &("saved-login", id.0).into(),
                        tokens::RADIUS_CHIP,
                        window,
                        cx,
                    )
                })
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_3))
                .min_h(px(ROW_HEIGHT))
                .px(px(tokens::SPACE_3))
                .text_size(px(tokens::TEXT_SM))
                .cursor_pointer()
                .hover(|row| row.bg(colors.hover))
                .when(place < last, |row| {
                    row.border_b_1().border_color(colors.line_soft)
                })
                .when(place == last, |row| row.rounded_b(px(tokens::RADIUS_CARD)))
                .on_click(move |_, _, cx| {
                    let _ = view.update(cx, |view, cx| view.select(Some(id), cx));
                })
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
                        .child(login.site),
                )
                .child(
                    username
                        .flex_shrink(1.)
                        .min_w_0()
                        .max_w(px(260.))
                        .truncate(),
                )
                .child(
                    Icon::new(IconName::CaretRight)
                        .size(px(14.))
                        .color(colors.ink_3),
                )
        });
        Card::new()
            .title("Saved passwords")
            .children(rows)
            .into_any_element()
    }

    /// The login `id` alone: its site, user name and password, and what
    /// can be done with it. `None` once it is no longer saved.
    fn details(&self, id: LoginId, view: &WeakEntity<Self>, cx: &App) -> Option<AnyElement> {
        let login = self.passwords.read(cx).store().get(id)?;
        let colors = cx.theme().colors();
        let act = |guarded: Guarded| {
            let view = view.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| view.check_then(guarded, window, cx));
            }
        };
        let small = |name: &'static str, icon: IconName, tip: &'static str| {
            Button::new(name)
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip(tip, None::<SharedString>)
        };
        // The password is the last of them: the footer's own line parts it
        // from the actions.
        let field = |label: &'static str, value: AnyElement, actions: Vec<AnyElement>| {
            CardBody::new().divided(label != "Password").child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .min_h(px(24.))
                    .child(
                        div()
                            .w(px(LABEL_WIDTH))
                            .flex_none()
                            .text_size(px(tokens::TEXT_SM))
                            .text_color(colors.ink_2)
                            .child(label),
                    )
                    .child(div().flex_1().min_w_0().child(value))
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.))
                            .children(actions),
                    ),
            )
        };
        let text = |text: SharedString| div().truncate().child(text).into_any_element();

        let site: SharedString = login.origin.site().into();
        let card = Card::new().title(site.clone());
        let card = match &self.editing {
            Some(editing) if editing.id == id => {
                let save = {
                    let view = view.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = view.update(cx, |view, cx| view.save_edit(cx));
                    }
                };
                let cancel = {
                    let view = view.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = view.update(cx, |view, cx| {
                            view.editing = None;
                            view.said = None;
                            cx.notify();
                        });
                    }
                };
                card.child(field(
                    "Website",
                    text(login.origin.as_str().to_string().into()),
                    Vec::new(),
                ))
                .child(field(
                    "Username",
                    InputGroup::new("edit-username", editing.username.clone()).into_any_element(),
                    Vec::new(),
                ))
                .child(field(
                    "Password",
                    PasswordInput::new("edit-password", editing.password.clone())
                        .shape(Shape::Rounded)
                        .into_any_element(),
                    Vec::new(),
                ))
                .child(
                    CardFooter::new()
                        .child(div().flex_1())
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
            }
            _ => {
                let username: SharedString = login.username.clone().into();
                let copy_username = (!username.is_empty()).then(|| {
                    let username = username.clone();
                    let view = view.clone();
                    small("copy-username", IconName::Copy, "Copy username")
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(username.to_string()));
                            let _ = view.update(cx, |view, cx| {
                                view.said = Some("Username copied".into());
                                cx.notify();
                            });
                        })
                        .into_any_element()
                });
                let username = if username.is_empty() {
                    div()
                        .text_color(colors.ink_3)
                        .child("No username")
                        .into_any_element()
                } else {
                    text(username)
                };
                let shown = self.revealed == Some(id);
                let reveal = if shown {
                    let view = view.clone();
                    small("hide-password", IconName::EyeSlash, "Hide password").on_click(
                        move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| {
                                view.revealed = None;
                                cx.notify();
                            });
                        },
                    )
                } else {
                    small("show-password", IconName::Eye, "Show password")
                        .on_click(act(Guarded::Reveal(id)))
                };
                let password = if shown {
                    text(login.password.expose().to_string().into())
                } else {
                    text(HIDDEN.into())
                };
                let (who, view_to_delete) = (deleted_login(&site, &login.username), view.clone());
                card.child(field(
                    "Website",
                    text(login.origin.as_str().to_string().into()),
                    Vec::new(),
                ))
                .child(field(
                    "Username",
                    username,
                    copy_username.into_iter().collect(),
                ))
                .child(field(
                    "Password",
                    password,
                    vec![
                        reveal.into_any_element(),
                        small("copy-password", IconName::Copy, "Copy password")
                            .on_click(act(Guarded::Copy(id)))
                            .into_any_element(),
                    ],
                ))
                .child(
                    CardFooter::new()
                        .child(
                            Button::new("edit-login")
                                .icon(IconName::PencilSimple)
                                .label("Edit")
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(act(Guarded::Edit(id))),
                        )
                        .child(
                            Button::new("delete-login")
                                .icon(IconName::Trash)
                                .label("Delete")
                                .variant(ButtonVariant::DangerOutline)
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(move |_, _, cx| {
                                    let _ = view_to_delete.update(cx, |view, cx| {
                                        view.deleting = Some((id, who.clone()));
                                        cx.notify();
                                    });
                                }),
                        ),
                )
            }
        };
        Some(card.into_any_element())
    }

    /// Whether Navi offers to save passwords, and the sites it never offers
    /// for.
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
            "Asks when you sign in. Private windows never ask.",
            offer,
        )];
        rows.extend(never.into_iter().enumerate().map(|(place, origin)| {
            let passwords = self.passwords.clone();
            SettingRow::new(
                origin.site(),
                "Never saved",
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
        card(Card::new().title("Saving"), rows)
    }

    /// The password managers whose logins Navi offers with its own.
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
                Standing::NotInstalled => format!("Install its command-line tool, {tool}, first."),
                Standing::Off => format!("Offer its logins with yours, through {tool}."),
                Standing::Reading => "Reading…".into(),
                Standing::SignedOut => format!("Run {tool} login first."),
                Standing::Locked if id == SourceId::Bitwarden => {
                    "Locked. Run bw unlock and paste the session below.".into()
                }
                Standing::Locked => "Locked. Unlock it in the 1Password app.".into(),
                Standing::Read(count) => match count {
                    1 => "1 login available.".to_string(),
                    count => format!("{count} logins available."),
                },
                Standing::Failed(why) => format!("Couldn't read it: {why}"),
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
                            .label("Reload")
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
                let unlock = cx.listener(|view, _: &ClickEvent, _, cx| {
                    let session = Secret::new(view.session.read(cx).text());
                    view.session.update(cx, |field, cx| field.set_text("", cx));
                    view.passwords.update(cx, |passwords, cx| {
                        passwords.set_bitwarden_session(session, cx)
                    });
                });
                rows.push(
                    SettingRow::new(
                        "Bitwarden session",
                        "Kept in memory until you quit. Your master password is never seen or stored.",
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
                                    .label("Unlock")
                                    .size(ButtonSize::Sm)
                                    .shape(Shape::Rounded)
                                    .on_click(unlock),
                            ),
                    )
                    .tall(),
                );
            }
        }
        card(Card::new().title("Password managers"), rows)
    }

    /// The dialogs of the page: deleting a login, exporting, and asking in
    /// place of the system.
    fn dialogs(&self, view: &WeakEntity<Self>) -> [AlertDialog; 3] {
        let update = |change: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let view = view.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |view, cx| {
                    change(view, window, cx);
                    cx.notify();
                });
            }
        };
        let deleting = AlertDialog::new("confirm-delete-password", self.deleting.is_some())
            .title("Delete password?")
            .description(match &self.deleting {
                Some((_, who)) => format!("This deletes {who}. You can't undo this."),
                None => String::new(),
            })
            .action("Delete")
            .danger()
            .on_cancel(update(|view, _, _| view.deleting = None))
            .on_action(update(|view, _, cx| {
                let Some((id, _)) = view.deleting.take() else {
                    return;
                };
                let removed = view
                    .passwords
                    .update(cx, |passwords, cx| passwords.remove(id, cx));
                match removed {
                    Ok(_) => {
                        if view.selected == Some(id) {
                            view.select(None, cx);
                        }
                        view.said = Some("Password deleted".into());
                    }
                    Err(error) => {
                        view.said = Some(format!("Couldn't delete it: {error:#}").into());
                    }
                }
            }));
        let warning = AlertDialog::new("confirm-export-passwords", self.warning_export)
            .title("Export passwords?")
            .description(
                "Anyone who opens the file can read every password in it. Delete it once you've \
                 imported it elsewhere.",
            )
            .action("Export")
            .on_cancel(update(|view, _, _| view.warning_export = false))
            .on_action(update(|view, window, cx| {
                view.warning_export = false;
                view.check_then(Guarded::Export, window, cx);
            }));
        let instead = self.asking_instead.as_ref();
        let asking_instead = AlertDialog::new("confirm-without-system", instead.is_some())
            .title(instead.map_or("", |(guarded, _)| guarded.question()))
            .description(
                "Your system can't confirm it's you here. Anyone at this computer can \
                 answer, so lock it when you leave.",
            )
            .action(instead.map_or("", |(guarded, _)| guarded.action()))
            .on_cancel(update(|view, _, _| view.asking_instead = None))
            .on_action(update(|view, window, cx| {
                if let Some((guarded, _)) = view.asking_instead.take() {
                    view.carry_out(guarded, window, cx);
                }
            }));
        [deleting, warning, asking_instead]
    }
}

impl Render for PasswordsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        let colors = cx.theme().colors();
        let none = self.passwords.read(cx).store().is_empty();
        let import = cx.listener(|view, _: &ClickEvent, _, cx| view.import(cx));
        let export = cx.listener(|view, _: &ClickEvent, _, cx| {
            view.warning_export = true;
            cx.notify();
        });
        let (standing, failed) = self.standing(cx);
        let header = PageHeader::new("Passwords")
            .description(if failed { "" } else { standing.as_ref() }.to_string())
            .action(
                Button::new("import-passwords")
                    .icon(IconName::UploadSimple)
                    .label("Import")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .tooltip(
                        "From a CSV file of another browser or password manager",
                        None::<SharedString>,
                    )
                    .on_click(import),
            )
            .action(
                Button::new("export-passwords")
                    .icon(IconName::DownloadSimple)
                    .label("Export")
                    .variant(ButtonVariant::Secondary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .tooltip("To a CSV file. It isn't encrypted.", None::<SharedString>)
                    .disabled(none)
                    .on_click(export),
            );
        let line = |text: SharedString, color| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(color)
                .child(text)
                .into_any_element()
        };

        let mut children = vec![header.into_any_element()];
        if failed {
            children.push(line(standing, colors.red));
        }
        if let Some(said) = self.said.clone() {
            children.push(line(said, colors.ink_2));
        }
        let details = self
            .selected
            .and_then(|selected| self.details(selected, &view, cx));
        match details {
            Some(details) => {
                let back = cx.listener(|view, _: &ClickEvent, _, cx| view.select(None, cx));
                children.push(
                    div()
                        .child(
                            Button::new("all-passwords")
                                .icon(IconName::CaretLeft)
                                .label("All passwords")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .shape(Shape::Rounded)
                                .on_click(back),
                        )
                        .into_any_element(),
                );
                children.push(details);
            }
            None => {
                children.push(
                    InputGroup::new("passwords-search", self.search.clone())
                        .start(IconName::MagnifyingGlass)
                        .into_any_element(),
                );
                children.push(self.list(&view, window, cx));
                children.push(self.saving(cx));
                children.push(self.managers(cx));
            }
        }
        children.extend(self.dialogs(&view).map(IntoElement::into_any_element));
        built_in_page::column(window, cx, "passwords-page", children)
    }
}

/// The login being deleted, as the question names it.
fn deleted_login(site: &str, username: &str) -> SharedString {
    if username.is_empty() {
        format!("the password for {site}").into()
    } else {
        format!("the password of {username} for {site}").into()
    }
}

/// What the user is told once `count` passwords were written to `path`.
fn exported_to(count: usize, path: &str) -> String {
    let passwords = match count {
        1 => "1 password".to_string(),
        count => format!("{count} passwords"),
    };
    format!("Exported {passwords} to {path}. Delete the file once you're done with it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_login_to_delete_is_named_by_its_site_and_user() {
        assert_eq!(
            deleted_login("example.com", "ada"),
            "the password of ada for example.com"
        );
        assert_eq!(
            deleted_login("example.com", ""),
            "the password for example.com"
        );
    }

    #[test]
    fn an_export_says_how_many_passwords_went_where() {
        assert_eq!(
            exported_to(1, "C:/x.csv"),
            "Exported 1 password to C:/x.csv. Delete the file once you're done with it."
        );
        assert!(exported_to(3, "x.csv").starts_with("Exported 3 passwords"));
    }
}
