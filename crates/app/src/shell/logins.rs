//! What a window does with the login forms of its pages: it offers to save
//! the password the user signed in with in their password manager, and
//! lists the logins the managers have under the field the user went into,
//! to fill the form with the one chosen.
//!
//! The engine says which frame of a page the user was in, and its origin,
//! which the engine read from what the browser knows of the frame and never
//! from the page: the logins offered and filled are those of that origin,
//! and those of the rest of its site, apart, for the user to choose. Nothing
//! is filled that the user did not choose. The password is asked of the
//! manager as it is filled, and dropped once given to the page. A private
//! tab never offers to save, and may fill. The logins on this device are
//! always there to save to.
//!
//! A field that asks for a one-time code lists the logins of its origin
//! that may have one (those on this device without a key of codes are left
//! out), and is filled with the code of the one chosen, asked of its
//! manager as it is filled.

use super::{Shell, pages};
use crate::{
    login_list::{self, LoginList, Row},
    password_prompt::{self, Answer},
    passwords::{self, Offer},
};
use browser_core::{
    BuiltIn, TabId,
    passwords::{LoginOrigin, Secret, manager::ManagerId},
};
use engine::{Credentials, KeyPress, LoginField, LoginFrame, PageEvent, Rect};
use fndn::layer::layer;
use fndn::motion::{self, Timing};
use gpui::{AnyElement, App, Context, IntoElement as _, ParentElement as _, Window, anchored, px};
use std::{rc::Rc, time::Duration};

/// How long the list waits, once the page said its field was left, before
/// it goes: a press in the list leaves the field too, and comes first.
const LEAVE_DELAY: Duration = Duration::from_millis(250);

/// What the window knows of logins.
#[derive(Default)]
pub(super) struct Logins {
    /// What the user signed in with, offered to save, by tab: one each.
    offers: Vec<SaveOffer>,
    /// Numbers the offers.
    offers_made: u64,
    /// The field the user was last in, in a page of the window.
    field: Option<Field>,
    /// The list is open under that field.
    list_open: bool,
    /// The row of the list the highlight is on.
    highlighted: Option<usize>,
    /// The pointer went down in the list since it opened.
    list_pressed: bool,
    /// Counts the times the page said its field was left: a wait to close
    /// the list is over when another began.
    leaves: u64,
    /// The password prompt last shown and the tab it was over, kept while
    /// it leaves.
    prompt_last: Option<(TabId, password_prompt::Offered)>,
    /// The prompt is in its place: the page leaves the pointer to it.
    prompt_settled: bool,
    /// The keys the open list takes from the page, as last asked.
    keys_held: Vec<KeyPress>,
}

struct SaveOffer {
    number: u64,
    tab: TabId,
    origin: LoginOrigin,
    username: String,
    password: Secret,
    /// To save in one of the managers, or to update the login one has
    /// under the same name.
    offer: Offer,
}

#[derive(Clone)]
struct Field {
    tab: TabId,
    at: LoginFrame,
    origin: LoginOrigin,
    /// What it asks for: a one-time code, or a name or password.
    kind: LoginField,
    /// Where it is in its page, in the units of the page's place.
    bounds: Rect,
}

impl Shell {
    /// Takes in what a page says of its login forms. `true` when the event
    /// was one of those.
    pub(super) fn login_event(
        &mut self,
        tab: TabId,
        private: bool,
        event: &PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match event {
            PageEvent::LoginFieldEntered { at, field, bounds } => {
                self.login_field_entered(tab, at, *field, *bounds, cx);
            }
            PageEvent::LoginFieldLeft => self.login_field_left(tab, window, cx),
            PageEvent::SignedIn { at, login } => self.signed_in(tab, private, at, login, cx),
            // The page went to another document: its fields went with it.
            PageEvent::Url(_) => {
                if self
                    .logins
                    .field
                    .as_ref()
                    .is_some_and(|field| field.tab == tab)
                {
                    self.close_login_list(cx);
                    self.logins.field = None;
                }
                return false;
            }
            _ => return false,
        }
        true
    }

