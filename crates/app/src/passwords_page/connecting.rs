//! The dialog that connects a password manager, or unlocks one connected:
//! the user signs in there, and answers there what the manager's tool asks
//! on the way, the code of two-step login among them. Nothing is left for a
//! terminal.
//!
//! Bitwarden asks for the email and the master password, or the master
//! password alone when the tool is signed in already. 1Password asks for
//! the sign-in address, the email, the Secret Key and the password, the
//! first time, and for the password after; or, when its tool goes through
//! the 1Password app, it waits for the app's own approval and says so. A
//! code is asked in the same dialog, when the manager asks for one.
//!
//! The tools are run away from the window. A step the user leaves (the
//! dialog closed, a step started over) is let go, and a tool waiting on
//! the user is stopped.

use crate::passwords::{self, Passwords};
use browser_core::{
    passwords::{
        Secret,
        bitwarden::Status,
        manager::{ManagerId, Problem, Stop, Vault},
        one_password::{self, Account, OnePassword},
        sign_in::{Code, Progress, Question, SignIn},
    },
    settings::OnePasswordPlace,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Dialog, Field, IconName, InputGroup,
    PasswordInput, Select, Shape, Spinner, TextField, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable as _,
    IntoElement, ParentElement as _, Render, Styled as _, Window, div, prelude::FluentBuilder as _,
    px,
};

/// Where 1Password's tool and its setup are documented.
pub const ONE_PASSWORD_SETUP: &str = "https://developer.1password.com/docs/cli/get-started/";
/// Where Bitwarden's tool is documented.
pub const BITWARDEN_SETUP: &str = "https://bitwarden.com/help/cli/";

/// Where the setup of `id`'s tool is documented.
pub fn setup_guide(id: ManagerId) -> &'static str {
    match id {
        ManagerId::OnePassword | ManagerId::Local => ONE_PASSWORD_SETUP,
        ManagerId::Bitwarden => BITWARDEN_SETUP,
    }
}

/// What the dialog asks the page to do.
pub enum ConnectingEvent {
    /// Connect `manager`: the user signed in. 1Password works in the place
    /// the user chose.
    Connected(ManagerId, Option<OnePasswordPlace>),
    /// Open this address in a new tab.
    Open(String),
}

/// Where the dialog stands.
enum Stage {
    /// The tool is asked where it stands.
    Looking,
    /// The tool is not on this computer.
    Missing,
    /// Something went wrong that the user can only try again.
    Failed,
    /// Bitwarden's email and master password.
    BitwardenSignIn,
    /// Bitwarden's master password, for the account signed in.
    BitwardenUnlock { email: Option<String> },
    /// The account of 1Password to add: its sign-in address, email, Secret
    /// Key and password.
    AddAccount,
    /// One of the accounts of 1Password the tool knows.
    ChooseAccount {
        accounts: Vec<Account>,
        chosen: usize,
    },
    /// 1Password's tool is signing in: the app may be asking the user to
    /// approve.
    Approving,
    /// The tool waits for the user's answer.
    Asks(Question),
    /// The vault of 1Password new logins are saved in.
    ChooseVault {
        account: String,
        vaults: Vec<Vault>,
        chosen: usize,
    },
}

pub struct Connecting {
    passwords: Entity<Passwords>,
    open: bool,
    manager: ManagerId,
    /// The manager is being connected, rather than unlocked.
    connecting: bool,
    stage: Stage,
    /// A step runs away from the window.
    working: bool,
    problem: Option<String>,
    /// The account of 1Password signed in to.
    account: Option<Account>,
    /// The tool waiting for the user's answer.
    sign_in: Option<SignIn>,
    /// Stops the tool of the sign-in under way.
    stop: Option<Stop>,
    /// 1Password's session, until the user chose a vault.
    session: Option<Secret>,
    email: Entity<TextField>,
    password: Entity<TextField>,
    address: Entity<TextField>,
    secret_key: Entity<TextField>,
    code: Entity<TextField>,
    /// Counts the steps: the answer of one the user left is let go.
    step: u64,
    /// The stage whose first field was given the keys.
    focused: Option<std::mem::Discriminant<Stage>>,
}

