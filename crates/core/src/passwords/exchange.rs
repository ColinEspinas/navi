//! Logins in the files other browsers and password managers export: a table
//! of comma-separated values, one login a row, under a row that names the
//! columns.
//!
//! Each of them names its columns its own way. What is read here:
//!
//! | From | Address | Name | Password |
//! | --- | --- | --- | --- |
//! | Chrome, Edge, Arc, Brave, Helium, Opera, Vivaldi | `url` | `username` | `password` |
//! | Firefox | `url` | `username` | `password` |
//! | Safari | `URL` | `Username` | `Password` |
//! | Bitwarden | `login_uri` | `login_username` | `login_password` |
//! | 1Password | `url` or `website` | `username` | `password` |
//! | Proton Pass | `url` | `username`, or `email` without one | `password` |
//! | LastPass | `url` | `username` | `password` |
//! | Dashlane | `url` | `username`, or the next ones without one | `password` |
//! | Keeper | the fifth | the third | the fourth |
//! | Navi | `url` | `username` | `password` |
//!
//! Keeper writes no row of names: its columns are known by their place
//! (folder, title, login, password, address, notes, shared folder, then a
//! name and a value for each field of the user's own).
//!
//! The key of a login's one-time codes is read too, where the file has it:
//! `login_totp` (Bitwarden), `otpauth` (1Password, Safari), `totp` (Proton
//! Pass, LastPass, Navi), `otpUrl` or `otpSecret` (Dashlane), the field
//! `TFC:Keeper` (Keeper). One that is not a key of codes Navi can make is left out,
//! and the login kept without it. [`write`] writes the logins kept on this
//! device in the columns of Chrome's file, with `totp` after them.
//!
//! A row of another kind than a login (a note, a card, an alias), as
//! Bitwarden and Proton Pass say in their `type` column, is passed over, and
//! so is one without an address of the web or without a password.

use super::{LoginOrigin, Secret};
use anyhow::{Result, bail};
use std::fmt;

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
    LastPass,
    Dashlane,
    Keeper,
    /// What [`write`] writes.
    Navi,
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
            Flavour::LastPass => "LastPass",
            Flavour::Dashlane => "Dashlane",
            Flavour::Keeper => "Keeper",
            Flavour::Navi => "Navi",
            Flavour::Other => "another password manager",
        })
    }
}

/// A login read from a file.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    /// What it is called in the file: empty when that is only its site.
    pub title: String,
    /// Its addresses: one at least.
    pub origins: Vec<LoginOrigin>,
    pub username: String,
    pub password: Secret,
    pub note: Secret,
    /// The key of its one-time codes, as the file wrote it.
    pub one_time: Option<Secret>,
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
        self.says_from(&self.flavour.to_string())
    }

    /// The same, for a file the user said is from `source`: Edge's and
    /// Arc's are Chrome's to the letter.
    pub fn says_from(&self, source: &str) -> String {
        let logins = |count: usize| match count {
            1 => "1 login".to_string(),
            count => format!("{count} logins"),
        };
        let mut said = format!("Imported {} from {}.", logins(self.added), source);
        if self.added == 0 {
            said = format!("No new logins from {source}.");
        }
        if self.already_saved > 0 {
            said.push_str(&format!(" {} already saved.", logins(self.already_saved)));
        }
        if self.differing > 0 {
            said.push_str(&format!(
                " {} already saved with a different password, left unchanged.",
                logins(self.differing)
            ));
        }
        if self.refused > 0 {
            let rows = match self.refused {
                1 => "1 row".to_string(),
                count => format!("{count} rows"),
            };
            said.push_str(&format!(
                " Skipped {rows} without a web address or password."
            ));
        }
        said
    }
}

/// The columns a file is read by, where it has them.
struct Columns {
    url: usize,
    /// The first of these with something in it is the name.
    names: Vec<usize>,
    password: usize,
    kind: Option<usize>,
    title: Option<usize>,
    note: Option<usize>,
    one_time: Option<usize>,
    /// Where the fields of the user's own start, a name then its value
    /// each: Keeper keeps the key of codes in one.
    own_fields: Option<usize>,
}

