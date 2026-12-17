//! What a window does with the login forms of its pages: it offers to save
//! the password the user signed in with, and lists the logins it has under
//! the field the user went into, to fill the form with the one chosen.
//!
//! The engine says which frame of a page the user was in, and its origin,
//! which the engine read from what the browser knows of the frame and never
//! from the page: the logins offered and filled are those of that origin,
//! and those of the rest of its site, apart, for the user to choose. Nothing
//! is filled that the user did not choose. A private tab never offers to
//! save, and may fill.

use super::{Shell, pages};
use crate::{
    login_list::{self, LoginList},
    password_prompt::{self, Answer},
    passwords,
};
use browser_core::{
    TabId,
    passwords::{LoginId, LoginOrigin, Offer, Secret, source::Offered},
};
use engine::{Credentials, KeyPress, LoginField, LoginFrame, PageEvent, Rect};
use fndn::motion::{self, Timing};
use gpui::{
    AnyElement, App, Context, IntoElement as _, ParentElement as _, Window, anchored, deferred, px,
};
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
    /// The login saved under the same name, when the offer is to change it.
    update: Option<LoginId>,
}

#[derive(Clone)]
struct Field {
    tab: TabId,
    at: LoginFrame,
    origin: LoginOrigin,
    /// Where it is in its page, in the units of the page's place.
    bounds: Rect,
    /// What the sources had for its origin when the user went in.
    offered: Vec<Offered>,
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
        let offered = self.browser.read(cx).passwords().read(cx).offered(&origin);
        log::debug!(
            "the user went into a {field:?} field of {origin}: {} logins to offer",
            offered.len()
        );
        self.logins.list_open = !offered.is_empty();
        self.logins.field = Some(Field {
            tab,
            at: at.clone(),
            origin,
            bounds,
            offered,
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
        if private || !self.browser.read(cx).settings().offer_saving_passwords {
            return;
        }
        let Some(origin) = LoginOrigin::of(&at.origin) else {
            return;
        };
        let offer =
            self.browser
                .read(cx)
                .passwords()
                .read(cx)
                .offer(&origin, &login.name, &login.password);
        let update = match offer {
            Offer::Nothing => return,
            Offer::Save => None,
            Offer::Update(id) => Some(id),
        };
        self.logins.offers_made += 1;
        self.logins.offers.retain(|offer| offer.tab != tab);
        self.logins.offers.push(SaveOffer {
            number: self.logins.offers_made,
            tab,
            origin,
            username: login.name.clone(),
            password: Secret::new(login.password.as_str()),
            update,
        });
        cx.notify();
    }

    /// The offer to save over the page of `tab`, as the prompt shows it.
    pub(super) fn password_offer_over(&self, tab: TabId) -> Option<password_prompt::Offered> {
        let offer = self.logins.offers.iter().find(|offer| offer.tab == tab)?;
        Some(password_prompt::Offered {
            number: offer.number,
            site: offer.origin.site().into(),
            username: offer.username.clone().into(),
            update: offer.update.is_some(),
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
        let passwords = self.browser.read(cx).passwords().clone();
        let done = passwords.update(cx, |passwords, cx| match answer {
            Answer::NotNow => Ok(()),
            Answer::Never => passwords.set_never_saved(&offer.origin, true, cx),
            Answer::Save => passwords
                .save(&offer.origin, &offer.username, offer.password.clone(), cx)
                .map(|saved| log::info!("a login was saved for {}: {saved:?}", offer.origin)),
        });
        if let Err(error) = done {
            log::error!("the login could not be saved: {error:#}");
            self.tell(offer.tab, "The password could not be saved", cx);
        }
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

    /// The command to fill a password: fills the field the user was last
    /// in, in the page in view, with the one login there is for its origin,
    /// or opens the list of them to choose from.
    pub(super) fn fill_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.site_in_view() else {
            return;
        };
        let Some(field) = self.logins.field.as_mut().filter(|field| field.tab == tab) else {
            self.tell(tab, "Go into the sign-in form of the page first", cx);
            return;
        };
        // What the sources have may have changed since.
        field.offered = self
            .browser
            .read(cx)
            .passwords()
            .read(cx)
            .offered(&field.origin);
        let exact = field
            .offered
            .iter()
            .filter(|offered| !offered.same_site)
            .count();
        if field.offered.is_empty() {
            let site = field.origin.site();
            self.tell(tab, format!("No password is saved for {site}"), cx);
        } else if exact == 1 && field.offered.len() == 1 {
            self.fill_with(0, window, cx);
        } else {
            self.logins.list_open = true;
            self.logins.list_pressed = false;
            cx.notify();
        }
    }

    /// Fills the field the user was in with the login at `row` of its list.
    fn fill_with(&mut self, row: usize, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = self.logins.field.clone() else {
            return;
        };
        let Some(offered) = field.offered.get(row) else {
            return;
        };
        self.close_login_list(cx);
        let giving = self
            .browser
            .read(cx)
            .passwords()
            .read(cx)
            .give(offered, &field.origin);
        let given = passwords::given(giving, cx);
        let engine = self.engine.clone();
        cx.spawn(async move |shell, cx| match given.await {
            Ok((name, password)) => engine.fill_login(
                pages::page_of(field.tab),
                &field.at,
                Credentials {
                    name,
                    password: password.expose().to_string(),
                },
            ),
            Err(error) => {
                log::warn!("a login could not be filled: {error:#}");
                let _ = shell.update(cx, |shell, cx| {
                    shell.tell(field.tab, "The password could not be had", cx);
                });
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
        if !self.keys_of_list().contains(press) {
            return false;
        }
        let rows = self
            .logins
            .field
            .as_ref()
            .map_or(0, |field| field.offered.len());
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
    fn keys_of_list(&self) -> Vec<KeyPress> {
        let in_view = self.site_in_view();
        let open = self.logins.list_open
            && self
                .logins
                .field
                .as_ref()
                .is_some_and(|field| Some(field.tab) == in_view && !field.offered.is_empty());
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
        let keys = self.keys_of_list();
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
        let Some(field) = field else {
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
        let list = LoginList::new(
            field.offered.clone(),
            bounds.width as f32,
            on_choose,
            on_point,
            on_press,
            on_bounds,
        )
        .highlighted(self.logins.highlighted);
        Some(
            deferred(anchored().position(at).snap_to_window().child(list))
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
            .and_then(|tab| Some((tab, self.password_offer_over(tab)?)));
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
