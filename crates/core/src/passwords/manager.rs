//! The seam between the browser and the user's password manager.
//!
//! A [`Manager`] lists the logins it keeps, without their passwords, gives
//! the name and password of one when it is filled, gives its one-time code,
//! saves a new login and changes a password. 1Password and Bitwarden are
//! the two there are: see [`super::one_password`] and [`super::bitwarden`].
//!
//! Both are reached through their command-line tool, which a [`Runner`]
//! runs: the application's runs the real `op` and `bw`, and tests give a
//! fake one. Most runs are asked and answered at once; signing in is a
//! [`Conversation`], as the tool asks for a code on the way (see
//! [`super::sign_in`]). A secret goes to the tool in its environment or on its input,
//! never among its arguments, which other programs of the computer can
//! read. Only what the browser itself makes goes among the arguments: an id
//! the manager gave, checked to be of its own form, and the tool's options.

use super::{LoginOrigin, Secret, local::Whole as WholeLogin, origin::Match};
use serde_json::Value;
use std::fmt;
use zeroize::{Zeroize as _, Zeroizing};

/// Names a password manager.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "kebab-case")]
pub enum ManagerId {
    OnePassword,
    Bitwarden,
    /// The logins the browser keeps itself, on this device.
    Local,
}

impl ManagerId {
    pub const ALL: [ManagerId; 3] = [
        ManagerId::OnePassword,
        ManagerId::Bitwarden,
        ManagerId::Local,
    ];
    /// The managers reached through a tool of theirs, which the user
    /// connects.
    pub const TOOLS: [ManagerId; 2] = [ManagerId::OnePassword, ManagerId::Bitwarden];

    /// Its name, as the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            ManagerId::OnePassword => "1Password",
            ManagerId::Bitwarden => "Bitwarden",
            ManagerId::Local => "This device",
        }
    }

    /// The name of its command-line tool; none for the logins kept on this
    /// device.
    pub fn tool(self) -> &'static str {
        match self {
            ManagerId::OnePassword => "op",
            ManagerId::Bitwarden => "bw",
            ManagerId::Local => "",
        }
    }
}

/// One run of a manager's tool.
#[derive(Default)]
pub struct Command {
    pub arguments: Vec<String>,
    /// Secrets the tool reads from its environment, by the variable's name.
    pub environment: Vec<(&'static str, Secret)>,
    /// What the tool reads on its input: nothing when `None`.
    pub input: Option<Zeroizing<Vec<u8>>>,
}

impl Command {
    pub fn new<S: Into<String>>(arguments: impl IntoIterator<Item = S>) -> Self {
        Self {
            arguments: arguments.into_iter().map(Into::into).collect(),
            ..Self::default()
        }
    }

