//! A login on this device, open on the passwords page to see and change, or
//! typed there to add: its websites, its name, its username, its password,
//! the key of its one-time codes, its note, and the passwords it had before.
//!
//! One is opened only once the system confirmed the user. When that runs
//! out while it is open, it closes; with changes not saved yet, its secrets
//! are hidden instead, and showing or copying one asks again.

use super::{Confirm, Guarded, PasswordsPage, View, back, small_button};
use crate::{
    passwords::{self},
    system,
};
use browser_core::{
    calendar::Clock,
    passwords::{
        LoginOrigin, Secret,
        generator::strong_password,
        health::Flaw,
        local::{Earlier, Whole},
        manager::{Entry, ManagerId},
        one_time::OneTimeKey,
        password_rules::PasswordRules,
    },
};
use fndn::{
    ActiveTheme as _, Alert, AlertTone, Button, ButtonSize, ButtonVariant, Card, CardBody,
    CardFooter, IconName, InputGroup, Menu, MenuItem, PageHeader, Shape, TextArea, TextField,
    tabular_figures, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, Entity, Focusable as _, FontWeight,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, SharedString,
    Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::time::Duration;

/// The width of the names of the fields of a login.
const LABEL_WIDTH: f32 = 96.;
/// The height of a field, which its name is centred on.
const FIELD_HEIGHT: f32 = 32.;
/// The most lines the note grows to before it scrolls.
const NOTE_LINES: usize = 8;
const HIDDEN: &str = "••••••••••••";

/// A login on this device, open.
pub(super) struct Editing {
    /// `None` for one being added.
    pub entry: Option<Entry>,
    /// What it held as it was opened.
    opened: Whole,
    sites: Vec<Entity<TextField>>,
    title: Entity<TextField>,
    username: Entity<TextField>,
    password: Entity<TextField>,
    /// The key of its one-time codes, as the site gave it; empty for none.
    one_time: Entity<TextField>,
    note: Entity<TextArea>,
    /// The key it has now, to show its code: the one typed counts once
    /// saved.
    key: Option<OneTimeKey>,
    history: Vec<Earlier>,
    /// The earlier password shown, among [`Editing::history`].
    shown_earlier: Option<usize>,
    /// The confirmation ran out: what is secret is hidden.
    locked: bool,
    /// Why the last change was not saved.
    pub problem: Option<String>,
}

/// An address as the user types one: without its scheme when it is the
/// usual one.
fn typed(origin: &LoginOrigin) -> String {
    let address = origin.as_str();
    address
        .strip_prefix("https://")
        .unwrap_or(address)
        .to_string()
}

impl Editing {
    fn new(
        entry: Option<Entry>,
        whole: Whole,
        history: Vec<Earlier>,
        window: &mut Window,
        cx: &mut Context<PasswordsPage>,
    ) -> Self {
        let mut field = |placeholder: &'static str, text: String, masked: bool| {
            cx.new(|cx| {
                let mut field = TextField::new(window, cx)
                    .placeholder(placeholder)
                    .masked(masked);
                field.set_text(text, cx);
                field
            })
        };
        let mut sites: Vec<_> = whole
            .origins
            .iter()
            .map(|origin| field("example.com", typed(origin), false))
            .collect();
        if sites.is_empty() {
            sites.push(field("example.com", String::new(), false));
        }
        let title = field("Same as the website", whole.title.clone(), false);
        let username = field("No username", whole.username.clone(), false);
        // One being typed is read as it is: the user has to check it.
        let password = field(
            "Password",
            whole.password.expose().to_string(),
            entry.is_some(),
        );
        let key = whole.one_time.as_ref().map(Secret::expose).unwrap_or("");
        let one_time = field(
            "Key from the site's two-step sign-in",
            key.to_string(),
            entry.is_some(),
        );
        let note = cx.new(|cx| {
            let mut note = TextArea::new(window, cx)
                .placeholder("Optional")
                .most_lines(NOTE_LINES);
            note.set_text(whole.note.expose().to_string(), cx);
            note
        });
        Self {
            key: OneTimeKey::parse(key).ok(),
            entry,
            opened: whole,
            sites,
            title,
            username,
            password,
            one_time,
            note,
            history,
            shown_earlier: None,
            locked: false,
            problem: None,
        }
    }

    /// The login as it is typed now, or what is wrong with it.
    fn typed(&self, cx: &App) -> Result<Whole, String> {
        let mut origins = Vec::new();
        for site in &self.sites {
            let address = site.read(cx).text().trim();
            if address.is_empty() {
                continue;
            }
            match LoginOrigin::of(address) {
                Some(origin) => origins.push(origin),
                None => return Err(format!("“{address}” is not a website address.")),
            }
        }
        let key = self.one_time.read(cx).text().trim();
        Ok(Whole {
            title: self.title.read(cx).text().to_string(),
            username: self.username.read(cx).text().to_string(),
            password: Secret::new(self.password.read(cx).text()),
            origins,
            one_time: (!key.is_empty()).then(|| Secret::new(key)),
            note: Secret::new(self.note.read(cx).text()),
        })
    }

    fn is_changed(&self, cx: &App) -> bool {
        self.typed(cx).as_ref() != Ok(&self.opened)
    }

    fn mask(&self, masked: bool, cx: &mut Context<PasswordsPage>) {
        for field in [&self.password, &self.one_time] {
            field.update(cx, |field, cx| field.set_masked(masked, cx));
        }
    }
}

