//! Signing in to a password manager through its tool, which asks on the
//! way: for a code of two-step login, for a code mailed to a new device,
//! for a password it was not given.
//!
//! The tool runs as a [`Conversation`]. What it writes on its error output
//! is read as it comes; once it stops at a question, the question is told
//! by its words. What the user already typed (the email, the sign-in
//! address, the Secret Key, the password) answers the question at once;
//! anything else stops the sign-in with a [`Progress::Asks`], and the user
//! answers it with [`SignIn::answer`]. A question asked a second time means
//! the first answer was wrong.
//!
//! Every answer goes on the tool's input, never among its arguments. A
//! question the browser cannot answer (a choice among several two-step
//! methods, say) ends the sign-in with a [`Problem::Refused`] that says so:
//! the tool is stopped, nothing is chosen for the user.

use super::{
    Secret,
    manager::{Command, Conversation, Heard, ManagerId, Problem, Runner, Stop},
};

/// A code a manager asks for while signing in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The code of two-step login: from an authenticator app, or mailed.
    TwoStep,
    /// The code the manager mailed to verify a new device.
    NewDevice,
}

/// What the user is asked while signing in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Password,
    Code(Code),
}

/// A question a tool asked, as its words tell it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Prompt {
    Email,
    Address,
    SecretKey,
    Password,
    Code(Code),
    /// A question the browser does not answer: why, for the user.
    Unsupported(String),
}

/// What the user typed before the tool started: it answers the tool's
/// questions without asking the user again.
#[derive(Default)]
pub struct Known {
    pub email: Option<String>,
    pub address: Option<String>,
    pub secret_key: Option<Secret>,
    pub password: Option<Secret>,
}

/// Where a sign-in stands.
pub enum Progress {
    /// The tool waits for the user to answer `Question`.
    Asks(SignIn, Question),
    /// Signed in: the session the tool gave, when it gives one.
    Done(Option<Secret>),
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Progress::Asks(_, question) => write!(f, "Asks({question:?})"),
            Progress::Done(session) => write!(f, "Done({session:?})"),
        }
    }
}

/// A sign-in under way. Dropped before it is done, it stops the tool.
pub struct SignIn {
    conversation: Box<dyn Conversation>,
    /// The question the tool stopped at, read from what it said since it
    /// was last answered; `None` while it has not stopped at one.
    prompt: fn(&str) -> Option<Prompt>,
    /// What went wrong, from what the tool said as it failed.
    problem: fn(&str) -> Problem,
    known: Known,
    /// What the tool said since it was last answered, without its colors.
    heard: String,
    /// The questions answered so far.
    answered: Vec<Prompt>,
    /// Signing in that ends without a session failed.
    needs_session: bool,
}

impl SignIn {
    /// Starts the tool of `manager` with `command`. [`SignIn::go_on`]
    /// waits for what it does.
    pub(crate) fn start(
        runner: &dyn Runner,
        manager: ManagerId,
        command: Command,
        prompt: fn(&str) -> Option<Prompt>,
        problem: fn(&str) -> Problem,
        known: Known,
    ) -> Result<Self, Problem> {
        let conversation = runner.talk(manager, command)?;
        Ok(SignIn {
            conversation,
            prompt,
            problem,
            known,
            heard: String::new(),
            answered: Vec::new(),
            needs_session: false,
        })
    }

    /// Signing in that ends without a session failed.
    pub(crate) fn needing_session(mut self) -> Self {
        self.needs_session = true;
        self
    }

    /// What stops the tool, from any thread, while the sign-in waits on it.
    pub fn stopper(&self) -> Stop {
        self.conversation.stopper()
    }

    /// Answers the question the tool waits on, and goes on. Blocking.
    pub fn answer(mut self, answer: Secret) -> Result<Progress, Problem> {
        let answer = Secret::new(answer.expose().trim());
        self.conversation.answer(&answer)?;
        self.heard.clear();
        self.go_on()
    }

