//! What a page's title says is waiting unread.
//!
//! Sites that keep something for the user to read, mail, chat, a feed
//! reader, say in their pages' titles how much of it waits: "(3) WhatsApp",
//! "Inbox (3) - name@gmail.com - Gmail", "• Discord". The pinned tabs and
//! the favorites show it (see the shell's `tab_face`).
//!
//! The reading is conservative: a title is taken to tell a count only in
//! the shapes those sites write, and a number that could be something else
//! is left alone. Missing a count is better than making one up.
//!
//! Read as telling one:
//! - a count in brackets first: "(3) WhatsApp", "(20+) Facebook",
//!   "[3] Inbox";
//! - a dot first, for something new with no number: "• Discord | #general";
//! - a count of unread things, wherever it is: "Inbox · 3 unread",
//!   "Feeds (12 unread items)";
//! - a count in brackets last: "Telegram (3)";
//! - on the mail sites of [`LABELLED`] only, a count after the folder's
//!   name: "Inbox (1,234) - name@gmail.com - Gmail".
//!
//! Not read as one: a number that reads as a year ("Dune (2021)", "(1999)
//! Prince"), a number in brackets in the middle of a title on any other site
//! ("Untitled document (1) - Google Docs"), "(1/3)", "(007)", "(1,5)", zero,
//! more than 999,999, a bracket the title runs on from ("(3)Inbox"), a word
//! that only starts as "unread" ("3 unreadable files").

/// The sites whose titles name a mail folder with its count after it,
/// before the rest of the title: "Inbox (3) - name@gmail.com - Gmail".
/// Elsewhere, a number there is too often something else, as the copy of a
/// file is: "Untitled document (1) - Google Docs".
pub const LABELLED: [&str; 7] = [
    "mail.google.com",
    "mail.yahoo.com",
    "outlook.live.com",
    "outlook.office.com",
    "outlook.office365.com",
    "app.fastmail.com",
    "mail.proton.me",
];

/// The largest count read: past it, the number is likely something else.
const MOST: u32 = 999_999;
/// The largest count a badge shows as it is: past it, "99+".
const SHOWN_UP_TO: u32 = 99;
/// What may follow "N unread", the things counted.
const COUNTED: [&str; 18] = [
    "messages",
    "message",
    "items",
    "item",
    "notifications",
    "notification",
    "conversations",
    "conversation",
    "emails",
    "email",
    "mails",
    "mail",
    "chats",
    "chat",
    "posts",
    "post",
    "articles",
    "article",
];

/// What waits unread, as a title tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unread {
    /// A number of things: at least that many when `more`, as in "(20+)".
    Count { count: u32, more: bool },
    /// Something new, with no number: a dot before the title.
    New,
}

impl Unread {
    /// `count` things, no more.
    pub fn count(count: u32) -> Self {
        Unread::Count { count, more: false }
    }

    /// The number a badge shows: "3", "20+", and "99+" past 99. None for
    /// something new with no number, which is shown as a dot.
    pub fn badge(self) -> Option<String> {
        match self {
            Unread::New => None,
            Unread::Count { count, .. } if count > SHOWN_UP_TO => Some(format!("{SHOWN_UP_TO}+")),
            Unread::Count { count, more: true } => Some(format!("{count}+")),
            Unread::Count { count, more: false } => Some(count.to_string()),
        }
    }

    /// What several tabs have unread together, as a folder that holds them
    /// shows it: their counts added up, or something new when none has a
    /// number. None when none has anything.
    pub fn sum(all: impl IntoIterator<Item = Unread>) -> Option<Unread> {
        let mut counted: Option<(u32, bool)> = None;
        let mut new = false;
        for unread in all {
            match unread {
                Unread::Count { count, more } => {
                    let (total, any_more) = counted.unwrap_or((0, false));
                    counted = Some((total.saturating_add(count).min(MOST), any_more || more));
                }
                Unread::New => new = true,
            }
        }
        match counted {
            Some((count, more)) => Some(Unread::Count { count, more }),
            None => new.then_some(Unread::New),
        }
    }
}