impl EventEmitter<ConnectingEvent> for Connecting {}

impl Connecting {
    pub fn new(passwords: Entity<Passwords>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field = |placeholder: &'static str, masked: bool, cx: &mut Context<Self>| {
            cx.new(|cx| {
                TextField::new(window, cx)
                    .placeholder(placeholder)
                    .masked(masked)
            })
        };
        let email = field("you@example.com", false, cx);
        let password = field("", true, cx);
        let address = field(one_password::DEFAULT_ADDRESS, false, cx);
        let secret_key = field("A3-…", true, cx);
        let code = field("", false, cx);
        Self {
            passwords,
            open: false,
            manager: ManagerId::Bitwarden,
            connecting: true,
            stage: Stage::Looking,
            working: false,
            problem: None,
            account: None,
            sign_in: None,
            stop: None,
            session: None,
            email,
            password,
            address,
            secret_key,
            code,
            step: 0,
            focused: None,
        }
    }

    /// Opens the dialog for `manager`: to connect it, or to unlock it when
    /// it is connected.
    pub fn open(&mut self, manager: ManagerId, cx: &mut Context<Self>) {
        // The logins on this device have nothing to connect or unlock: the
        // dialog is for the managers reached through a tool.
        if manager == ManagerId::Local {
            return;
        }
        self.leave_step();
        self.open = true;
        self.focused = None;
        self.manager = manager;
        self.connecting = !self.passwords.read(cx).is_connected(manager);
        self.account = None;
        self.session = None;
        self.problem = None;
        for field in [&self.email, &self.password, &self.secret_key, &self.code] {
            field.update(cx, |field, cx| field.set_text("", cx));
        }
        self.address.update(cx, |field, cx| {
            field.set_text(one_password::DEFAULT_ADDRESS, cx)
        });
        self.look(cx);
    }

    /// Closes the dialog, and stops what it started.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.leave_step();
        self.open = false;
        self.session = None;
        for field in [&self.password, &self.secret_key, &self.code] {
            field.update(cx, |field, cx| field.set_text("", cx));
        }
        cx.notify();
    }

    /// Lets the step under way go: its answer is ignored, and a tool that
    /// waits is stopped.
    fn leave_step(&mut self) {
        self.step += 1;
        self.working = false;
        if let Some(stop) = self.stop.take() {
            stop();
        }
        self.sign_in = None;
    }

    /// Runs `work` away from the window, then `then` with its answer, unless
    /// the user left the step meanwhile.
    fn run<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.step += 1;
        let step = self.step;
        self.working = true;
        self.problem = None;
        cx.notify();
        let working = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |connecting, cx| {
            let answer = working.await;
            let _ = connecting.update(cx, |connecting, cx| {
                if connecting.step != step {
                    return;
                }
                connecting.working = false;
                then(connecting, answer, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks the tool where it stands, and goes to what it needs.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.stage = Stage::Looking;
        match self.manager {
            ManagerId::Bitwarden => {
                let bitwarden = self.passwords.read(cx).locked_bitwarden();
                self.run(
                    move || bitwarden.status(),
                    |connecting, status, _| {
                        connecting.stage = match status {
                            Ok(standing) => match standing.status {
                                Status::SignedOut => Stage::BitwardenSignIn,
                                // Unlocked by a session the browser does not
                                // have: unlocked again, for one of its own.
                                Status::Locked | Status::Unlocked => Stage::BitwardenUnlock {
                                    email: standing.email,
                                },
                            },
                            Err(problem) => connecting.stage_of(problem),
                        };
                    },
                    cx,
                );
            }
            ManagerId::OnePassword | ManagerId::Local => {
                if !self.connecting
                    && let Some(account) = self.passwords.read(cx).one_password_account()
                {
                    let account = account.to_string();
                    let runner = self.passwords.read(cx).runner();
                    self.run(
                        move || OnePassword::accounts(runner.as_ref()),
                        move |connecting, accounts, cx| {
                            let known = accounts.ok().and_then(|accounts| {
                                accounts.into_iter().find(|a| a.id == account)
                            });
                            connecting.account = known;
                            connecting.sign_in_to_one_password(&account, cx);
                        },
                        cx,
                    );
                    return;
                }
                let runner = self.passwords.read(cx).runner();
                self.run(
                    move || OnePassword::accounts(runner.as_ref()),
                    |connecting, accounts, cx| match accounts {
                        Ok(accounts) if accounts.is_empty() => connecting.stage = Stage::AddAccount,
                        Err(Problem::NotSetUp) => connecting.stage = Stage::AddAccount,
                        Ok(mut accounts) if accounts.len() == 1 => {
                            let account = accounts.remove(0);
                            let id = account.id.clone();
                            connecting.account = Some(account);
                            connecting.sign_in_to_one_password(&id, cx);
                        }
                        Ok(accounts) => {
                            connecting.stage = Stage::ChooseAccount {
                                accounts,
                                chosen: 0,
                            }
                        }
                        Err(problem) => connecting.stage = connecting.stage_of(problem),
                    },
                    cx,
                );
            }
        }
    }

    /// The stage a problem of the tool leads to, with what it says.
    fn stage_of(&mut self, problem: Problem) -> Stage {
        if problem == Problem::NotInstalled {
            return Stage::Missing;
        }
        self.problem = Some(passwords::told(self.manager, &problem));
        Stage::Failed
    }

    /// Starts signing in to the account `account` of 1Password, which the
    /// tool knows.
    fn sign_in_to_one_password(&mut self, account: &str, cx: &mut Context<Self>) {
        let runner = self.passwords.read(cx).runner();
        self.stage = Stage::Approving;
        match OnePassword::sign_in(runner.as_ref(), account) {
            Ok(sign_in) => self.go_on(sign_in, cx),
            Err(problem) => self.stage = self.stage_of(problem),
        }
    }

    /// Waits, away from the window, for the tool of `sign_in` to ask or be
    /// done.
    fn go_on(&mut self, sign_in: SignIn, cx: &mut Context<Self>) {
        let stop = sign_in.stopper();
        self.run(move || sign_in.go_on(), Self::progressed, cx);
        // After `run`, which lets the step before go.
        self.stop = Some(stop);
    }

    /// Takes in where the sign-in stands.
    fn progressed(&mut self, progress: Result<Progress, Problem>, cx: &mut Context<Self>) {
        self.stop = None;
        match progress {
            Ok(Progress::Asks(sign_in, question)) => {
                self.stop = Some(sign_in.stopper());
                self.sign_in = Some(sign_in);
                self.stage = Stage::Asks(question);
            }
            Ok(Progress::Done(session)) => self.signed_in(session, cx),
            Err(problem) => self.sign_in_failed(problem),
        }
    }

    /// The sign-in failed: back to what the user typed, saying why.
    fn sign_in_failed(&mut self, problem: Problem) {
        self.sign_in = None;
        self.problem = Some(passwords::told(self.manager, &problem));
        self.stage = match (&self.stage, self.manager) {
            (Stage::BitwardenUnlock { email }, _) => Stage::BitwardenUnlock {
                email: email.clone(),
            },
            (_, ManagerId::Bitwarden) => Stage::BitwardenSignIn,
            (Stage::AddAccount, _) => Stage::AddAccount,
            (_, ManagerId::OnePassword | ManagerId::Local) if self.account.is_none() => {
                Stage::AddAccount
            }
            (_, ManagerId::OnePassword | ManagerId::Local) => Stage::Failed,
        };
        if problem == Problem::NotInstalled {
            self.problem = None;
            self.stage = Stage::Missing;
        }
    }

    /// Signed in, with the session the tool gave.
    fn signed_in(&mut self, session: Option<Secret>, cx: &mut Context<Self>) {
        match self.manager {
            ManagerId::Bitwarden => {
                // Signing in fetched the vault; unlocking did not.
                let bitwarden = self.passwords.read(cx).locked_bitwarden();
                let Some(session) = session else {
                    self.sign_in_failed(Problem::Failed("bw gave no session key".into()));
                    return;
                };
                let runner = self.passwords.read(cx).runner();
                self.run(
                    move || {
                        let server = bitwarden.status().ok().and_then(|standing| standing.server);
                        let session = std::sync::Arc::new(session);
                        let unlocked = browser_core::passwords::bitwarden::Bitwarden::new(
                            runner,
                            Some(session.clone()),
                            server,
                        );
                        if let Err(problem) = unlocked.sync() {
                            log::warn!("Bitwarden could not be fetched from its server: {problem}");
                        }
                        Secret::clone(&session)
                    },
                    |connecting, session, cx| connecting.finish(Some(session), None, cx),
                    cx,
                );
            }
            ManagerId::OnePassword if self.connecting => {
                self.session = session;
                let runner = self.passwords.read(cx).runner();
                let account = self.account.clone();
                let typed = self.email.read(cx).text().trim().to_lowercase();
                let session = self.session.clone().map(std::sync::Arc::new);
                self.stage = Stage::Approving;
                self.run(
                    move || {
                        // An account just added is known by its email.
                        let account = match account {
                            Some(account) => account,
                            None => OnePassword::accounts(runner.as_ref())?
                                .into_iter()
                                .find(|account| account.email.to_lowercase() == typed)
                                .ok_or_else(|| {
                                    Problem::Failed("the account added is not listed".into())
                                })?,
                        };
                        let vaults =
                            OnePassword::vaults(runner.as_ref(), &account.id, session.as_ref())?;
                        Ok::<_, Problem>((account, vaults))
                    },
                    |connecting, found, _| match found {
                        Ok((_, vaults)) if vaults.is_empty() => {
                            connecting.problem =
                                Some("This account has no vault to save in.".into());
                            connecting.stage = Stage::Failed;
                        }
                        Ok((account, vaults)) => {
                            let id = account.id.clone();
                            connecting.account = Some(account);
                            connecting.stage = Stage::ChooseVault {
                                account: id,
                                vaults,
                                chosen: 0,
                            };
                        }
                        Err(problem) => connecting.stage = connecting.stage_of(problem),
                    },
                    cx,
                );
            }
            ManagerId::OnePassword | ManagerId::Local => self.finish(session, None, cx),
        }
    }

    /// Hands the session to the passwords, connects the manager if it is
    /// being connected, and closes.
    fn finish(
        &mut self,
        session: Option<Secret>,
        place: Option<(OnePasswordPlace, Vec<Vault>)>,
        cx: &mut Context<Self>,
    ) {
        let manager = self.manager;
        let vaults = place
            .as_ref()
            .map(|(place, vaults)| (place.account.clone(), vaults.clone()));
        self.passwords.update(cx, |passwords, cx| {
            passwords.signed_in(manager, session, vaults, cx)
        });
        if self.connecting {
            cx.emit(ConnectingEvent::Connected(
                manager,
                place.map(|(place, _)| place),
            ));
        }
        self.close(cx);
    }

    /// What the primary button does, and Enter.
    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        match &self.stage {
            Stage::Looking | Stage::Approving => {}
            Stage::Missing | Stage::Failed => {
                self.problem = None;
                self.account = None;
                self.look(cx);
            }
            Stage::BitwardenSignIn => {
                let email = self.email.read(cx).text().trim().to_string();
                let Some(password) = self.take(&self.password.clone(), cx) else {
                    return;
                };
                let bitwarden = self.passwords.read(cx).locked_bitwarden();
                match bitwarden.sign_in(&email, password) {
                    Ok(sign_in) => self.go_on(sign_in, cx),
                    Err(problem) => self.sign_in_failed(problem),
                }
            }
            Stage::BitwardenUnlock { .. } => {
                let Some(password) = self.take(&self.password.clone(), cx) else {
                    return;
                };
                let bitwarden = self.passwords.read(cx).locked_bitwarden();
                self.run(
                    move || bitwarden.unlock(password),
                    |connecting, unlocked, cx| match unlocked {
                        Ok(session) => connecting.signed_in(Some(session), cx),
                        Err(problem) => connecting.sign_in_failed(problem),
                    },
                    cx,
                );
            }
            Stage::AddAccount => {
                let address = self.address.read(cx).text().trim().to_string();
                let email = self.email.read(cx).text().trim().to_string();
                let secret_key = Secret::new(self.secret_key.read(cx).text().trim());
                let Some(password) = self.take(&self.password.clone(), cx) else {
                    return;
                };
                let runner = self.passwords.read(cx).runner();
                match OnePassword::add_account(
                    runner.as_ref(),
                    &address,
                    &email,
                    secret_key,
                    password,
                ) {
                    Ok(sign_in) => self.go_on(sign_in, cx),
                    Err(problem) => self.sign_in_failed(problem),
                }
            }
            Stage::ChooseAccount { accounts, chosen } => {
                let Some(account) = accounts.get(*chosen).cloned() else {
                    return;
                };
                let id = account.id.clone();
                self.account = Some(account);
                self.sign_in_to_one_password(&id, cx);
            }
            Stage::Asks(question) => {
                let field = match *question {
                    Question::Password => self.password.clone(),
                    Question::Code(_) => self.code.clone(),
                };
                let Some(answer) = self.take(&field, cx) else {
                    return;
                };
                let Some(sign_in) = self.sign_in.take() else {
                    return;
                };
                let stop = sign_in.stopper();
                self.run(move || sign_in.answer(answer), Self::progressed, cx);
                self.stop = Some(stop);
            }
            Stage::ChooseVault {
                account,
                vaults,
                chosen,
            } => {
                let Some(vault) = vaults.get(*chosen) else {
                    return;
                };
                let place = OnePasswordPlace {
                    account: account.clone(),
                    vault: vault.id.clone(),
                };
                let vaults = vaults.clone();
                let session = self.session.take();
                self.finish(session, Some((place, vaults)), cx);
            }
        }
        cx.notify();
    }

    /// What `field` holds, as a secret, and clears it: `None` when empty.
    fn take(&self, field: &Entity<TextField>, cx: &mut Context<Self>) -> Option<Secret> {
        let typed = Secret::new(field.read(cx).text().trim());
        field.update(cx, |field, cx| field.set_text("", cx));
        (!typed.is_empty()).then_some(typed)
    }

    fn name(&self) -> &'static str {
        self.manager.name()
    }

    /// What is said under the title.
    fn description(&self) -> Option<String> {
        let name = self.name();
        let email = self.account.as_ref().map(|account| account.email.clone());
        Some(match &self.stage {
            Stage::Looking | Stage::Failed => return None,
            Stage::Missing => format!("{name} fills logins through its command-line tool."),
            Stage::BitwardenSignIn => "Sign in with your Bitwarden account.".into(),
            Stage::BitwardenUnlock { email: Some(email) } => {
                format!("Enter the master password of {email}.")
            }
            Stage::BitwardenUnlock { email: None } => "Enter your master password.".into(),
            Stage::AddAccount => {
                "Your Secret Key is in your Emergency Kit, and in 1Password on your other devices."
                    .into()
            }
            Stage::ChooseAccount { .. } => "Choose the account to use.".into(),
            Stage::Approving => return None,
            Stage::Asks(Question::Password) => match (self.manager, email) {
                (ManagerId::Bitwarden, _) => "Enter your master password.".into(),
                (ManagerId::OnePassword | ManagerId::Local, Some(email)) => {
                    format!("Enter the password of {email}.")
                }
                (ManagerId::OnePassword | ManagerId::Local, None) => {
                    "Enter your 1Password password.".into()
                }
            },
            Stage::Asks(Question::Code(Code::TwoStep)) => match self.manager {
                ManagerId::Bitwarden => {
                    "Enter the code from your authenticator app, or the one sent to your email."
                        .into()
                }
                ManagerId::OnePassword | ManagerId::Local => {
                    "Enter the code from your authenticator app.".into()
                }
            },
            Stage::Asks(Question::Code(Code::NewDevice)) => {
                format!("{name} sent a code to your email to confirm this device.")
            }
            Stage::ChooseVault { .. } => "New logins are saved in this vault.".into(),
        })
    }

    /// The label of the primary button, if the stage has one.
    fn action(&self) -> Option<&'static str> {
        Some(match &self.stage {
            Stage::Looking | Stage::Approving => return None,
            Stage::Missing | Stage::Failed => "Try again",
            Stage::BitwardenSignIn | Stage::AddAccount => "Sign in",
            Stage::BitwardenUnlock { .. } => "Unlock",
            Stage::Asks(Question::Password) if !self.connecting => "Unlock",
            Stage::ChooseAccount { .. } | Stage::Asks(_) => "Continue",
            Stage::ChooseVault { .. } => "Connect",
        })
    }

    /// The field that has the keys as the stage opens.
    fn first_focus(&self, cx: &App) -> Option<FocusHandle> {
        let field = match &self.stage {
            Stage::BitwardenSignIn => {
                if self.email.read(cx).text().trim().is_empty() {
                    &self.email
                } else {
                    &self.password
                }
            }
            Stage::AddAccount => {
                if self.address.read(cx).text().is_empty() {
                    &self.address
                } else {
                    &self.email
                }
            }
            Stage::BitwardenUnlock { .. } | Stage::Asks(Question::Password) => &self.password,
            Stage::Asks(Question::Code(_)) => &self.code,
            _ => return None,
        };
        Some(field.read(cx).focus_handle(cx))
    }

    /// The fields and choices of the stage.
    fn body(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let text = |id: &'static str, label: &'static str, field: &Entity<TextField>, cx: &App| {
            let focus = field.read(cx).focus_handle(cx);
            Field::new(id, label, InputGroup::new((id, 1usize), field.clone()))
                .focus(&focus)
                .into_any_element()
        };
        let secret =
            |id: &'static str, label: &'static str, field: &Entity<TextField>, cx: &App| {
                let focus = field.read(cx).focus_handle(cx);
                Field::new(
                    id,
                    label,
                    PasswordInput::new((id, 1usize), field.clone()).shape(Shape::Rounded),
                )
                .focus(&focus)
                .into_any_element()
            };
        let waiting = |said: String| {
            div()
                .flex()
                .items_center()
                .gap(px(tokens::SPACE_2))
                .child(Spinner::new("connecting-waiting").size(px(16.)))
                .child(said)
                .into_any_element()
        };
        let name = self.name();
        match &self.stage {
            Stage::Looking => vec![waiting(format!("Looking for {name}…"))],
            Stage::Approving => vec![waiting(
                "Waiting for 1Password… If the 1Password app asks, approve it.".into(),
            )],
            Stage::Missing => {
                let colors = cx.theme().colors();
                let steps: &[&str] = match self.manager {
                    ManagerId::OnePassword | ManagerId::Local => &[
                        "Install 1Password CLI.",
                        "In the 1Password app, turn on Settings › Developer › Integrate with 1Password CLI, to approve with the app instead of typing your password.",
                        "Come back here and select Try again.",
                    ],
                    ManagerId::Bitwarden => &[
                        "Install the Bitwarden CLI.",
                        "Come back here and select Try again.",
                    ],
                };
                vec![
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(tokens::SPACE_2))
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink_2)
                        .children(steps.iter().enumerate().map(|(place, step)| {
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
                                .child(div().flex_1().min_w_0().child(*step))
                        }))
                        .into_any_element(),
                ]
            }
            Stage::Failed => Vec::new(),
            Stage::BitwardenSignIn => vec![
                text("connecting-email", "Email", &self.email, cx),
                secret("connecting-password", "Master password", &self.password, cx),
            ],
            Stage::BitwardenUnlock { .. } => vec![secret(
                "connecting-password",
                "Master password",
                &self.password,
                cx,
            )],
            Stage::AddAccount => vec![
                text("connecting-address", "Sign-in address", &self.address, cx),
                text("connecting-email", "Email", &self.email, cx),
                secret("connecting-secret-key", "Secret Key", &self.secret_key, cx),
                secret("connecting-password", "Password", &self.password, cx),
            ],
            Stage::Asks(Question::Password) => vec![secret(
                "connecting-password",
                if self.manager == ManagerId::Bitwarden {
                    "Master password"
                } else {
                    "Password"
                },
                &self.password,
                cx,
            )],
            Stage::Asks(Question::Code(_)) => {
                vec![text("connecting-code", "Code", &self.code, cx)]
            }
            Stage::ChooseAccount { accounts, chosen } => {
                let view = cx.weak_entity();
                let select = accounts
                    .iter()
                    .fold(
                        Select::new("connecting-account", *chosen, px(0.)).fill(),
                        |select, account| select.option(account.email.clone()),
                    )
                    .on_change(move |index, _, cx| {
                        let _ = view.update(cx, |connecting, cx| {
                            if let Stage::ChooseAccount { chosen, .. } = &mut connecting.stage {
                                *chosen = index;
                            }
                            cx.notify();
                        });
                    });
                vec![Field::new("connecting-account-label", "Account", select).into_any_element()]
            }
            Stage::ChooseVault { vaults, chosen, .. } => {
                let view = cx.weak_entity();
                let select = vaults
                    .iter()
                    .fold(
                        Select::new("connecting-vault", *chosen, px(0.)).fill(),
                        |select, vault| select.option(vault.name.clone()),
                    )
                    .on_change(move |index, _, cx| {
                        let _ = view.update(cx, |connecting, cx| {
                            if let Stage::ChooseVault { chosen, .. } = &mut connecting.stage {
                                *chosen = index;
                            }
                            cx.notify();
                        });
                    });
                vec![Field::new("connecting-vault-label", "Vault", select).into_any_element()]
            }
        }
    }
}