/// The place of Keeper's columns.
const KEEPER: Columns = Columns {
    url: 4,
    names: Vec::new(),
    password: 3,
    kind: None,
    title: Some(1),
    note: Some(5),
    one_time: None,
    own_fields: Some(7),
};
const KEEPER_LOGIN: usize = 2;

/// Reads the logins of an exported file.
pub fn read(text: &str) -> Result<Rows> {
    // A file saved by some programs starts with the mark of its encoding.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let reading = |has_headers| {
        csv::ReaderBuilder::new()
            .flexible(true)
            .has_headers(has_headers)
            .from_reader(text.as_bytes())
    };
    let mut reader = reading(true);
    let first = reader.headers()?.clone();
    let headers: Vec<String> = first
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let find = |names: &[&str]| {
        headers
            .iter()
            .position(|name| names.contains(&name.as_str()))
    };
    let named = match (
        find(&[
            "url",
            "login_uri",
            "website",
            "web site",
            "uri",
            "login url",
            "website address",
        ]),
        find(&["password", "login_password"]),
    ) {
        (Some(url), Some(password)) => Some((url, password)),
        _ => None,
    };
    // A first row that names nothing, with a login where Keeper has it.
    let keepers = named.is_none()
        && first
            .get(KEEPER.url)
            .is_some_and(|cell| cell.trim().is_empty() || !origins_in(cell).is_empty())
        && reading(false).records().flatten().any(|record| {
            let cell = |at: usize| record.get(at).unwrap_or("");
            cell(KEEPER.url).contains("://") && !cell(KEEPER.password).is_empty()
        });
    if keepers {
        let columns = Columns {
            names: vec![KEEPER_LOGIN],
            ..KEEPER
        };
        return rows_of(reading(false), &columns, Flavour::Keeper);
    }
    let Some((url, password)) = named else {
        bail!("this file has no address and password columns, so it is not a list of logins");
    };
    let names = [
        &[
            "username",
            "login_username",
            "user name",
            "login name",
            "login",
        ][..],
        &["email", "e-mail"],
        &["username2"],
        &["username3"],
    ];
    let columns = Columns {
        url,
        names: names.into_iter().filter_map(find).collect(),
        password,
        kind: find(&["type"]),
        title: find(&["name", "title", "account"]),
        note: find(&["note", "notes", "extra", "comments"]),
        one_time: find(&["totp", "login_totp", "otpauth", "otpurl", "otpsecret"]),
        own_fields: None,
    };
    rows_of(reader, &columns, flavour_of(&headers))
}

/// Reads the rows of a file by its `columns`.
fn rows_of(mut reader: csv::Reader<&[u8]>, columns: &Columns, flavour: Flavour) -> Result<Rows> {
    let mut rows = Rows {
        flavour,
        ..Rows::default()
    };
    for record in reader.records() {
        let record = record?;
        // LastPass writes some characters as a page of the web would.
        let plain = |text: &str| match flavour {
            Flavour::LastPass => unescaped(text),
            _ => text.to_string(),
        };
        let cell = |at: Option<usize>| plain(at.and_then(|at| record.get(at)).unwrap_or("").trim());
        // Bitwarden and Proton Pass say what kind of entry a row is.
        let kind = cell(columns.kind).to_lowercase();
        if !kind.is_empty() && kind != "login" && kind != "1" {
            rows.refused += 1;
            continue;
        }
        let password = plain(record.get(columns.password).unwrap_or(""));
        // What LastPass gives a note for an address.
        let address = cell(Some(columns.url));
        let is_note = flavour == Flavour::LastPass && address == "http://sn";
        let origins = origins_in(&address);
        if is_note || origins.is_empty() || password.is_empty() {
            rows.refused += 1;
            continue;
        }
        let username = columns
            .names
            .iter()
            .map(|at| cell(Some(*at)))
            .find(|name| !name.is_empty())
            .unwrap_or_default();
        let own_key = columns.own_fields.and_then(|start| {
            let at = (start..record.len())
                .step_by(2)
                .find(|at| record.get(*at) == Some("TFC:Keeper"))?;
            Some(at + 1)
        });
        let one_time = Some(cell(columns.one_time.or(own_key)))
            .filter(|key| super::one_time::OneTimeKey::parse(key).is_ok())
            .map(Secret::new);
        rows.logins.push(Row {
            title: title_of(&cell(columns.title), &origins[0], &username),
            origins,
            username,
            password: Secret::new(password),
            note: Secret::new(cell(columns.note)),
            one_time,
        });
    }
    Ok(rows)
}