impl PasswordsPage {
    /// Opens `entry`, a login on this device, once the user is confirmed.
    pub(super) fn open_login(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let passwords = self.passwords.read(cx);
        let whole = match passwords.whole_local(&entry) {
            Ok(whole) => whole,
            Err(problem) => {
                log::error!("a login on this device was not opened: {problem}");
                return;
            }
        };
        let history = passwords.history(&entry);
        let editing = Editing::new(Some(entry), whole, history, window, cx);
        self.go(View::Login(Box::new(editing)), cx);
        self.tick(window, cx);
    }

    /// Opens an empty form, for a login the user types.
    pub(super) fn add_login(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let editing = Editing::new(None, Whole::default(), Vec::new(), window, cx);
        let first = editing.sites[0].read(cx).focus_handle(cx);
        self.go(View::Login(Box::new(editing)), cx);
        window.focus(&first, cx);
    }

    /// Opens the form filled with the draft `id`, to save it as a login.
    pub(super) fn open_draft(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let passwords = self.passwords.read(cx);
        let Some(password) = passwords.draft_password(id) else {
            return;
        };
        let Some(draft) = passwords.drafts().into_iter().find(|draft| draft.id == id) else {
            return;
        };
        let whole = Whole {
            username: draft.username,
            password,
            origins: vec![draft.origin],
            ..Whole::default()
        };
        let editing = Editing::new(None, whole, Vec::new(), window, cx);
        editing.mask(true, cx);
        self.go(View::Login(Box::new(editing)), cx);
    }

    fn editing(&mut self) -> Option<&mut Editing> {
        match &mut self.view {
            View::Login(editing) => Some(editing),
            _ => None,
        }
    }

