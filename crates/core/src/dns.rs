//! How the browser looks up the names of sites: through the system's name
//! servers, encrypted when they can be, or always through one server that
//! answers over HTTPS (DNS over HTTPS), which the network the computer is
//! on can then neither read nor change.

use serde::{Deserialize, Serialize};

/// Where the names of sites are looked up.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SecureDns {
    /// Through the system's name servers, over HTTPS when they are known to
    /// answer over it: Chromium's own default.
    #[default]
    Automatic,
    /// Always through this server, over HTTPS. A name it cannot be asked
    /// for is not looked up some other way: the page does not load.
    Server(DnsServer),
}

/// A server that answers over HTTPS.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DnsServer {
    Cloudflare,
    Quad9,
    Mullvad,
    Google,
    /// One the user named by its address: a URI template, as the standard
    /// has them (RFC 8484), `https://dns.example/dns-query{?dns}`.
    Other(String),
}

impl DnsServer {
    /// The servers offered by name, in the order offered.
    pub const NAMED: [DnsServer; 4] = [
        DnsServer::Cloudflare,
        DnsServer::Quad9,
        DnsServer::Mullvad,
        DnsServer::Google,
    ];

    /// Its name, as the settings show it.
    pub fn label(&self) -> &str {
        match self {
            DnsServer::Cloudflare => "Cloudflare",
            DnsServer::Quad9 => "Quad9",
            DnsServer::Mullvad => "Mullvad",
            DnsServer::Google => "Google",
            DnsServer::Other(_) => "Another server",
        }
    }

    /// The address it is asked at.
    pub fn template(&self) -> &str {
        match self {
            DnsServer::Cloudflare => "https://cloudflare-dns.com/dns-query",
            DnsServer::Quad9 => "https://dns.quad9.net/dns-query",
            DnsServer::Mullvad => "https://dns.mullvad.net/dns-query",
            DnsServer::Google => "https://dns.google/dns-query{?dns}",
            DnsServer::Other(template) => template,
        }
    }

    /// The server at the address the user typed, when it is one: an
    /// `https:` address with a host, and nothing around it.
    pub fn other(typed: &str) -> Result<Self, NotAServer> {
        let typed = typed.trim();
        let rest = typed.strip_prefix("https://").ok_or(NotAServer::NotHttps)?;
        let host = rest.split(['/', '{', '?']).next().unwrap_or_default();
        if host.is_empty() || host.contains(char::is_whitespace) {
            return Err(NotAServer::NoHost);
        }
        if typed.contains(char::is_whitespace) {
            return Err(NotAServer::Spaces);
        }
        Ok(DnsServer::Other(typed.to_string()))
    }
}

/// Why an address typed for a server is not one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAServer {
    NotHttps,
    NoHost,
    Spaces,
}

impl NotAServer {
    /// What to tell the user.
    pub fn message(self) -> &'static str {
        match self {
            NotAServer::NotHttps => "Start the address with https://",
            NotAServer::NoHost => "Name a server after https://",
            NotAServer::Spaces => "Take the spaces out of the address",
        }
    }
}

impl SecureDns {
    /// The server names are always looked up through, if any.
    pub fn server(&self) -> Option<&DnsServer> {
        match self {
            SecureDns::Automatic => None,
            SecureDns::Server(server) => Some(server),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_looked_up_as_chromium_does_unless_the_user_chose_a_server() {
        assert_eq!(SecureDns::default(), SecureDns::Automatic);
        assert_eq!(SecureDns::default().server(), None);
    }

    #[test]
    fn a_named_server_is_asked_at_its_own_address() {
        assert_eq!(
            DnsServer::Quad9.template(),
            "https://dns.quad9.net/dns-query"
        );
        let other = DnsServer::other(" https://dns.nextdns.io/abc123 ").expect("a server");
        assert_eq!(other.template(), "https://dns.nextdns.io/abc123");
    }

    #[test]
    fn an_address_that_is_not_https_with_a_host_is_no_server() {
        assert_eq!(
            DnsServer::other("http://dns.example/dns-query"),
            Err(NotAServer::NotHttps)
        );
        assert_eq!(
            DnsServer::other("https:///dns-query"),
            Err(NotAServer::NoHost)
        );
        assert_eq!(
            DnsServer::other("https://dns.example/a b"),
            Err(NotAServer::Spaces)
        );
    }

    #[test]
    fn the_choice_is_kept_in_the_settings_file_by_name() {
        let chosen = SecureDns::Server(DnsServer::Mullvad);
        let kept = serde_json::to_string(&chosen).expect("written");
        assert_eq!(kept, r#"{"server":"mullvad"}"#);
        assert_eq!(
            serde_json::from_str::<SecureDns>(&kept).expect("read"),
            chosen
        );
        let other = SecureDns::Server(DnsServer::Other("https://dns.example/q".into()));
        let kept = serde_json::to_string(&other).expect("written");
        assert_eq!(
            serde_json::from_str::<SecureDns>(&kept).expect("read"),
            other
        );
        assert_eq!(
            serde_json::from_str::<SecureDns>(r#""automatic""#).expect("read"),
            SecureDns::Automatic
        );
    }
}
