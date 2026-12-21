//! Bitwarden, through its tool `bw`.
//!
//! The tool keeps the user signed in to their account, and their vault
//! locked until it is unlocked with the master password, which answers
//! with a session key: the key decrypts the vault for the runs it is given
//! to. The browser keeps that key in memory alone, until the user locks
//! Bitwarden or the browser quits, and gives it to each run in the
//! `BW_SESSION` variable of its environment. The master password goes to
//! the tool in a variable of its environment too (`--passwordenv`), and is
//! wiped once given. What it runs, as Bitwarden documents it
//! (bitwarden.com/help/cli), each with `--nointeraction` so that it never
//! waits for an answer no one will give, but signing in:
//!
//! * `bw status`: whether the user is signed in, and unlocked;
//! * `bw login EMAIL --passwordenv V --raw`: the session key. The tool
//!   asks on its error output for a code of two-step login, or for the code
//!   it mailed to verify a new device, which has no option of its own: the
//!   user answers in the browser, on the tool's input (see
//!   [`super::sign_in`]);
//! * `bw unlock --passwordenv V --raw`: the session key;
//! * `bw sync`: the vault, fetched again from the server;
//! * `bw list items`: every item, read for its name, user name and
//!   addresses, its passwords left unread and the buffer wiped;
//! * `bw get item ID` and `bw get totp ID`: one login, as it is filled;
//! * `bw create item` and `bw edit item ID`: the item, as JSON in base 64,
//!   on the tool's input.

use super::{
    LoginOrigin, Secret,
    local::Whole as WholeLogin,
    manager::{
        self, Command, Entry, Manager, ManagerId, NewLogin, Problem, Revealed, Runner, Whole,
        first_line,
    },
    sign_in::{Code, Known, Prompt, SignIn, waiting_line},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use zeroize::Zeroizing;

const ID: ManagerId = ManagerId::Bitwarden;

/// The variable of the tool's environment that holds the session key.
const SESSION: &str = "BW_SESSION";
/// The variable of the tool's environment the master password is given in.
const PASSWORD: &str = "NAVI_BW_PASSWORD";
/// The variable of the tool's environment that keeps it from asking: it is
/// turned off for signing in, should the user's environment turn it on.
const NO_INTERACTION: &str = "BW_NOINTERACTION";
/// Where the vault of a Bitwarden account is, unless it is on a server of
/// the user's own.
const VAULT: &str = "https://vault.bitwarden.com";

/// Whether the user is signed in to the tool, and unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    SignedOut,
    Locked,
    Unlocked,
}

/// What `bw status` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Standing {
    pub status: Status,
    /// The account signed in.
    pub email: Option<String>,
    /// The server of the account, when it is not Bitwarden's own.
    pub server: Option<String>,
}

/// Bitwarden, unlocked with `session` when there is one.
pub struct Bitwarden {
    runner: Arc<dyn Runner>,
    session: Option<Arc<Secret>>,
    server: Option<String>,
}

impl Bitwarden {
    /// `server` is where the account's vault is, as `bw status` said.
    pub fn new(
        runner: Arc<dyn Runner>,
        session: Option<Arc<Secret>>,
        server: Option<String>,
    ) -> Self {
        Self {
            runner,
            session,
            server,
        }
    }

