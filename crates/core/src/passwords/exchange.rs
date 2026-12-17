//! Logins in the files other browsers and password managers export and
//! import: a table of comma-separated values, one login a row, under a row
//! that names the columns.
//!
//! Each of them names its columns its own way. What is read here:
//!
//! | From | Address | Name | Password |
//! | --- | --- | --- | --- |
//! | Chrome, Edge, Brave, Helium, Opera, Vivaldi | `url` | `username` | `password` |
//! | Firefox | `url` | `username` | `password` |
//! | Safari | `URL` | `Username` | `Password` |
//! | Bitwarden | `login_uri` | `login_username` | `login_password` |
//! | 1Password | `url` or `website` | `username` | `password` |
//! | Proton Pass | `url` | `username`, or `email` without one | `password` |
//!
//! A row of another kind than a login (a note, a card, an alias), as
//! Bitwarden and Proton Pass say in their `type` column, is passed over, and
//! so is one without an address of the web or without a password. What is
//! written is what Chrome writes, which all of the others import.

use super::{LoginOrigin, SavedLogin, Secret};
use anyhow::{Result, bail};
use std::fmt;
use zeroize::Zeroizing;

/// The browser or manager a file is most likely from, by its columns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flavour {
    /// Chrome, and the browsers made from Chromium.
    Chrome,
    Firefox,
    Safari,
    Bitwarden,
    OnePassword,
    ProtonPass,
    /// Columns of the usual names, in no order known.
    #[default]
    Other,
}

impl fmt::Display for Flavour {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Flavour::Chrome => "Chrome",
            Flavour::Firefox => "Firefox",
            Flavour::Safari => "Safari",
            Flavour::Bitwarden => "Bitwarden",
            Flavour::OnePassword => "1Password",
            Flavour::ProtonPass => "Proton Pass",
            Flavour::Other => "another password manager",
        })
    }
}

/// A login read from a file.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub origin: LoginOrigin,
    pub username: String,
    pub password: Secret,
}

/// What a file holds.
#[derive(Debug, Default)]
pub struct Rows {
    pub flavour: Flavour,
    pub logins: Vec<Row>,
    /// The rows passed over: not logins, or logins without an address of
    /// the web or without a password.
    pub refused: usize,
}

/// What importing a file did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub flavour: Flavour,
    /// The logins added.
    pub added: usize,
    /// Those saved already, as they are.
    pub already_saved: usize,
    /// Those saved already under the same name on the same site, with
    /// another password: the one saved is kept.
    pub differing: usize,
    /// The rows that were not logins to keep.
    pub refused: usize,
}

impl Imported {
    /// What the import did, in a sentence or two.
    pub fn says(&self) -> String {
        let logins = |count: usize| match count {
            1 => "1 login".to_string(),
            count => format!("{count} logins"),
        };
        let mut said = format!("{} added from {}.", logins(self.added), self.flavour);
        if self.added == 0 {
            said = format!("Nothing was added from {}.", self.flavour);
        }
        if self.already_saved > 0 {
            said.push_str(&format!(" {} saved already.", logins(self.already_saved)));
        }
        if self.differing > 0 {
            said.push_str(&format!(
                " {} saved already with another password: the saved one is kept.",
                logins(self.differing)
            ));
        }
        if self.refused > 0 {
            let rows = match self.refused {
                1 => "1 row".to_string(),
                count => format!("{count} rows"),
            };
            said.push_str(&format!(
                " {rows} without a web address or a password left out."
            ));
        }
        said
    }
}

/// The columns a file is read by, where it has them.
struct Columns {
    url: usize,
    username: Option<usize>,
    email: Option<usize>,
    password: usize,
    kind: Option<usize>,
}