impl Render for Connecting {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Each stage that opens on a field gives it the keys, as the dialog
        // gives them to the first field as it opens.
        let stage = std::mem::discriminant(&self.stage);
        if self.open && self.focused != Some(stage) {
            self.focused = Some(stage);
            if let Some(focus) = self.first_focus(cx) {
                window.defer(cx, move |window, cx| window.focus(&focus, cx));
            }
        }
        let colors = cx.theme().colors();
        let view = cx.weak_entity();
        let close = {
            let view = view.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |connecting, cx| connecting.close(cx));
            }
        };
        let submit = {
            let view = view.clone();
            move |_: &mut Window, cx: &mut App| {
                let _ = view.update(cx, |connecting, cx| connecting.submit(cx));
            }
        };
        let name = self.name();
        let title = if matches!(self.stage, Stage::Missing) {
            format!("Set up {name}")
        } else if self.connecting {
            format!("Connect {name}")
        } else {
            format!("Unlock {name}")
        };
        let problem = self.problem.clone().map(|problem| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.red)
                .child(problem)
        });
        let body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .children(self.body(cx))
            .children(problem);
        let button = |id: &'static str, label: &'static str| {
            Button::new(id)
                .label(label)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
        };
        let missing = matches!(self.stage, Stage::Missing);
        let guide = setup_guide(self.manager);
        let mut dialog = Dialog::new("connect-password-manager", self.open)
            .title(title)
            .dismissed_outside(false)
            .on_dismiss(close.clone())
            .on_submit(submit.clone())
            .when_some(self.description(), |dialog, description| {
                dialog.description(description)
            })
            .when_some(self.first_focus(cx), |dialog, focus| {
                dialog.first_focus(&focus)
            })
            .child(body)
            .when(self.working, |dialog| {
                dialog.action(Spinner::new("connecting-working").size(px(16.)))
            })
            .when(missing, |dialog| {
                let view = view.clone();
                dialog.action(
                    button("connecting-guide", "Setup guide")
                        .variant(ButtonVariant::Ghost)
                        .icon(IconName::ArrowSquareOut)
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |_, cx| {
                                cx.emit(ConnectingEvent::Open(guide.to_string()))
                            });
                        }),
                )
            })
            .when(!missing, |dialog| {
                dialog.action(
                    button("connecting-cancel", "Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_click(move |_, window, cx| close(window, cx)),
                )
            });
        if let Some(action) = self.action() {
            dialog = dialog.action(
                button("connecting-submit", action)
                    .variant(ButtonVariant::Primary)
                    .disabled(self.working)
                    .on_click(move |_, window, cx| submit(window, cx)),
            );
        }
        dialog
    }
}
