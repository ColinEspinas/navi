//! Naming a tab in the message being written, with `@`: what is typed after
//! it picks among the open tabs, and the one chosen goes with the message.

/// The most tabs offered at once.
pub const OFFERED_AT_MOST: usize = 6;
/// The longest text after `@` still read as naming a tab.
const QUERY_AT_MOST: usize = 40;

/// A tab that can be named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TabChoice {
    pub id: u64,
    pub title: String,
    pub url: String,
}

/// The `@` being typed at the end of `text`: where it is, and what follows
/// it. An `@` inside a word, as in an address, names nothing.
pub fn typing(text: &str) -> Option<(usize, &str)> {
    let at = text.rfind('@')?;
    let before = text[..at].chars().next_back();
    if before.is_some_and(|c| !c.is_whitespace()) {
        return None;
    }
    let query = &text[at + 1..];
    if query.contains('\n') || query.chars().count() > QUERY_AT_MOST || query.starts_with(' ') {
        return None;
    }
    Some((at, query))
}

/// The tabs `query` names, best first: those whose title or site starts
/// with it, then those that hold it anywhere. Every tab for no query.
pub fn matches<'a>(query: &str, tabs: &'a [TabChoice]) -> Vec<&'a TabChoice> {
    let query = query.trim().to_lowercase();
    let site = |tab: &TabChoice| browser_core::address::site_of(&tab.url).to_lowercase();
    let mut first = Vec::new();
    let mut then = Vec::new();
    for tab in tabs {
        let title = tab.title.to_lowercase();
        let site = site(tab);
        if query.is_empty() || title.starts_with(&query) || site.starts_with(&query) {
            first.push(tab);
        } else if title.contains(&query) || site.contains(&query) {
            then.push(tab);
        }
    }
    first.extend(then);
    first.truncate(OFFERED_AT_MOST);
    first
}

/// `text` without the `@` being typed at `at` and what follows it.
pub fn without(text: &str, at: usize) -> String {
    text[..at].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(id: u64, title: &str, url: &str) -> TabChoice {
        TabChoice {
            id,
            title: title.into(),
            url: url.into(),
        }
    }

    #[test]
    fn an_at_starts_a_mention_at_a_word_s_start_only() {
        assert_eq!(typing("compare with @git"), Some((13, "git")));
        assert_eq!(typing("@"), Some((0, "")));
        assert_eq!(typing("compare @hacker news"), Some((8, "hacker news")));
        // An address, a line written since, a space after the @.
        assert_eq!(typing("mail me at a@b.c"), None);
        assert_eq!(typing("@x\nmore"), None);
        assert_eq!(typing("say @ hello"), None);
        assert_eq!(typing("no mention"), None);
        assert_eq!(typing(&format!("@{}", "a".repeat(41))), None);
    }

    #[test]
    fn tabs_are_offered_by_title_or_site_starts_first() {
        let tabs = vec![
            tab(1, "Pull requests", "https://github.com/pulls"),
            tab(2, "My GitHub notes", "https://notes.example/"),
            tab(3, "Hacker News", "https://news.ycombinator.com/"),
        ];
        let ids =
            |query: &str| -> Vec<u64> { matches(query, &tabs).iter().map(|tab| tab.id).collect() };
        assert_eq!(ids("git"), vec![1, 2]);
        assert_eq!(ids("GITHUB"), vec![1, 2]);
        assert_eq!(ids("news"), vec![3]);
        assert_eq!(ids(""), vec![1, 2, 3]);
        assert!(ids("zzz").is_empty());
        let many: Vec<TabChoice> = (0..20)
            .map(|id| tab(id, "Tab", "https://a.example/"))
            .collect();
        assert_eq!(matches("", &many).len(), OFFERED_AT_MOST);
    }

    #[test]
    fn choosing_takes_the_mention_out_of_the_text() {
        let text = "compare with @git";
        let (at, _) = typing(text).expect("a mention");
        assert_eq!(without(text, at), "compare with ");
    }
}
