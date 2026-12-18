//! The hosts a mod's views may ask for what they hold: what its manifest
//! declares in `network`, and nothing else.
//!
//! A host is named whole, `api.example.com`, or with `*.` before it,
//! `*.example.org`, for every host under it (and not itself: name both
//! when both are meant). A view's request goes to such a host over https
//! or not at all.

use url::{Host, Url};

/// The most hosts a mod declares.
const MOST_HOSTS: usize = 32;

/// The hosts a mod declares.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Network {
    /// As declared, in lower case: a host, or `*.` and a host.
    hosts: Vec<String>,
}

impl Network {
    /// The hosts a manifest declares, or why they cannot be followed.
    pub fn read(written: &[String]) -> Result<Self, String> {
        if written.len() > MOST_HOSTS {
            return Err(format!(
                "network: a mod declares at most {MOST_HOSTS} hosts"
            ));
        }
        let mut hosts: Vec<String> = Vec::with_capacity(written.len());
        for entry in written {
            let host = entry.trim().to_ascii_lowercase();
            if let Some(problem) = problem_with(&host) {
                return Err(format!("network: {entry:?} {problem}"));
            }
            if hosts.contains(&host) {
                return Err(format!("network: {entry:?} is declared twice"));
            }
            hosts.push(host);
        }
        Ok(Self { hosts })
    }

    /// The hosts, as declared.
    pub fn hosts(&self) -> &[String] {
        &self.hosts
    }

    pub fn is_empty(&self) -> bool {
        self.hosts.is_empty()
    }

    /// The address, read, when a view may send a request to it: over
    /// https, with no name or password in it, to a host declared. Says why
    /// not otherwise.
    pub fn allows(&self, address: &str) -> Result<Url, String> {
        let url = Url::parse(address.trim())
            .map_err(|error| format!("{address:?} is not an address: {error}"))?;
        if url.scheme() != "https" {
            return Err(format!(
                "{address:?} is not an https address: a view reaches its hosts over https only"
            ));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(format!("{address:?} has a name or a password in it"));
        }
        let host = match url.host() {
            Some(Host::Domain(host)) => host.to_ascii_lowercase(),
            Some(_) => {
                return Err(format!(
                    "{address:?} names its host by number: name a host the mod declares"
                ));
            }
            None => return Err(format!("{address:?} has no host")),
        };
        if self.hosts.iter().any(|declared| matches(declared, &host)) {
            Ok(url)
        } else if self.hosts.is_empty() {
            Err(format!(
                "{host} is not declared: the mod declares no host in \"network\""
            ))
        } else {
            Err(format!(
                "{host} is not one of the hosts the mod declares in \"network\""
            ))
        }
    }
}

/// Whether the host `declared`, as a manifest writes it, is `host`'s.
fn matches(declared: &str, host: &str) -> bool {
    match declared.strip_prefix("*.") {
        Some(under) => host
            .strip_suffix(under)
            .is_some_and(|before| before.len() > 1 && before.ends_with('.')),
        None => declared == host,
    }
}