/// What a title tells of what is unread, and the title without it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Told {
    pub unread: Unread,
    /// The title with the count, or the dot, taken out: "(3) WhatsApp" is
    /// "WhatsApp". A title that is nothing but the count is left whole.
    pub title: String,
}

/// What `title`, the title of a page of `site` (as
/// [`crate::address::site_of`] names it), tells is unread, if it tells
/// anything.
pub fn told(title: &str, site: &str) -> Option<Told> {
    let (unread, start, end) = first(title)
        .or_else(|| counted(title))
        .or_else(|| LABELLED.contains(&site).then(|| labelled(title)).flatten())
        .or_else(|| last(title))?;
    let rest = without(title, start, end);
    Some(Told {
        unread,
        title: if rest.is_empty() {
            title.trim().to_string()
        } else {
            rest
        },
    })
}

/// `title` without what it tells is unread: what a pinned tab is called
/// once its count no longer holds.
pub fn unmarked(title: &str, site: &str) -> String {
    told(title, site).map_or_else(|| title.to_string(), |told| told.title)
}

/// A count in brackets, or a dot, that starts the title, with a space
/// after it: "(3) WhatsApp", "[3] Inbox", "• Discord".
fn first(title: &str) -> Option<(Unread, usize, usize)> {
    let start = title.len() - title.trim_start().len();
    let text = &title[start..];
    let lead = text.chars().next()?;
    let (unread, end) = match lead {
        '•' | '●' => (Unread::New, start + lead.len_utf8()),
        '(' | '[' => {
            let close = if lead == '(' { ')' } else { ']' };
            let inner_end = text.find(close)?;
            let (count, more) = number(&text[1..inner_end])?;
            (Unread::Count { count, more }, start + inner_end + 1)
        }
        _ => return None,
    };
    // What tells it stands apart from the rest; a count may be the whole
    // title, a dot not.
    let next = title[end..].chars().next();
    let apart = match unread {
        Unread::New => next.is_some_and(char::is_whitespace),
        Unread::Count { .. } => next.is_none_or(char::is_whitespace),
    };
    apart.then_some((unread, start, end))
}

/// A count of unread things, wherever it is: "3 unread", "(12 unread
/// messages)".
fn counted(title: &str) -> Option<(Unread, usize, usize)> {
    // The same length as the title, byte for byte: the places found in one
    // are those of the other.
    let lower = title.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("unread") {
        let at = from + found;
        from = at + "unread".len();
        if let Some(told) = counted_at(title, &lower, at) {
            return Some(told);
        }
    }
    None
}

/// The count of unread things whose word "unread" is at `at` of `title`.
fn counted_at(title: &str, lower: &str, at: usize) -> Option<(Unread, usize, usize)> {
    let before = title[..at].strip_suffix(' ')?;
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_ascii_digit() || matches!(c, ',' | '.' | '+')))
        .map_or(0, |(place, c)| place + c.len_utf8());
    let (count, more) = number(&before[start..])?;
    // The number is a word of its own.
    let ahead = &before[..start];
    let opened = ahead.ends_with('(');
    if !(ahead.is_empty() || opened || ahead.ends_with(char::is_whitespace)) {
        return None;
    }
    let mut end = at + "unread".len();
    if title[end..]
        .chars()
        .next()
        .is_some_and(char::is_alphanumeric)
    {
        return None;
    }
    // The things counted go with it.
    if let Some(after) = lower[end..].strip_prefix(' ') {
        let named = COUNTED.iter().find(|thing| {
            after
                .strip_prefix(**thing)
                .is_some_and(|rest| !rest.chars().next().is_some_and(char::is_alphanumeric))
        });
        if let Some(thing) = named {
            end += 1 + thing.len();
        }
    }
    let unread = Unread::Count { count, more };
    match (opened, title[end..].starts_with(')')) {
        (true, true) => Some((unread, start - 1, end + 1)),
        (true, false) => None,
        (false, _) => Some((unread, start, end)),
    }
}

