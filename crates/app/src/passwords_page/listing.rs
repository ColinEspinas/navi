//! The logins of the passwords page, in the order the user chose: by site,
//! those of one site under one name, or the last used first.

use browser_core::passwords::{LoginOrigin, manager::Entry};
use std::collections::HashMap;

/// The orders the list can have, as the user chooses among them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    BySite,
    /// Known for the logins on this device: the others come after.
    LastUsed,
}

impl Order {
    pub const ALL: [Order; 2] = [Order::BySite, Order::LastUsed];

    pub fn name(self) -> &'static str {
        match self {
            Order::BySite => "By site",
            Order::LastUsed => "Last used",
        }
    }
}

/// A row of the list.
#[derive(Debug, PartialEq, Eq)]
pub struct Row {
    pub entry: Entry,
    /// What it is shown as.
    pub label: String,
    /// The row before is of the same site, under the same name: the name is
    /// not said again.
    pub follows: bool,
}

/// What `entry` is shown as: the name the user gave it, or its site when the
/// name only says that again, as "GitHub" does for `github.com`. Managers
/// name most logins so, and those of one site then stand together.
pub fn label(entry: &Entry) -> String {
    let site = entry.site();
    let domain = entry
        .origins
        .first()
        .and_then(LoginOrigin::registrable_domain)
        .unwrap_or(&site);
    let name = entry.title.trim();
    let says_the_site = [domain, domain.split('.').next().unwrap_or(domain), ""]
        .iter()
        .any(|said| name.eq_ignore_ascii_case(said));
    if says_the_site && !site.is_empty() {
        site
    } else {
        name.to_string()
    }
}

fn matches(entry: &Entry, query: &str) -> bool {
    query.is_empty()
        || entry.title.to_lowercase().contains(query)
        || entry.username.to_lowercase().contains(query)
        || entry
            .origins
            .iter()
            .any(|origin| origin.as_str().contains(query))
}

/// The first `most` of `entries` that match `query`, in `order`, and how
/// many match. `used` says when logins were last used, by id.
pub fn arrange(
    entries: Vec<&Entry>,
    query: &str,
    order: Order,
    used: &HashMap<String, u64>,
    most: usize,
) -> (Vec<Row>, usize) {
    let query = query.trim().to_lowercase();
    let mut matching: Vec<(String, &Entry)> = entries
        .into_iter()
        .filter(|entry| matches(entry, &query))
        .map(|entry| (label(entry), entry))
        .collect();
    matching.sort_by_cached_key(|(label, entry)| {
        let last_used = match order {
            Order::BySite => 0,
            Order::LastUsed => used.get(&entry.id).copied().unwrap_or(0),
        };
        (
            std::cmp::Reverse(last_used),
            label.to_lowercase(),
            entry.username.to_lowercase(),
            entry.manager,
        )
    });
    let total = matching.len();
    let mut rows: Vec<Row> = Vec::with_capacity(total.min(most));
    for (label, entry) in matching.into_iter().take(most) {
        let follows = order == Order::BySite
            && rows
                .last()
                .is_some_and(|before| before.label == label && before.entry.site() == entry.site());
        rows.push(Row {
            entry: entry.clone(),
            label,
            follows,
        });
    }
    (rows, total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::passwords::manager::ManagerId;

    fn entry(manager: ManagerId, title: &str, username: &str, address: &str) -> Entry {
        Entry {
            manager,
            id: format!("{title}/{username}"),
            vault: None,
            title: title.into(),
            username: username.into(),
            origins: LoginOrigin::of(address).into_iter().collect(),
        }
    }

    fn logins() -> Vec<Entry> {
        vec![
            entry(
                ManagerId::Local,
                "Studio router",
                "admin",
                "http://192.168.1.1",
            ),
            entry(
                ManagerId::Local,
                "github.com",
                "moreau",
                "https://github.com",
            ),
            entry(
                ManagerId::OnePassword,
                "GitHub",
                "ines",
                "https://github.com",
            ),
            entry(
                ManagerId::Local,
                "example.com",
                "ines",
                "https://example.com",
            ),
        ]
    }

    fn shown(rows: &[Row]) -> Vec<(&str, &str, bool)> {
        rows.iter()
            .map(|row| (row.label.as_str(), row.entry.username.as_str(), row.follows))
            .collect()
    }

    #[test]
    fn the_logins_of_a_site_stand_together_under_one_name() {
        let logins = logins();
        let (rows, total) = arrange(
            logins.iter().collect(),
            "",
            Order::BySite,
            &HashMap::new(),
            10,
        );
        assert_eq!(total, 4);
        assert_eq!(
            shown(&rows),
            [
                ("example.com", "ines", false),
                ("github.com", "ines", false),
                ("github.com", "moreau", true),
                ("Studio router", "admin", false),
            ]
        );
    }

    #[test]
    fn the_last_used_come_first_and_each_says_its_name() {
        let logins = logins();
        let used = HashMap::from([
            ("Studio router/admin".to_string(), 20),
            ("github.com/moreau".to_string(), 30),
        ]);
        let (rows, _) = arrange(logins.iter().collect(), "", Order::LastUsed, &used, 3);
        assert_eq!(
            shown(&rows),
            [
                ("github.com", "moreau", false),
                ("Studio router", "admin", false),
                ("example.com", "ines", false),
            ]
        );
    }

    #[test]
    fn a_search_looks_in_the_name_the_username_and_every_address() {
        let logins = logins();
        for (query, found) in [("ROUTER", 1), ("192.168", 1), ("ines", 2), ("nothing", 0)] {
            let (_, total) = arrange(
                logins.iter().collect(),
                query,
                Order::BySite,
                &HashMap::new(),
                10,
            );
            assert_eq!(total, found, "{query}");
        }
    }
}