    /// A run of the tool with `arguments`, never waiting for an answer,
    /// and given the session.
    fn command<'a>(&self, arguments: impl IntoIterator<Item = &'a str>) -> Command {
        let command = Command::new(arguments).arg("--nointeraction");
        match &self.session {
            Some(session) => command.env(SESSION, Secret::clone(session)),
            None => command,
        }
    }

    fn run(&self, command: Command) -> Result<Zeroizing<Vec<u8>>, Problem> {
        manager::run(self.runner.as_ref(), ID, command, problem)
    }

    pub fn status(&self) -> Result<Standing, Problem> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            status: String,
            #[serde(default)]
            user_email: Option<String>,
            #[serde(default)]
            server_url: Option<String>,
        }
        let answer: Answer = manager::read(&self.run(self.command(["status"]))?, "bw status")?;
        let status = match answer.status.as_str() {
            "unauthenticated" => Status::SignedOut,
            "locked" => Status::Locked,
            "unlocked" => Status::Unlocked,
            other => {
                return Err(Problem::Failed(format!(
                    "bw says its vault is {other}, which this version does not know"
                )));
            }
        };
        Ok(Standing {
            status,
            email: answer.user_email,
            server: answer
                .server_url
                .filter(|server| server.starts_with("https://")),
        })
    }

    /// Starts signing in to the account of `email` with its master
    /// password, which unlocks it: [`SignIn::go_on`] goes on until the tool
    /// asks for a code, or gives the session key.
    pub fn sign_in(&self, email: &str, password: Secret) -> Result<SignIn, Problem> {
        let email = email.trim();
        if email.is_empty()
            || email.starts_with('-')
            || !email.contains('@')
            || email.chars().any(char::is_whitespace)
        {
            return Err(Problem::Refused("Enter the email of your account.".into()));
        }
        let command = Command::new(["login", email, "--passwordenv", PASSWORD, "--raw"])
            .env(PASSWORD, password)
            .env(NO_INTERACTION, Secret::new("false"));
        SignIn::start(
            self.runner.as_ref(),
            ID,
            command,
            prompt,
            problem,
            Known::default(),
        )
        .map(SignIn::needing_session)
    }

    /// Unlocks the vault with the master password: the session key.
    pub fn unlock(&self, password: Secret) -> Result<Secret, Problem> {
        let command = self
            .command(["unlock", "--passwordenv", PASSWORD, "--raw"])
            .env(PASSWORD, password);
        session(&self.run(command)?)
    }

    /// Fetches the vault from the server again.
    pub fn sync(&self) -> Result<(), Problem> {
        self.run(self.command(["sync"])).map(drop)
    }

    /// Locks the vault: the session key no longer opens it.
    pub fn lock(&self) -> Result<(), Problem> {
        self.run(self.command(["lock"])).map(drop)
    }

    fn get(&self, what: &str, entry: &Entry) -> Result<Zeroizing<Vec<u8>>, Problem> {
        let id = checked(&entry.id)?;
        self.run(self.command(["get", what, id]))
    }
}

impl Bitwarden {
    /// Creates an item of all `login` holds.
    fn save(&self, login: &WholeLogin) -> Result<Entry, Problem> {
        #[derive(Deserialize)]
        struct Created {
            id: String,
        }
        let title = login.shown_title();
        let uris: Vec<Value> = login
            .origins
            .iter()
            .map(|origin| json!({ "match": null, "uri": origin.as_str() }))
            .collect();
        let note = Some(login.note.expose()).filter(|note| !note.is_empty());
        let item = Whole(json!({
            "organizationId": null,
            "collectionIds": null,
            "folderId": null,
            "type": LOGIN,
            "name": title,
            "notes": note,
            "favorite": false,
            "fields": [],
            "login": {
                "uris": uris,
                "username": login.username,
                "password": login.password.expose(),
                "totp": login.one_time.as_ref().map(Secret::expose),
            },
            "secureNote": null,
            "card": null,
            "identity": null,
            "reprompt": 0,
        }));
        let input = base64(&manager::json(&item.0)?);
        let answer = self.run(self.command(["create", "item"]).input(input))?;
        let created: Created = manager::read(&answer, "bw create item")?;
        if !is_id(&created.id) {
            return Err(Problem::Failed("bw create item gave no id".into()));
        }
        Ok(Entry {
            manager: ID,
            id: created.id,
            vault: None,
            title,
            username: login.username.clone(),
            origins: login.origins.clone(),
        })
    }
}

impl Manager for Bitwarden {
    fn id(&self) -> ManagerId {
        ID
    }

    fn list(&self) -> Result<Vec<Entry>, Problem> {
        let answer = self.run(self.command(["list", "items"]))?;
        entries(&answer)
    }

