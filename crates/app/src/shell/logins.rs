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
//!
//! A field for a new password is offered a strong one, made for what the
//! site asks. It is kept on this device before it is written in the page,
//! and as the user changes it there: a sign-up that fails does not lose
//! it. Once the site took it, the prompt offers to save it with its name,
//! and it is let go from where it was kept. It is not offered where nothing
//! may be kept: in a private tab, or on a site never saved on.
//!
//! A page may wait for a passkey while its login field is used: the engine
//! is asked for those that can answer it as the user goes into the field, and
//! they are listed with the logins. The one chosen is used by the system,
//! which asks for the finger or the code: the window never holds it.
//!
//! A site may ask the name first and the password on another page. The name
//! given is remembered for a few minutes, for the password sent to the same
//! site without one, as Chrome does.

use super::{Shell, pages};
use crate::{
    login_list::{self, LoginList, Row},
    password_prompt::{self, Answer},
    passwords::{self, Offer},
    sign_in_prompt::SignInPrompt,
};
use browser_core::{
    BuiltIn, TabId,
    passwords::{
        LoginOrigin, Secret,
        generator::strong_password,
        manager::{Entry, ManagerId},
        origin::Match,
        password_rules::PasswordRules,
    },
};
use engine::{
    Credentials, KeyPress, LoginField, LoginFrame, NewPasswordAsks, PageEvent, Passkey, Rect,
};
use fndn::TextField;
use fndn::layer::layer;
use fndn::motion::{self, Timing};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, Focusable as _, IntoElement as _,
    ParentElement as _, Window, anchored, px,
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

/// How long the list waits, once the page said its field was left, before
/// it goes: a press in the list leaves the field too, and comes first.
const LEAVE_DELAY: Duration = Duration::from_millis(250);

/// How long the strong password in a field stays unchanged before it is kept
/// again, as the user edits it.
const EDIT_DELAY: Duration = Duration::from_millis(300);

/// A strong password edited to fewer characters than this is being erased.
const SHORTEST_KEPT: usize = 6;

/// How long the name given on a first page is the one of a password sent
/// without a name after it: Chrome's own figure.
const NAME_KEPT: Duration = Duration::from_secs(5 * 60);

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
    /// Its fields.
    fields_last: Option<password_prompt::Fields>,
    /// The prompt is in its place: the page leaves the pointer to it.
    prompt_settled: bool,
    /// The keys the open list takes from the page, as last asked.
    keys_held: Vec<KeyPress>,
    /// The keys are in the password prompt in view, not in the page.
    prompt_keys: bool,
    /// The strong passwords written in the forms of pages, those of a form
    /// that failed too, until one is saved.
    strong: Vec<Strong>,
    /// The names given on a first page, the last of each tab.
    names: Vec<GivenName>,
    /// What the user gave servers that asked them to sign in, until it is
    /// known to be taken.
    given: Vec<Given>,
}

/// A strong password written in a form.
struct Strong {
    tab: TabId,
    origin: LoginOrigin,
    /// The draft it is kept as.
    draft: String,
    /// Its document is still there, and holds it. Once another came, it was
    /// sent, and may be the one the site took: it is offered again as a
    /// draft, and the next one made does not take its place.
    in_page: bool,
    /// Counts its changes: only the last is kept again.
    changes: u64,
}

struct GivenName {
    tab: TabId,
    origin: LoginOrigin,
    name: String,
    at: Instant,
}

/// The name and password given to a server that asked for them.
struct Given {
    tab: TabId,
    origin: LoginOrigin,
    login: Credentials,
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
    /// The draft the password was kept as, when the browser made it.
    draft: Option<String>,
    fields: password_prompt::Fields,
}

#[derive(Clone)]
struct Field {
    tab: TabId,
    at: LoginFrame,
    origin: LoginOrigin,
    kind: Asked,
    /// Where it is in its page, in the units of the page's place.
    bounds: Rect,
    passkeys: Passkeys,
}