    /// Waits until the tool asks the user something, or ends, answering
    /// what is known on the way. Blocking.
    pub fn go_on(mut self) -> Result<Progress, Problem> {
        loop {
            let said = match self.conversation.hear() {
                Heard::Said(said) => said,
                Heard::Ended(output) => {
                    if !output.success {
                        self.heard.push_str(&output.stderr);
                        let mut said = without_questions(&plain(&self.heard));
                        if said.is_empty() {
                            said = String::from_utf8_lossy(&output.stdout).trim().to_string();
                        }
                        return Err((self.problem)(&said));
                    }
                    let session = String::from_utf8_lossy(&output.stdout).trim().to_string();
                    let session = (!session.is_empty()
                        && !session.chars().any(char::is_whitespace))
                    .then(|| Secret::new(session));
                    if session.is_none() && self.needs_session {
                        return Err(Problem::Failed("the tool gave no session".into()));
                    }
                    return Ok(Progress::Done(session));
                }
            };
            self.heard.push_str(&said);
            let Some(prompt) = (self.prompt)(&plain(&self.heard)) else {
                continue;
            };
            self.heard.clear();
            if self.answered.contains(&prompt) {
                return Err(asked_again(&prompt));
            }
            self.answered.push(prompt.clone());
            let known = match &prompt {
                Prompt::Email => self.known.email.take().map(Secret::new),
                Prompt::Address => self.known.address.take().map(Secret::new),
                Prompt::SecretKey => self.known.secret_key.take(),
                Prompt::Password => self.known.password.take(),
                Prompt::Code(_) => None,
                Prompt::Unsupported(why) => return Err(Problem::Refused(why.clone())),
            };
            if let Some(known) = known {
                self.conversation.answer(&known)?;
                continue;
            }
            let question = match prompt {
                Prompt::Password => Question::Password,
                Prompt::Code(code) => Question::Code(code),
                _ => return Err(Problem::Refused(not_typed(&prompt).into())),
            };
            return Ok(Progress::Asks(self, question));
        }
    }
}

/// What a question asked a second time says of the first answer.
fn asked_again(prompt: &Prompt) -> Problem {
    match prompt {
        Prompt::Password => Problem::WrongPassword,
        Prompt::Code(_) => Problem::WrongCode,
        Prompt::SecretKey => Problem::Refused("Check your Secret Key and try again.".into()),
        Prompt::Email | Prompt::Address => {
            Problem::Refused("Check your email and sign-in address and try again.".into())
        }
        Prompt::Unsupported(why) => Problem::Refused(why.clone()),
    }
}

/// What a tool said, without the questions it asked and their answers:
/// the lines an interactive prompt starts with `?`.
fn without_questions(said: &str) -> String {
    said.lines()
        .filter(|line| !line.trim_start().starts_with('?'))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Why a question that only a field of the form answers stops the sign-in.
fn not_typed(prompt: &Prompt) -> &'static str {
    match prompt {
        Prompt::SecretKey => "Enter your Secret Key.",
        Prompt::Address => "Enter your sign-in address.",
        _ => "Enter your email.",
    }
}

/// `text` without the escapes terminals read as colors and moves of the
/// cursor, its carriage returns read as line ends.
pub(crate) fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{1b}' => match chars.next() {
                // A control sequence ends with its first letter, or `@`
                // to `~`.
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                // An operating system command ends with BEL, or ESC \.
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\u{7}' || (c == '\u{1b}' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => plain.push('\n'),
            c if c.is_control() && c != '\n' => {}
            c => plain.push(c),
        }
    }
    plain
}

