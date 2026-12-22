//! 1Password, through its tool `op`.
//!
//! The tool reaches an account one of two ways. With "Integrate with
//! 1Password CLI" on, in the 1Password app's Developer settings, it goes
//! through the app, which asks the user to approve the browser (Windows
//! Hello, Touch ID or the system's password) the first time the browser
//! runs the tool, and again once ten minutes went by without it running:
//! the browser never sees the account's password. Otherwise the user signs
//! in in the browser, with the account's sign-in address, email, Secret Key
//! and password, and a code when the account asks for one: `op account add
//! --address A --email E --signin --raw` the first time, `op signin
//! --account A --raw` after. The tool asks for each on its error output,
//! and is answered on its input (see [`super::sign_in`]). It gives a
//! session token, which the browser keeps in memory alone and gives to each
//! run in the `OP_SESSION` variable of its environment; it expires after
//! thirty minutes without a run, and the user signs in again.
//!
//! The browser works in one account the user chose, by its id, and saves
//! new logins in one vault of it they chose. It lists the logins of the
//! whole account. What it runs, as 1Password documents it
//! (developer.1password.com/docs/cli/reference/management-commands/item):
//!
//! * `op item list --categories Login --account A --format json`: the
//!   logins, without passwords;
//! * `op item get ID --vault V --account A --reveal --format json`: one
//!   login whole, as it is filled or changed;
//! * `op item get ID --vault V --account A --otp`: its one-time code;
//! * `op item create --account A --vault V --format json -`, the item on
//!   its input, and `op item edit ID --vault V --account A --format json`,
//!   the item changed on its input: 1Password asks that secrets go in such
//!   a template and never among the arguments;
//! * `op account list --format json` and `op vault list --account A
//!   --format json`, for the user to choose.

use super::{
    LoginOrigin, Secret,
    local::Whole as WholeLogin,
    manager::{
        self, Command, Entry, Manager, ManagerId, NewLogin, Problem, Revealed, Runner, Vault,
        Whole, first_line,
    },
    sign_in::{Code, Known, Prompt, SignIn, waiting_line},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

const ID: ManagerId = ManagerId::OnePassword;
/// The variable of the tool's environment that holds the session token.
const SESSION: &str = "OP_SESSION";
/// Where most accounts sign in.
pub const DEFAULT_ADDRESS: &str = "my.1password.com";

/// An account of the 1Password app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Its id, which the browser keeps.
    pub id: String,
    pub email: String,
    /// Where it signs in: `my.1password.com`.
    pub address: String,
}

/// 1Password, in the account `account`, saving in the vault `vault`, with
/// the session the user signed in to, unless the app approves each run.
pub struct OnePassword {
    runner: Arc<dyn Runner>,
    account: String,
    vault: String,
    session: Option<Arc<Secret>>,
}

impl OnePassword {
    pub fn new(
        runner: Arc<dyn Runner>,
        account: &str,
        vault: &str,
        session: Option<Arc<Secret>>,
    ) -> Self {
        Self {
            runner,
            account: account.to_string(),
            vault: vault.to_string(),
            session,
        }
    }

    /// Starts adding the account the user typed to the tool, and signing in
    /// to it: [`SignIn::go_on`] goes on until the tool asks for something
    /// the user did not type, a code, or is done.
    pub fn add_account(
        runner: &dyn Runner,
        address: &str,
        email: &str,
        secret_key: Secret,
        password: Secret,
    ) -> Result<SignIn, Problem> {
        let address = sign_in_address(address)
            .ok_or_else(|| Problem::Refused("Enter your sign-in address.".into()))?;
        let email = email.trim();
        if email.is_empty()
            || email.starts_with('-')
            || !email.contains('@')
            || email.chars().any(char::is_whitespace)
        {
            return Err(Problem::Refused("Enter the email of your account.".into()));
        }
        if secret_key.is_empty() {
            return Err(Problem::Refused("Enter your Secret Key.".into()));
        }
        let command = Command::new([
            "account",
            "add",
            "--address",
            address.as_str(),
            "--email",
            email,
            "--signin",
            "--raw",
        ]);
        let known = Known {
            email: Some(email.to_string()),
            address: Some(address.clone()),
            secret_key: Some(secret_key),
            password: Some(password),
        };
        SignIn::start(runner, ID, command, prompt, problem, known)
    }