    fn login_field_entered(
        &mut self,
        tab: TabId,
        at: &LoginFrame,
        field: LoginField,
        bounds: Rect,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = LoginOrigin::of(&at.origin) else {
            return;
        };
        // A manager not asked yet is asked now: its logins fill the list
        // as they come.
        let passwords = self.browser.read(cx).passwords().clone();
        passwords.update(cx, |passwords, cx| passwords.wake(cx));
        log::debug!("the user went into a {field:?} field of {origin}");
        self.logins.list_open = true;
        self.logins.field = Some(Field {
            tab,
            at: at.clone(),
            origin,
            kind: field,
            bounds,
        });
        self.logins.highlighted = None;
        self.logins.list_pressed = false;
        self.logins.leaves += 1;
        cx.notify();
    }

    fn login_field_left(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.logins.list_open
            || self
                .logins
                .field
                .as_ref()
                .is_none_or(|field| field.tab != tab)
        {
            return;
        }
        self.logins.leaves += 1;
        let leave = self.logins.leaves;
        cx.spawn_in(window, async move |shell, cx| {
            cx.background_executor().timer(LEAVE_DELAY).await;
            let _ = shell.update(cx, |shell, cx| {
                if shell.logins.leaves == leave && !shell.logins.list_pressed {
                    shell.close_login_list(cx);
                }
            });
        })
        .detach();
    }

    fn close_login_list(&mut self, cx: &mut Context<Self>) {
        if self.logins.list_open {
            self.logins.list_open = false;
            self.logins.highlighted = None;
            self.pages.set_overlay(pages::Over::LoginList, None, 1.);
            cx.notify();
        }
    }