    pub fn arg(mut self, argument: impl Into<String>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    pub fn env(mut self, name: &'static str, secret: Secret) -> Self {
        self.environment.push((name, secret));
        self
    }

    pub fn input(mut self, input: Zeroizing<Vec<u8>>) -> Self {
        self.input = Some(input);
        self
    }
}

/// What a tool wrote, and whether it succeeded. What it wrote out is wiped
/// from memory once read: it may hold a password.
pub struct Output {
    pub success: bool,
    pub stdout: Zeroizing<Vec<u8>>,
    pub stderr: String,
}

/// What a tool in a conversation did next.
pub enum Heard {
    /// It wrote this on its error output, where tools ask their questions.
    Said(String),
    /// It ended: what it wrote out, what it wrote on its error output
    /// that was not heard yet, and whether it succeeded.
    Ended(Output),
}

/// Stops the tool of a conversation, from any thread: what waits to hear
/// from it hears it end.
pub type Stop = std::sync::Arc<dyn Fn() + Send + Sync>;

/// A run of a tool that asks as it goes, and is answered on its input. The
/// tool is stopped when the conversation is dropped before it ended.
pub trait Conversation: Send {
    /// What stops the tool while another thread waits to hear from it.
    fn stopper(&self) -> Stop;
    /// Waits until the tool writes more on its error output, or ends.
    /// Blocking: the application calls it away from its windows.
    fn hear(&mut self) -> Heard;
    /// Writes `answer`, then the end of a line, on the tool's input.
    fn answer(&mut self, answer: &Secret) -> Result<(), Problem>;
}

/// Runs the tool of a manager, and waits for it. Blocking: the application
/// calls it away from its windows.
pub trait Runner: Send + Sync {
    /// Whether the tool is on this computer.
    fn installed(&self, manager: ManagerId) -> bool;
    /// [`Problem::NotInstalled`] when the tool is not on this computer.
    fn run(&self, manager: ManagerId, command: Command) -> Result<Output, Problem>;
    /// Starts the tool for a conversation: its input stays open for the
    /// answers. [`Problem::NotInstalled`] when it is not on this computer.
    fn talk(&self, manager: ManagerId, command: Command) -> Result<Box<dyn Conversation>, Problem>;
}

/// Why a manager did not do what it was asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// Its tool is not on this computer.
    NotInstalled,
    /// 1Password's tool is not tied to the 1Password app: its integration
    /// is off, or the app has no account.
    NotSetUp,
    /// The app the tool goes through is not running.
    AppClosed,
    /// No one is signed in to the tool.
    SignedOut,
    /// The manager is locked, or the user did not approve, or the
    /// approval expired.
    Locked,
    /// The master password was not the right one.
    WrongPassword,
    /// The code of two-step login, or of a new device, was not the right
    /// one, or it expired.
    WrongCode,
    /// The manager can do it, the browser will not: the reason, as the
    /// user reads it.
    Refused(String),
    /// Anything else, as the tool said it.
    Failed(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::NotInstalled => f.write_str("the tool is not installed"),
            Problem::NotSetUp => f.write_str("the tool is not connected to its app"),
            Problem::AppClosed => f.write_str("the app is not running"),
            Problem::SignedOut => f.write_str("signed out"),
            Problem::Locked => f.write_str("locked"),
            Problem::WrongPassword => f.write_str("wrong master password"),
            Problem::WrongCode => f.write_str("wrong code"),
            Problem::Refused(why) | Problem::Failed(why) => f.write_str(why),
        }
    }
}

/// A vault of 1Password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vault {
    pub id: String,
    pub name: String,
}

/// A login a manager keeps, without its password: what the browser keeps
/// in memory to offer it on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub manager: ManagerId,
    /// The manager's own id for it.
    pub id: String,
    /// The vault it is in, for 1Password.
    pub vault: Option<Vault>,
    /// What the user called it.
    pub title: String,
    pub username: String,
    /// The origins of the addresses of the web it is kept for.
    pub origins: Vec<LoginOrigin>,
}

impl Entry {
    /// How it stands to a page at `page`: the best of its addresses.
    pub fn matching(&self, page: &LoginOrigin) -> Match {
        let mut best = Match::None;
        for origin in &self.origins {
            match origin.matching(page) {
                Match::Exact => return Match::Exact,
                Match::SameSite => best = Match::SameSite,
                Match::None => {}
            }
        }
        best
    }

    /// The site it is shown under: its first address's.
    pub fn site(&self) -> String {
        self.origins
            .first()
            .map(LoginOrigin::site)
            .unwrap_or_default()
    }
}

/// A login offered on a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub entry: Entry,
    /// The site it was kept for, as shown.
    pub site: String,
    /// It was kept for another host of the page's site: shown apart, and
    /// never filled but by the user's choice.
    pub same_site: bool,
}

/// What `entries` offer on a page at `page`: those kept for its origin, by
/// name, then those kept for other hosts of its site, by site and name.
pub fn offered<'a>(
    entries: impl IntoIterator<Item = &'a Entry>,
    page: &LoginOrigin,
) -> Vec<Offered> {
    let mut exact = Vec::new();
    let mut same_site = Vec::new();
    for entry in entries {
        let matching = entry.matching(page);
        let site = entry
            .origins
            .iter()
            .find(|origin| origin.matching(page) == matching)
            .map(LoginOrigin::site)
            .unwrap_or_default();
        let offer = |same_site| Offered {
            entry: entry.clone(),
            site,
            same_site,
        };
        match matching {
            Match::Exact => exact.push(offer(false)),
            Match::SameSite => same_site.push(offer(true)),
            Match::None => {}
        }
    }
    let key = |offered: &Offered| {
        (
            offered.site.clone(),
            offered.entry.username.to_lowercase(),
            offered.entry.manager,
        )
    };
    exact.sort_by_key(key);
    same_site.sort_by_key(key);
    exact.into_iter().chain(same_site).collect()
}