    /// Starts signing in to `account`, which the tool knows. Through the
    /// app, it waits for the user to approve; otherwise the password is
    /// asked.
    pub fn sign_in(runner: &dyn Runner, account: &str) -> Result<SignIn, Problem> {
        let account = checked(account)?;
        let command = Command::new(["signin", "--account", account, "--raw"]);
        SignIn::start(runner, ID, command, prompt, problem, Known::default())
    }

    /// A run of the tool with `arguments`, given the session.
    fn command<'a>(
        session: Option<&Arc<Secret>>,
        arguments: impl IntoIterator<Item = &'a str>,
    ) -> Command {
        let command = Command::new(arguments);
        match session {
            Some(session) => command.env(SESSION, Secret::clone(session)),
            None => command,
        }
    }

    /// The accounts the tool knows: those of the 1Password app, and those
    /// added to the tool itself.
    pub fn accounts(runner: &dyn Runner) -> Result<Vec<Account>, Problem> {
        #[derive(Deserialize)]
        struct Listed {
            #[serde(default)]
            url: String,
            #[serde(default)]
            email: String,
            account_uuid: String,
        }
        let answer = manager::run(
            runner,
            ID,
            Command::new(["account", "list", "--format", "json"]),
            problem,
        )?;
        let listed: Vec<Listed> = manager::read(&answer, "op account list")?;
        Ok(listed
            .into_iter()
            .filter(|account| is_id(&account.account_uuid))
            .map(|account| Account {
                id: account.account_uuid,
                email: account.email,
                address: account.url,
            })
            .collect())
    }

    /// The vaults of `account`. The app asks the user to approve the
    /// browser, if it has not yet.
    pub fn vaults(
        runner: &dyn Runner,
        account: &str,
        session: Option<&Arc<Secret>>,
    ) -> Result<Vec<Vault>, Problem> {
        #[derive(Deserialize)]
        struct Listed {
            id: String,
            #[serde(default)]
            name: String,
        }
        let account = checked(account)?;
        let answer = manager::run(
            runner,
            ID,
            Self::command(
                session,
                ["vault", "list", "--account", account, "--format", "json"],
            ),
            problem,
        )?;
        let listed: Vec<Listed> = manager::read(&answer, "op vault list")?;
        Ok(listed
            .into_iter()
            .filter(|vault| is_id(&vault.id))
            .map(|vault| Vault {
                id: vault.id,
                name: vault.name,
            })
            .collect())
    }

    /// `op item get` of `entry`, with `options`.
    fn get(&self, entry: &Entry, options: &[&str]) -> Result<zeroize::Zeroizing<Vec<u8>>, Problem> {
        let id = checked(&entry.id)?;
        let vault = checked(entry.vault.as_ref().map_or("", |vault| vault.id.as_str()))?;
        let account = checked(&self.account)?;
        let command = Self::command(
            self.session.as_ref(),
            ["item", "get", id, "--vault", vault, "--account", account],
        );
        let command = options
            .iter()
            .fold(command, |command, option| command.arg(*option));
        manager::run(self.runner.as_ref(), ID, command, problem)
    }
}