    fn reveal(&self, entry: &Entry) -> Result<Revealed, Problem> {
        #[derive(Deserialize)]
        struct Login {
            #[serde(default)]
            username: Option<String>,
            #[serde(default)]
            password: Option<Secret>,
        }
        #[derive(Deserialize)]
        struct Item {
            #[serde(default)]
            reprompt: u8,
            #[serde(default)]
            login: Option<Login>,
        }
        let item: Item = manager::read(&self.get("item", entry)?, "bw get item")?;
        if item.reprompt != 0 {
            return Err(reprompted());
        }
        let login = item
            .login
            .ok_or_else(|| Problem::Refused("This item is not a login.".into()))?;
        let Some(password) = login.password.filter(|password| !password.is_empty()) else {
            return Err(Problem::Refused("This login has no password.".into()));
        };
        Ok(Revealed {
            username: login.username.unwrap_or_default(),
            password,
        })
    }

    fn one_time_code(&self, entry: &Entry) -> Result<Secret, Problem> {
        let answer = self.get("totp", entry)?;
        let code = String::from_utf8_lossy(&answer).trim().to_string();
        if code.is_empty() {
            return Err(Problem::Refused("This login has no one-time code.".into()));
        }
        Ok(Secret::new(code))
    }

    fn create(&self, login: &NewLogin) -> Result<Entry, Problem> {
        // Bitwarden has no tags: the tags are left out.
        self.save(&WholeLogin {
            username: login.username.clone(),
            password: login.password.clone(),
            origins: vec![login.origin.clone()],
            ..WholeLogin::default()
        })
    }

    fn take_in(&self, login: &WholeLogin) -> Result<Entry, Problem> {
        self.save(login)
    }

    fn set_password(&self, entry: &Entry, password: &Secret) -> Result<(), Problem> {
        let mut item = Whole(manager::read(&self.get("item", entry)?, "bw get item")?);
        if item.0.get("reprompt").and_then(Value::as_u64).unwrap_or(0) != 0 {
            return Err(reprompted());
        }
        let Some(login) = item.0.get_mut("login").and_then(Value::as_object_mut) else {
            return Err(Problem::Refused("This item is not a login.".into()));
        };
        login.insert(
            "password".into(),
            Value::String(password.expose().to_string()),
        );
        let input = base64(&manager::json(&item.0)?);
        let id = checked(&entry.id)?;
        self.run(self.command(["edit", "item", id]).input(input))
            .map(drop)
    }

    fn link(&self, entry: &Entry) -> Option<String> {
        let vault = self
            .server
            .as_deref()
            .unwrap_or(VAULT)
            .trim_end_matches('/');
        is_id(&entry.id).then(|| format!("{vault}/#/vault?itemId={}", entry.id))
    }
}

/// What Bitwarden calls a login, among the kinds of items it holds.
const LOGIN: u8 = 1;

/// Whether `id` is of Bitwarden's form: letters, digits and dashes, as a
/// UUID is. Only such an id goes among the tool's arguments.
pub fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('-')
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn checked(id: &str) -> Result<&str, Problem> {
    if is_id(id) {
        Ok(id)
    } else {
        Err(Problem::Failed(
            "Bitwarden gave an id this version does not pass on".into(),
        ))
    }
}

/// A login that asks for the master password again before it is used:
/// the browser does not ask for it.
fn reprompted() -> Problem {
    Problem::Refused(
        "This login asks for your master password each time. Use it from Bitwarden.".into(),
    )
}

/// The session key `bw login --raw` or `bw unlock --raw` wrote.
fn session(answer: &[u8]) -> Result<Secret, Problem> {
    let session = String::from_utf8_lossy(answer).trim().to_string();
    if session.is_empty() || session.chars().any(char::is_whitespace) {
        return Err(Problem::Failed("bw gave no session key".into()));
    }
    Ok(Secret::new(session))
}

