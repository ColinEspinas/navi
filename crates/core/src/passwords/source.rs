//! Where the logins offered on a page come from: a [`PasswordSource`].
//!
//! The browser's own store is one; a password manager the user has, read
//! through its command-line tool, is another. The browser asks each source
//! that is on for what it has for the origin of a page, shows them together,
//! and asks the one the user chose for the password. Asking may take time,
//! as when a tool has to be run: the source says what to run, and the
//! browser runs it away from the window.

use super::{LoginOrigin, PasswordStore, Secret, cli::ManagedLogin, origin::Match};
use anyhow::{Result, anyhow};

/// Names a source among those the browser has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SourceId {
    /// The browser's own store.
    Navi,
    Bitwarden,
    OnePassword,
}

impl SourceId {
    /// Its name, shown with the logins it offers.
    pub fn name(self) -> &'static str {
        match self {
            SourceId::Navi => "Navi",
            SourceId::Bitwarden => "Bitwarden",
            SourceId::OnePassword => "1Password",
        }
    }
}

/// A login a source offers for a page, without its password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub source: SourceId,
    /// The source's own name for it, to ask for its password by.
    pub key: String,
    pub username: String,
    /// The site it was kept for, as shown.
    pub site: String,
    /// It was kept for another host of the page's site: shown apart, and
    /// never filled but by the user's choice.
    pub same_site: bool,
}

/// Asks a password manager for the login it names.
pub type Ask = std::sync::Arc<dyn Fn(&str) -> Given + Send + Sync>;

/// The name and password of a login, as a source gives them.
pub type Given = Result<(String, Secret)>;

/// How a source gives the password of a login.
pub enum Giving {
    /// At once.
    Now(Given),
    /// By running this, which may take time, away from the window.
    Later(Box<dyn FnOnce() -> Given + Send>),
}

/// Somewhere logins come from.
pub trait PasswordSource {
    fn id(&self) -> SourceId;
    /// What it has for a page at `page`: those kept for its origin, then
    /// those kept for other hosts of its site.
    fn offered(&self, page: &LoginOrigin) -> Vec<Offered>;
    /// The name and password of the login it offered as `key`, for a page
    /// at `page`. It checks again that the login is one for that page.
    fn give(&self, key: &str, page: &LoginOrigin) -> Giving;
}

impl PasswordSource for PasswordStore {
    fn id(&self) -> SourceId {
        SourceId::Navi
    }

    fn offered(&self, page: &LoginOrigin) -> Vec<Offered> {
        let found = self.find(page);
        let offer = |same_site: bool| {
            move |login: &&super::SavedLogin| Offered {
                source: SourceId::Navi,
                key: login.id.0.to_string(),
                username: login.username.clone(),
                site: login.origin.site(),
                same_site,
            }
        };
        let exact = found.exact.iter().map(offer(false));
        let same_site = found.same_site.iter().map(offer(true));
        exact.chain(same_site).collect()
    }

    fn give(&self, key: &str, page: &LoginOrigin) -> Giving {
        let login = key
            .parse()
            .ok()
            .and_then(|id| self.get(super::LoginId(id)))
            .filter(|login| login.origin.matching(page) != Match::None);
        Giving::Now(match login {
            Some(login) => Ok((login.username.clone(), login.password.clone())),
            None => Err(anyhow!("the login is no longer saved for this site")),
        })
    }
}

/// The logins a password manager listed, last time it was asked, kept in
/// memory while the browser runs, and how to ask it for a password it did
/// not list.
pub struct Listed {
    pub id: SourceId,
    pub logins: Vec<ManagedLogin>,
    /// Asks the manager for the login it names: given when the manager
    /// does not list passwords.
    pub ask: Option<Ask>,
}

impl PasswordSource for Listed {
    fn id(&self) -> SourceId {
        self.id
    }