impl OnePassword {
    /// Creates an item of all `login` holds.
    fn save(&self, login: &WholeLogin, tags: &[String]) -> Result<Entry, Problem> {
        let account = checked(&self.account)?;
        let vault = checked(&self.vault)?;
        let title = login.shown_title();
        let urls: Vec<Value> = login
            .origins
            .iter()
            .enumerate()
            .map(|(place, origin)| {
                json!({ "label": "website", "primary": place == 0, "href": origin.as_str() })
            })
            .collect();
        let mut fields = vec![
            json!({
                "id": "username", "type": "STRING", "purpose": "USERNAME",
                "label": "username", "value": login.username,
            }),
            json!({
                "id": "password", "type": "CONCEALED", "purpose": "PASSWORD",
                "label": "password", "value": login.password.expose(),
            }),
        ];
        if !login.note.is_empty() {
            fields.push(json!({
                "id": "notesPlain", "type": "STRING", "purpose": "NOTES",
                "label": "notesPlain", "value": login.note.expose(),
            }));
        }
        if let Some(key) = &login.one_time {
            fields.push(json!({
                "type": "OTP", "label": "one-time password", "value": key.expose(),
            }));
        }
        let item = Whole(json!({
            "title": title,
            "category": "LOGIN",
            "tags": tags,
            "urls": urls,
            "fields": fields,
        }));
        let answer = manager::run(
            self.runner.as_ref(),
            ID,
            Self::command(
                self.session.as_ref(),
                [
                    "item",
                    "create",
                    "--account",
                    account,
                    "--vault",
                    vault,
                    "--format",
                    "json",
                    "-",
                ],
            )
            .input(manager::json(&item.0)?),
            problem,
        )?;
        let created: Item = manager::read(&answer, "op item create")?;
        if !is_id(&created.id) {
            return Err(Problem::Failed("op item create gave no id".into()));
        }
        Ok(Entry {
            manager: ID,
            id: created.id,
            vault: Some(created.vault.map_or_else(
                || Vault {
                    id: self.vault.clone(),
                    name: String::new(),
                },
                Into::into,
            )),
            title,
            username: login.username.clone(),
            origins: login.origins.clone(),
        })
    }
}

impl Manager for OnePassword {
    fn id(&self) -> ManagerId {
        ID
    }

    fn list(&self) -> Result<Vec<Entry>, Problem> {
        let account = checked(&self.account)?;
        let answer = manager::run(
            self.runner.as_ref(),
            ID,
            Self::command(
                self.session.as_ref(),
                [
                    "item",
                    "list",
                    "--categories",
                    "Login",
                    "--account",
                    account,
                    "--format",
                    "json",
                ],
            ),
            problem,
        )?;
        entries(&answer)
    }

    fn reveal(&self, entry: &Entry) -> Result<Revealed, Problem> {
        let answer = self.get(entry, &["--reveal", "--format", "json"])?;
        revealed(&answer)
    }

    fn one_time_code(&self, entry: &Entry) -> Result<Secret, Problem> {
        let answer = self.get(entry, &["--otp"])?;
        let code = String::from_utf8_lossy(&answer).trim().to_string();
        if code.is_empty() {
            return Err(Problem::Refused("This login has no one-time code.".into()));
        }
        Ok(Secret::new(code))
    }

    fn create(&self, login: &NewLogin) -> Result<Entry, Problem> {
        let whole = WholeLogin {
            username: login.username.clone(),
            password: login.password.clone(),
            origins: vec![login.origin.clone()],
            ..WholeLogin::default()
        };
        self.save(&whole, &login.tags)
    }

    fn take_in(&self, login: &WholeLogin) -> Result<Entry, Problem> {
        self.save(login, &[])
    }

    fn set_password(&self, entry: &Entry, password: &Secret) -> Result<(), Problem> {
        let answer = self.get(entry, &["--reveal", "--format", "json"])?;
        let mut item = Whole(manager::read(&answer, "op item get")?);
        // 1Password's templates do not hold passkeys: an item edited
        // through one loses its passkey.
        if has_passkey(&item.0) {
            return Err(Problem::Refused(
                "This login has a passkey. Update it in 1Password.".into(),
            ));
        }
        let field = item
            .0
            .get_mut("fields")
            .and_then(Value::as_array_mut)
            .and_then(|fields| {
                fields
                    .iter_mut()
                    .find(|field| field.get("purpose").and_then(Value::as_str) == Some("PASSWORD"))
            });
        let Some(field) = field.and_then(Value::as_object_mut) else {
            return Err(Problem::Refused(
                "This login has no password field. Update it in 1Password.".into(),
            ));
        };
        field.insert("value".into(), Value::String(password.expose().to_string()));
        let id = checked(&entry.id)?;
        let vault = checked(entry.vault.as_ref().map_or("", |vault| vault.id.as_str()))?;
        let account = checked(&self.account)?;
        manager::run(
            self.runner.as_ref(),
            ID,
            Self::command(
                self.session.as_ref(),
                [
                    "item",
                    "edit",
                    id,
                    "--vault",
                    vault,
                    "--account",
                    account,
                    "--format",
                    "json",
                ],
            )
            .input(manager::json(&item.0)?),
            problem,
        )?;
        Ok(())
    }