    /// Follows the login open each second: its code changes and says how
    /// long it lasts, and the confirmation of the user runs out.
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ticking = Some(cx.spawn_in(window, async move |view, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let going = view.update(cx, |view, cx| view.ticked(cx));
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        }));
    }

    /// Whether the login is still open.
    fn ticked(&mut self, cx: &mut Context<Self>) -> bool {
        let present = self.passwords.read(cx).is_present();
        let View::Login(editing) = &mut self.view else {
            return false;
        };
        if !present && !editing.locked {
            if !editing.is_changed(cx) {
                self.go(View::List, cx);
                return false;
            }
            editing.locked = true;
            editing.shown_earlier = None;
            editing.mask(true, cx);
            cx.notify();
        } else if editing.key.is_some() {
            cx.notify();
        }
        true
    }

    /// Does what the user was confirmed for, in the login open.
    pub(super) fn carry_out_in_login(&mut self, guarded: &Guarded, cx: &mut Context<Self>) {
        let Some(editing) = self.editing() else {
            return;
        };
        editing.locked = false;
        let copied = match guarded {
            Guarded::Show => {
                let masked = editing.password.read(cx).is_masked();
                editing.mask(!masked, cx);
                None
            }
            Guarded::CopyPassword => Some(editing.password.read(cx).text().to_string()),
            Guarded::CopyCode => editing
                .key
                .as_ref()
                .map(|key| key.code_now().0.expose().to_string()),
            Guarded::ShowEarlier(at) => {
                editing.shown_earlier = (editing.shown_earlier != Some(*at)).then_some(*at);
                None
            }
            Guarded::CopyEarlier(at) => editing
                .history
                .get(*at)
                .map(|earlier| earlier.password.expose().to_string()),
            _ => None,
        };
        if let Some(copied) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(copied));
        }
        cx.notify();
    }

    /// Saves what is typed in the login open.
    fn save_login(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing() else {
            return;
        };
        let whole = match editing.typed(cx) {
            Ok(whole) => whole,
            Err(why) => {
                editing.problem = Some(why);
                cx.notify();
                return;
            }
        };
        editing.problem = None;
        let entry = editing.entry.clone();
        let saving = self.passwords.update(cx, |passwords, cx| match &entry {
            Some(entry) => passwords.edit_local(entry, whole, cx),
            None => passwords.add_local(whole, cx),
        });
        cx.spawn(async move |view, cx| {
            let saved = saving.await;
            let _ = view.update(cx, |view, cx| {
                match saved {
                    Ok(_) => view.go(View::List, cx),
                    Err(problem) => {
                        if let Some(editing) = view.editing() {
                            editing.problem = Some(passwords::told(ManagerId::Local, &problem));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Types a new password in the login open, shown: one the site takes,
    /// where its rules are known.
    fn make_password(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = self.editing() else {
            return;
        };
        let rules = LoginOrigin::of(editing.sites[0].read(cx).text())
            .and_then(|origin| PasswordRules::listed_for(origin.host()))
            .unwrap_or_default();
        match strong_password(&rules) {
            Some(password) => {
                editing.password.update(cx, |field, cx| {
                    field.set_masked(false, cx);
                    field.set_text(password.expose().to_string(), cx);
                });
            }
            None => editing.problem = Some("No password could be made. Try again.".into()),
        }
        cx.notify();
    }

    /// Asks whether to move the login open to `to`: what is typed is saved
    /// first, by the user.
    fn ask_to_move(&mut self, to: ManagerId, cx: &mut Context<Self>) {
        let Some(editing) = self.editing() else {
            return;
        };
        let Some(entry) = editing.entry.clone() else {
            return;
        };
        if editing.is_changed(cx) {
            editing.problem = Some("Save your changes first, then move the login.".into());
        } else {
            self.confirming = Some(Confirm::Move(entry, to));
        }
        cx.notify();
    }

    /// Moves `entry` to `to`, as the user confirmed.
    pub(super) fn move_login(&mut self, entry: Entry, to: ManagerId, cx: &mut Context<Self>) {
        let moving = self
            .passwords
            .update(cx, |passwords, cx| passwords.move_local(&entry, to, cx));
        cx.spawn(async move |view, cx| {
            let moved = moving.await;
            let _ = view.update(cx, |view, cx| {
                match moved {
                    Ok(()) => view.go(View::List, cx),
                    Err(problem) => {
                        if let Some(editing) = view.editing() {
                            editing.problem = Some(passwords::told(to, &problem));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The login open, its fields and what can be done with it.
    pub(super) fn login(&self, editing: &Editing, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let header = match &editing.entry {
            Some(entry) => {
                PageHeader::new(entry.title.clone()).description(if entry.title == entry.site() {
                    String::new()
                } else {
                    entry.site()
                })
            }
            None => PageHeader::new("Add login").description("Kept on this device, encrypted."),
        };
        let mut children = vec![back(cx), header.into_any_element()];
        children.extend(
            editing
                .entry
                .as_ref()
                .and_then(|entry| self.flaw(entry, cx)),
        );
        children.push(self.form(editing, cx));
        if !editing.history.is_empty() {
            children.push(Self::earlier(editing, cx));
        }
        children
    }

    /// The most pressing thing wrong with the password of `entry`.
    fn flaw(&self, entry: &Entry, cx: &mut Context<Self>) -> Option<AnyElement> {
        let flaw = self
            .passwords
            .read(cx)
            .findings()?
            .iter()
            .find(|found| found.entry.id == entry.id && !found.dismissed)?
            .flaw;
        let (tone, title) = match flaw {
            Flaw::Breached => (AlertTone::Red, "Found in a data breach"),
            Flaw::Reused => (AlertTone::Orange, "Used for another login too"),
            Flaw::Weak => (AlertTone::Orange, "Easy to guess"),
        };
        let dismissed = entry.clone();
        Some(
            Alert::new(tone)
                .title(title)
                .description(
                    "Change this password on the site. When you sign in with the new one, \
                     you're asked to update it here.",
                )
                .action(self.change_password(entry, "login", cx))
                .action(
                    small_button("dismiss-flaw", "Dismiss")
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.dismiss(&dismissed, flaw, true, cx);
                        })),
                )
                .into_any_element(),
        )
    }

    fn form(&self, editing: &Editing, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let adding = editing.entry.is_none();
        let label = |text: &'static str| {
            div()
                .w(px(LABEL_WIDTH))
                .flex_none()
                .line_height(px(FIELD_HEIGHT))
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2)
                .child(text)
        };
        // A field's name stays beside its first line.
        let row = |name: &'static str, control: AnyElement| {
            CardBody::new().divided(true).child(
                div()
                    .flex()
                    .items_start()
                    .gap(px(tokens::SPACE_3))
                    .child(label(name))
                    .child(div().flex_1().min_w_0().child(control)),
            )
        };
        let removable = editing.sites.len() > 1;
        let sites = editing.sites.iter().enumerate().map(|(place, site)| {
            let field = InputGroup::new(("login-site", place), site.clone());
            if !removable {
                return field;
            }
            field.end(
                field_button(("remove-site", place), IconName::X, "Remove website").on_click(
                    cx.listener(move |view, _, _, cx| {
                        if let Some(editing) = view.editing()
                            && editing.sites.len() > 1
                            && place < editing.sites.len()
                        {
                            editing.sites.remove(place);
                        }
                        cx.notify();
                    }),
                ),
            )
        });
        let websites = div()
            .flex()
            .flex_col()
            .items_stretch()
            .gap(px(tokens::SPACE_2))
            .children(sites.collect::<Vec<_>>())
            .child(
                div().flex().child(
                    small_button("add-site", "Add website")
                        .variant(ButtonVariant::Ghost)
                        .icon(IconName::Plus)
                        .on_click(cx.listener(|view, _, window, cx| {
                            let site =
                                cx.new(|cx| TextField::new(window, cx).placeholder("example.com"));
                            let keys = site.read(cx).focus_handle(cx);
                            if let Some(editing) = view.editing() {
                                editing.sites.push(site);
                            }
                            window.focus(&keys, cx);
                            cx.notify();
                        })),
                ),
            );
        let mut username = InputGroup::new("login-username", editing.username.clone());
        if !adding {
            let field = editing.username.clone();
            username = username.end(
                field_button("copy-username", IconName::Copy, "Copy username").on_click(
                    move |_, _, cx| {
                        let name = field.read(cx).text().to_string();
                        cx.write_to_clipboard(ClipboardItem::new_string(name));
                    },
                ),
            );
        }
        let hidden = editing.password.read(cx).is_masked();
        let (eye, says) = if hidden {
            (IconName::Eye, "Show password")
        } else {
            (IconName::EyeSlash, "Hide password")
        };
        let show = field_button(if hidden { "show" } else { "hide" }, eye, says).on_click(
            cx.listener(move |view, _, window, cx| {
                if adding || !hidden {
                    // Typed just now, or shown already: no one is asked.
                    view.carry_out_in_login(&Guarded::Show, cx);
                } else {
                    view.guarded(Guarded::Show, window, cx);
                }
            }),
        );
        let copy = (!adding).then(|| {
            field_button("copy-password", IconName::Copy, "Copy password").on_click(
                cx.listener(|view, _, window, cx| view.guarded(Guarded::CopyPassword, window, cx)),
            )
        });
        let make = field_button(
            "make-password",
            IconName::ArrowsClockwise,
            "Make a strong password",
        )
        .on_click(cx.listener(|view, _, _, cx| view.make_password(cx)));
        let password = InputGroup::new("login-password", editing.password.clone()).end(
            div()
                .flex()
                .gap(px(tokens::SPACE_1))
                .child(show)
                .children(copy)
                .child(make),
        );
        // The code of the moment, in two groups as authenticators show it,
        // and the seconds it lasts.
        let code = editing.key.as_ref().map(|key| {
            let (code, left) = key.code_now();
            let digits = code.expose();
            let grouped = if editing.locked {
                "••• •••".to_string()
            } else {
                let half = digits.len() / 2;
                format!("{} {}", &digits[..half], &digits[half..])
            };
            let line = div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .min_h(px(FIELD_HEIGHT))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .font_features(tabular_figures())
                        .child(grouped),
                )
                .child(
                    div()
                        .flex_1()
                        .text_size(px(tokens::TEXT_SM))
                        .font_features(tabular_figures())
                        .text_color(colors.ink_2)
                        .child(format!("{left} s")),
                )
                .child(
                    small_button("copy-code", "Copy")
                        .variant(ButtonVariant::Ghost)
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.guarded(Guarded::CopyCode, window, cx)
                        })),
                );
            row("Code", line.into_any_element())
        });
        let note_keys = editing.note.read(cx).focus_handle(cx);
        let note = div()
            .min_h(px(56.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(tokens::RADIUS_CONTROL))
            .bg(colors.field)
            .cursor_text()
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.focus(&note_keys, cx)
            })
            .child(editing.note.clone());
        let key = InputGroup::new("login-one-time", editing.one_time.clone());
        Card::new()
            .child(row("Website", websites.into_any_element()))
            .child(row(
                "Name",
                InputGroup::new("login-title", editing.title.clone()).into_any_element(),
            ))
            .child(row("Username", username.into_any_element()))
            .child(row("Password", password.into_any_element()))
            .child(row("Code key", key.into_any_element()))
            .children(code)
            .child(row("Note", note.into_any_element()))
            .children(editing.problem.clone().map(|problem| {
                CardBody::new().divided(true).child(
                    div()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.red)
                        .child(problem),
                )
            }))
            .child(self.footer(editing, cx))
            .into_any_element()
    }

    fn footer(&self, editing: &Editing, cx: &mut Context<Self>) -> CardFooter {
        let mut footer = CardFooter::new();
        if let Some(entry) = editing.entry.clone() {
            footer = footer.child(
                small_button("delete-login", "Delete")
                    .variant(ButtonVariant::DangerOutline)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.confirming = Some(Confirm::DeleteLogin(entry.clone()));
                        cx.notify();
                    })),
            );
            let places = self.passwords.read(cx).movable_to();
            if !places.is_empty() {
                let view = cx.weak_entity();
                let menu = places
                    .iter()
                    .fold(
                        Menu::new("move-login", small_button("move-login-to", "Move to…")).above(),
                        |menu, place| menu.item(MenuItem::new(place.name())),
                    )
                    .on_choose(move |at, _, cx| {
                        if let Some(to) = places.get(at).copied() {
                            let _ = view.update(cx, |view, cx| view.ask_to_move(to, cx));
                        }
                    });
                footer = footer.child(menu);
            }
        }
        let save = if editing.entry.is_none() {
            "Add login"
        } else {
            "Save"
        };
        footer
            .child(div().flex_1())
            .child(
                small_button("cancel-login", "Cancel")
                    .variant(ButtonVariant::Ghost)
                    .on_click(cx.listener(|view, _, _, cx| view.go(View::List, cx))),
            )
            .child(
                small_button("save-login", save)
                    .variant(ButtonVariant::Primary)
                    .on_click(cx.listener(|view, _, _, cx| view.save_login(cx))),
            )
    }

    /// The passwords the login had before, the latest first.
    fn earlier(editing: &Editing, cx: &mut Context<Self>) -> AnyElement {
        let colors = cx.theme().colors();
        let clock = Clock {
            now: system::now(),
            utc_offset: system::utc_offset(),
        };
        let last = editing.history.len() - 1;
        let rows: Vec<_> = editing
            .history
            .iter()
            .enumerate()
            .map(|(place, earlier)| {
                let shown = editing.shown_earlier == Some(place);
                let (eye, says) = if shown {
                    (IconName::EyeSlash, "Hide password")
                } else {
                    (IconName::Eye, "Show password")
                };
                let text: SharedString = if shown {
                    earlier.password.expose().to_string().into()
                } else {
                    HIDDEN.into()
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .min_h(px(44.))
                    .px(px(tokens::SPACE_3))
                    .text_size(px(tokens::TEXT_SM))
                    .when(place < last, |row| {
                        row.border_b_1().border_color(colors.line_soft)
                    })
                    .child(div().flex_1().min_w_0().truncate().child(text))
                    .child(
                        div()
                            .flex_none()
                            .text_color(colors.ink_2)
                            .child(format!("Until {}", clock.when(earlier.until))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(tokens::SPACE_1))
                            .child(field_button(("show-earlier", place), eye, says).on_click(
                                cx.listener(move |view, _, window, cx| {
                                    view.guarded(Guarded::ShowEarlier(place), window, cx)
                                }),
                            ))
                            .child(
                                field_button(
                                    ("copy-earlier", place),
                                    IconName::Copy,
                                    "Copy password",
                                )
                                .on_click(cx.listener(
                                    move |view, _, window, cx| {
                                        view.guarded(Guarded::CopyEarlier(place), window, cx)
                                    },
                                )),
                            ),
                    )
            })
            .collect();
        Card::new()
            .title("Earlier passwords")
            .children(rows)
            .into_any_element()
    }
}

/// A button at the end of a field, or of a row as dense.
pub(super) fn field_button(
    id: impl Into<gpui::ElementId>,
    icon: IconName,
    says: &'static str,
) -> Button {
    Button::new(id)
        .icon(icon)
        .variant(ButtonVariant::Ghost)
        .size(ButtonSize::Xs)
        .shape(Shape::Rounded)
        .muted()
        .tooltip(says, None::<SharedString>)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_shown_as_it_is_typed_and_read_back_the_same() {
        for address in ["https://www.example.com", "http://192.168.1.1:8080"] {
            let origin = LoginOrigin::of(address).expect("an origin");
            assert_eq!(LoginOrigin::of(&typed(&origin)), Some(origin));
        }
        let origin = LoginOrigin::of("https://example.com/login").expect("an origin");
        assert_eq!(typed(&origin), "example.com");
    }
}