/// The passkeys the page of a field waits for.
#[derive(Clone, Default)]
struct Passkeys {
    /// Those that can answer it: none may be, and one of another device can
    /// still. None when the page waits for no passkey.
    found: Option<Vec<Passkey>>,
    /// They came while a row was highlighted: they go under the rows there
    /// were, so that none moves from under the pointer.
    below: bool,
}

impl Passkeys {
    /// The list with the passkeys, around the `rows` of logins.
    fn around(&self, rows: Vec<Row>) -> Vec<Row> {
        let Some(found) = &self.found else {
            return rows;
        };
        let passkeys = found.iter().cloned().map(Row::Passkey);
        let mut all: Vec<Row> = match self.below {
            true => rows.into_iter().chain(passkeys).collect(),
            false => passkeys.chain(rows).collect(),
        };
        all.push(Row::PasskeyElsewhere);
        all
    }
}

/// What the field the user is in asks for.
#[derive(Clone)]
enum Asked {
    /// A name or a password the user has, or a one-time code.
    Kept(LoginField),
    /// A new password.
    New {
        /// What the site takes.
        rules: PasswordRules,
        /// The name in the form.
        username: String,
        /// The strong one offered, or the one the field holds.
        password: Secret,
        held: bool,
    },
}

impl Asked {
    fn is_code(&self) -> bool {
        matches!(self, Asked::Kept(LoginField::OneTimeCode))
    }

    /// Whether a passkey can take the place of what it asks for.
    fn takes_passkey(&self) -> bool {
        matches!(self, Asked::Kept(_)) && !self.is_code()
    }
}