    fn link(&self, entry: &Entry) -> Option<String> {
        let vault = entry.vault.as_ref()?;
        let ids = [&self.account, &vault.id, &entry.id];
        ids.iter().all(|id| is_id(id)).then(|| {
            format!(
                "https://start.1password.com/open/i?a={}&v={}&i={}",
                self.account, vault.id, entry.id
            )
        })
    }
}

/// Whether `id` is of 1Password's form: letters and digits alone. Only
/// such an id goes among the tool's arguments.
pub fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
}

fn checked(id: &str) -> Result<&str, Problem> {
    if is_id(id) {
        Ok(id)
    } else {
        Err(Problem::Failed(
            "1Password gave an id this version does not pass on".into(),
        ))
    }
}

/// `address` as the tool takes it: a host name, without a scheme or a
/// path. `None` when it is not one.
fn sign_in_address(address: &str) -> Option<String> {
    let address = address.trim();
    let address = address
        .strip_prefix("https://")
        .or_else(|| address.strip_prefix("http://"))
        .unwrap_or(address);
    let address = address.trim_end_matches('/').to_lowercase();
    let host = !address.is_empty()
        && address.len() <= 253
        && address.contains('.')
        && !address.starts_with(['-', '.'])
        && address
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    host.then_some(address)
}

/// The question `op` stopped at, as it words it. Its words are not
/// documented: they are read by what each question has to name.
fn prompt(heard: &str) -> Option<Prompt> {
    let line = waiting_line(heard)?.to_lowercase();
    let names = |words: &[&str]| words.iter().any(|word| line.contains(word));
    Some(if names(&["secret key"]) {
        Prompt::SecretKey
    } else if names(&["code", "one-time", "otp", "authenticat"]) {
        Prompt::Code(Code::TwoStep)
    } else if names(&["password"]) {
        Prompt::Password
    } else if names(&["email"]) {
        Prompt::Email
    } else if names(&["address"]) {
        Prompt::Address
    } else {
        return None;
    })
}

/// What went wrong, as `op` said it. Its messages are not documented: what
/// is read here is what its versions say, and anything else is shown.
fn problem(said: &str) -> Problem {
    let lower = said.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|word| lower.contains(word));
    if says(&["secret key"]) && says(&["invalid", "incorrect", "malformed", "wrong"]) {
        Problem::Refused("Check your Secret Key and try again.".into())
    } else if says(&[
        "incorrect password",
        "invalid password",
        "wrong password",
        "password is incorrect",
    ]) {
        Problem::WrongPassword
    } else if says(&[
        "invalid code",
        "incorrect code",
        "code is invalid",
        "code is incorrect",
        "invalid one-time",
    ]) {
        Problem::WrongCode
    } else if says(&[
        "no accounts configured",
        "no account found",
        "account not found",
    ]) {
        Problem::NotSetUp
    } else if says(&[
        "lostconnectiontoapp",
        "connectionreset",
        "connection reset",
        "cannot connect to",
        "couldn't connect to",
        "is not running",
    ]) {
        Problem::AppClosed
    } else if says(&[
        "dismissed",
        "not currently signed in",
        "not signed in",
        "session expired",
        "authorization",
        "locked",
    ]) {
        Problem::Locked
    } else {
        Problem::Failed(without_stamp(&first_line(said)))
    }
}

/// `op`'s message without what it starts with: `[ERROR] 2026/12/18
/// 10:00:00 `.
fn without_stamp(line: &str) -> String {
    match line.strip_prefix("[ERROR]") {
        Some(rest) => rest
            .trim_start()
            .splitn(3, ' ')
            .nth(2)
            .unwrap_or(rest)
            .to_string(),
        None => line.to_string(),
    }
}

#[derive(Deserialize)]
struct Item {
    id: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    vault: Option<ItemVault>,
    /// What 1Password shows under the title: a login's user name.
    #[serde(default)]
    additional_information: Option<String>,
    #[serde(default)]
    urls: Option<Vec<Url>>,
}

#[derive(Deserialize)]
struct ItemVault {
    id: String,
    #[serde(default)]
    name: Option<String>,
}