/// `text` with the characters LastPass writes as in a page of the web.
fn unescaped(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// The origins of the addresses in a cell: some write the several of one
/// login there, parted by commas or lines. An address may hold a comma of
/// its own, so what follows one counts only when it starts as an address.
fn origins_in(cell: &str) -> Vec<LoginOrigin> {
    let mut origins = Vec::new();
    for (at, address) in cell.split([',', '\n']).enumerate() {
        let address = address.trim();
        if at > 0 && !address.starts_with("https://") && !address.starts_with("http://") {
            continue;
        }
        if let Some(origin) = LoginOrigin::of(address)
            && !origins.contains(&origin)
        {
            origins.push(origin);
        }
    }
    origins
}

/// The name a file gives a login, or nothing when it only says its site
/// again, as browsers write it (`example.com`, or `example.com (ada)` in
/// Safari's).
fn title_of(name: &str, origin: &LoginOrigin, username: &str) -> String {
    let named = |site: &str| {
        name.eq_ignore_ascii_case(site) || name == format!("{site} ({username})").as_str()
    };
    let only_its_site = [origin.host(), &origin.site(), origin.as_str()]
        .into_iter()
        .any(named);
    if only_its_site {
        String::new()
    } else {
        name.to_string()
    }
}

/// A login as [`write`] writes it.
pub struct Written<'a> {
    /// What the user called it: empty for one known by its site.
    pub title: &'a str,
    pub origin: &'a LoginOrigin,
    pub username: &'a str,
    pub password: &'a Secret,
    pub note: &'a Secret,
    pub one_time: Option<&'a Secret>,
}

/// `logins` as a file other browsers and password managers import: the
/// columns of Chrome's (`name`, `url`, `username`, `password`, `note`),
/// which every one of them reads, then `totp`. It holds every password in
/// the clear, and is wiped from memory when dropped.
pub fn write<'a>(logins: impl IntoIterator<Item = Written<'a>>) -> zeroize::Zeroizing<String> {
    let mut writer = csv::Writer::from_writer(Wiped::default());
    let written = || -> Result<()> {
        writer.write_record(["name", "url", "username", "password", "note", "totp"])?;
        for login in logins {
            let site = login.origin.site();
            writer.write_record([
                if login.title.is_empty() {
                    site.as_str()
                } else {
                    login.title
                },
                login.origin.as_str(),
                login.username,
                login.password.expose(),
                login.note.expose(),
                login.one_time.map(Secret::expose).unwrap_or(""),
            ])?;
        }
        Ok(())
    };
    // Writing to memory does not fail.
    let _ = written();
    let bytes = writer.into_inner().unwrap_or_default();
    zeroize::Zeroizing::new(String::from_utf8_lossy(&bytes.0).into_owned())
}

/// Bytes written in memory, wiped when dropped.
#[derive(Default)]
struct Wiped(zeroize::Zeroizing<Vec<u8>>);

