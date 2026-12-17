//! What the command-line tools of password managers answer, read.
//!
//! The browser can use the logins of a password manager the user already
//! has, through the tool the manager publishes for the command line:
//! Bitwarden's `bw` and 1Password's `op`. The user signs in and unlocks it
//! themselves; the browser never sees their master password. It runs the
//! tool with arguments of its own, never with anything a page says, and
//! reads the JSON the tool writes, as its documentation describes it. This
//! module reads that JSON; running the tools is the application's.

use super::{LoginOrigin, Secret, origin::Match};
use anyhow::{Context as _, Result, bail};
use serde::Deserialize;
use std::fmt;

/// A login a password manager holds, as its tool lists it.
#[derive(Clone, PartialEq, Eq)]
pub struct ManagedLogin {
    /// The manager's own name for it, to ask for its password by.
    pub id: String,
    /// What the user called it in the manager.
    pub title: String,
    /// The origins of the addresses it is kept for.
    pub origins: Vec<LoginOrigin>,
    pub username: String,
    /// Its password, when the tool lists it with the login. 1Password's
    /// does not: it is asked for when the login is filled.
    pub password: Option<Secret>,
}

impl fmt::Debug for ManagedLogin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ManagedLogin")
            .field("id", &self.id)
            .field("origins", &self.origins)
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

impl ManagedLogin {
    /// How the login stands to a page at `page`: the best of its addresses.
    pub fn matching(&self, page: &LoginOrigin) -> Match {
        let matches: Vec<Match> = self
            .origins
            .iter()
            .map(|origin| origin.matching(page))
            .collect();
        if matches.contains(&Match::Exact) {
            Match::Exact
        } else if matches.contains(&Match::SameSite) {
            Match::SameSite
        } else {
            Match::None
        }
    }
}

/// Bitwarden's `bw`.
pub mod bitwarden {
    use super::*;

    /// Where the user's vault stands, as `bw status` says.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Status {
        /// No one is signed in: the user runs `bw login`.
        SignedOut,
        /// Signed in, and locked: the user runs `bw unlock`, and gives the
        /// browser the session it prints.
        Locked,
        Unlocked,
    }

    #[derive(Deserialize)]
    struct StatusAnswer {
        status: String,
    }

    /// Reads what `bw status` writes.
    pub fn status(answer: &[u8]) -> Result<Status> {
        let answer: StatusAnswer =
            serde_json::from_slice(answer).context("bw status did not answer as documented")?;
        Ok(match answer.status.as_str() {
            "unauthenticated" => Status::SignedOut,
            "locked" => Status::Locked,
            "unlocked" => Status::Unlocked,
            other => bail!("bw says its vault is {other}, which this version does not know"),
        })
    }

    /// What Bitwarden calls a login, among the kinds of items it holds.
    const LOGIN: u8 = 1;

    #[derive(Deserialize)]
    struct Item {
        id: String,
        #[serde(rename = "type")]
        kind: u8,
        #[serde(default)]
        name: Option<String>,
        /// The user asked to give their master password again before this
        /// login is used: the browser cannot, so it does not use it.
        #[serde(default)]
        reprompt: u8,
        #[serde(default)]
        login: Option<Login>,
    }

    #[derive(Deserialize)]
    struct Login {
        #[serde(default)]
        uris: Option<Vec<Uri>>,
        #[serde(default)]
        username: Option<String>,
        #[serde(default)]
        password: Option<String>,
    }

    #[derive(Deserialize)]
    struct Uri {
        #[serde(default)]
        uri: Option<String>,
    }

    /// Reads what `bw list items` writes: the logins with an address of the
    /// web and a password, those that ask for the master password again
    /// left out.
    pub fn items(answer: &[u8]) -> Result<Vec<ManagedLogin>> {
        let items: Vec<Item> =
            serde_json::from_slice(answer).context("bw list items did not answer as documented")?;
        Ok(items
            .into_iter()
            .filter(|item| item.kind == LOGIN && item.reprompt == 0)
            .filter_map(|item| {
                let login = item.login?;
                let password = login.password.filter(|password| !password.is_empty())?;
                let origins: Vec<LoginOrigin> = login
                    .uris
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|uri| LoginOrigin::of(uri.uri.as_deref()?))
                    .collect();
                (!origins.is_empty()).then(|| ManagedLogin {
                    id: item.id,
                    title: item.name.unwrap_or_default(),
                    origins,
                    username: login.username.unwrap_or_default(),
                    password: Some(Secret::new(password)),
                })
            })
            .collect())
    }
}