/// The question a tool stopped at: its last line, written without the end
/// of a line after it, and ending as a question ends. Without the `?` an
/// interactive prompt starts with.
pub(crate) fn waiting_line(heard: &str) -> Option<&str> {
    let line = heard.rsplit('\n').next()?.trim();
    if !(line.ends_with(':') || line.ends_with('?')) {
        return None;
    }
    let line = line.strip_prefix('?').unwrap_or(line).trim_start();
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passwords::manager::fake::{Fake, Step};

    fn prompt(heard: &str) -> Option<Prompt> {
        let line = waiting_line(heard)?.to_lowercase();
        Some(if line.contains("code") {
            Prompt::Code(Code::TwoStep)
        } else if line.contains("secret key") {
            Prompt::SecretKey
        } else if line.contains("password") {
            Prompt::Password
        } else {
            Prompt::Unsupported("asked something else".into())
        })
    }

    fn start(fake: &Fake, known: Known) -> Result<Progress, Problem> {
        SignIn::start(
            fake,
            ManagerId::OnePassword,
            Command::new(["signin"]),
            prompt,
            |said| Problem::Failed(said.to_string()),
            known,
        )
        .and_then(SignIn::go_on)
    }

    #[test]
    fn colors_and_moves_of_the_cursor_are_left_out() {
        assert_eq!(
            plain("\u{1b}[32m?\u{1b}[39m \u{1b}[1mTwo-step login code:\u{1b}[22m \u{1b}[?25h"),
            "? Two-step login code: "
        );
        assert_eq!(plain("a\r\nb\u{1b}]0;title\u{7}c"), "a\n\nbc");
    }

    #[test]
    fn a_question_is_a_last_line_that_ends_as_one() {
        assert_eq!(
            waiting_line("? Two-step login code: "),
            Some("Two-step login code:")
        );
        assert_eq!(
            waiting_line("Syncing...\nEnter the password:"),
            Some("Enter the password:")
        );
        assert_eq!(waiting_line("? Two-step login code: 123456\n"), None);
        assert_eq!(waiting_line("Two-step login co"), None);
        assert_eq!(waiting_line("?"), None);
    }

    #[test]
    fn what_is_known_answers_and_the_rest_is_asked() {
        let fake = Fake::default().talk(
            &["signin"],
            &[
                Step::Say("Enter your Secret"),
                Step::Say(" Key: "),
                Step::Read,
                Step::Say("Enter the password: "),
                Step::Read,
                Step::Say("Enter your code: "),
                Step::Read,
                Step::End {
                    success: true,
                    stdout: "TOKEN\n",
                    stderr: "",
                },
            ],
        );
        let known = Known {
            secret_key: Some("A3-KEY".into()),
            password: Some("pw".into()),
            ..Known::default()
        };
        let Ok(Progress::Asks(sign_in, Question::Code(Code::TwoStep))) = start(&fake, known) else {
            panic!("the code is asked");
        };
        let Ok(Progress::Done(Some(session))) = sign_in.answer(" 123456 ".into()) else {
            panic!("signed in");
        };
        assert_eq!(session.expose(), "TOKEN");
        assert_eq!(fake.answers(), ["A3-KEY", "pw", "123456"]);
        assert!(!fake.all_arguments().contains("pw"));
    }

    #[test]
    fn a_password_asked_again_was_wrong() {
        let fake = Fake::default().talk(
            &["signin"],
            &[
                Step::Say("Enter the password: "),
                Step::Read,
                Step::Say("Enter the password: "),
            ],
        );
        let known = Known {
            password: Some("wrong".into()),
            ..Known::default()
        };
        assert!(matches!(start(&fake, known), Err(Problem::WrongPassword)));
    }

    #[test]
    fn a_question_not_answered_here_ends_the_sign_in() {
        let fake = Fake::default().talk(&["signin"], &[Step::Say("Pick one?")]);
        assert_eq!(
            start(&fake, Known::default()).map(|_| ()),
            Err(Problem::Refused("asked something else".into()))
        );
        let fake = Fake::default().talk(&["signin"], &[Step::Say("Your Secret Key:")]);
        assert_eq!(
            start(&fake, Known::default()).map(|_| ()),
            Err(Problem::Refused("Enter your Secret Key.".into()))
        );
    }

    #[test]
    fn a_tool_that_fails_says_why_and_one_that_succeeds_may_give_no_session() {
        let fake = Fake::default().talk(
            &["signin"],
            &[Step::End {
                success: false,
                stdout: "",
                stderr: "\u{1b}[31mLogin failed.\u{1b}[0m",
            }],
        );
        assert_eq!(
            start(&fake, Known::default()).map(|_| ()),
            Err(Problem::Failed("Login failed.".into()))
        );
        let fake = Fake::default().talk(
            &["signin"],
            &[Step::End {
                success: true,
                stdout: "",
                stderr: "",
            }],
        );
        assert!(matches!(
            start(&fake, Known::default()),
            Ok(Progress::Done(None))
        ));
        assert!(matches!(
            start(&Fake::missing(), Known::default()),
            Err(Problem::NotInstalled)
        ));
    }
}