/// Reads the logins of an exported file.
pub fn read(text: &str) -> Result<Rows> {
    // A file saved by some programs starts with the mark of its encoding.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .has_headers(true)
        .from_reader(text.as_bytes());
    let headers: Vec<String> = reader
        .headers()?
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let find = |names: &[&str]| {
        headers
            .iter()
            .position(|name| names.contains(&name.as_str()))
    };
    let (Some(url), Some(password)) = (
        find(&[
            "url",
            "login_uri",
            "website",
            "web site",
            "uri",
            "login url",
        ]),
        find(&["password", "login_password"]),
    ) else {
        bail!("this file has no columns of addresses and passwords: it is not a list of logins");
    };
    let columns = Columns {
        url,
        username: find(&[
            "username",
            "login_username",
            "user name",
            "login name",
            "login",
        ]),
        email: find(&["email", "e-mail"]),
        password,
        kind: find(&["type"]),
    };
    let flavour = flavour_of(&headers);
    let mut rows = Rows {
        flavour,
        ..Rows::default()
    };
    for record in reader.records() {
        let record = record?;
        let cell = |at: Option<usize>| at.and_then(|at| record.get(at)).unwrap_or("").trim();
        // Bitwarden and Proton Pass say what kind of entry a row is.
        let kind = cell(columns.kind).to_lowercase();
        if !kind.is_empty() && kind != "login" && kind != "1" {
            rows.refused += 1;
            continue;
        }
        let password = record.get(columns.password).unwrap_or("");
        // Several addresses of one entry are written on one line by some.
        let origin = cell(Some(columns.url))
            .split([',', '\n'])
            .find_map(LoginOrigin::of);
        let (Some(origin), false) = (origin, password.is_empty()) else {
            rows.refused += 1;
            continue;
        };
        let username = match cell(columns.username) {
            "" => cell(columns.email),
            username => username,
        };
        rows.logins.push(Row {
            origin,
            username: username.to_string(),
            password: Secret::new(password),
        });
    }
    Ok(rows)
}

/// Which browser or manager wrote a file with these columns, in small
/// letters.
fn flavour_of(headers: &[String]) -> Flavour {
    let has = |name: &str| headers.iter().any(|header| header == name);
    if has("login_uri") && has("login_password") {
        Flavour::Bitwarden
    } else if has("httprealm") || has("formactionorigin") {
        Flavour::Firefox
    } else if has("vault") && has("email") && has("createtime") {
        Flavour::ProtonPass
    } else if has("otpauth") && (has("archived") || has("tags")) {
        Flavour::OnePassword
    } else if has("otpauth") && has("title") {
        Flavour::Safari
    } else if has("name") && has("url") && has("username") && has("password") {
        Flavour::Chrome
    } else {
        Flavour::Other
    }
}