/// The question `bw login` stopped at, as it words it.
fn prompt(heard: &str) -> Option<Prompt> {
    let lower = heard.to_lowercase();
    // A list to choose from: the tool waits for the arrow keys.
    if lower.contains("two-step login method") {
        return Some(Prompt::Unsupported(
            "Your account has several two-step login methods, which aren't supported here yet."
                .into(),
        ));
    }
    if lower.contains("use arrow keys") {
        return Some(Prompt::Unsupported(
            "Bitwarden asked for a choice that isn't supported here yet.".into(),
        ));
    }
    let line = waiting_line(heard)?;
    let lower = line.to_lowercase();
    Some(if lower.contains("two-step login code") {
        Prompt::Code(Code::TwoStep)
    } else if lower.contains("new device") || lower.contains("otp") {
        Prompt::Code(Code::NewDevice)
    } else if lower.contains("master password") {
        Prompt::Password
    } else if lower.contains("email") {
        Prompt::Email
    } else if heard
        .rsplit('\n')
        .next()
        .is_some_and(|last| last.trim_start().starts_with('?'))
    {
        Prompt::Unsupported(format!(
            "Bitwarden asked \"{line}\", which isn't supported here yet."
        ))
    } else {
        return None;
    })
}

/// What went wrong, as `bw` said it.
fn problem(said: &str) -> Problem {
    let lower = said.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if says(&["not logged in", "unauthenticated"]) {
        Problem::SignedOut
    } else if says(&[
        "invalid master password",
        "username or password is incorrect",
    ]) {
        Problem::WrongPassword
    } else if says(&[
        "token is invalid",
        "invalid token",
        "invalid code",
        "code is invalid",
        "otp is invalid",
        "invalid new device",
        "code is required",
    ]) {
        Problem::WrongCode
    } else if says(&["locked", "session"]) {
        Problem::Locked
    } else {
        Problem::Failed(first_line(said))
    }
}

/// The logins `bw list items` wrote, with an address of the web, those
/// that ask for the master password again left out. Their passwords and
/// codes are never read out of what the tool wrote.
fn entries(answer: &[u8]) -> Result<Vec<Entry>, Problem> {
    #[derive(Deserialize)]
    struct Uri {
        #[serde(default)]
        uri: Option<String>,
    }
    #[derive(Deserialize)]
    struct Login {
        #[serde(default)]
        uris: Option<Vec<Uri>>,
        #[serde(default)]
        username: Option<String>,
    }
    #[derive(Deserialize)]
    struct Item {
        id: String,
        #[serde(rename = "type")]
        kind: u8,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        reprompt: u8,
        #[serde(default)]
        login: Option<Login>,
    }
    let items: Vec<Item> = manager::read(answer, "bw list items")?;
    Ok(items
        .into_iter()
        .filter(|item| item.kind == LOGIN && item.reprompt == 0 && is_id(&item.id))
        .filter_map(|item| {
            let login = item.login?;
            let origins: Vec<LoginOrigin> = login
                .uris
                .unwrap_or_default()
                .iter()
                .filter_map(|uri| LoginOrigin::of(uri.uri.as_deref()?))
                .collect();
            (!origins.is_empty()).then(|| Entry {
                manager: ID,
                id: item.id,
                vault: None,
                title: item.name.unwrap_or_default(),
                username: login.username.unwrap_or_default(),
                origins,
            })
        })
        .collect())
}