/// The name and the password of a login, as its manager gave them to be
/// filled. The password is wiped from memory when dropped.
#[derive(Debug)]
pub struct Revealed {
    pub username: String,
    pub password: Secret,
}

/// A login to save in a manager.
#[derive(Debug)]
pub struct NewLogin {
    pub origin: LoginOrigin,
    pub username: String,
    pub password: Secret,
    /// Tags the manager gives it, where it has tags.
    pub tags: Vec<String>,
}

/// A password manager.
pub trait Manager: Send + Sync {
    fn id(&self) -> ManagerId;
    /// Every login it keeps for the web, without passwords.
    fn list(&self) -> Result<Vec<Entry>, Problem>;
    /// The name and the password of `entry`, to fill.
    fn reveal(&self, entry: &Entry) -> Result<Revealed, Problem>;
    /// The one-time code of `entry`, as it is now.
    fn one_time_code(&self, entry: &Entry) -> Result<Secret, Problem>;
    /// Saves `login`, and lists it.
    fn create(&self, login: &NewLogin) -> Result<Entry, Problem>;
    /// Saves everything `login` holds, moved from this device: its name,
    /// its websites, its note and the key of its one-time codes too.
    fn take_in(&self, login: &WholeLogin) -> Result<Entry, Problem> {
        let _ = login;
        Err(Problem::Refused(format!(
            "Logins can't be moved to {}.",
            self.id().name()
        )))
    }
    /// Gives `entry` a new password, leaving the rest of it as it is.
    fn set_password(&self, entry: &Entry, password: &Secret) -> Result<(), Problem>;
    /// The address that opens `entry` in the manager's own app or site.
    fn link(&self, entry: &Entry) -> Option<String>;
}

/// Runs `command` and gives what it wrote, or what went wrong, as
/// `problem` reads what the tool said.
pub(crate) fn run(
    runner: &dyn Runner,
    manager: ManagerId,
    command: Command,
    problem: fn(&str) -> Problem,
) -> Result<Zeroizing<Vec<u8>>, Problem> {
    let output = runner.run(manager, command)?;
    if output.success {
        return Ok(output.stdout);
    }
    // Some tools say what went wrong on their output: it holds no secret
    // when they failed.
    let mut said = output.stderr.trim().to_string();
    if said.is_empty() {
        said = String::from_utf8_lossy(&output.stdout).trim().to_string();
    }
    Err(problem(&said))
}

/// The first line of what a tool said, for the user.
pub(crate) fn first_line(said: &str) -> String {
    let line = said.lines().map(str::trim).find(|line| !line.is_empty());
    let line = line.unwrap_or("it gave no reason");
    line.chars().take(200).collect()
}