/// A count in brackets after a mail folder's name, before the rest of the
/// title: "Inbox (3) - name@gmail.com - Gmail".
fn labelled(title: &str) -> Option<(Unread, usize, usize)> {
    title.match_indices(" (").find_map(|(space, _)| {
        let open = space + 1;
        let close = open + title[open..].find(')')?;
        let (count, more) = number(&title[open + 1..close])?;
        let after = &title[close + 1..];
        let parted = after
            .strip_prefix(char::is_whitespace)
            .and_then(|rest| rest.chars().next())
            .is_some_and(is_separator);
        (parted || after.trim().is_empty()).then_some((
            Unread::Count { count, more },
            open,
            close + 1,
        ))
    })
}

/// A count in brackets that ends the title, after a word: "Telegram (3)".
fn last(title: &str) -> Option<(Unread, usize, usize)> {
    let trimmed = title.trim_end();
    let inner = trimmed.strip_suffix(')')?;
    let open = inner.rfind('(')?;
    let (count, more) = number(&inner[open + 1..])?;
    let before = title[..open].strip_suffix(char::is_whitespace)?;
    (!before.trim().is_empty()).then_some((Unread::Count { count, more }, open, trimmed.len()))
}

/// The count `text` is, all of it: "3", "20+", "1,234", "1.234", "1 234".
/// None for anything else, and for what reads as a year, zero, or more
/// than [`MOST`].
fn number(text: &str) -> Option<(u32, bool)> {
    let (digits, more) = match text.strip_suffix('+') {
        Some(digits) => (digits, true),
        None => (text, false),
    };
    let all_digits =
        |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    let count = match digits.chars().find(|c| !c.is_ascii_digit()) {
        None => {
            if !all_digits(digits)
                || digits.len() > 5
                || (digits.len() > 1 && digits.starts_with('0'))
            {
                return None;
            }
            let count: u32 = digits.parse().ok()?;
            // A year, more likely than that many unread.
            if !more && digits.len() == 4 && (1800..=2199).contains(&count) {
                return None;
            }
            count
        }
        // Grouped by thousands, as a count of many is written, never a
        // year.
        Some(mark) => {
            if !matches!(mark, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}' | '\'') {
                return None;
            }
            let mut groups = digits.split(mark);
            let head = groups.next()?;
            if !all_digits(head) || head.len() > 3 || head.starts_with('0') {
                return None;
            }
            let mut count: u32 = head.parse().ok()?;
            for group in groups {
                if !all_digits(group) || group.len() != 3 {
                    return None;
                }
                count = count.checked_mul(1000)?.checked_add(group.parse().ok()?)?;
            }
            count
        }
    };
    (count > 0 && count <= MOST).then_some((count, more))
}

/// What stands between the parts of a title: "Inbox - name - Gmail".
fn is_separator(c: char) -> bool {
    matches!(
        c,
        '-' | '–' | '—' | '|' | '·' | '•' | '›' | '»' | ':' | '/' | '~'
    )
}