/// `bytes` in base 64, as `bw encode` writes it, in a buffer wiped from
/// memory when dropped.
fn base64(bytes: &[u8]) -> Zeroizing<Vec<u8>> {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = Zeroizing::new(Vec::with_capacity(bytes.len().div_ceil(3) * 4));
    for chunk in bytes.chunks(3) {
        let at = |index: usize| u32::from(chunk.get(index).copied().unwrap_or(0));
        let group = (at(0) << 16) | (at(1) << 8) | at(2);
        for place in 0..4 {
            if place <= chunk.len() {
                encoded.push(DIGITS[(group >> (18 - 6 * place)) as usize & 63]);
            } else {
                encoded.push(b'=');
            }
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passwords::{
        manager::fake::{Asked, Fake, Step},
        sign_in::{Progress, Question},
    };

    const LIST: &str = r#"[
      {"object":"item","id":"0a1b-2c3d","organizationId":null,"folderId":null,"type":1,"reprompt":0,
       "name":"Example","notes":null,"favorite":false,
       "login":{"fido2Credentials":[],"uris":[{"match":null,"uri":"https://accounts.example.com/login"},{"match":3,"uri":"androidapp://com.example"}],
                "username":"ada","password":"pw1","totp":"JBSWY3DPEHPK3PXP","passwordRevisionDate":null},
       "collectionIds":[],"revisionDate":"2026-01-01T00:00:00.000Z"},
      {"object":"item","id":"2c3d","type":1,"reprompt":1,"name":"Bank",
       "login":{"uris":[{"uri":"https://bank.example"}],"username":"ada","password":"pw2"}},
      {"object":"item","id":"4e5f","type":2,"name":"A note","secureNote":{"type":0}},
      {"object":"item","id":"6a7b","type":1,"reprompt":0,"name":"No address",
       "login":{"uris":[],"username":"bob","password":"pw3"}},
      {"object":"item","id":"8c9d","type":1,"reprompt":0,"name":"Bare",
       "login":{"uris":[{"uri":"example.org"}],"username":null,"password":"pw4"}}
    ]"#;

    const ITEM: &str = r#"{"object":"item","id":"0a1b-2c3d","type":1,"reprompt":0,"name":"Example",
      "login":{"fido2Credentials":[{"credentialId":"c"}],"uris":[{"match":null,"uri":"https://accounts.example.com/login"}],
               "username":"ada","password":"old secret","totp":null}}"#;

    fn bitwarden(fake: Fake, session: Option<&str>) -> (Bitwarden, Arc<Fake>) {
        let fake = Arc::new(fake);
        let session = session.map(|session| Arc::new(Secret::new(session)));
        (Bitwarden::new(fake.clone(), session, None), fake)
    }

    fn decoded(asked: &Asked) -> Value {
        let input = asked.input.as_deref().expect("input");
        serde_json::from_slice(&unbase64(input)).expect("json")
    }

    fn unbase64(text: &str) -> Vec<u8> {
        const DIGITS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let values: Vec<u32> = text
            .bytes()
            .filter(|byte| *byte != b'=')
            .map(|byte| DIGITS.find(char::from(byte)).expect("a digit") as u32)
            .collect();
        let mut bytes = Vec::new();
        for group in values.chunks(4) {
            let mut bits = 0u32;
            for (place, value) in group.iter().enumerate() {
                bits |= value << (18 - 6 * place);
            }
            for place in 0..group.len() - 1 {
                bytes.push((bits >> (16 - 8 * place)) as u8);
            }
        }
        bytes
    }

    #[test]
    fn the_logins_are_listed_without_their_passwords() {
        let (bw, fake) = bitwarden(
            Fake::default().answer(&["list", "items"], LIST),
            Some("KEY"),
        );
        let entries = bw.list().expect("listed");
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(ids, ["0a1b-2c3d", "8c9d"]);
        assert_eq!(
            entries[0].origins,
            [LoginOrigin::of("https://accounts.example.com").expect("origin")]
        );
        assert_eq!(entries[1].username, "");
        assert!(!format!("{entries:?}").contains("pw1"));
        let asked = &fake.asked()[0];
        assert_eq!(asked.manager, ManagerId::Bitwarden);
        assert_eq!(asked.arguments, ["list", "items", "--nointeraction"]);
        assert_eq!(
            asked.environment,
            [("BW_SESSION".to_string(), "KEY".to_string())]
        );
    }

    #[test]
    fn the_master_password_goes_in_the_environment_and_the_session_comes_back() {
        let (bw, fake) = bitwarden(Fake::default().answer(&["unlock"], "SESSIONKEY\n"), None);
        let session = bw.unlock("correct horse".into()).expect("unlocked");
        assert_eq!(session.expose(), "SESSIONKEY");
        let asked = &fake.asked()[0];
        assert_eq!(
            asked.arguments,
            [
                "unlock",
                "--passwordenv",
                "NAVI_BW_PASSWORD",
                "--raw",
                "--nointeraction"
            ]
        );
        assert_eq!(
            asked.environment,
            [("NAVI_BW_PASSWORD".to_string(), "correct horse".to_string())]
        );
        assert!(!fake.all_arguments().contains("correct horse"));
    }

    fn signed_in(progress: Result<Progress, Problem>) -> String {
        match progress {
            Ok(Progress::Done(Some(session))) => session.expose().to_string(),
            other => panic!("not signed in: {other:?}"),
        }
    }

    #[test]
    fn signing_in_names_the_account_and_refuses_what_is_not_an_email() {
        let (bw, fake) = bitwarden(
            Fake::default().talk(
                &["login"],
                &[Step::End {
                    success: true,
                    stdout: "KEY\n",
                    stderr: "",
                }],
            ),
            None,
        );
        assert_eq!(
            signed_in(
                bw.sign_in("ada@example.com", "pw".into())
                    .and_then(SignIn::go_on)
            ),
            "KEY"
        );
        let asked = &fake.asked()[0];
        assert_eq!(
            asked.arguments,
            [
                "login",
                "ada@example.com",
                "--passwordenv",
                "NAVI_BW_PASSWORD",
                "--raw"
            ]
        );
        assert_eq!(
            asked.environment,
            [
                ("NAVI_BW_PASSWORD".to_string(), "pw".to_string()),
                ("BW_NOINTERACTION".to_string(), "false".to_string())
            ]
        );
        assert!(bw.sign_in("--apikey", "pw".into()).is_err());
        assert!(bw.sign_in("", "pw".into()).is_err());
        assert!(bw.sign_in("ada", "pw".into()).is_err());
        assert_eq!(fake.asked().len(), 1);
    }

    #[test]
    fn a_code_of_two_step_login_is_asked_and_goes_on_the_input() {
        let (bw, fake) = bitwarden(
            Fake::default().talk(
                &["login"],
                &[
                    Step::Say("\u{1b}[32m?\u{1b}[39m \u{1b}[1mTwo-step login co"),
                    Step::Say("de:\u{1b}[22m \u{1b}[?25h"),
                    Step::Read,
                    Step::Say("? Two-step login code: 123456\n"),
                    Step::End {
                        success: true,
                        stdout: "KEY",
                        stderr: "",
                    },
                ],
            ),
            None,
        );
        let Ok(Progress::Asks(sign_in, Question::Code(Code::TwoStep))) = bw
            .sign_in("ada@example.com", "pw".into())
            .and_then(SignIn::go_on)
        else {
            panic!("the code is asked");
        };
        assert_eq!(signed_in(sign_in.answer("123456".into())), "KEY");
        assert_eq!(fake.answers(), ["123456"]);
        assert!(!fake.all_arguments().contains("123456"));
    }

    #[test]
    fn a_new_device_is_verified_with_the_mailed_code() {
        let (bw, _) = bitwarden(
            Fake::default().talk(
                &["login"],
                &[
                    Step::Say(
                        "? New device verification required. Enter OTP sent to login email: ",
                    ),
                    Step::Read,
                    Step::End {
                        success: false,
                        stdout: "",
                        stderr: "Invalid new device OTP.",
                    },
                ],
            ),
            None,
        );
        let Ok(Progress::Asks(sign_in, Question::Code(Code::NewDevice))) = bw
            .sign_in("ada@example.com", "pw".into())
            .and_then(SignIn::go_on)
        else {
            panic!("the code is asked");
        };
        assert!(matches!(
            sign_in.answer("000000".into()),
            Err(Problem::WrongCode)
        ));
    }

    #[test]
    fn several_two_step_methods_are_said_to_be_unsupported() {
        let (bw, _) = bitwarden(
            Fake::default().talk(
                &["login"],
                &[Step::Say(
                    "? Two-step login method: (Use arrow keys)\n> Authenticator app\n  Email\n",
                )],
            ),
            None,
        );
        assert!(matches!(
            bw.sign_in("ada@example.com", "pw".into()).and_then(SignIn::go_on),
            Err(Problem::Refused(why)) if why.contains("several two-step login methods")
        ));
    }

    #[test]
    fn what_bw_says_is_read_as_where_it_stands() {
        assert_eq!(problem("You are not logged in."), Problem::SignedOut);
        assert_eq!(problem("Vault is locked."), Problem::Locked);
        assert_eq!(problem("Invalid master password."), Problem::WrongPassword);
        assert_eq!(
            problem("Username or password is incorrect. Try again."),
            Problem::WrongPassword
        );
        assert_eq!(
            problem("Two-step token is invalid. Try again."),
            Problem::WrongCode
        );
        assert_eq!(problem("Code is required."), Problem::WrongCode);
        assert_eq!(problem("Not found."), Problem::Failed("Not found.".into()));
    }

    #[test]
    fn the_status_says_whether_the_vault_is_unlocked() {
        let (bw, _) = bitwarden(
            Fake::default().answer(
                &["status"],
                r#"{"serverUrl":"https://vault.bitwarden.eu","lastSync":"2026-12-01T10:00:00.000Z","userEmail":"ada@example.com","userId":"x","status":"locked"}"#,
            ),
            None,
        );
        assert_eq!(
            bw.status(),
            Ok(Standing {
                status: Status::Locked,
                email: Some("ada@example.com".into()),
                server: Some("https://vault.bitwarden.eu".into()),
            })
        );
        let (bw, _) = bitwarden(
            Fake::default().answer(&["status"], r#"{"status":"sleeping"}"#),
            None,
        );
        assert!(bw.status().is_err());
    }

    #[test]
    fn a_login_is_revealed_one_at_a_time() {
        let (bw, fake) = bitwarden(
            Fake::default()
                .answer(&["list", "items"], LIST)
                .answer(&["get", "item"], ITEM),
            Some("KEY"),
        );
        let entry = bw.list().expect("listed").remove(0);
        let revealed = bw.reveal(&entry).expect("revealed");
        assert_eq!(
            (revealed.username.as_str(), revealed.password.expose()),
            ("ada", "old secret")
        );
        assert_eq!(
            fake.asked()[1].arguments,
            ["get", "item", "0a1b-2c3d", "--nointeraction"]
        );
    }

    #[test]
    fn a_new_login_goes_encoded_on_the_input() {
        let (bw, fake) = bitwarden(
            Fake::default().answer(
                &["create", "item"],
                r#"{"id":"new-id","login":{"password":"x"}}"#,
            ),
            Some("KEY"),
        );
        let created = bw
            .create(&NewLogin {
                origin: LoginOrigin::of("https://example.com/login").expect("origin"),
                username: "ada".into(),
                password: "s3cret pass".into(),
                tags: vec!["Navi".into()],
            })
            .expect("created");
        assert_eq!(created.id, "new-id");
        assert_eq!(created.title, "example.com");
        let asked = &fake.asked()[0];
        assert_eq!(asked.arguments, ["create", "item", "--nointeraction"]);
        assert!(!fake.all_arguments().contains("s3cret"));
        let item = decoded(asked);
        assert_eq!(item["type"], 1);
        assert_eq!(item["login"]["password"], "s3cret pass");
        assert_eq!(item["login"]["uris"][0]["uri"], "https://example.com");
    }

    #[test]
    fn a_login_moved_takes_all_it_holds() {
        let (bw, fake) = bitwarden(
            Fake::default().answer(&["create", "item"], r#"{"id":"new-id"}"#),
            Some("KEY"),
        );
        let moved = bw.take_in(&moved()).expect("moved");
        assert_eq!(moved.title, "Work");
        assert_eq!(moved.origins.len(), 2);
        assert!(!fake.all_arguments().contains("s3cret"));
        let item = decoded(&fake.asked()[0]);
        assert_eq!(item["name"], "Work");
        assert_eq!(item["notes"], "a note");
        assert_eq!(item["login"]["uris"][1]["uri"], "https://example.net");
        assert_eq!(item["login"]["totp"], "JBSWY3DPEHPK3PXP");
    }

    fn moved() -> WholeLogin {
        WholeLogin {
            title: "Work".into(),
            username: "ada".into(),
            password: "s3cret pass".into(),
            origins: ["https://example.com", "https://example.net"]
                .into_iter()
                .filter_map(LoginOrigin::of)
                .collect(),
            one_time: Some("JBSWY3DPEHPK3PXP".into()),
            note: "a note".into(),
        }
    }

    #[test]
    fn a_password_is_changed_and_the_rest_of_the_item_kept() {
        let (bw, fake) = bitwarden(
            Fake::default()
                .answer(&["list", "items"], LIST)
                .answer(&["get", "item"], ITEM)
                .answer(&["edit", "item"], "{}"),
            Some("KEY"),
        );
        let entry = bw.list().expect("listed").remove(0);
        bw.set_password(&entry, &"new secret".into())
            .expect("changed");
        let asked = fake.asked();
        let edit = asked.last().expect("edit");
        assert_eq!(
            edit.arguments,
            ["edit", "item", "0a1b-2c3d", "--nointeraction"]
        );
        let item = decoded(edit);
        assert_eq!(item["login"]["password"], "new secret");
        assert_eq!(item["login"]["fido2Credentials"][0]["credentialId"], "c");
    }

    #[test]
    fn a_login_that_asks_for_the_master_password_again_is_not_used() {
        let (bw, fake) = bitwarden(
            Fake::default().answer(
                &["get", "item"],
                &ITEM.replace(r#""reprompt":0"#, r#""reprompt":1"#),
            ),
            Some("KEY"),
        );
        let entry = Entry {
            manager: ID,
            id: "0a1b-2c3d".into(),
            vault: None,
            title: String::new(),
            username: String::new(),
            origins: Vec::new(),
        };
        assert!(matches!(bw.reveal(&entry), Err(Problem::Refused(_))));
        assert!(matches!(
            bw.set_password(&entry, &"x".into()),
            Err(Problem::Refused(_))
        ));
        assert!(
            fake.asked()
                .iter()
                .all(|asked| asked.arguments[0] != "edit")
        );
    }

    #[test]
    fn an_entry_opens_in_the_vault_of_its_server() {
        let entry = Entry {
            manager: ID,
            id: "0a1b-2c3d".into(),
            vault: None,
            title: String::new(),
            username: String::new(),
            origins: Vec::new(),
        };
        let own = Bitwarden::new(Arc::new(Fake::default()), None, None);
        assert_eq!(
            own.link(&entry).as_deref(),
            Some("https://vault.bitwarden.com/#/vault?itemId=0a1b-2c3d")
        );
        let eu = Bitwarden::new(
            Arc::new(Fake::default()),
            None,
            Some("https://vault.bitwarden.eu/".into()),
        );
        assert_eq!(
            eu.link(&entry).as_deref(),
            Some("https://vault.bitwarden.eu/#/vault?itemId=0a1b-2c3d")
        );
    }

    #[test]
    fn base_64_is_written_as_bw_encode_writes_it() {
        assert_eq!(&base64(b"")[..], b"");
        assert_eq!(&base64(b"f")[..], b"Zg==");
        assert_eq!(&base64(b"fo")[..], b"Zm8=");
        assert_eq!(&base64(b"foo")[..], b"Zm9v");
        assert_eq!(&base64(b"foobar")[..], b"Zm9vYmFy");
        assert_eq!(&base64(&[0xff, 0xfe])[..], b"//4=");
        assert_eq!(unbase64("Zm9vYmFy"), b"foobar");
    }
}