/// Wipes every text in `value` from memory: a manager's item, read whole,
/// holds its secrets.
pub(crate) fn wipe(value: &mut Value) {
    match value {
        Value::String(text) => text.zeroize(),
        Value::Array(values) => values.iter_mut().for_each(wipe),
        Value::Object(fields) => fields.values_mut().for_each(wipe),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// A manager's item read whole, wiped from memory when dropped.
pub(crate) struct Whole(pub Value);

impl Drop for Whole {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// `value` written as JSON, in a buffer wiped from memory when dropped.
pub(crate) fn json(value: &Value) -> Result<Zeroizing<Vec<u8>>, Problem> {
    serde_json::to_vec(value)
        .map(Zeroizing::new)
        .map_err(|error| Problem::Failed(format!("the item could not be written: {error}")))
}

/// What a tool wrote, read as `T`, or [`Problem::Failed`] naming `what`.
pub(crate) fn read<T: serde::de::DeserializeOwned>(
    answer: &[u8],
    what: &str,
) -> Result<T, Problem> {
    serde_json::from_slice(answer)
        .map_err(|error| Problem::Failed(format!("{what} did not answer as documented: {error}")))
}

#[cfg(test)]
pub(crate) mod fake {
    //! A tool that answers what a test says, and keeps what it was asked.

    use super::*;
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    /// What the fake tool was asked.
    #[derive(Clone, Debug)]
    pub struct Asked {
        pub manager: ManagerId,
        pub arguments: Vec<String>,
        pub environment: Vec<(String, String)>,
        pub input: Option<String>,
    }

    type Answer = Result<(bool, String, String), Problem>;

    /// A step of what the fake tool does in a conversation.
    #[derive(Clone, Debug)]
    pub enum Step {
        /// It writes this on its error output.
        Say(&'static str),
        /// It waits for an answer.
        Read,
        /// It ends, writing out `stdout` and, failing, `stderr`.
        End {
            success: bool,
            stdout: &'static str,
            stderr: &'static str,
        },
    }

    #[derive(Default)]
    pub struct Fake {
        answers: Vec<(Vec<String>, Answer)>,
        talks: Vec<(Vec<String>, Vec<Step>)>,
        pub asked: Mutex<Vec<Asked>>,
        /// What the conversations were answered, in order.
        pub answered: Arc<Mutex<Vec<String>>>,
    }

    impl Fake {
        /// The tool succeeds, writing `stdout`, when its arguments start
        /// with `start`. The first answer that fits is given.
        pub fn answer(mut self, start: &[&str], stdout: &str) -> Self {
            let start = start.iter().map(ToString::to_string).collect();
            self.answers
                .push((start, Ok((true, stdout.to_string(), String::new()))));
            self
        }

        /// The tool fails, saying `stderr`.
        pub fn fail(mut self, start: &[&str], stderr: &str) -> Self {
            let start = start.iter().map(ToString::to_string).collect();
            self.answers
                .push((start, Ok((false, String::new(), stderr.to_string()))));
            self
        }

        /// The tool, started for a conversation with arguments that start
        /// with `start`, does `steps`.
        pub fn talk(mut self, start: &[&str], steps: &[Step]) -> Self {
            let start = start.iter().map(ToString::to_string).collect();
            self.talks.push((start, steps.to_vec()));
            self
        }

        /// What the conversations were answered.
        pub fn answers(&self) -> Vec<String> {
            self.answered
                .lock()
                .map(|answered| answered.clone())
                .unwrap_or_default()
        }

        fn missing_tool(&self) -> bool {
            self.answers
                .iter()
                .any(|(start, answer)| start.is_empty() && *answer == Err(Problem::NotInstalled))
        }

        fn keep(&self, manager: ManagerId, command: &Command) {
            if let Ok(mut asked) = self.asked.lock() {
                asked.push(Asked {
                    manager,
                    arguments: command.arguments.clone(),
                    environment: command
                        .environment
                        .iter()
                        .map(|(name, value)| (name.to_string(), value.expose().to_string()))
                        .collect(),
                    input: command
                        .input
                        .as_ref()
                        .map(|input| String::from_utf8_lossy(input).into_owned()),
                });
            }
        }

        /// The tool is not installed.
        pub fn missing() -> Self {
            let mut fake = Self::default();
            fake.answers.push((Vec::new(), Err(Problem::NotInstalled)));
            fake
        }

        pub fn asked(&self) -> Vec<Asked> {
            self.asked
                .lock()
                .map(|asked| asked.clone())
                .unwrap_or_default()
        }

        /// Every argument of every run, a run a line, for a test to check
        /// that no secret was among them.
        pub fn all_arguments(&self) -> String {
            self.asked()
                .iter()
                .map(|asked| asked.arguments.join(" "))
                .collect::<Vec<_>>()
                .join("\n")
        }
    }

    impl Runner for Fake {
        fn installed(&self, _: ManagerId) -> bool {
            !self.missing_tool()
        }

        fn talk(
            &self,
            manager: ManagerId,
            command: Command,
        ) -> Result<Box<dyn Conversation>, Problem> {
            if self.missing_tool() {
                return Err(Problem::NotInstalled);
            }
            self.keep(manager, &command);
            let steps = self
                .talks
                .iter()
                .find(|(start, _)| command.arguments.starts_with(start))
                .map(|(_, steps)| steps.clone())
                .ok_or_else(|| {
                    Problem::Failed(format!(
                        "the fake tool was not told to talk for {:?}",
                        command.arguments
                    ))
                })?;
            Ok(Box::new(Talk {
                steps: steps.into(),
                unread: 0,
                answered: self.answered.clone(),
            }))
        }

        fn run(&self, manager: ManagerId, command: Command) -> Result<Output, Problem> {
            self.keep(manager, &command);
            let answer = self
                .answers
                .iter()
                .find(|(start, _)| command.arguments.starts_with(start))
                .map(|(_, answer)| answer.clone());
            let (success, stdout, stderr) = answer.unwrap_or_else(|| {
                Err(Problem::Failed(format!(
                    "the fake tool was not told to answer {:?}",
                    command.arguments
                )))
            })?;
            Ok(Output {
                success,
                stdout: Zeroizing::new(stdout.into_bytes()),
                stderr,
            })
        }
    }

    /// A conversation of the fake tool.
    struct Talk {
        steps: VecDeque<Step>,
        /// Answers written and not read yet.
        unread: usize,
        answered: Arc<Mutex<Vec<String>>>,
    }

    impl Conversation for Talk {
        fn stopper(&self) -> Stop {
            Arc::new(|| {})
        }

        fn hear(&mut self) -> Heard {
            loop {
                match self.steps.pop_front() {
                    Some(Step::Say(text)) => return Heard::Said(text.to_string()),
                    Some(Step::Read) if self.unread > 0 => self.unread -= 1,
                    // A real tool would wait for good: the test is wrong.
                    Some(Step::Read) => {
                        panic!("the fake tool waits for an answer it was not given")
                    }
                    Some(Step::End {
                        success,
                        stdout,
                        stderr,
                    }) => {
                        return Heard::Ended(Output {
                            success,
                            stdout: Zeroizing::new(stdout.as_bytes().to_vec()),
                            stderr: stderr.to_string(),
                        });
                    }
                    None => panic!("the fake tool was not told how its conversation ends"),
                }
            }
        }

        fn answer(&mut self, answer: &Secret) -> Result<(), Problem> {
            self.unread += 1;
            if let Ok(mut answered) = self.answered.lock() {
                answered.push(answer.expose().to_string());
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str) -> LoginOrigin {
        LoginOrigin::of(address).expect("an origin")
    }

    fn entry(manager: ManagerId, id: &str, username: &str, addresses: &[&str]) -> Entry {
        Entry {
            manager,
            id: id.into(),
            vault: None,
            title: id.into(),
            username: username.into(),
            origins: addresses.iter().map(|address| page(address)).collect(),
        }
    }

    #[test]
    fn logins_are_offered_for_the_origin_then_for_the_rest_of_the_site() {
        let entries = [
            entry(
                ManagerId::Bitwarden,
                "b",
                "bob",
                &["https://accounts.example.com"],
            ),
            entry(
                ManagerId::OnePassword,
                "a",
                "ada",
                &["https://example.com/login"],
            ),
            entry(ManagerId::OnePassword, "c", "Cy", &["https://example.com"]),
            entry(ManagerId::Bitwarden, "e", "eve", &["https://example.org"]),
            entry(
                ManagerId::Bitwarden,
                "m",
                "max",
                &["https://other.net", "https://www.example.com"],
            ),
        ];
        let offered = offered(&entries, &page("https://example.com/sign-in"));
        let shown: Vec<(&str, &str, bool)> = offered
            .iter()
            .map(|offered| {
                (
                    offered.entry.id.as_str(),
                    offered.site.as_str(),
                    offered.same_site,
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("a", "example.com", false),
                ("c", "example.com", false),
                ("b", "accounts.example.com", true),
                ("m", "example.com", true),
            ]
        );
    }

    #[test]
    fn a_failing_tool_is_read_by_what_it_said() {
        let fake = fake::Fake::default().fail(&["x"], "\n  Vault is locked.\nmore");
        let ran = run(&fake, ManagerId::Bitwarden, Command::new(["x"]), |said| {
            Problem::Failed(first_line(said))
        });
        assert_eq!(ran, Err(Problem::Failed("Vault is locked.".into())));
        let missing = fake::Fake::missing();
        let ran = run(
            &missing,
            ManagerId::OnePassword,
            Command::new(["y"]),
            |_| Problem::Locked,
        );
        assert_eq!(ran, Err(Problem::NotInstalled));
    }

    #[test]
    fn an_item_read_whole_is_wiped() {
        let mut item: Value =
            serde_json::from_str(r#"{"login":{"password":"pw","uris":[{"uri":"x"}]},"n":1}"#)
                .expect("json");
        wipe(&mut item);
        assert_eq!(item["login"]["password"], "");
        assert_eq!(item["login"]["uris"][0]["uri"], "");
        assert_eq!(item["n"], 1);
    }
}