/// Whether `one` and `other` are of one site: a name given to the first may
/// be who signs in to the second.
fn same_site(one: &LoginOrigin, other: &LoginOrigin) -> bool {
    one.matching(other) != Match::None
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
                self.login_field_entered(tab, at, Asked::Kept(*field), *bounds, cx);
            }
            PageEvent::NewPasswordFieldEntered { at, asks, bounds } => {
                self.new_password_asked(tab, private, at, asks, *bounds, cx);
            }
            PageEvent::StrongPasswordHeld { at, login, bounds } => {
                self.strong_password_held(tab, at, login, *bounds, window, cx);
            }
            PageEvent::UsernameGiven { at, name } => {
                if let Some(origin) = LoginOrigin::of(&at.origin) {
                    self.name_given(tab, origin, name.clone());
                }
            }
            PageEvent::LoginFieldLeft => self.login_field_left(tab, window, cx),
            PageEvent::Passkeys { at, passkeys } => self.passkeys_told(tab, at, passkeys, cx),
            PageEvent::SignedIn { at, login, current } => {
                if let Some(origin) = LoginOrigin::of(&at.origin)
                    && self.may_keep(private, &origin, cx)
                {
                    self.signed_in(tab, origin, login, current.as_ref(), window, cx);
                }
            }
            // The page is there, and the server did not ask again: it took
            // what it was given.
            PageEvent::Load { loading: false, .. } => {
                self.given_was_taken(tab, private, window, cx);
                return false;
            }
            PageEvent::NewDocument => {
                let of_tab = |strong: &&mut Strong| strong.tab == tab;
                for strong in self.logins.strong.iter_mut().filter(of_tab) {
                    strong.in_page = false;
                }
                return false;
            }
            PageEvent::LoadFailed { .. } => {
                self.logins.given.retain(|given| given.tab != tab);
                return false;
            }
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
        kind: Asked,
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
        // Those told for the same form stay until the answer comes: the list
        // does not lose them and gain them again.
        let passkeys = match self.logins.field.take() {
            Some(field) if field.tab == tab && field.at == *at && kind.takes_passkey() => {
                Passkeys {
                    below: false,
                    ..field.passkeys
                }
            }
            _ => Passkeys::default(),
        };
        if kind.takes_passkey() {
            self.engine.read_passkeys(pages::page_of(tab), at);
        }
        self.logins.list_open = true;
        self.logins.field = Some(Field {
            tab,
            at: at.clone(),
            origin,
            kind,
            bounds,
            passkeys,
        });
        self.logins.highlighted = None;
        self.logins.list_pressed = false;
        self.logins.leaves += 1;
        cx.notify();
    }

    /// The passkeys that can answer the document at `at`, asked for as the
    /// user went into its field. The highlight stays on the row it is on.
    fn passkeys_told(
        &mut self,
        tab: TabId,
        at: &LoginFrame,
        passkeys: &Option<Vec<Passkey>>,
        cx: &mut Context<Self>,
    ) {
        let is_asked =
            |field: &Field| field.tab == tab && field.at == *at && field.kind.takes_passkey();
        if !self.logins.field.as_ref().is_some_and(is_asked) {
            return;
        }
        let highlighted = match self.logins.highlighted {
            Some(row) => self.rows(cx).into_iter().nth(row),
            None => None,
        };
        if let Some(field) = &mut self.logins.field {
            let before = &field.passkeys;
            field.passkeys = Passkeys {
                below: before.below || (highlighted.is_some() && before.found.is_none()),
                found: passkeys.clone(),
            };
        }
        self.logins.highlighted =
            highlighted.and_then(|on| self.rows(cx).iter().position(|row| *row == on));
        cx.notify();
    }

    /// Whether a password of a page at `origin` may be kept.
    fn may_keep(&self, private: bool, origin: &LoginOrigin, cx: &App) -> bool {
        let settings = self.browser.read(cx).settings();
        !private && settings.offer_saving_passwords && !settings.never_saves_on(origin)
    }

    /// The user went into an empty field for a new password: a strong one is
    /// made for it. The one offered there before is offered again.
    fn new_password_asked(
        &mut self,
        tab: TabId,
        private: bool,
        at: &LoginFrame,
        asks: &NewPasswordAsks,
        bounds: Rect,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = LoginOrigin::of(&at.origin) else {
            return;
        };
        if !self.may_keep(private, &origin, cx) {
            return;
        }
        let rules = PasswordRules::of_field(
            origin.host(),
            &asks.rules,
            &asks.pattern,
            asks.min_length,
            asks.max_length,
        );
        let before = match &self.logins.field {
            Some(field) if field.tab == tab && field.at == *at => match &field.kind {
                Asked::New {
                    rules: had,
                    password,
                    held: false,
                    ..
                } if *had == rules => Some(password.clone()),
                _ => None,
            },
            _ => None,
        };
        let Some(password) = before.or_else(|| strong_password(&rules)) else {
            return;
        };
        let username = match asks.username.trim() {
            "" => self.name_for(tab, &origin).unwrap_or_default(),
            name => name.to_string(),
        };
        let kind = Asked::New {
            rules,
            username,
            password,
            held: false,
        };
        self.login_field_entered(tab, at, kind, bounds, cx);
    }

    /// The user is in the field that holds the strong password, or changed
    /// it there: the list shows what it is now, and it is kept so.
    fn strong_password_held(
        &mut self,
        tab: TabId,
        at: &LoginFrame,
        login: &Credentials,
        bounds: Rect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = LoginOrigin::of(&at.origin) else {
            return;
        };
        let rules = match &self.logins.field {
            Some(Field {
                tab: of,
                kind: Asked::New { rules, .. },
                ..
            }) if *of == tab => rules.clone(),
            _ => PasswordRules::default(),
        };
        let password = Secret::new(login.password.as_str());
        let kind = Asked::New {
            rules,
            username: login.name.clone(),
            password: password.clone(),
            held: true,
        };
        self.login_field_entered(tab, at, kind, bounds, cx);
        let strong = self
            .logins
            .strong
            .iter_mut()
            .find(|strong| strong.tab == tab && strong.origin == origin && strong.in_page);
        let Some(strong) = strong else {
            return;
        };
        strong.changes += 1;
        // The user is erasing it: what is left on the way is no password,
        // and the last that was one stays kept.
        if login.password.len() < SHORTEST_KEPT {
            return;
        }
        let (draft, change) = (strong.draft.clone(), strong.changes);
        let username = login.name.clone();
        let passwords = self.browser.read(cx).passwords().clone();
        cx.spawn_in(window, async move |shell, cx| {
            cx.background_executor().timer(EDIT_DELAY).await;
            let is_last = shell.update(cx, |shell, _| {
                let mut strong = shell.logins.strong.iter();
                strong.any(|strong| strong.draft == draft && strong.changes == change)
            });
            if !matches!(is_last, Ok(true)) {
                return;
            }
            let keeping = passwords.update(cx, |passwords, cx| {
                passwords.keep_draft(Some(draft), &origin, &username, password, cx)
            });
            if let Err(problem) = keeping.await {
                log::warn!("a changed strong password was not kept: {problem}");
            }
        })
        .detach();
    }

    fn name_given(&mut self, tab: TabId, origin: LoginOrigin, name: String) {
        self.logins.names.retain(|given| given.tab != tab);
        self.logins.names.push(GivenName {
            tab,
            origin,
            name,
            at: Instant::now(),
        });
    }

    /// The name given a step before a form of `origin` that has none.
    fn name_for(&self, tab: TabId, origin: &LoginOrigin) -> Option<String> {
        self.logins
            .names
            .iter()
            .find(|given| {
                given.tab == tab
                    && given.at.elapsed() < NAME_KEPT
                    && same_site(&given.origin, origin)
            })
            .map(|given| given.name.clone())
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

    /// A site at `origin`, whose logins may be kept, took `login`, in place
    /// of `current` when the user changed their password.
    fn signed_in(
        &mut self,
        tab: TabId,
        origin: LoginOrigin,
        login: &Credentials,
        current: Option<&Credentials>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let password = Secret::new(login.password.as_str());
        let passwords = self.browser.read(cx).passwords().clone();
        let username = match login.name.as_str() {
            "" => self.name_for(tab, &origin).unwrap_or_default(),
            name => name.to_string(),
        };
        let current = current.map(|login| Secret::new(login.password.as_str()));
        let offer = passwords.update(cx, |passwords, cx| {
            passwords.offer(&origin, &username, password.clone(), current, cx)
        });
        let draft = passwords.read(cx).draft_with(&origin, &password);
        cx.spawn_in(window, async move |shell, cx| {
            let offer = offer.await;
            // The site took it, for this name: it is kept so, in case the
            // user does not save it now, or a manager could not be asked.
            let name = match &offer {
                Offer::Update(entry) => &entry.username,
                _ => &username,
            };
            if let (Some(draft), false) = (draft.clone(), name.is_empty()) {
                let keeping = passwords.update(cx, |passwords, cx| {
                    passwords.keep_draft(Some(draft), &origin, name, password.clone(), cx)
                });
                if let Err(problem) = keeping.await {
                    log::warn!("the name of a strong password was not kept: {problem}");
                }
            }
            if offer == Offer::Nothing {
                return;
            }
            let _ = shell.update_in(cx, |shell, window, cx| {
                let fields = prompt_fields(&username, &password, window, cx);
                shell.logins.offers_made += 1;
                shell.logins.offers.retain(|offer| offer.tab != tab);
                shell.logins.offers.push(SaveOffer {
                    number: shell.logins.offers_made,
                    tab,
                    origin,
                    username,
                    password,
                    offer,
                    draft,
                    fields,
                });
                shell.logins.prompt_keys = false;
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
            username: match &offer.offer {
                Offer::Update(entry) => entry.username.clone().into(),
                _ => offer.username.clone().into(),
            },
            to,
            chosen,
            update,
            strong: offer.draft.is_some(),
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
        self.logins.prompt_keys = false;
        // As the user left them in the prompt.
        let username = offer.fields.username.read(cx).text().trim().to_string();
        let password = match offer.fields.password.read(cx).text() {
            "" => offer.password.clone(),
            password => Secret::new(password),
        };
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
            Offer::Update(entry) => passwords.update(entry, password, cx),
            _ => passwords.save(to, &offer.origin, &username, password, cx),
        });
        let tab = offer.tab;
        // Those tried in the same tab before the one the site took are over
        // with it, when they were for the same name, or for none: one that
        // was taken has its name.
        let mut drafts: Vec<String> = offer.draft.iter().cloned().collect();
        if offer.draft.is_some() {
            let name = match &offer.offer {
                Offer::Update(entry) => &entry.username,
                _ => &username,
            };
            let kept = passwords.read(cx).drafts_for(&offer.origin);
            let tried = |strong: &&Strong| strong.tab == tab && strong.origin == offer.origin;
            for strong in self.logins.strong.iter().filter(tried) {
                let same_name = kept.iter().any(|draft| {
                    draft.id == strong.draft
                        && (draft.username.is_empty() || draft.username == *name)
                });
                if same_name && !drafts.contains(&strong.draft) {
                    drafts.push(strong.draft.clone());
                }
            }
            let strong = &mut self.logins.strong;
            strong.retain(|strong| !drafts.contains(&strong.draft));
        }
        cx.spawn(async move |shell, cx| {
            let said = match saving.await {
                Ok(()) => {
                    passwords.update(cx, |passwords, cx| {
                        for draft in drafts {
                            passwords.forget_draft(draft, cx).detach();
                        }
                    });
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
        let is_there = |tab: TabId| session.tab(tab).is_some_and(|tab| tab.has_page());
        self.logins.strong.retain(|strong| is_there(strong.tab));
        self.logins.names.retain(|given| is_there(given.tab));
        self.logins.given.retain(|given| is_there(given.tab));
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
    /// passkeys the page can be answered with, the logins the managers have for its origin, then the rest of its site,
    /// then a row for each manager that is locked. Under a field for a new
    /// password, a strong one, and those made there before and never saved.
    fn rows(&self, cx: &App) -> Vec<Row> {
        let Some(field) = &self.logins.field else {
            return Vec::new();
        };
        let passwords = self.browser.read(cx).passwords().read(cx);
        // The one in the page is no other than the one in the field.
        let in_page = self
            .logins
            .strong
            .iter()
            .find(|strong| {
                strong.tab == field.tab && strong.origin == field.origin && strong.in_page
            })
            .map(|strong| strong.draft.as_str());
        let drafts = passwords
            .drafts_for(&field.origin)
            .into_iter()
            .filter(|draft| Some(draft.id.as_str()) != in_page)
            .map(Row::Draft);
        if let Asked::New { password, held, .. } = &field.kind {
            // Not before it can be kept: the logins on this device are
            // being opened.
            if !passwords.keeps_drafts() {
                return Vec::new();
            }
            let strong = Row::Strong {
                password: password.clone(),
                held: *held,
            };
            return [strong, Row::Another].into_iter().chain(drafts).collect();
        }
        let (mut offered, locked) = passwords.offered(&field.origin);
        let locked = locked.into_iter().map(Row::Unlock);
        if field.kind.is_code() {
            offered.retain(|login| passwords.has_one_time(&login.entry) != Some(false));
            return offered.into_iter().map(Row::Code).chain(locked).collect();
        }
        // On the second page of two, the login of the name given on the
        // first comes first.
        if let Some(name) = self.name_for(field.tab, &field.origin) {
            offered.sort_by_key(|login| (login.same_site, login.entry.username != name));
        }
        let logins = offered.into_iter().map(Row::Login);
        field
            .passkeys
            .around(logins.chain(drafts).chain(locked).collect())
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
        // The page may wait for others by now.
        if field.kind.takes_passkey() {
            self.engine.read_passkeys(pages::page_of(tab), &field.at);
        }
        let mut rows = self.rows(cx);
        // A passkey that is not here is no answer to the command.
        rows.retain(|row| *row != Row::PasskeyElsewhere);
        let exact = rows
            .iter()
            .filter(|row| matches!(row, Row::Login(login) | Row::Code(login) if !login.same_site))
            .count();
        if rows.is_empty() && field.kind.is_code() {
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
        if let Row::Another = row {
            return self.suggest_another(window, cx);
        }
        self.close_login_list(cx);
        let passwords = self.browser.read(cx).passwords().clone();
        let page = pages::page_of(field.tab);
        let (login, code) = match row {
            Row::Passkey(passkey) => {
                return self.engine.use_passkey(page, &field.at, passkey.id);
            }
            Row::PasskeyElsewhere => {
                return self.engine.use_passkey_elsewhere(page, &field.at);
            }
            // It is in the field already.
            Row::Strong { held: true, .. } | Row::Another => return,
            Row::Strong { password, .. } => {
                return self.fill_strong(field, password, None, cx);
            }
            Row::Draft(draft) => {
                let Some(password) = passwords.read(cx).draft_password(&draft.id) else {
                    return;
                };
                if let Asked::New { .. } = field.kind {
                    return self.fill_strong(field, password, Some(draft.id), cx);
                }
                let login = Credentials {
                    name: draft.username,
                    password: password.expose().to_string(),
                };
                self.engine.fill_login(page, &field.at, login);
                return;
            }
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
            Row::Login(login) => (login, false),
            Row::Code(login) => (login, true),
        };
        if code {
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
        // The next page may ask for the password alone.
        if !login.entry.username.is_empty() {
            let name = login.entry.username.clone();
            self.name_given(field.tab, field.origin.clone(), name);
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

    /// Offers another strong password in place of the one shown. The list
    /// stays, and what the field holds too: it is the user's to choose.
    fn suggest_another(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &mut self.logins.field else {
            return;
        };
        if let Asked::New {
            rules,
            password,
            held,
            ..
        } = &mut field.kind
            && let Some(another) = strong_password(rules)
        {
            *password = another;
            *held = false;
        }
        cx.notify();
        // The press that asked for it is over once the page had the time to
        // say its field was left: from then on, leaving it closes the list.
        cx.spawn_in(window, async move |shell, cx| {
            cx.background_executor().timer(LEAVE_DELAY * 2).await;
            let _ = shell.update(cx, |shell, _| shell.logins.list_pressed = false);
        })
        .detach();
    }

    /// Keeps `password` on this device, then writes it in the field for a
    /// new one: it is never in the page alone. `draft` is the one it is
    /// already kept as.
    fn fill_strong(
        &mut self,
        field: Field,
        password: Secret,
        draft: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let username = match &field.kind {
            Asked::New { username, .. } => username.clone(),
            Asked::Kept(_) => String::new(),
        };
        // One tried in the same form before gives way to this one.
        let of_form = |strong: &&Strong| {
            strong.tab == field.tab && strong.origin == field.origin && strong.in_page
        };
        let replacing =
            draft.or_else(|| Some(self.logins.strong.iter().find(of_form)?.draft.clone()));
        let passwords = self.browser.read(cx).passwords().clone();
        let keeping = passwords.update(cx, |passwords, cx| {
            passwords.keep_draft(replacing, &field.origin, &username, password.clone(), cx)
        });
        let engine = self.engine.clone();
        cx.spawn(async move |shell, cx| {
            let kept = keeping.await;
            let _ = shell.update(cx, |shell, cx| match kept {
                Ok(draft) => {
                    shell.logins.strong.retain(|strong| {
                        strong.draft != draft.id && !(strong.tab == field.tab && strong.in_page)
                    });
                    shell.logins.strong.push(Strong {
                        tab: field.tab,
                        origin: field.origin,
                        draft: draft.id,
                        in_page: true,
                        changes: 0,
                    });
                    engine.fill_strong_password(
                        pages::page_of(field.tab),
                        &field.at,
                        password.expose().to_string(),
                    );
                }
                Err(problem) => {
                    log::warn!("a strong password was not kept, and not filled: {problem}");
                    let said = passwords::told(ManagerId::Local, &problem);
                    shell.tell(field.tab, said, cx);
                }
            });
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
        let note = match &field.kind {
            Asked::New { held: false, .. } => Some("Kept on this device as soon as you use it."),
            Asked::New { held: true, .. } => {
                Some("Edit it in the field. It is kept on this device as you type.")
            }
            Asked::Kept(_) => None,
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
        .note(note)
        .highlighted(highlighted);
        Some(
            layer(anchored().position(at).snap_to_window().child(list))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

/// The fields of the prompt that offers to save `username` and `password`.
fn prompt_fields(
    username: &str,
    password: &Secret,
    window: &mut Window,
    cx: &mut Context<Shell>,
) -> password_prompt::Fields {
    let field = |text: String, masked: bool, window: &mut Window, cx: &mut Context<Shell>| {
        cx.new(|cx| {
            let mut field = TextField::new(window, cx)
                .masked(masked)
                .placeholder(if masked { "" } else { "Add a username" });
            field.set_text(text, cx);
            // A long name is read from its start.
            field.show_start(cx);
            field
        })
    };
    let username = field(username.to_string(), false, window, cx);
    let password = field(password.expose().to_string(), true, window, cx);
    // The main button follows what is in the password.
    cx.observe(&password, |_, _, cx| cx.notify()).detach();
    let scope = cx.focus_handle();
    cx.on_focus_out(&scope, window, |shell, _, window, cx| {
        // The window going behind another takes nothing from the prompt.
        if window.is_window_active() && shell.logins.prompt_keys {
            shell.logins.prompt_keys = false;
            shell.settle(window, cx);
        }
    })
    .detach();
    password_prompt::Fields {
        username,
        password,
        scope,
    }
}

/// The dialog of a server that asks the user to sign in.
impl Shell {
    /// The origin of the server at `asked`, whose logins are offered in the
    /// dialog. None for a proxy: it is on the way to every site, and is none.
    pub(super) fn origin_asking(asked: &crate::sign_in_prompt::Asked) -> Option<LoginOrigin> {
        LoginOrigin::of(&asked.address()?)
    }

    /// A server asks the page of `tab` to sign in. Asking again, it did not
    /// take what it was given.
    pub(super) fn sign_in_asks_again(&mut self, tab: TabId, origin: &LoginOrigin) {
        self.logins
            .given
            .retain(|given| given.tab != tab || given.origin != *origin);
    }

    /// The user answered the dialog with `login`.
    pub(super) fn sign_in_given(&mut self, tab: TabId, origin: &LoginOrigin, login: &Credentials) {
        self.sign_in_asks_again(tab, origin);
        if login.password.is_empty() {
            return;
        }
        self.logins.given.push(Given {
            tab,
            origin: origin.clone(),
            login: login.clone(),
        });
    }

    fn given_was_taken(
        &mut self,
        tab: TabId,
        private: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // It waits for an answer still, for this or for another part of it.
        let asking = |waiting: &super::Waiting| {
            waiting.tab == tab && matches!(waiting.request, super::Waited::SignIn(_))
        };
        if self.waiting.iter().any(asking) {
            return;
        }
        let taken = self.logins.given.iter().position(|given| given.tab == tab);
        if let Some(at) = taken {
            let given = self.logins.given.remove(at);
            self.logins.given.retain(|given| given.tab != tab);
            if self.may_keep(private, &given.origin, cx) {
                self.signed_in(tab, given.origin, &given.login, None, window, cx);
            }
        }
    }

    /// The user chose `entry` in the dialog of a server at `origin`: its name
    /// and password are asked of its manager, and written in the fields.
    pub(super) fn fill_sign_in_prompt(
        &mut self,
        tab: TabId,
        origin: LoginOrigin,
        entry: Entry,
        prompt: &Entity<SignInPrompt>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let passwords = self.browser.read(cx).passwords().clone();
        let revealed = passwords.update(cx, |passwords, cx| passwords.reveal(&entry, cx));
        let prompt = prompt.downgrade();
        cx.spawn_in(window, async move |shell, cx| match revealed.await {
            Ok(revealed) => {
                passwords.update(cx, |passwords, cx| {
                    let password = &revealed.password;
                    passwords.remember_filled(&entry, &origin, &revealed.username, password);
                    passwords.used_now(&entry, cx);
                });
                let _ = prompt.update_in(cx, |prompt, window, cx| {
                    prompt.fill(&revealed.username, revealed.password.expose(), window, cx);
                });
            }
            Err(problem) => {
                log::warn!("a login could not be filled: {problem}");
                let said = passwords::told(entry.manager, &problem);
                let _ = shell.update(cx, |shell, cx| shell.tell(tab, said, cx));
            }
        })
        .detach();
    }
}

/// The keys in the password prompt.
impl Shell {
    /// The user pressed in a field of the password prompt, or asked for the
    /// keys to go to it; or gives them back to the page.
    pub(super) fn type_in_password_offer(
        &mut self,
        typing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.logins.prompt_keys = typing;
        self.keyboard = None;
        self.settle(window, cx);
    }

    /// A command takes the keys from the password prompt. Says whether they
    /// were there.
    pub(super) fn leave_password_offer(&mut self) -> bool {
        std::mem::take(&mut self.logins.prompt_keys)
    }

    /// The tab whose password prompt has the keys.
    pub(super) fn password_offer_with_keys(&self) -> Option<TabId> {
        let tab = self.site_in_view().filter(|_| self.logins.prompt_keys)?;
        self.has_password_offer(tab).then_some(tab)
    }

    pub(super) fn has_password_offer(&self, tab: TabId) -> bool {
        self.logins.offers.iter().any(|offer| offer.tab == tab)
    }

    /// Whether the page in view has a password prompt over it.
    pub(super) fn password_offer_in_view(&self) -> bool {
        self.site_in_view()
            .is_some_and(|tab| self.has_password_offer(tab))
    }

    /// Gives the keys to the password prompt over `tab`: to its first
    /// field, unless they are in it already.
    pub(super) fn give_password_offer_keys(
        &self,
        tab: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(offer) = self.logins.offers.iter().find(|offer| offer.tab == tab) else {
            return;
        };
        if offer.fields.scope.contains_focused(window, cx) {
            return;
        }
        let first = match offer.offer {
            Offer::Update(_) => &offer.fields.password,
            _ => &offer.fields.username,
        };
        let focus = first.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
    }

    /// The fields of the offer numbered `number`: those last shown while
    /// the prompt leaves.
    pub(super) fn password_offer_fields(&self, number: u64) -> Option<password_prompt::Fields> {
        let mut offers = self.logins.offers.iter();
        let there = offers.find(|offer| offer.number == number);
        there
            .map(|offer| offer.fields.clone())
            .or_else(|| self.logins.fields_last.clone())
    }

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
        if let Some((_, showing)) = &offered {
            self.logins.fields_last = self.password_offer_fields(showing.number);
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
            self.logins.fields_last = None;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn passkey(id: &str) -> Passkey {
        Passkey {
            id: id.into(),
            ..Passkey::default()
        }
    }

    fn told(found: Option<Vec<Passkey>>, below: bool) -> Vec<Row> {
        Passkeys { found, below }.around(vec![Row::Unlock(ManagerId::Bitwarden)])
    }

    #[test]
    fn the_passkeys_come_first_and_the_one_of_another_device_last() {
        assert_eq!(
            told(Some(vec![passkey("1"), passkey("2")]), false),
            [
                Row::Passkey(passkey("1")),
                Row::Passkey(passkey("2")),
                Row::Unlock(ManagerId::Bitwarden),
                Row::PasskeyElsewhere,
            ]
        );
    }

    #[test]
    fn passkeys_that_come_late_move_no_row_that_is_there() {
        assert_eq!(
            told(Some(vec![passkey("1")]), true),
            [
                Row::Unlock(ManagerId::Bitwarden),
                Row::Passkey(passkey("1")),
                Row::PasskeyElsewhere,
            ]
        );
    }

    #[test]
    fn a_page_that_waits_for_none_is_offered_none() {
        assert_eq!(told(None, false), [Row::Unlock(ManagerId::Bitwarden)]);
        // It waits, and this computer has none for it.
        assert_eq!(
            told(Some(Vec::new()), false),
            [Row::Unlock(ManagerId::Bitwarden), Row::PasskeyElsewhere]
        );
    }

    #[test]
    fn a_passkey_answers_a_name_or_a_password_and_no_code() {
        assert!(Asked::Kept(LoginField::Password).takes_passkey());
        assert!(!Asked::Kept(LoginField::OneTimeCode).takes_passkey());
    }
}
