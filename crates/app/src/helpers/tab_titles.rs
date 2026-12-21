//! Tidy tab titles: a tab whose page has a long, noisy title ("(3) Inbox —
//! user@x.com — Gmail") is given a short name of it as its tab name, as
//! the user asked in the settings.
//!
//! This is what decides, apart from the window and from the model: which
//! titles are asked about, gathered a moment so that several go in one
//! question, the answers kept for each site and title while the browser
//! runs, and what each tab's name becomes as its page changes. A tab the
//! user named, or whose name they took back, is never named here; a
//! private tab is never looked at.

use super::prompts::{self, TitleAsked};
use browser_core::{TabId, address};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

/// How long the titles wait for others before they are asked about: a
/// page's title changes a few times as it loads.
pub const SETTLE: Duration = Duration::from_millis(1500);
/// The longest a title waits, however many others come.
const LONGEST_WAIT: Duration = Duration::from_secs(5);
/// The most titles in one question.
const BATCH: usize = 8;
/// How long nothing is asked after a question failed.
const QUIET: Duration = Duration::from_secs(60);
/// The most answers kept; past it they are all let go.
const ANSWERS_KEPT: usize = 500;
/// A title is long past so many words...
const WORDS: usize = 4;
/// ...or so many characters.
const CHARACTERS: usize = 40;
/// The most of a title sent, in characters.
const SENT_AT_MOST: usize = 200;

/// A tab as it is now, as the window tells it.
#[derive(Clone, Copy, Debug)]
pub struct Seen<'a> {
    pub tab: TabId,
    pub url: &'a str,
    /// What its page calls itself: empty until it says.
    pub title: &'a str,
    /// Its tab name, the user's or a tidied one.
    pub name: Option<&'a str>,
    /// Its name was tidied, not given by the user.
    pub tidied: bool,
    pub private: bool,
}

/// What becomes of a tab's name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is named so.
    Name(String),
    /// Its tidied name goes: it is listed by its title again.
    Reset,
}

#[derive(Default)]
pub struct TabTitles {
    /// What the model answered for each site and title: `None` when it had no
    /// short name, or failed.
    answers: HashMap<TitleAsked, Option<String>>,
    /// The titles to ask about, in the order they came.
    waiting: Vec<TitleAsked>,
    first_waiting: Option<Instant>,
    last_waiting: Option<Instant>,
    /// The titles asked about, waiting for the answer.
    asking: Vec<TitleAsked>,
    /// The tabs waiting for the answer about their title.
    wanted: HashMap<TabId, TitleAsked>,
    /// The tabs named here, with the title their name was made of.
    tidied: HashMap<TabId, TitleAsked>,
    /// The tabs the user named, or whose tidied name they took back.
    left_alone: HashSet<TabId>,
    quiet_until: Option<Instant>,
}