    fn signed_in(
        &mut self,
        tab: TabId,
        private: bool,
        at: &LoginFrame,
        login: &Credentials,
        cx: &mut Context<Self>,
    ) {
        // Nothing of a private tab is kept.
        let settings = self.browser.read(cx).settings();
        if private || !settings.offer_saving_passwords {
            return;
        }
        let Some(origin) = LoginOrigin::of(&at.origin) else {
            return;
        };
        if settings.never_saves_on(&origin) {
            return;
        }
        let password = Secret::new(login.password.as_str());
        let passwords = self.browser.read(cx).passwords().clone();
        let offer = passwords.update(cx, |passwords, cx| {
            passwords.offer(&origin, &login.name, password.clone(), cx)
        });
        let username = login.name.clone();
        cx.spawn(async move |shell, cx| {
            let offer = offer.await;
            if offer == Offer::Nothing {
                return;
            }
            let _ = shell.update(cx, |shell, cx| {
                shell.logins.offers_made += 1;
                shell.logins.offers.retain(|offer| offer.tab != tab);
                shell.logins.offers.push(SaveOffer {
                    number: shell.logins.offers_made,
                    tab,
                    origin,
                    username,
                    password,
                    offer,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The offer to save over the page of `tab`, as the prompt shows it.
    pub(super) fn password_offer_over(
        &self,
        tab: TabId,
        cx: &App,
    ) -> Option<password_prompt::Offered> {
        let offer = self.logins.offers.iter().find(|offer| offer.tab == tab)?;
        let passwords = self.browser.read(cx).passwords().read(cx);
        let named = |manager: ManagerId| (manager, passwords.destination(manager).into());
        let (to, update): (Vec<_>, bool) = match &offer.offer {
            Offer::Nothing => return None,
            Offer::Save(managers) => (managers.iter().copied().map(named).collect(), false),
            Offer::Update(entry) => (vec![named(entry.manager)], true),
        };
        let last = self.browser.read(cx).settings().password_managers.save_to;
        let chosen = to
            .iter()
            .position(|(manager, _)| Some(*manager) == last)
            .unwrap_or(0);
        Some(password_prompt::Offered {
            number: offer.number,
            site: offer.origin.site().into(),
            username: offer.username.clone().into(),
            to,
            chosen,
            update,
        })
    }

    /// The user answered the offer numbered `number`.
    pub(super) fn answer_password_offer(
        &mut self,
        number: u64,
        answer: Answer,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self
            .logins
            .offers
            .iter()
            .position(|offer| offer.number == number)
        else {
            return;
        };
        let offer = self.logins.offers.remove(at);
        self.pages
            .set_overlay(pages::Over::PasswordPrompt, None, 1.);
        let to = match answer {
            Answer::NotNow => return cx.notify(),
            Answer::Never => {
                let mut settings = self.browser.read(cx).settings().clone();
                settings.set_never_saves_on(&offer.origin, true);
                self.change_settings(settings, cx);
                return cx.notify();
            }
            Answer::Save(to) => to,
        };
        // Where the user saves is offered first the next time.
        let mut settings = self.browser.read(cx).settings().clone();
        if !matches!(offer.offer, Offer::Update(_))
            && settings.password_managers.save_to != Some(to)
        {
            settings.password_managers.save_to = Some(to);
            self.change_settings(settings, cx);
        }
        let passwords = self.browser.read(cx).passwords().clone();
        let saving = passwords.update(cx, |passwords, cx| match &offer.offer {
            Offer::Update(entry) => passwords.update(entry, offer.password.clone(), cx),
            _ => passwords.save(
                to,
                &offer.origin,
                &offer.username,
                offer.password.clone(),
                cx,
            ),
        });
        let tab = offer.tab;
        cx.spawn(async move |shell, cx| {
            let said = match saving.await {
                Ok(()) => {
                    log::info!("a login was saved in {} for {}", to.name(), offer.origin);
                    match to {
                        ManagerId::Local => "Saved on this device".to_string(),
                        _ => format!("Saved to {}", to.name()),
                    }
                }
                Err(problem) => {
                    log::warn!("a login could not be saved in {}: {problem}", to.name());
                    passwords::told(to, &problem)
                }
            };
            let _ = shell.update(cx, |shell, cx| shell.tell(tab, said, cx));
        })
        .detach();
        cx.notify();
    }

    /// Forgets what is offered over pages that are gone.
    pub(super) fn forget_logins_of_closed_tabs(&mut self) {
        let session = &self.session;
        self.logins
            .offers
            .retain(|offer| session.tab(offer.tab).is_some_and(|tab| tab.has_page()));
        if self
            .logins
            .field
            .as_ref()
            .is_some_and(|field| session.tab(field.tab).is_none_or(|tab| !tab.has_page()))
        {
            self.logins.field = None;
            self.logins.list_open = false;
        }
    }

    /// The tab whose page is in view, when it is a site's.
    fn site_in_view(&self) -> Option<TabId> {
        let tab = self.peek_in_view().or(self.session.active_id())?;
        let tab = self.session.tab(tab)?;
        (tab.built_in().is_none()).then(|| tab.id())
    }

    /// The rows of the list under the field the user was last in: the
    /// logins the managers have for its origin, then the rest of its site,
    /// then a row for each manager that is locked.
    fn rows(&self, cx: &App) -> Vec<Row> {
        let Some(field) = &self.logins.field else {
            return Vec::new();
        };
        let passwords = self.browser.read(cx).passwords().read(cx);
        let (mut offered, locked) = passwords.offered(&field.origin);
        if field.kind == LoginField::OneTimeCode {
            offered.retain(|login| passwords.has_one_time(&login.entry) != Some(false));
        }
        offered
            .into_iter()
            .map(Row::Login)
            .chain(locked.into_iter().map(Row::Unlock))
            .collect()
    }

    /// The command to fill a password: fills the field the user was last
    /// in, in the page in view, with the one login there is for its origin,
    /// or opens the list of them to choose from.
    pub(super) fn fill_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.site_in_view() else {
            return;
        };
        let Some(field) = self.logins.field.as_ref().filter(|field| field.tab == tab) else {
            self.tell(tab, "Click a sign-in field first", cx);
            return;
        };
        let site = field.origin.site();
        let passwords = self.browser.read(cx).passwords().clone();
        passwords.update(cx, |passwords, cx| passwords.wake(cx));
        let rows = self.rows(cx);
        let exact = rows
            .iter()
            .filter(|row| matches!(row, Row::Login(login) if !login.same_site))
            .count();
        if rows.is_empty() && field.kind == LoginField::OneTimeCode {
            self.tell(tab, format!("No saved one-time code for {site}"), cx);
        } else if rows.is_empty() {
            self.tell(tab, format!("No saved password for {site}"), cx);
        } else if exact == 1 && rows.len() == 1 {
            self.fill_with(0, window, cx);
        } else {
            self.logins.list_open = true;
            self.logins.list_pressed = false;
            cx.notify();
        }
    }

    /// Fills the field the user was in with the login at `row` of its
    /// list, or unlocks the manager of the row.
    fn fill_with(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.logins.field.clone() else {
            return;
        };
        let Some(row) = self.rows(cx).into_iter().nth(row) else {
            return;
        };
        self.close_login_list(cx);
        let passwords = self.browser.read(cx).passwords().clone();
        let login = match row {
            Row::Unlock(id @ (ManagerId::OnePassword | ManagerId::Local)) => {
                passwords.update(cx, |passwords, cx| passwords.ask(id, cx));
                return;
            }
            // Its master password is asked on the passwords page.
            Row::Unlock(ManagerId::Bitwarden) => {
                self.show(BuiltIn::Passwords);
                self.settle(window, cx);
                return;
            }
            Row::Login(login) => login,
        };
        if field.kind == LoginField::OneTimeCode {
            let code = passwords.update(cx, |passwords, cx| {
                passwords.one_time_code(&login.entry, cx)
            });
            let engine = self.engine.clone();
            cx.spawn(async move |shell, cx| match code.await {
                Ok(code) => engine.fill_code(
                    pages::page_of(field.tab),
                    &field.at,
                    code.expose().to_string(),
                ),
                Err(problem) => {
                    log::warn!("a one-time code could not be filled: {problem}");
                    let said = passwords::told(login.entry.manager, &problem);
                    let _ = shell.update(cx, |shell, cx| shell.tell(field.tab, said, cx));
                }
            })
            .detach();
            return;
        }
        let revealed = passwords.update(cx, |passwords, cx| passwords.reveal(&login.entry, cx));
        let engine = self.engine.clone();
        cx.spawn(async move |shell, cx| match revealed.await {
            Ok(revealed) => {
                passwords.update(cx, |passwords, cx| {
                    passwords.used_now(&login.entry, cx);
                    passwords.remember_filled(
                        &login.entry,
                        &field.origin,
                        &revealed.username,
                        &revealed.password,
                    );
                });
                engine.fill_login(
                    pages::page_of(field.tab),
                    &field.at,
                    Credentials {
                        name: revealed.username.clone(),
                        password: revealed.password.expose().to_string(),
                    },
                );
            }
            Err(problem) => {
                log::warn!("a login could not be filled: {problem}");
                let said = passwords::told(login.entry.manager, &problem);
                let _ = shell.update(cx, |shell, cx| shell.tell(field.tab, said, cx));
            }
        })
        .detach();
    }

    /// Takes a key the list holds, pressed in the page: `true` when it was
    /// the list's. Down and Up move the highlight, round from one end to
    /// the other; Enter fills with the login highlighted; Escape closes the
    /// list. The field keeps the keyboard, as in Chromium's own lists.
    pub(super) fn login_list_key(
        &mut self,
        press: &KeyPress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.keys_of_list(cx).contains(press) {
            return false;
        }
        let rows = self.rows(cx).len();
        match press.key.as_str() {
            "down" => {
                self.logins.highlighted =
                    Some(self.logins.highlighted.map_or(0, |row| (row + 1) % rows));
            }
            "up" => {
                self.logins.highlighted = Some(
                    self.logins
                        .highlighted
                        .map_or(rows - 1, |row| (row + rows - 1) % rows),
                );
            }
            "enter" => {
                if let Some(row) = self.logins.highlighted {
                    self.fill_with(row, window, cx);
                }
            }
            _ => self.close_login_list(cx),
        }
        cx.notify();
        true
    }

    /// The keys the list takes from the page while it is open over it:
    /// Enter only while a login is highlighted, so that it otherwise signs
    /// in as the page has it.
    fn keys_of_list(&self, cx: &App) -> Vec<KeyPress> {
        let in_view = self.site_in_view();
        let open = self.logins.list_open
            && self
                .logins
                .field
                .as_ref()
                .is_some_and(|field| Some(field.tab) == in_view)
            && !self.rows(cx).is_empty();
        if !open {
            return Vec::new();
        }
        let key = |name: &str| KeyPress {
            key: name.to_owned(),
            ctrl: false,
            shift: false,
            alt: false,
            cmd: false,
        };
        let mut keys = vec![key("down"), key("up"), key("escape")];
        if self.logins.highlighted.is_some() {
            keys.push(key("enter"));
        }
        keys
    }

    /// Has the pages leave the list's keys to the window while it is open,
    /// and give them back once it is not.
    fn hold_keys_of_list(&mut self, window: &Window, cx: &mut Context<Self>) {
        let keys = self.keys_of_list(cx);
        if keys == self.logins.keys_held {
            return;
        }
        self.logins.keys_held = keys.clone();
        let id = window.window_handle().window_id();
        self.browser
            .update(cx, |browser, _| browser.hold_keys(id, keys));
    }

    /// The list of logins under the field the user is in, when it is open
    /// over the page in view.
    pub(super) fn login_list(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        self.hold_keys_of_list(window, cx);
        let in_view = self.site_in_view();
        let field = self
            .logins
            .field
            .as_ref()
            .filter(|field| self.logins.list_open && Some(field.tab) == in_view);
        let rows = self.rows(cx);
        let Some(field) = field.filter(|_| !rows.is_empty()) else {
            self.pages.set_overlay(pages::Over::LoginList, None, 1.);
            return None;
        };
        let bounds = field.bounds;
        let below = (bounds.x, bounds.y + bounds.height);
        let at = self.pages.in_window(field.tab, below) + gpui::point(px(0.), px(login_list::GAP));
        let shell = cx.weak_entity();
        let on_choose: login_list::RowHandler = Rc::new({
            let shell = shell.clone();
            move |row, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.fill_with(row, window, cx));
            }
        });
        let on_point: login_list::RowHandler = Rc::new({
            let shell = shell.clone();
            move |row, _, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.logins.highlighted = Some(row);
                    cx.notify();
                });
            }
        });
        let on_press: login_list::PressHandler = Rc::new({
            let shell = shell.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = shell.update(cx, |shell, _| shell.logins.list_pressed = true);
            }
        });
        let on_bounds: login_list::BoundsHandler = Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell, _| {
                let overlay = Some((bounds, px(login_list::RADIUS)));
                shell
                    .pages
                    .set_overlay(pages::Over::LoginList, overlay, scale);
            });
        });
        let highlighted = self.logins.highlighted.filter(|row| *row < rows.len());
        let list = LoginList::new(
            rows,
            bounds.width as f32,
            on_choose,
            on_point,
            on_press,
            on_bounds,
        )
        .highlighted(highlighted);
        Some(
            layer(anchored().position(at).snap_to_window().child(list))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

impl Shell {
    /// The offer to save over the page in view, as the prompt shows it,
    /// and how far it has come: it comes as the permission prompt does and
    /// leaves faster, showing what it offered while it goes. It waits while
    /// the page asks for a permission: that prompt is where it would be.
    pub(super) fn password_prompt_in_view(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(TabId, password_prompt::Offered, f32)> {
        let asked_over = self.prompt_in_view().map(|asking| asking.tab);
        let offered = self
            .site_in_view()
            .filter(|tab| asked_over != Some(*tab))
            .and_then(|tab| Some((tab, self.password_offer_over(tab, cx)?)));
        let showing = offered.is_some();
        if showing {
            self.logins.prompt_last = offered;
        }
        let shown = motion::follow_from(
            "password-prompt-shown",
            0.,
            if showing { 1. } else { 0. },
            if showing {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        // Not while it comes or goes: the page shows through it.
        self.logins.prompt_settled = showing && shown >= 1.;
        if !self.logins.prompt_settled {
            self.pages
                .set_overlay(pages::Over::PasswordPrompt, None, 1.);
        }
        if !showing && shown <= 0. {
            self.logins.prompt_last = None;
        }
        let (tab, offered) = self.logins.prompt_last.clone().filter(|_| shown > 0.)?;
        Some((tab, offered, shown))
    }

    /// Told where the password prompt is: the page leaves the pointer to
    /// it there, once it is in its place.
    pub(super) fn password_prompt_bounds(
        &self,
        cx: &Context<Self>,
    ) -> password_prompt::BoundsHandler {
        let shell = cx.weak_entity();
        Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell: &mut Shell, _| {
                if shell.logins.prompt_settled {
                    let overlay = Some((bounds, px(password_prompt::RADIUS)));
                    shell
                        .pages
                        .set_overlay(pages::Over::PasswordPrompt, overlay, scale);
                }
            });
        })
    }
}