impl From<ItemVault> for Vault {
    fn from(vault: ItemVault) -> Self {
        Vault {
            id: vault.id,
            name: vault.name.unwrap_or_default(),
        }
    }
}

#[derive(Deserialize)]
struct Url {
    #[serde(default)]
    href: Option<String>,
}

/// The logins `op item list` wrote: those with an address of the web.
fn entries(answer: &[u8]) -> Result<Vec<Entry>, Problem> {
    let items: Vec<Item> = manager::read(answer, "op item list")?;
    Ok(items
        .into_iter()
        .filter(|item| item.category.as_deref().is_none_or(|kind| kind == "LOGIN"))
        .filter(|item| is_id(&item.id))
        .filter(|item| item.vault.as_ref().is_some_and(|vault| is_id(&vault.id)))
        .filter_map(|item| {
            let origins: Vec<LoginOrigin> = item
                .urls
                .unwrap_or_default()
                .iter()
                .filter_map(|url| LoginOrigin::of(url.href.as_deref()?))
                .collect();
            (!origins.is_empty()).then(|| Entry {
                manager: ID,
                id: item.id,
                vault: item.vault.map(Into::into),
                title: item.title.unwrap_or_default(),
                username: item.additional_information.unwrap_or_default(),
                origins,
            })
        })
        .collect())
}

/// The name and password of the login `op item get --reveal` wrote.
fn revealed(answer: &[u8]) -> Result<Revealed, Problem> {
    #[derive(Deserialize)]
    struct Field {
        #[serde(default)]
        purpose: Option<String>,
        #[serde(default)]
        value: Option<Secret>,
    }
    #[derive(Deserialize)]
    struct Revealing {
        #[serde(default)]
        fields: Vec<Field>,
    }
    let item: Revealing = manager::read(answer, "op item get")?;
    let value = |purpose: &str| {
        item.fields
            .iter()
            .find(|field| field.purpose.as_deref() == Some(purpose))
            .and_then(|field| field.value.clone())
    };
    let Some(password) = value("PASSWORD").filter(|password| !password.is_empty()) else {
        return Err(Problem::Refused("This login has no password.".into()));
    };
    let username = value("USERNAME").map(|name| name.expose().to_string());
    Ok(Revealed {
        username: username.unwrap_or_default(),
        password,
    })
}