/// The logins as Chrome exports them: `name,url,username,password,note`,
/// the name being the login's site. Every manager named above imports it.
/// The text holds the passwords as they are: it is wiped from memory when
/// dropped, and the file it is written to is not encrypted.
pub fn write(logins: &[&SavedLogin]) -> Result<Zeroizing<String>> {
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(Vec::new());
    writer.write_record(["name", "url", "username", "password", "note"])?;
    for login in logins {
        writer.write_record([
            login.origin.site().as_str(),
            &format!("{}/", login.origin),
            &login.username,
            login.password.expose(),
            "",
        ])?;
    }
    let bytes = writer
        .into_inner()
        .map_err(|error| anyhow::anyhow!("the export could not be written: {error}"))?;
    // The bytes become the text without a copy left behind.
    Ok(Zeroizing::new(String::from_utf8(bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::passwords::{LoginId, PasswordStore};

    fn logins(rows: &Rows) -> Vec<(String, String, String)> {
        rows.logins
            .iter()
            .map(|row| {
                (
                    row.origin.to_string(),
                    row.username.clone(),
                    row.password.expose().to_string(),
                )
            })
            .collect()
    }

    fn one(origin: &str, username: &str, password: &str) -> (String, String, String) {
        (origin.into(), username.into(), password.into())
    }

    #[test]
    fn chrome_s_file_is_read() -> Result<()> {
        let rows = read(
            "name,url,username,password,note\n\
             example.com,https://example.com/login,ada,\"pa,ss\"\"word\",\n\
             app,android://abc@com.example/,bob,x,\n",
        )?;
        assert_eq!(rows.flavour, Flavour::Chrome);
        assert_eq!(
            logins(&rows),
            [one("https://example.com", "ada", "pa,ss\"word")]
        );
        assert_eq!(rows.refused, 1);
        Ok(())
    }

    #[test]
    fn firefox_s_file_is_read() -> Result<()> {
        let rows = read(
            "\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\r\n\
             \"https://accounts.example.org\",\"ada@example.org\",\"s3cret\",,\"https://accounts.example.org\",\"{a}\",\"1\",\"2\",\"3\"\r\n",
        )?;
        assert_eq!(rows.flavour, Flavour::Firefox);
        assert_eq!(
            logins(&rows),
            [one(
                "https://accounts.example.org",
                "ada@example.org",
                "s3cret"
            )]
        );
        Ok(())
    }

    #[test]
    fn bitwarden_s_file_is_read_and_its_notes_passed_over() -> Result<()> {
        let rows = read(
            "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
             ,1,login,Example,,,0,https://example.com,ada,pw1,\n\
             Work,,note,A note,text,,0,,,,\n\
             ,,login,Many,,,0,\"https://a.example.net,https://b.example.net\",bob,pw2,\n",
        )?;
        assert_eq!(rows.flavour, Flavour::Bitwarden);
        assert_eq!(
            logins(&rows),
            [
                one("https://example.com", "ada", "pw1"),
                one("https://a.example.net", "bob", "pw2")
            ]
        );
        assert_eq!(rows.refused, 1);
        Ok(())
    }

    #[test]
    fn one_password_s_file_is_read() -> Result<()> {
        let rows = read(
            "Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\n\
             Example,https://example.com/,ada,pw,,false,false,,\n",
        )?;
        assert_eq!(rows.flavour, Flavour::OnePassword);
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        Ok(())
    }

    #[test]
    fn proton_pass_s_file_is_read_with_the_email_for_a_missing_name() -> Result<()> {
        let rows = read(
            "type,name,url,email,username,password,note,totp,createTime,modifyTime,vault\n\
             login,Example,https://example.com,ada@example.com,,pw,,,1,2,Personal\n\
             alias,Alias,,alias@pm.me,,,,,1,2,Personal\n",
        )?;
        assert_eq!(rows.flavour, Flavour::ProtonPass);
        assert_eq!(
            logins(&rows),
            [one("https://example.com", "ada@example.com", "pw")]
        );
        assert_eq!(rows.refused, 1);
        Ok(())
    }

    #[test]
    fn safari_s_file_is_read() -> Result<()> {
        let rows = read(
            "Title,URL,Username,Password,Notes,OTPAuth\n\
             example.com (ada),https://example.com/,ada,pw,,\n",
        )?;
        assert_eq!(rows.flavour, Flavour::Safari);
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        Ok(())
    }

    #[test]
    fn a_file_without_addresses_or_passwords_is_refused() {
        assert!(read("title,notes\nA,B\n").is_err());
        assert!(read("").is_err());
    }

    #[test]
    fn a_file_with_the_mark_of_its_encoding_is_read() -> Result<()> {
        let rows = read("\u{feff}url,username,password\nhttps://example.com,ada,pw\n")?;
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        Ok(())
    }

    #[test]
    fn what_is_exported_is_chrome_s_file_and_reads_back() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        let site = LoginOrigin::of("https://www.example.com").expect("origin");
        store.save(&site, "ada", Secret::new("a, \"quoted\" one"), 1)?;
        let exported = store.export()?;
        assert!(exported.starts_with("name,url,username,password,note\r\n"));
        assert!(exported.contains("example.com,https://www.example.com/,ada,"));
        let rows = read(&exported)?;
        assert_eq!(rows.flavour, Flavour::Chrome);
        assert_eq!(
            logins(&rows),
            [one("https://www.example.com", "ada", "a, \"quoted\" one")]
        );
        Ok(())
    }

    #[test]
    fn importing_adds_what_is_new_and_keeps_what_is_saved() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        let site = LoginOrigin::of("https://example.com").expect("origin");
        store.save(&site, "ada", "kept".into(), 1)?;
        store.save(&site, "bob", "same".into(), 1)?;
        let imported = store.import(
            "name,url,username,password,note\n\
             a,https://example.com,ada,other,\n\
             b,https://example.com,bob,same,\n\
             c,https://example.com,eve,new,\n\
             d,,nobody,pw,\n",
            5,
        )?;
        assert_eq!(
            imported,
            Imported {
                flavour: Flavour::Chrome,
                added: 1,
                already_saved: 1,
                differing: 1,
                refused: 1,
            }
        );
        assert_eq!(store.len(), 3);
        let found = store.find(&site);
        let ada = found.exact.iter().find(|login| login.username == "ada");
        assert_eq!(ada.map(|login| login.password.expose()), Some("kept"));
        assert!(found.exact.iter().all(|login| login.id != LoginId(99)));
        assert!(imported.says().starts_with("1 login added from Chrome."));
        Ok(())
    }
}