/// `title` without what is from `start` to `end`, and without a separator
/// left with nothing on one side of it.
fn without(title: &str, start: usize, end: usize) -> String {
    let left = title[..start].trim();
    let right = title[end..].trim();
    let right_alone = || right.trim_start_matches(is_separator).trim_start();
    match (left.is_empty(), right.is_empty()) {
        (true, true) => String::new(),
        (true, false) => right_alone().to_string(),
        (false, true) => left.trim_end_matches(is_separator).trim_end().to_string(),
        (false, false) if left.ends_with(is_separator) && right.starts_with(is_separator) => {
            format!("{left} {}", right_alone())
        }
        (false, false) => format!("{left} {right}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(title: &str) -> Option<(Unread, String)> {
        read_on(title, "example.com")
    }

    fn read_on(title: &str, site: &str) -> Option<(Unread, String)> {
        told(title, site).map(|told| (told.unread, told.title))
    }

    fn counts(title: &str, count: u32, rest: &str) {
        assert_eq!(
            read(title),
            Some((Unread::count(count), rest.to_string())),
            "{title}"
        );
    }

    #[test]
    fn a_count_in_brackets_first_is_read() {
        counts("(3) WhatsApp", 3, "WhatsApp");
        counts("(12) Feed | LinkedIn", 12, "Feed | LinkedIn");
        counts("(1) Home / X", 1, "Home / X");
        counts(
            "(3) Discord | #general | Friends",
            3,
            "Discord | #general | Friends",
        );
        counts("(2) Chat | Microsoft Teams", 2, "Chat | Microsoft Teams");
        counts(
            "(4) Inbox | name@proton.me | Proton Mail",
            4,
            "Inbox | name@proton.me | Proton Mail",
        );
        counts("(5) Messenger", 5, "Messenger");
        counts("(1) YouTube", 1, "YouTube");
        counts(
            "[3] Inbox - Roundcube Webmail",
            3,
            "Inbox - Roundcube Webmail",
        );
        counts("  (7)  Slack ", 7, "Slack");
    }

    #[test]
    fn a_count_that_says_at_least_is_read() {
        assert_eq!(
            read("(20+) Facebook"),
            Some((
                Unread::Count {
                    count: 20,
                    more: true
                },
                "Facebook".to_string()
            ))
        );
        assert_eq!(
            read("(99+) Messenger").map(|(unread, _)| unread.badge()),
            Some(Some("99+".to_string()))
        );
    }

    #[test]
    fn a_dot_first_is_something_new_with_no_number() {
        assert_eq!(
            read("• Discord | #general | Friends"),
            Some((Unread::New, "Discord | #general | Friends".to_string()))
        );
        assert_eq!(read("● Slack"), Some((Unread::New, "Slack".to_string())));
        // A dot elsewhere is the title's own.
        assert_eq!(read("Tips • Tricks"), None);
        assert_eq!(read("•Discord"), None);
        assert_eq!(read("•"), None);
    }

    #[test]
    fn a_count_of_unread_things_is_read_wherever_it_is() {
        counts("Inbox · 3 unread", 3, "Inbox");
        counts("12 unread - Feedbin", 12, "Feedbin");
        counts("Feeds | 4 unread | Reader", 4, "Feeds | Reader");
        counts("Inbox (3 unread) - Hey", 3, "Inbox - Hey");
        counts("Feeds (12 unread items)", 12, "Feeds");
        counts("Inbox - 5 Unread Messages", 5, "Inbox");
        counts("1,204 unread", 1204, "1,204 unread");
        counts("You have 2 unread notifications", 2, "You have");
    }

    #[test]
    fn a_word_that_only_starts_as_unread_is_not_a_count() {
        assert_eq!(read("3 unreadable files"), None);
        assert_eq!(read("Unread"), None);
        assert_eq!(read("unread 3"), None);
        assert_eq!(read("v3 unread"), None);
        assert_eq!(read("Inbox (3 unread"), None);
    }

    #[test]
    fn a_count_in_brackets_last_is_read() {
        counts("Telegram (3)", 3, "Telegram");
        counts("Inbox - Mail (25)", 25, "Inbox - Mail");
    }

    #[test]
    fn a_mail_folder_count_is_read_on_mail_sites() {
        let gmail = "mail.google.com";
        assert_eq!(
            read_on("Inbox (3) - name@gmail.com - Gmail", gmail),
            Some((
                Unread::count(3),
                "Inbox - name@gmail.com - Gmail".to_string()
            ))
        );
        assert_eq!(
            read_on("Inbox (1,234) - name@gmail.com - Gmail", gmail),
            Some((
                Unread::count(1234),
                "Inbox - name@gmail.com - Gmail".to_string()
            ))
        );
        // Grouped as German and French write it.
        assert_eq!(
            read_on("Posteingang (1.234) - name@gmail.com - Gmail", gmail)
                .map(|(unread, _)| unread),
            Some(Unread::count(1234))
        );
        assert_eq!(
            read_on(
                "Boîte de réception (12\u{a0}345) - name@gmail.com - Gmail",
                gmail
            )
            .map(|(unread, _)| unread),
            Some(Unread::count(12345))
        );
        assert_eq!(
            read_on("Inbox (2) – Fastmail", "app.fastmail.com").map(|(unread, _)| unread),
            Some(Unread::count(2))
        );
        // Read, the title has no count.
        assert_eq!(read_on("Inbox - name@gmail.com - Gmail", gmail), None);
        // A year is not a count there either: Gmail groups a count of
        // thousands.
        assert_eq!(
            read_on("Taxes (2024) - name@gmail.com - Gmail", gmail),
            None
        );
    }

    #[test]
    fn a_count_in_the_middle_of_a_title_is_read_only_on_mail_sites() {
        assert_eq!(
            read_on("Untitled document (1) - Google Docs", "docs.google.com"),
            None
        );
        assert_eq!(read("Inbox (3) - name@example.com - Mail"), None);
        assert_eq!(read_on("Report (2).pdf", "mail.google.com"), None);
    }

    #[test]
    fn a_year_is_not_a_count() {
        assert_eq!(read("Dune (2021)"), None);
        assert_eq!(read("(1999) Prince"), None);
        assert_eq!(
            read_on("iPhone 15 (2023) - Wikipedia", "en.wikipedia.org"),
            None
        );
        assert_eq!(read("Top 10 films of 2024"), None);
        assert_eq!(read("2024 unread"), None);
        // Grouped, or at least, it is one.
        counts("(2,024) Inbox", 2024, "Inbox");
    }

    #[test]
    fn what_is_not_a_count_in_brackets_is_left_alone() {
        for title in [
            "(1/3) Slides",
            "(1 of 3) Slides",
            "Page (1/3)",
            "(007) Bond",
            "(1,5) Ratio",
            "(1,23) Ratio",
            "(3)Inbox",
            "(0) Inbox",
            "Inbox (0)",
            "(1234567) Inbox",
            "(3 new) Inbox",
            "Mercury (planet) - Wikipedia",
            "C (programming language)",
            "(3",
            "()",
            "(+3) Inbox",
            "(3)",
            "Inbox",
            "",
        ] {
            let read = read(title);
            assert!(read.is_none() || title == "(3)", "{title} read as {read:?}");
        }
        // A count that is the whole title is read, and the title left whole.
        counts("(3)", 3, "(3)");
    }

    #[test]
    fn a_count_alone_after_a_word_needs_a_space() {
        assert_eq!(read("Telegram(3)"), None);
        assert_eq!(read(" (3)"), Some((Unread::count(3), "(3)".to_string())));
    }

    #[test]
    fn the_badge_shows_the_count_up_to_99() {
        assert_eq!(Unread::count(3).badge().as_deref(), Some("3"));
        assert_eq!(Unread::count(99).badge().as_deref(), Some("99"));
        assert_eq!(Unread::count(100).badge().as_deref(), Some("99+"));
        assert_eq!(
            Unread::Count {
                count: 20,
                more: true
            }
            .badge()
            .as_deref(),
            Some("20+")
        );
        assert_eq!(Unread::New.badge(), None);
    }

    #[test]
    fn a_folder_adds_up_what_its_tabs_have_unread() {
        assert_eq!(Unread::sum([]), None);
        assert_eq!(Unread::sum([Unread::New, Unread::New]), Some(Unread::New));
        assert_eq!(
            Unread::sum([Unread::count(2), Unread::New, Unread::count(3)]),
            Some(Unread::count(5))
        );
        assert_eq!(
            Unread::sum([
                Unread::count(2),
                Unread::Count {
                    count: 20,
                    more: true
                }
            ]),
            Some(Unread::Count {
                count: 22,
                more: true
            })
        );
        assert_eq!(
            Unread::sum([Unread::count(MOST), Unread::count(MOST)]),
            Some(Unread::count(MOST))
        );
    }

    #[test]
    fn a_title_without_its_count_is_what_the_tab_is_called_once_it_no_longer_holds() {
        assert_eq!(unmarked("(3) WhatsApp", "web.whatsapp.com"), "WhatsApp");
        assert_eq!(
            unmarked("Inbox (3) - name@gmail.com - Gmail", "mail.google.com"),
            "Inbox - name@gmail.com - Gmail"
        );
        assert_eq!(unmarked("Dune (2021)", "example.com"), "Dune (2021)");
    }
}