/// Whether the item holds a passkey anywhere: a field, or a part of it,
/// of that type or under that name.
fn has_passkey(item: &Value) -> bool {
    match item {
        Value::Object(fields) => fields.iter().any(|(name, value)| {
            name.eq_ignore_ascii_case("passkey")
                || name.eq_ignore_ascii_case("passkeys")
                || (name == "type"
                    && value
                        .as_str()
                        .is_some_and(|kind| kind.eq_ignore_ascii_case("passkey")))
                || has_passkey(value)
        }),
        Value::Array(values) => values.iter().any(has_passkey),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passwords::{
        manager::fake::{Fake, Step},
        sign_in::{Progress, Question},
    };

    const LIST: &str = r#"[
      {"id":"abcdefghijklmnopqrstuvwxyz","title":"Example","version":2,
       "vault":{"id":"v1private","name":"Private"},"category":"LOGIN",
       "last_edited_by":"X","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z",
       "additional_information":"ada@example.com",
       "urls":[{"label":"website","primary":true,"href":"https://example.com/login"}]},
      {"id":"bad id; rm","title":"Odd","category":"LOGIN","vault":{"id":"v1"},"urls":[{"href":"https://example.com"}]},
      {"id":"nourl","title":"Router","category":"LOGIN","vault":{"id":"v1"}},
      {"id":"zyx","title":"Card","category":"CREDIT_CARD","vault":{"id":"v1"}}
    ]"#;

    const ITEM: &str = r#"{"id":"abcdefghijklmnopqrstuvwxyz","title":"Example","category":"LOGIN",
      "vault":{"id":"v1private","name":"Private"},
      "fields":[
        {"id":"username","type":"STRING","purpose":"USERNAME","label":"username","value":"ada","reference":"op://Private/Example/username"},
        {"id":"password","type":"CONCEALED","purpose":"PASSWORD","label":"password","value":"old secret","reference":"op://Private/Example/password"},
        {"id":"notesPlain","type":"STRING","purpose":"NOTES","label":"notesPlain"}
      ],
      "urls":[{"primary":true,"href":"https://example.com/login"}]}"#;

    fn manager(fake: Fake) -> (OnePassword, Arc<Fake>) {
        let fake = Arc::new(fake);
        (
            OnePassword::new(fake.clone(), "ACCOUNT1", "v1private", None),
            fake,
        )
    }

    fn listed(manager: &OnePassword) -> Entry {
        manager.list().expect("listed").remove(0)
    }

    #[test]
    fn the_logins_are_listed_without_passwords_and_the_rest_left_out() {
        let (op, fake) = manager(Fake::default().answer(&["item", "list"], LIST));
        let entries = op.list().expect("listed");
        assert_eq!(entries.len(), 1);
        let entry = &entries[0];
        assert_eq!(entry.username, "ada@example.com");
        assert_eq!(entry.title, "Example");
        assert_eq!(
            entry.origins,
            [LoginOrigin::of("https://example.com").expect("origin")]
        );
        assert_eq!(
            entry.vault,
            Some(Vault {
                id: "v1private".into(),
                name: "Private".into()
            })
        );
        assert_eq!(
            fake.asked()[0].arguments,
            [
                "item",
                "list",
                "--categories",
                "Login",
                "--account",
                "ACCOUNT1",
                "--format",
                "json"
            ]
        );
    }

    #[test]
    fn a_login_is_revealed_from_its_fields() {
        let (op, fake) = manager(
            Fake::default()
                .answer(&["item", "list"], LIST)
                .answer(&["item", "get"], ITEM),
        );
        let entry = listed(&op);
        let revealed = op.reveal(&entry).expect("revealed");
        assert_eq!(
            (revealed.username.as_str(), revealed.password.expose()),
            ("ada", "old secret")
        );
        assert_eq!(
            fake.asked()[1].arguments,
            [
                "item",
                "get",
                "abcdefghijklmnopqrstuvwxyz",
                "--vault",
                "v1private",
                "--account",
                "ACCOUNT1",
                "--reveal",
                "--format",
                "json"
            ]
        );
    }

    #[test]
    fn a_new_login_goes_on_the_tool_s_input_and_never_among_its_arguments() {
        let (op, fake) = manager(Fake::default().answer(
            &["item", "create"],
            r#"{"id":"newitemid","title":"example.com","vault":{"id":"v1private","name":"Private"}}"#,
        ));
        let created = op
            .create(&NewLogin {
                origin: LoginOrigin::of("https://example.com/login").expect("origin"),
                username: "ada".into(),
                password: "s3cret pass".into(),
                tags: vec!["Navi".into()],
            })
            .expect("created");
        assert_eq!(created.id, "newitemid");
        assert_eq!(
            created.vault.map(|vault| vault.name),
            Some("Private".into())
        );
        let asked = &fake.asked()[0];
        assert!(!fake.all_arguments().contains("s3cret"));
        assert_eq!(asked.arguments.last().map(String::as_str), Some("-"));
        let input: Value =
            serde_json::from_str(asked.input.as_deref().expect("input")).expect("json");
        assert_eq!(input["category"], "LOGIN");
        assert_eq!(input["tags"][0], "Navi");
        assert_eq!(input["urls"][0]["href"], "https://example.com");
        assert_eq!(input["fields"][1]["purpose"], "PASSWORD");
        assert_eq!(input["fields"][1]["value"], "s3cret pass");
    }

    #[test]
    fn a_login_moved_takes_all_it_holds() {
        let (op, fake) = manager(Fake::default().answer(
            &["item", "create"],
            r#"{"id":"newitemid","title":"Work","vault":{"id":"v1private","name":"Private"}}"#,
        ));
        let moved = op
            .take_in(&WholeLogin {
                title: "Work".into(),
                username: "ada".into(),
                password: "s3cret pass".into(),
                origins: ["https://example.com", "https://example.net"]
                    .into_iter()
                    .filter_map(LoginOrigin::of)
                    .collect(),
                one_time: Some("JBSWY3DPEHPK3PXP".into()),
                note: "a note".into(),
            })
            .expect("moved");
        assert_eq!(moved.title, "Work");
        let said = fake.all_arguments();
        assert!(!said.contains("s3cret") && !said.contains("JBSWY"));
        let asked = &fake.asked()[0];
        let input: Value =
            serde_json::from_str(asked.input.as_deref().expect("input")).expect("json");
        assert_eq!(input["urls"][1]["href"], "https://example.net");
        assert_eq!(input["urls"][1]["primary"], false);
        assert_eq!(input["fields"][2]["purpose"], "NOTES");
        assert_eq!(input["fields"][3]["type"], "OTP");
        assert_eq!(input["fields"][3]["value"], "JBSWY3DPEHPK3PXP");
    }

    #[test]
    fn a_password_is_changed_in_the_item_sent_back_whole() {
        let (op, fake) = manager(
            Fake::default()
                .answer(&["item", "list"], LIST)
                .answer(&["item", "get"], ITEM)
                .answer(&["item", "edit"], "{}"),
        );
        let entry = listed(&op);
        op.set_password(&entry, &"new secret".into())
            .expect("changed");
        let asked = fake.asked();
        let edit = asked.last().expect("edit");
        assert_eq!(
            &edit.arguments[..3],
            ["item", "edit", "abcdefghijklmnopqrstuvwxyz"]
        );
        assert!(!fake.all_arguments().contains("new secret"));
        let input: Value =
            serde_json::from_str(edit.input.as_deref().expect("input")).expect("json");
        assert_eq!(input["fields"][1]["value"], "new secret");
        assert_eq!(input["fields"][0]["value"], "ada");
        assert_eq!(input["urls"][0]["href"], "https://example.com/login");
    }

    #[test]
    fn a_login_with_a_passkey_is_left_to_1password() {
        let with_passkey = ITEM.replace(r#""urls""#, r#""passkey":{"credential_id":"x"},"urls""#);
        let (op, fake) = manager(
            Fake::default()
                .answer(&["item", "list"], LIST)
                .answer(&["item", "get"], &with_passkey),
        );
        let entry = listed(&op);
        let refused = op.set_password(&entry, &"new".into());
        assert!(
            matches!(refused, Err(Problem::Refused(why)) if why.contains("Update it in 1Password"))
        );
        assert!(
            fake.asked()
                .iter()
                .all(|asked| asked.arguments[1] != "edit")
        );
        let typed = serde_json::json!({"fields":[{"type":"PASSKEY"}]});
        assert!(has_passkey(&typed));
        assert!(!has_passkey(&serde_json::from_str(ITEM).expect("json")));
    }

    #[test]
    fn an_id_of_another_form_never_reaches_the_tool() {
        let (op, fake) = manager(Fake::default());
        let mut entry = Entry {
            manager: ID,
            id: "--vault=x".into(),
            vault: Some(Vault {
                id: "v1".into(),
                name: String::new(),
            }),
            title: String::new(),
            username: String::new(),
            origins: Vec::new(),
        };
        assert!(op.reveal(&entry).is_err());
        entry.id = "fine".into();
        entry.vault = None;
        assert!(op.one_time_code(&entry).is_err());
        assert!(fake.asked().is_empty());
        assert_eq!(op.link(&entry), None);
    }

    #[test]
    fn what_op_says_is_read_as_where_it_stands() {
        assert_eq!(
            problem(
                "[ERROR] 2026/12/18 10:00:00 No accounts configured for use with 1Password CLI."
            ),
            Problem::NotSetUp
        );
        assert_eq!(
            problem("[ERROR] 2026/12/18 10:00:00 error initializing client: LostConnectionToApp"),
            Problem::AppClosed
        );
        assert_eq!(
            problem("[ERROR] 2026/12/18 10:00:00 authorization prompt dismissed, please try again"),
            Problem::Locked
        );
        assert_eq!(
            problem("[ERROR] 2026/12/18 10:00:00 \"zz\" isn't an item."),
            Problem::Failed("\"zz\" isn't an item.".into())
        );
    }

    #[test]
    fn accounts_and_vaults_are_listed_to_choose_from() {
        let fake = Fake::default()
            .answer(
                &["account", "list"],
                r#"[{"url":"my.1password.com","email":"ada@example.com","user_uuid":"USER1","account_uuid":"ACCOUNT1"}]"#,
            )
            .answer(
                &["vault", "list"],
                r#"[{"id":"v1private","name":"Private","content_version":3},{"id":"v2","name":"Shared"}]"#,
            );
        let accounts = OnePassword::accounts(&fake).expect("accounts");
        assert_eq!(
            accounts,
            [Account {
                id: "ACCOUNT1".into(),
                email: "ada@example.com".into(),
                address: "my.1password.com".into()
            }]
        );
        let vaults = OnePassword::vaults(&fake, "ACCOUNT1", None).expect("vaults");
        assert_eq!(vaults.len(), 2);
        assert_eq!(fake.asked()[1].arguments[3], "ACCOUNT1");
        assert!(OnePassword::vaults(&fake, "a b", None).is_err());
    }

    #[test]
    fn an_entry_opens_in_1password() {
        let (op, _) = manager(Fake::default().answer(&["item", "list"], LIST));
        let entry = listed(&op);
        assert_eq!(
            op.link(&entry).as_deref(),
            Some(
                "https://start.1password.com/open/i?a=ACCOUNT1&v=v1private&i=abcdefghijklmnopqrstuvwxyz"
            )
        );
    }

    #[test]
    fn an_account_is_added_with_what_the_user_typed_on_the_input() {
        let fake = Fake::default().talk(
            &["account", "add"],
            &[
                Step::Say("Enter your Secret Key: "),
                Step::Read,
                Step::Say("Enter the password for ada@example.com at my.1password.com: "),
                Step::Read,
                Step::Say("Enter your six-digit authentication code: "),
                Step::Read,
                Step::End {
                    success: true,
                    stdout: "TOKEN\n",
                    stderr: "",
                },
            ],
        );
        let progress = OnePassword::add_account(
            &fake,
            " https://My.1Password.com/ ",
            "ada@example.com",
            "A3-SECRET".into(),
            "pass word".into(),
        )
        .and_then(SignIn::go_on);
        let Ok(Progress::Asks(sign_in, Question::Code(Code::TwoStep))) = progress else {
            panic!("the code is asked: {progress:?}");
        };
        let Ok(Progress::Done(Some(session))) = sign_in.answer("123456".into()) else {
            panic!("signed in");
        };
        assert_eq!(session.expose(), "TOKEN");
        assert_eq!(
            fake.asked()[0].arguments,
            [
                "account",
                "add",
                "--address",
                "my.1password.com",
                "--email",
                "ada@example.com",
                "--signin",
                "--raw"
            ]
        );
        assert_eq!(fake.answers(), ["A3-SECRET", "pass word", "123456"]);
        assert!(!fake.all_arguments().contains("A3-SECRET"));
        assert!(
            OnePassword::add_account(
                &fake,
                "my.1password.com/--x y",
                "a@b.c",
                "k".into(),
                "p".into()
            )
            .is_err()
        );
    }

    #[test]
    fn signing_in_through_the_app_gives_no_session_and_otherwise_one_kept_for_each_run() {
        let fake = Fake::default().talk(
            &["signin"],
            &[Step::End {
                success: true,
                stdout: "",
                stderr: "",
            }],
        );
        assert!(matches!(
            OnePassword::sign_in(&fake, "ACCOUNT1").and_then(SignIn::go_on),
            Ok(Progress::Done(None))
        ));
        assert_eq!(
            fake.asked()[0].arguments,
            ["signin", "--account", "ACCOUNT1", "--raw"]
        );
        let fake = Arc::new(Fake::default().answer(&["item", "list"], LIST));
        let session = Some(Arc::new(Secret::new("TOKEN")));
        let op = OnePassword::new(fake.clone(), "ACCOUNT1", "v1private", session);
        op.list().expect("listed");
        assert_eq!(
            fake.asked()[0].environment,
            [("OP_SESSION".to_string(), "TOKEN".to_string())]
        );
    }

    #[test]
    fn a_tool_that_is_not_installed_says_so() {
        let (op, _) = manager(Fake::missing());
        assert_eq!(op.list(), Err(Problem::NotInstalled));
    }
}