impl std::io::Write for Wiped {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Which browser or manager wrote a file with these columns, in small
/// letters.
fn flavour_of(headers: &[String]) -> Flavour {
    let has = |name: &str| headers.iter().any(|header| header == name);
    if headers == ["name", "url", "username", "password", "note", "totp"] {
        Flavour::Navi
    } else if has("login_uri") && has("login_password") {
        Flavour::Bitwarden
    } else if has("httprealm") || has("formactionorigin") {
        Flavour::Firefox
    } else if has("grouping") && has("extra") {
        Flavour::LastPass
    } else if has("username2") && has("username3") {
        Flavour::Dashlane
    } else if has("vault") && has("email") && has("createtime") {
        Flavour::ProtonPass
    } else if has("otpauth") && (has("archived") || has("tags")) {
        Flavour::OnePassword
    } else if headers == ["title", "url", "username", "password"]
        || (has("otpauth") && has("title"))
    {
        Flavour::Safari
    } else if has("name") && has("url") && has("username") && has("password") {
        Flavour::Chrome
    } else {
        Flavour::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn logins(rows: &Rows) -> Vec<(String, String, String)> {
        rows.logins
            .iter()
            .map(|row| {
                (
                    row.origins[0].to_string(),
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
    fn a_login_keeps_its_name_unless_it_is_its_site() -> Result<()> {
        let rows = read(
            "name,url,username,password,note\n\
             Local test,http://127.0.0.1:8933/,ada,pw,a note\n\
             www.example.com,https://www.example.com/login,ada,pw,\n\
             example.com (ada),https://example.com/,ada,pw,\n",
        )?;
        let titles: Vec<&str> = rows.logins.iter().map(|row| row.title.as_str()).collect();
        assert_eq!(titles, ["Local test", "", ""]);
        assert_eq!(rows.logins[0].note, Secret::new("a note"));
        Ok(())
    }

    #[test]
    fn the_several_addresses_of_a_login_are_read() {
        let read = |cell: &str| -> Vec<String> {
            origins_in(cell).iter().map(ToString::to_string).collect()
        };
        assert_eq!(
            read("https://a.example.net/x,https://b.example.net\nhttps://a.example.net/y"),
            ["https://a.example.net", "https://b.example.net"]
        );
        // A comma of the address itself.
        assert_eq!(read("https://example.com/?at=1,2"), ["https://example.com"]);
        assert!(read("").is_empty());
    }

    /// What each of `rows` is called, and whether it has a key of codes.
    fn named(rows: &Rows) -> Vec<(&str, bool)> {
        rows.logins
            .iter()
            .map(|row| (row.title.as_str(), row.one_time.is_some()))
            .collect()
    }

    #[test]
    fn edge_s_and_arc_s_files_are_read_with_or_without_notes() -> Result<()> {
        for file in [
            "name,url,username,password,note\nexample.com,https://example.com/,ada,pw,\n",
            "name,url,username,password\nexample.com,https://example.com/,ada,pw\n",
        ] {
            let rows = read(file)?;
            assert_eq!(rows.flavour, Flavour::Chrome);
            assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        }
        let imported = Imported {
            added: 2,
            ..Imported::default()
        };
        assert_eq!(imported.says_from("Arc"), "Imported 2 logins from Arc.");
        Ok(())
    }

    #[test]
    fn the_file_of_an_older_safari_is_read() -> Result<()> {
        let rows = read(
            "Title,Url,Username,Password\n\
             example.com (ada),https://example.com/,ada,pw\n",
        )?;
        assert_eq!(rows.flavour, Flavour::Safari);
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        Ok(())
    }

    #[test]
    fn proton_pass_s_newer_file_is_read_with_all_its_addresses() -> Result<()> {
        let rows = read(
            "type,name,url,autofillUrls,email,username,password,note,totp,createTime,modifyTime,vault\n\
             login,Work,\"https://example.com/, https://example.net/\",,ada@example.com,ada,pw,n,JBSWY3DPEHPK3PXP,1,2,Personal\n",
        )?;
        assert_eq!(rows.flavour, Flavour::ProtonPass);
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        assert_eq!(rows.logins[0].origins.len(), 2);
        assert_eq!(named(&rows), [("Work", true)]);
        Ok(())
    }

    #[test]
    fn lastpass_s_file_is_read_and_its_notes_passed_over() -> Result<()> {
        let rows = read(
            "url,username,password,totp,extra,name,grouping,fav\n\
             https://example.com/login,ada,a&amp;b&lt;c,JBSWY3DPEHPK3PXP,a note,Work,Folder,0\n\
             http://sn,,secret,,text,A note,,0\n",
        )?;
        assert_eq!(rows.flavour, Flavour::LastPass);
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "a&b<c")]);
        assert_eq!(named(&rows), [("Work", true)]);
        assert_eq!(rows.logins[0].note, Secret::new("a note"));
        assert_eq!(rows.refused, 1);

        let older = read(
            "url,username,password,extra,name,grouping,fav\n\
             https://example.com,ada,pw,,Work,,1\n",
        )?;
        assert_eq!(older.flavour, Flavour::LastPass);
        assert_eq!(older.logins.len(), 1);
        Ok(())
    }

    #[test]
    fn dashlane_s_file_is_read_with_the_first_name_there_is() -> Result<()> {
        for key in ["otpUrl", "otpSecret"] {
            let rows = read(&format!(
                "username,username2,username3,title,password,note,url,category,{key}\n\
                 ada,,,Work,pw,a note,https://example.com,Dev,JBSWY3DPEHPK3PXP\n\
                 ,bob,,example.org,pw2,,https://example.org,,\n"
            ))?;
            assert_eq!(rows.flavour, Flavour::Dashlane);
            assert_eq!(
                logins(&rows),
                [
                    one("https://example.com", "ada", "pw"),
                    one("https://example.org", "bob", "pw2")
                ]
            );
            assert_eq!(named(&rows), [("Work", true), ("", false)]);
        }
        Ok(())
    }

    #[test]
    fn keeper_s_file_is_read_by_the_place_of_its_columns() -> Result<()> {
        let rows = read(
            "Personal,Work,ada,pw,https://example.com/login,a note,,Pin,1234,TFC:Keeper,\
             otpauth://totp/Work:ada?secret=JBSWY3DPEHPK3PXP\n\
             ,No address,bob,pw2,,,\n",
        )?;
        assert_eq!(rows.flavour, Flavour::Keeper);
        assert_eq!(logins(&rows), [one("https://example.com", "ada", "pw")]);
        assert_eq!(named(&rows), [("Work", true)]);
        assert_eq!(rows.logins[0].note, Secret::new("a note"));
        assert_eq!(rows.refused, 1);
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
    fn the_keys_of_one_time_codes_are_read_where_a_file_has_them() -> Result<()> {
        let rows = read(
            "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
             ,,login,Site,,,,https://example.com,ada,pw,otpauth://totp/Site:ada?secret=JBSWY3DPEHPK3PXP\n\
             ,,login,Other,,,,https://other.example,bob,pw,not a key\n",
        )?;
        let keys: Vec<Option<&str>> = rows
            .logins
            .iter()
            .map(|row| row.one_time.as_ref().map(Secret::expose))
            .collect();
        assert_eq!(
            keys,
            [
                Some("otpauth://totp/Site:ada?secret=JBSWY3DPEHPK3PXP"),
                None
            ]
        );
        Ok(())
    }

    #[test]
    fn what_is_written_is_read_again_whole() -> Result<()> {
        let origin = LoginOrigin::of("https://example.com/login").expect("an origin");
        let note = Secret::new("two\nlines");
        let (password, key) = (Secret::new("pa,ss\"word"), Secret::new("JBSWY3DPEHPK3PXP"));
        let file = write([
            Written {
                title: "Local test",
                origin: &origin,
                username: "ada",
                password: &password,
                note: &note,
                one_time: Some(&key),
            },
            Written {
                title: "",
                origin: &origin,
                username: "bob",
                password: &password,
                note: &Secret::default(),
                one_time: None,
            },
        ]);
        assert!(file.starts_with("name,url,username,password,note,totp\n"));
        let rows = read(&file)?;
        assert_eq!(rows.flavour, Flavour::Navi);
        assert_eq!(
            logins(&rows),
            [
                one("https://example.com", "ada", "pa,ss\"word"),
                one("https://example.com", "bob", "pa,ss\"word")
            ]
        );
        assert_eq!(rows.logins[0].one_time, Some(key));
        assert_eq!(rows.logins[1].one_time, None);
        assert_eq!(rows.logins[0].title, "Local test");
        assert_eq!(rows.logins[0].note, note);
        assert_eq!(rows.logins[1].title, "");
        Ok(())
    }
}