    fn offered(&self, page: &LoginOrigin) -> Vec<Offered> {
        let mut exact = Vec::new();
        let mut same_site = Vec::new();
        for login in &self.logins {
            let matching = login.matching(page);
            let site = login
                .origins
                .iter()
                .find(|origin| origin.matching(page) == matching)
                .map(LoginOrigin::site)
                .unwrap_or_default();
            let offered = |same_site| Offered {
                source: self.id,
                key: login.id.clone(),
                username: login.username.clone(),
                site,
                same_site,
            };
            match matching {
                Match::Exact => exact.push(offered(false)),
                Match::SameSite => same_site.push(offered(true)),
                Match::None => {}
            }
        }
        exact.sort_by(|a, b| a.username.cmp(&b.username));
        same_site.sort_by(|a, b| (&a.site, &a.username).cmp(&(&b.site, &b.username)));
        exact.into_iter().chain(same_site).collect()
    }

    fn give(&self, key: &str, page: &LoginOrigin) -> Giving {
        let Some(login) = self
            .logins
            .iter()
            .find(|login| login.id == key && login.matching(page) != Match::None)
        else {
            return Giving::Now(Err(anyhow!(
                "{} no longer has the login for this site",
                self.id.name()
            )));
        };
        if let Some(password) = &login.password {
            return Giving::Now(Ok((login.username.clone(), password.clone())));
        }
        match &self.ask {
            Some(ask) => {
                let ask = ask.clone();
                let key = login.id.clone();
                Giving::Later(Box::new(move || ask(&key)))
            }
            None => Giving::Now(Err(anyhow!("{} gave no password", self.id.name()))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str) -> LoginOrigin {
        LoginOrigin::of(address).expect("an origin")
    }

    fn now(giving: Giving) -> Given {
        match giving {
            Giving::Now(given) => given,
            Giving::Later(ask) => ask(),
        }
    }

    #[test]
    fn the_store_offers_its_logins_for_the_origin_then_for_the_site() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        store.save(&page("https://example.com"), "ada", "pw".into(), 1)?;
        store.save(&page("https://accounts.example.com"), "bob", "pw".into(), 1)?;
        store.save(&page("https://other.org"), "eve", "pw".into(), 1)?;
        let offered = store.offered(&page("https://example.com/login"));
        let names: Vec<(&str, bool)> = offered
            .iter()
            .map(|offered| (offered.username.as_str(), offered.same_site))
            .collect();
        assert_eq!(names, [("ada", false), ("bob", true)]);
        let (username, password) = now(store.give(&offered[0].key, &page("https://example.com")))?;
        assert_eq!((username.as_str(), password.expose()), ("ada", "pw"));
        Ok(())
    }

    #[test]
    fn a_source_gives_nothing_for_a_page_its_login_is_not_for() -> Result<()> {
        let mut store = PasswordStore::in_memory();
        store.save(&page("https://example.com"), "ada", "pw".into(), 1)?;
        let key = store.offered(&page("https://example.com"))[0].key.clone();
        assert!(now(store.give(&key, &page("https://evil.example.org"))).is_err());
        let listed = Listed {
            id: SourceId::Bitwarden,
            logins: vec![ManagedLogin {
                id: "a".into(),
                title: "Example".into(),
                origins: vec![page("https://example.com")],
                username: "ada".into(),
                password: Some("pw".into()),
            }],
            ask: None,
        };
        assert!(now(listed.give("a", &page("https://other.org"))).is_err());
        assert!(now(listed.give("a", &page("https://example.com"))).is_ok());
        Ok(())
    }

    #[test]
    fn a_manager_that_lists_no_passwords_is_asked_for_the_one_chosen() -> Result<()> {
        let listed = Listed {
            id: SourceId::OnePassword,
            logins: vec![ManagedLogin {
                id: "abc".into(),
                title: "Example".into(),
                origins: vec![page("https://www.example.com")],
                username: "ada".into(),
                password: None,
            }],
            ask: Some(std::sync::Arc::new(|key: &str| {
                Ok((format!("asked for {key}"), Secret::new("pw")))
            })),
        };
        let offered = listed.offered(&page("https://example.com"));
        assert_eq!(offered.len(), 1);
        assert!(offered[0].same_site);
        assert_eq!(offered[0].site, "example.com");
        let (username, _) = now(listed.give("abc", &page("https://example.com")))?;
        assert_eq!(username, "asked for abc");
        Ok(())
    }
}