/// 1Password's `op`.
pub mod one_password {
    use super::*;

    #[derive(Deserialize)]
    struct Item {
        id: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        category: Option<String>,
        /// What 1Password shows under the title: a login's user name.
        #[serde(default)]
        additional_information: Option<String>,
        #[serde(default)]
        urls: Option<Vec<Url>>,
        #[serde(default)]
        fields: Option<Vec<Field>>,
    }

    #[derive(Deserialize)]
    struct Url {
        #[serde(default)]
        href: Option<String>,
    }

    #[derive(Deserialize)]
    struct Field {
        #[serde(default)]
        purpose: Option<String>,
        #[serde(default)]
        value: Option<String>,
    }

    /// Whether `id` is one of 1Password's: letters and digits alone. Only
    /// such a name is given back to the tool.
    pub fn is_id(id: &str) -> bool {
        !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())
    }

    /// Reads what `op item list --categories Login --format json` writes:
    /// the logins with an address of the web, without their passwords,
    /// which it does not list.
    pub fn items(answer: &[u8]) -> Result<Vec<ManagedLogin>> {
        let items: Vec<Item> =
            serde_json::from_slice(answer).context("op item list did not answer as documented")?;
        Ok(items
            .into_iter()
            .filter(|item| item.category.as_deref().is_none_or(|kind| kind == "LOGIN"))
            .filter(|item| is_id(&item.id))
            .filter_map(|item| {
                let origins: Vec<LoginOrigin> = item
                    .urls
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|url| LoginOrigin::of(url.href.as_deref()?))
                    .collect();
                (!origins.is_empty()).then(|| ManagedLogin {
                    id: item.id,
                    title: item.title.unwrap_or_default(),
                    origins,
                    username: item.additional_information.unwrap_or_default(),
                    password: None,
                })
            })
            .collect())
    }

    /// Reads what `op item get <id> --reveal --format json` writes: the
    /// login's user name and its password.
    pub fn secret(answer: &[u8]) -> Result<(String, Secret)> {
        let item: Item =
            serde_json::from_slice(answer).context("op item get did not answer as documented")?;
        let fields = item.fields.unwrap_or_default();
        let value = |purpose: &str| {
            fields
                .iter()
                .find(|field| field.purpose.as_deref() == Some(purpose))
                .and_then(|field| field.value.clone())
        };
        let Some(password) = value("PASSWORD").filter(|password| !password.is_empty()) else {
            bail!("the login has no password in 1Password");
        };
        Ok((value("USERNAME").unwrap_or_default(), Secret::new(password)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str) -> LoginOrigin {
        LoginOrigin::of(address).expect("an origin")
    }

    #[test]
    fn bitwarden_s_status_is_read() -> Result<()> {
        let answer = br#"{"serverUrl":null,"lastSync":"2026-12-01T10:00:00.000Z","userEmail":"user@example.com","userId":"00000000-0000-0000-0000-000000000000","status":"locked"}"#;
        assert_eq!(bitwarden::status(answer)?, bitwarden::Status::Locked);
        assert_eq!(
            bitwarden::status(br#"{"status":"unauthenticated"}"#)?,
            bitwarden::Status::SignedOut
        );
        assert!(bitwarden::status(br#"{"status":"sleeping"}"#).is_err());
        assert!(bitwarden::status(b"You are not logged in.").is_err());
        Ok(())
    }

    #[test]
    fn bitwarden_s_logins_are_read_and_the_rest_left_out() -> Result<()> {
        let answer = br#"[
          {"object":"item","id":"0a1b","organizationId":null,"folderId":null,"type":1,"reprompt":0,
           "name":"Example","notes":null,"favorite":false,
           "login":{"fido2Credentials":[],"uris":[{"match":null,"uri":"https://accounts.example.com/login"},{"match":3,"uri":"androidapp://com.example"}],
                    "username":"ada","password":"pw1","totp":null,"passwordRevisionDate":null},
           "collectionIds":[],"revisionDate":"2026-01-01T00:00:00.000Z"},
          {"object":"item","id":"2c3d","type":1,"reprompt":1,"name":"Bank",
           "login":{"uris":[{"uri":"https://bank.example"}],"username":"ada","password":"pw2"}},
          {"object":"item","id":"4e5f","type":2,"name":"A note","secureNote":{"type":0}},
          {"object":"item","id":"6a7b","type":1,"reprompt":0,"name":"No address",
           "login":{"uris":[],"username":"bob","password":"pw3"}},
          {"object":"item","id":"8c9d","type":1,"reprompt":0,"name":"Bare",
           "login":{"uris":[{"uri":"example.org"}],"username":null,"password":"pw4"}}
        ]"#;
        let logins = bitwarden::items(answer)?;
        assert_eq!(logins.len(), 2);
        assert_eq!(logins[0].id, "0a1b");
        assert_eq!(logins[0].origins, [page("https://accounts.example.com")]);
        assert_eq!(logins[0].username, "ada");
        assert_eq!(logins[0].password.as_ref().map(Secret::expose), Some("pw1"));
        assert_eq!(logins[1].origins, [page("https://example.org")]);
        assert_eq!(logins[1].username, "");
        assert_eq!(
            logins[0].matching(&page("https://www.example.com")),
            Match::SameSite
        );
        assert_eq!(
            logins[0].matching(&page("https://accounts.example.com/x")),
            Match::Exact
        );
        assert!(!format!("{:?}", logins[0]).contains("pw1"));
        Ok(())
    }

    #[test]
    fn one_password_s_logins_are_read_without_their_passwords() -> Result<()> {
        let answer = br#"[
          {"id":"abcdefghijklmnopqrstuvwxyz","title":"Example","version":2,
           "vault":{"id":"v1","name":"Private"},"category":"LOGIN",
           "last_edited_by":"X","created_at":"2026-01-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z",
           "additional_information":"ada@example.com",
           "urls":[{"label":"website","primary":true,"href":"https://example.com/login"}]},
          {"id":"bad id; rm","title":"Odd","category":"LOGIN","urls":[{"href":"https://example.com"}]},
          {"id":"zyx","title":"Card","category":"CREDIT_CARD"}
        ]"#;
        let logins = one_password::items(answer)?;
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].username, "ada@example.com");
        assert_eq!(logins[0].origins, [page("https://example.com")]);
        assert!(logins[0].password.is_none());
        Ok(())
    }

    #[test]
    fn one_password_s_secret_is_read_from_the_item_s_fields() -> Result<()> {
        let answer = br#"{"id":"abcdefghijklmnopqrstuvwxyz","title":"Example","category":"LOGIN",
          "fields":[
            {"id":"username","type":"STRING","purpose":"USERNAME","label":"username","value":"ada","reference":"op://Private/Example/username"},
            {"id":"password","type":"CONCEALED","purpose":"PASSWORD","label":"password","value":"pw","entropy":20.1,"reference":"op://Private/Example/password"},
            {"id":"notesPlain","type":"STRING","purpose":"NOTES","label":"notesPlain","reference":"op://Private/Example/notesPlain"}
          ]}"#;
        let (username, password) = one_password::secret(answer)?;
        assert_eq!((username.as_str(), password.expose()), ("ada", "pw"));
        assert!(one_password::secret(br#"{"id":"a","fields":[]}"#).is_err());
        Ok(())
    }

    #[test]
    fn only_names_of_letters_and_digits_go_back_to_the_tool() {
        assert!(one_password::is_id("abcdefghijklmnopqrstuvwxyz"));
        assert!(!one_password::is_id("--vault=x"));
        assert!(!one_password::is_id(""));
    }
}