/// A title without what changes while the page stays the same: counts in
/// brackets, and runs of spaces.
fn cleaned(title: &str) -> String {
    title
        .split_whitespace()
        .filter(|word| {
            let inner = word
                .trim_start_matches(['(', '['])
                .trim_end_matches([')', ']', '+']);
            !(word.starts_with(['(', '['])
                && !inner.is_empty()
                && inner.chars().all(|character| character.is_ascii_digit()))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether a title is long enough to be worth a short name.
fn is_long(title: &str) -> bool {
    title.split_whitespace().count() > WORDS || title.chars().count() > CHARACTERS
}

/// What is asked about the page at `url` titled `title`: none for a page
/// that is not of the web, or has no title yet.
fn asked(url: &str, title: &str) -> Option<TitleAsked> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let title: String = cleaned(title).chars().take(SENT_AT_MOST).collect();
    // A page with no title of its own is called by its address.
    if title.is_empty() || title == address::display(url) {
        return None;
    }
    Some(TitleAsked {
        site: address::site_of(url).to_string(),
        title,
    })
}

impl TabTitles {
    /// Takes in a tab as it is now, and says what its name becomes.
    pub fn seen(&mut self, seen: Seen, now: Instant) -> Option<Change> {
        let tab = seen.tab;
        if seen.private {
            self.forget(tab);
            return None;
        }
        if self.left_alone.contains(&tab) {
            return None;
        }
        // The user gave a name of their own, or took the tidied one back.
        let user_named = seen.name.is_some() && !seen.tidied;
        let user_reset = seen.name.is_none() && self.tidied.contains_key(&tab);
        if user_named || user_reset {
            let ours = self.tidied.remove(&tab).is_some() | self.wanted.remove(&tab).is_some();
            if ours || user_reset {
                self.left_alone.insert(tab);
            }
            return None;
        }
        let Some(key) = asked(seen.url, seen.title) else {
            self.wanted.remove(&tab);
            return None;
        };
        // A name tidied in an earlier run stays, for the title it has now.
        if seen.tidied && !self.tidied.contains_key(&tab) {
            self.tidied.insert(tab, key);
            return None;
        }
        if self.tidied.get(&tab) == Some(&key) {
            return None;
        }
        // The page has another title: the name follows it, or goes.
        let reset = |titles: &mut Self| titles.tidied.remove(&tab).map(|_| Change::Reset);
        if !is_long(&key.title) {
            self.wanted.remove(&tab);
            return reset(self);
        }
        match self.answers.get(&key).cloned() {
            Some(Some(name)) => {
                self.wanted.remove(&tab);
                self.tidied.insert(tab, key);
                (seen.name != Some(name.as_str())).then_some(Change::Name(name))
            }
            Some(None) => {
                self.wanted.remove(&tab);
                reset(self)
            }
            None => {
                self.wait_for(key.clone(), now);
                self.wanted.insert(tab, key);
                reset(self)
            }
        }
    }

    fn wait_for(&mut self, key: TitleAsked, now: Instant) {
        if self.asking.contains(&key) || self.waiting.contains(&key) {
            return;
        }
        self.waiting.push(key);
        self.first_waiting.get_or_insert(now);
        self.last_waiting = Some(now);
    }

    /// The tab is gone, or is no more to be looked at.
    pub fn forget(&mut self, tab: TabId) {
        self.wanted.remove(&tab);
        self.tidied.remove(&tab);
    }

    /// How long until [`TabTitles::due`] may have titles to ask about:
    /// `None` while nothing waits, or a question is out.
    pub fn next_check(&self, now: Instant) -> Option<Duration> {
        if self.waiting.is_empty() || !self.asking.is_empty() {
            return None;
        }
        let settled = self.last_waiting? + SETTLE;
        let longest = self.first_waiting? + LONGEST_WAIT;
        let at = settled.min(longest).max(self.quiet_until.unwrap_or(now));
        Some(at.saturating_duration_since(now))
    }

    /// The titles to ask about now, in one question: none while one is
    /// out, while titles still come, or for a while after one failed.
    pub fn due(&mut self, now: Instant) -> Option<Vec<TitleAsked>> {
        if !self.asking.is_empty() || self.waiting.is_empty() {
            return None;
        }
        if self.quiet_until.is_some_and(|until| now < until) {
            return None;
        }
        let settled = self
            .last_waiting
            .is_some_and(|last| now.duration_since(last) >= SETTLE);
        let waited_long = self
            .first_waiting
            .is_some_and(|first| now.duration_since(first) >= LONGEST_WAIT);
        if !settled && !waited_long {
            return None;
        }
        let batch: Vec<TitleAsked> = self
            .waiting
            .drain(..self.waiting.len().min(BATCH))
            .collect();
        self.first_waiting = (!self.waiting.is_empty()).then_some(now);
        self.asking = batch.clone();
        Some(batch)
    }

    /// Takes in the model's answer to the question about the titles asked,
    /// or why there is none: the tabs whose name may change with it.
    pub fn answered(&mut self, answer: Result<String, String>, now: Instant) -> Vec<TabId> {
        let asked = std::mem::take(&mut self.asking);
        if self.answers.len() + asked.len() > ANSWERS_KEPT {
            self.answers.clear();
        }
        let names = match answer {
            Ok(answer) => prompts::read_tab_titles(&answer, asked.len()),
            Err(why) => {
                log::warn!("helpers: tab titles weren't tidied: {why}");
                self.quiet_until = Some(now + QUIET);
                HashMap::new()
            }
        };
        log::debug!(
            "helpers: {} of {} tab titles were given a short name",
            names.len(),
            asked.len()
        );
        for (at, key) in asked.iter().enumerate() {
            self.answers.insert(key.clone(), names.get(&at).cloned());
        }
        self.wanted
            .iter()
            .filter(|(_, key)| asked.contains(key))
            .map(|(tab, _)| *tab)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::helpers::{Kind, test_model::Scripted};

    const GMAIL: &str = "https://mail.google.com/mail/u/0/#inbox";
    const NOISY: &str = "(3) Inbox — user@x.com — Gmail";

    fn tab(id: u64) -> TabId {
        TabId::from_u64(id)
    }

    fn seen<'a>(id: u64, url: &'a str, title: &'a str) -> Seen<'a> {
        Seen {
            tab: tab(id),
            url,
            title,
            name: None,
            tidied: false,
            private: false,
        }
    }

    /// Asks what is due with `claude`, as the window does.
    fn ask_due(titles: &mut TabTitles, claude: &Scripted, now: Instant) -> Vec<TabId> {
        let batch = titles.due(now).expect("titles due");
        let answer = futures::executor::block_on(claude.ask_now(prompts::tab_titles(&batch)));
        titles.answered(answer, now)
    }

    #[test]
    fn titles_are_gathered_into_one_question_once_they_settle() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        assert_eq!(titles.seen(seen(1, GMAIL, NOISY), start), None);
        let docs = "Quarterly planning notes for the team - Google Docs";
        titles.seen(seen(2, "https://docs.google.com/d/1", docs), start);
        // A short title is let be.
        titles.seen(seen(3, "https://github.com/", "GitHub"), start);
        assert_eq!(titles.due(start), None);
        assert_eq!(titles.next_check(start), Some(SETTLE));
        let later = start + SETTLE;
        let claude = Scripted::answering(&[
            r#"{"names":[{"id":1,"name":"Gmail inbox"},{"id":2,"name":"Planning notes"}]}"#,
        ]);
        let changed = ask_due(&mut titles, &claude, later);
        let asked = claude.asked();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].kind, Kind::TabTitles);
        // The count goes out of the title; the user's address stays in, as
        // the settings say it does.
        assert!(asked[0].text.contains("Inbox — user@x.com — Gmail"));
        assert!(!asked[0].text.contains("(3)"));
        assert!(!asked[0].text.contains("GitHub"));
        let mut changed = changed;
        changed.sort();
        assert_eq!(changed, [tab(1), tab(2)]);
        assert_eq!(
            titles.seen(seen(1, GMAIL, NOISY), later),
            Some(Change::Name("Gmail inbox".into()))
        );
    }

    #[test]
    fn a_title_asked_once_is_answered_from_what_was_kept() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        titles.seen(seen(1, GMAIL, NOISY), start);
        let claude = Scripted::answering(&[r#"{"names":[{"id":1,"name":"Gmail inbox"}]}"#]);
        ask_due(&mut titles, &claude, start + SETTLE);
        // Another tab on the same title, and the count that changes, need
        // no question.
        assert_eq!(
            titles.seen(
                seen(2, GMAIL, "(4) Inbox — user@x.com — Gmail"),
                start + SETTLE
            ),
            Some(Change::Name("Gmail inbox".into()))
        );
        assert_eq!(titles.due(start + SETTLE * 4), None);
        assert_eq!(claude.asked().len(), 1);
    }

    #[test]
    fn many_titles_go_in_batches_one_question_at_a_time() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        let pages: Vec<String> = (0..11)
            .map(|at| format!("Page number {at} of a very long article series"))
            .collect();
        for (at, title) in pages.iter().enumerate() {
            titles.seen(seen(at as u64 + 1, "https://example.com/", title), start);
        }
        let first = titles.due(start + SETTLE).expect("a batch");
        assert_eq!(first.len(), BATCH);
        // Not while the first is out.
        assert_eq!(titles.due(start + SETTLE), None);
        titles.answered(Ok("{\"names\":[]}".into()), start + SETTLE);
        let second = titles.due(start + SETTLE * 2).expect("the rest");
        assert_eq!(second.len(), 3);
    }

    #[test]
    fn a_bad_answer_names_nothing_and_a_failure_quiets_the_questions() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        titles.seen(seen(1, GMAIL, NOISY), start);
        let claude = Scripted::answering(&["Sure! I'd call it: Gmail inbox"]);
        ask_due(&mut titles, &claude, start + SETTLE);
        assert_eq!(titles.seen(seen(1, GMAIL, NOISY), start + SETTLE), None);
        let docs = "Quarterly planning notes for the team - Google Docs";
        titles.seen(seen(2, "https://docs.google.com/d/1", docs), start + SETTLE);
        titles.due(start + SETTLE * 2).expect("a batch");
        titles.answered(Err("offline".into()), start + SETTLE * 2);
        let other = "Another long title that is worth a short name";
        titles.seen(seen(3, "https://example.com/", other), start + SETTLE * 2);
        assert_eq!(titles.due(start + SETTLE * 4), None);
        assert!(titles.due(start + SETTLE * 2 + QUIET).is_some());
    }

    #[test]
    fn a_private_tab_is_never_asked_about() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        let private = Seen {
            private: true,
            ..seen(1, GMAIL, NOISY)
        };
        assert_eq!(titles.seen(private, start), None);
        assert_eq!(titles.due(start + LONGEST_WAIT), None);
        assert_eq!(titles.next_check(start), None);
    }

    #[test]
    fn a_user_s_name_is_never_replaced() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        // Named by the user before anything was asked.
        let named = Seen {
            name: Some("My mail"),
            ..seen(1, GMAIL, NOISY)
        };
        assert_eq!(titles.seen(named, start), None);
        assert_eq!(titles.due(start + LONGEST_WAIT), None);
        // Named while the question was out.
        titles.seen(seen(2, GMAIL, NOISY), start);
        titles.due(start + SETTLE).expect("a batch");
        let changed = titles.answered(
            Ok(r#"{"names":[{"id":1,"name":"Gmail inbox"}]}"#.into()),
            start + SETTLE,
        );
        assert_eq!(changed, [tab(2)]);
        let renamed = Seen {
            name: Some("Work"),
            ..seen(2, GMAIL, NOISY)
        };
        assert_eq!(titles.seen(renamed, start + SETTLE), None);
        // Tidied, then taken back by the user: it stays as they left it.
        assert_eq!(
            titles.seen(seen(3, GMAIL, NOISY), start + SETTLE),
            Some(Change::Name("Gmail inbox".into()))
        );
        assert_eq!(titles.seen(seen(3, GMAIL, NOISY), start + SETTLE), None);
        let other = "Another long title that is worth a short name";
        assert_eq!(titles.seen(seen(3, GMAIL, other), start + SETTLE), None);
        assert_eq!(titles.due(start + LONGEST_WAIT * 2), None);
    }

    #[test]
    fn a_tidied_name_follows_its_page() {
        let start = Instant::now();
        let mut titles = TabTitles::default();
        titles.seen(seen(1, GMAIL, NOISY), start);
        titles.due(start + SETTLE).expect("a batch");
        titles.answered(
            Ok(r#"{"names":[{"id":1,"name":"Gmail inbox"}]}"#.into()),
            start + SETTLE,
        );
        titles.seen(seen(1, GMAIL, NOISY), start + SETTLE);
        let tidied = |title| Seen {
            name: Some("Gmail inbox"),
            tidied: true,
            ..seen(1, GMAIL, title)
        };
        // To a short title: it goes.
        assert_eq!(titles.seen(tidied("GitHub"), start), Some(Change::Reset));
        // To another long one: it goes until the new one is answered.
        titles.seen(seen(1, GMAIL, NOISY), start + SETTLE);
        let thread = "Re: the plan for Monday — user@x.com — Gmail";
        assert_eq!(titles.seen(tidied(thread), start), Some(Change::Reset));
        assert!(titles.due(start + SETTLE).is_some());
    }
}