/// What is wrong with a host as a manifest declares it, if anything.
fn problem_with(host: &str) -> Option<String> {
    let (wildcard, name) = match host.strip_prefix("*.") {
        Some(name) => (true, name),
        None => (false, host),
    };
    if host.contains("://") || host.contains(['/', ':', '@', '?', '#']) {
        return Some("is not a host: write it alone, as \"api.example.com\"".into());
    }
    if name.contains('*') {
        return Some("has a * elsewhere than at its start, as \"*.example.org\"".into());
    }
    if !name.is_ascii() {
        return Some("is not written in ASCII: write its punycode, as \"xn--...\"".into());
    }
    if name.len() > 253 {
        return Some("is longer than a host is".into());
    }
    let labels: Vec<&str> = name.split('.').collect();
    let fits = |label: &&str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
    };
    if (labels.len() < 2 && !wildcard) || !labels.iter().all(fits) {
        return Some("is not a host of the web, as \"api.example.com\"".into());
    }
    if labels
        .last()
        .is_some_and(|last| last.chars().all(|c| c.is_ascii_digit()))
    {
        return Some("is an address by number: declare a host by its name".into());
    }
    // Every site under a public suffix is no one's to declare.
    let suffix = psl::suffix(name.as_bytes()).map(|suffix| suffix.as_bytes().to_vec());
    if suffix.as_deref() == Some(name.as_bytes()) {
        return Some(if wildcard {
            "names every site under a public suffix".into()
        } else {
            "is a public suffix, not a host".into()
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(hosts: &[&str]) -> Network {
        Network::read(
            &hosts
                .iter()
                .map(|host| host.to_string())
                .collect::<Vec<_>>(),
        )
        .expect("declared")
    }

    fn problem(host: &str) -> String {
        Network::read(&[host.to_string()]).expect_err("refused")
    }

    #[test]
    fn a_host_declared_whole_is_that_host_alone() {
        let network = network(&["api.example.com"]);
        assert!(network.allows("https://api.example.com/v1?q=1").is_ok());
        assert!(network.allows("https://API.Example.com/").is_ok());
        assert!(network.allows("https://api.example.com:8443/").is_ok());
        assert!(network.allows("https://example.com/").is_err());
        assert!(network.allows("https://www.api.example.com/").is_err());
        assert!(network.allows("https://api.example.com.evil.org/").is_err());
        assert!(network.allows("https://evilapi.example.com/").is_err());
    }

    #[test]
    fn a_host_declared_with_a_star_is_every_host_under_it() {
        let network = network(&["*.example.org"]);
        assert!(network.allows("https://a.example.org/").is_ok());
        assert!(network.allows("https://a.b.example.org/").is_ok());
        assert!(network.allows("https://example.org/").is_err());
        assert!(network.allows("https://badexample.org/").is_err());
        assert!(network.allows("https://.example.org/").is_err());
    }

    #[test]
    fn a_request_goes_over_https_to_a_host_by_its_name_only() {
        let network = network(&["api.example.com"]);
        let http = network
            .allows("http://api.example.com/")
            .expect_err("refused");
        assert!(http.contains("https"), "{http}");
        assert!(network.allows("ftp://api.example.com/").is_err());
        let signed = network
            .allows("https://me:secret@api.example.com/")
            .expect_err("refused");
        assert!(signed.contains("password"), "{signed}");
        assert!(
            network
                .allows("https://127.0.0.1/")
                .expect_err("refused")
                .contains("number")
        );
        assert!(network.allows("not an address").is_err());
    }

    #[test]
    fn an_undeclared_host_is_named_in_the_refusal() {
        let refused = network(&["api.example.com"])
            .allows("https://tracker.example.net/")
            .expect_err("refused");
        assert_eq!(
            refused,
            "tracker.example.net is not one of the hosts the mod declares in \"network\""
        );
        let none = Network::default()
            .allows("https://api.example.com/")
            .expect_err("refused");
        assert!(none.contains("declares no host"), "{none}");
    }

    #[test]
    fn a_declaration_that_is_not_a_host_is_refused() {
        assert!(problem("https://api.example.com").contains("write it alone"));
        assert!(problem("api.example.com/v1").contains("write it alone"));
        assert!(problem("api.example.com:443").contains("write it alone"));
        assert!(problem("api.*.example.com").contains("elsewhere"));
        assert!(problem("*").contains("\"*.example.org\""));
        assert!(problem("localhost").contains("not a host"));
        assert!(problem("exa mple.com").contains("not a host"));
        assert!(problem("-bad.example.com").contains("not a host"));
        assert!(problem("10.0.0.1").contains("by number"));
        assert!(problem("*.com").contains("public suffix"));
        assert!(problem("*.co.uk").contains("public suffix"));
        assert!(problem("github.io").contains("public suffix"));
        assert!(problem("café.example").contains("punycode"));
        let twice =
            Network::read(&["a.example.com".into(), "A.example.com".into()]).expect_err("refused");
        assert!(twice.contains("twice"), "{twice}");
        let many: Vec<String> = (0..33).map(|at| format!("h{at}.example.com")).collect();
        assert!(
            Network::read(&many)
                .expect_err("refused")
                .contains("at most 32")
        );
    }

    #[test]
    fn hosts_are_kept_as_declared_in_lower_case() {
        assert_eq!(
            network(&["API.example.com", " *.Example.org "]).hosts(),
            ["api.example.com", "*.example.org"]
        );
    }
}
