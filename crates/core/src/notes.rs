//! Notes: plain text the user writes beside the page, as Vivaldi's notes
//! panel and Arc's notes have it, with what they take from pages.
//!
//! A note is its text and when it was made and last edited, and the page
//! it was taken on when it began as a quote from one. The text is plain,
//! with a little Markdown that reads well as it is: headings, bullets,
//! quotes and links. The list shows a title and a snippet without the
//! marks; the editor shows the text as it was typed.
//!
//! The notes are the profile's, not a space's or a window's: one list,
//! kept in one file, `notes.json`. Every field is read with a default and
//! fields this version does not know are left alone, so a file written by
//! a later version is still read.

use crate::{address, calendar::Clock};
use serde::{Deserialize, Serialize};

/// Milliseconds since the Unix epoch: notes edited within one second are
/// still told apart in the order of the list.
pub type Millis = u64;

/// How much of a note the list shows under its title, in characters.
const SNIPPET: usize = 160;
/// What a note with nothing written in it yet is called.
pub const UNTITLED: &str = "New note";

/// The page a note, or a part of it, was taken on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Source {
    pub url: String,
    pub title: String,
}

impl Source {
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
        }
    }

    /// The site the page is on, as the list names it.
    pub fn site(&self) -> &str {
        address::site_of(&self.url)
    }

    /// What the list calls the page: its site, or its title for a page of
    /// no site, as a file's.
    pub fn name(&self) -> &str {
        match (self.site(), self.title.trim()) {
            ("", "") => &self.url,
            ("", title) => title,
            (site, _) => site,
        }
    }

    /// The page as a Markdown link: its title, or its address when it has
    /// none, leading to its address.
    fn link(&self) -> String {
        let title = match self.title.trim() {
            "" => address::display(&self.url).to_string(),
            title => title.to_string(),
        };
        format!("[{}]({})", escaped(&title), link_target(&self.url))
    }
}

/// One note.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Note {
    /// Never given to another note of the profile, even once this one is
    /// deleted: a deleted note can be put back under it.
    pub id: u64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub created: Millis,
    #[serde(default)]
    pub edited: Millis,
    /// The page the note began on, when it began as something taken from
    /// a page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<Source>,
}

impl Note {
    /// Its first line that says something, without its Markdown marks.
    pub fn title(&self) -> String {
        self.text
            .lines()
            .map(plain)
            .find(|line| !line.is_empty())
            .unwrap_or_else(|| UNTITLED.to_string())
    }

    /// What follows its title, on one line and without Markdown marks, cut
    /// where the list has no more room for it.
    pub fn snippet(&self) -> String {
        let mut lines = self.text.lines().map(plain).filter(|line| !line.is_empty());
        lines.next();
        let rest = lines.collect::<Vec<_>>().join(" ");
        cut(&rest, SNIPPET)
    }

    /// Whether nothing is written in it.
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty()
    }

    /// Whether every word of `words`, in small letters, is in its text or
    /// in the title or address of the page it was taken on.
    fn matches(&self, words: &[String]) -> bool {
        let text = self.text.to_lowercase();
        let (title, url) = match &self.source {
            Some(source) => (source.title.to_lowercase(), source.url.to_lowercase()),
            None => Default::default(),
        };
        words
            .iter()
            .all(|word| text.contains(word) || title.contains(word) || url.contains(word))
    }
}

/// The notes of the profile.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Notes {
    notes: Vec<Note>,
    /// The id the next note is given, at least: ids are not given again.
    next_id: u64,
}

impl Notes {
    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    pub fn len(&self) -> usize {
        self.notes.len()
    }

    pub fn get(&self, id: u64) -> Option<&Note> {
        self.notes.iter().find(|note| note.id == id)
    }

    /// The notes, the one edited last first.
    pub fn newest_first(&self) -> Vec<&Note> {
        let mut notes: Vec<&Note> = self.notes.iter().collect();
        notes.sort_by(|a, b| b.edited.cmp(&a.edited).then(b.id.cmp(&a.id)));
        notes
    }

    /// The notes that have every word of `query` in them, in any case, the
    /// one edited last first. Every note, for a query of no words.
    pub fn matching(&self, query: &str) -> Vec<&Note> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.newest_first()
            .into_iter()
            .filter(|note| note.matches(&words))
            .collect()
    }

    fn fresh_id(&mut self) -> u64 {
        let id = self
            .notes
            .iter()
            .map(|note| note.id + 1)
            .max()
            .unwrap_or(1)
            .max(self.next_id)
            .max(1);
        self.next_id = id + 1;
        id
    }

    /// Makes a note of `text`, taken on `source` if it was, and gives its
    /// id.
    pub fn add(&mut self, text: &str, source: Option<Source>, now: Millis) -> u64 {
        let id = self.fresh_id();
        self.notes.push(Note {
            id,
            text: normalized(text),
            created: now,
            edited: now,
            source,
        });
        id
    }

    /// Writes `text` in place of the note's. Says whether it changed: a
    /// note is edited only when its text is.
    pub fn set_text(&mut self, id: u64, text: &str, now: Millis) -> bool {
        let text = normalized(text);
        match self.notes.iter_mut().find(|note| note.id == id) {
            Some(note) if note.text != text => {
                note.text = text;
                note.edited = now;
                true
            }
            _ => false,
        }
    }

    /// Adds `quote`, the text the user selected on the page `page`, with a
    /// link to the page: at the end of the note `into`, or in a new note
    /// taken on that page when there is no such note. Gives the id of the
    /// note it went in.
    pub fn add_quote(&mut self, into: Option<u64>, quote: &str, page: &Source, now: Millis) -> u64 {
        let block = format!("{}\n\n{}", quoted(quote), page.link());
        self.append(into, &block, page, now)
    }

    /// Adds a link to the page `page`, as [`Notes::add_quote`] adds a
    /// quote.
    pub fn add_page(&mut self, into: Option<u64>, page: &Source, now: Millis) -> u64 {
        self.append(into, &page.link(), page, now)
    }

    fn append(&mut self, into: Option<u64>, block: &str, page: &Source, now: Millis) -> u64 {
        match into.and_then(|id| self.notes.iter_mut().find(|note| note.id == id)) {
            Some(note) => {
                let kept = note.text.trim_end();
                note.text = match kept {
                    "" => block.to_string(),
                    kept => format!("{kept}\n\n{block}"),
                };
                note.edited = now;
                note.id
            }
            None => self.add(block, Some(page.clone()), now),
        }
    }

    /// Takes the note away and gives it, to be put back with
    /// [`Notes::restore`].
    pub fn remove(&mut self, id: u64) -> Option<Note> {
        let at = self.notes.iter().position(|note| note.id == id)?;
        Some(self.notes.remove(at))
    }

    /// Puts back a note that was taken away, as it was. A note whose id is
    /// there again is not put back twice.
    pub fn restore(&mut self, note: Note) {
        if self.get(note.id).is_none() {
            self.next_id = self.next_id.max(note.id + 1);
            self.notes.push(note);
        }
    }

    /// Every note in one Markdown document, the one edited last first, each
    /// under a rule and followed by when it was edited and the page it was
    /// taken on, as `clock` tells the date.
    pub fn to_markdown(&self, clock: &Clock) -> String {
        let mut document = String::from("# Notes\n");
        for note in self.newest_first() {
            if note.is_blank() {
                continue;
            }
            document.push_str("\n---\n\n");
            document.push_str(note.text.trim_end());
            document.push_str("\n\n");
            // The whole date, year and all: the file outlives this year.
            let stamp = clock.stamp(note.edited / 1000);
            let date = stamp.split(' ').next().unwrap_or_default();
            let mut line = format!("_Edited {date}");
            // The page it was taken on, unless the note links to it already.
            if let Some(source) = note
                .source
                .as_ref()
                .filter(|source| !note.text.contains(&link_target(&source.url)))
            {
                line.push_str(&format!(" · {}", source.link()));
            }
            line.push_str("_\n");
            document.push_str(&line);
        }
        document
    }
}

/// The text with every line break `\n`.
fn normalized(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// `text` as a Markdown quote: each of its lines behind `> `, the blank
/// ones at its ends left out.
fn quoted(text: &str) -> String {
    normalized(text)
        .trim_matches(|c: char| c == '\n' || c.is_whitespace())
        .lines()
        .map(|line| match line.trim_end() {
            "" => ">".to_string(),
            line => format!("> {line}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A title as the text of a Markdown link: its brackets kept as text.
fn escaped(title: &str) -> String {
    title
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace('[', "\\[")
        .replace(']', "\\]")
}

/// An address as the target of a Markdown link: what would end the link
/// early, spaces and parentheses, written as an address may write them.
fn link_target(url: &str) -> String {
    url.replace(' ', "%20")
        .replace('(', "%28")
        .replace(')', "%29")
}

/// A line of a note as the list reads it: without the marks of headings,
/// quotes, bullets, tasks and emphasis, and its links as their text.
pub fn plain(line: &str) -> String {
    let mut line = line.trim();
    // The marks at the start of a line, as many as there are: "> - [ ] ".
    loop {
        let before = line;
        line = line.trim_start_matches('#').trim_start();
        for mark in ["> ", ">", "- [ ] ", "- [x] ", "- ", "* ", "+ "] {
            if let Some(rest) = line.strip_prefix(mark) {
                line = rest.trim_start();
            }
        }
        if line == before {
            break;
        }
    }
    let mut text = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        if let Some((label, _, after)) = markdown_link(rest) {
            text.push_str(&label.replace("\\[", "[").replace("\\]", "]"));
            rest = after;
            continue;
        }
        let mut chars = rest.chars();
        let next = chars.next().unwrap_or_default();
        text.push(next);
        rest = chars.as_str();
    }
    text.replace("**", "")
        .replace("__", "")
        .replace('`', "")
        .trim()
        .to_string()
}

/// A Markdown link at the start of `text`: its label, its target, and
/// what follows it.
fn markdown_link(text: &str) -> Option<(&str, &str, &str)> {
    let rest = text.strip_prefix('[')?;
    let mut escaped = false;
    let mut close = None;
    for (at, c) in rest.char_indices() {
        match c {
            '\\' if !escaped => {
                escaped = true;
                continue;
            }
            ']' if !escaped => {
                close = Some(at);
                break;
            }
            '\n' => return None,
            _ => {}
        }
        escaped = false;
    }
    let close = close?;
    let label = &rest[..close];
    let target = rest[close + 1..].strip_prefix('(')?;
    let end = target.find([')', '\n', ' '])?;
    if !target[end..].starts_with(')') {
        return None;
    }
    Some((label, &target[..end], &target[end + 1..]))
}

/// The address of the link `offset` is in, in `text`: a Markdown link,
/// its label or its target, or an address written out. `offset` counts
/// bytes, and may be just past the link's end, where a caret after it is.
pub fn link_at(text: &str, offset: usize) -> Option<String> {
    let offset = offset.min(text.len());
    let start = text[..offset].rfind('\n').map_or(0, |at| at + 1);
    let end = text[offset..]
        .find('\n')
        .map_or(text.len(), |at| offset + at);
    let line = &text[start..end];
    let within = offset - start;
    // Markdown links first: their target is not read again as an address.
    let mut covered = Vec::new();
    for (at, _) in line.match_indices('[') {
        if let Some((_, target, after)) = markdown_link(&line[at..]) {
            let span = at..line.len() - after.len();
            if span.contains(&within) || span.end == within {
                return web_address(target);
            }
            covered.push(span);
        }
    }
    let apart = |c: char| c.is_whitespace() || c == '<' || c == '>';
    let mut start = 0;
    for (at, c) in line.char_indices().chain([(line.len(), ' ')]) {
        if !apart(c) {
            continue;
        }
        let word = &line[start..at];
        let from = start;
        start = at + c.len_utf8();
        if word.is_empty() || covered.iter().any(|link| link.contains(&from)) {
            continue;
        }
        let address = word.trim_end_matches(['.', ',', ';', ':', '!', '?', '"', '\'', ')']);
        let span = from..from + address.len();
        if (span.contains(&within) || span.end == within)
            && let Some(address) = web_address(address)
        {
            return Some(address);
        }
    }
    None
}

/// `text` if it is an address of the web.
fn web_address(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let has_host = |rest: &str| !rest.is_empty() && !rest.starts_with('/');
    match lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
    {
        Some(rest) if has_host(rest) => Some(text.to_string()),
        _ => None,
    }
}

/// The start of `text`, cut at a word where it is longer than `most`
/// characters.
fn cut(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let start: String = text.chars().take(most).collect();
    let start = match start.rfind(' ') {
        Some(at) if at > most / 2 => &start[..at],
        _ => start.as_str(),
    };
    format!("{}\u{2026}", start.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Source {
        Source::new("https://www.example.org/a (b)", "An [odd] page")
    }

    #[test]
    fn the_note_edited_last_comes_first() {
        let mut notes = Notes::default();
        let first = notes.add("First", None, 1_000);
        let second = notes.add("Second", None, 2_000);
        let third = notes.add("Third", None, 2_000);
        let order = |notes: &Notes| {
            notes
                .newest_first()
                .iter()
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        // Edited at the same moment, the later note first.
        assert_eq!(order(&notes), [third, second, first]);
        assert!(notes.set_text(first, "First, again", 3_000));
        assert_eq!(order(&notes), [first, third, second]);
        // Writing the same text edits nothing.
        assert!(!notes.set_text(second, "Second", 9_000));
        assert_eq!(notes.get(second).map(|note| note.edited), Some(2_000));
    }

    #[test]
    fn a_search_finds_every_word_in_any_case_in_the_text_or_the_page() {
        let mut notes = Notes::default();
        let rust = notes.add("Learning Rust\nOwnership and borrowing", None, 1);
        let quote = notes.add_quote(
            None,
            "Borrow checker",
            &Source::new("https://doc.rust-lang.org/book", "The Book"),
            2,
        );
        notes.add("Groceries", None, 3);
        let found = |query: &str| {
            notes
                .matching(query)
                .iter()
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(found("BORROW"), [quote, rust]);
        assert_eq!(found("rust ownership"), [rust]);
        assert_eq!(found("book"), [quote]);
        assert_eq!(found("rust-lang"), [quote]);
        assert_eq!(found("nothing here"), Vec::<u64>::new());
        assert_eq!(found("  ").len(), 3);
    }

    #[test]
    fn a_quote_goes_at_the_end_of_the_note_open_or_in_a_new_one_taken_on_its_page() {
        let mut notes = Notes::default();
        let new = notes.add_quote(None, "  The first line\r\nthe second\n\n", &page(), 5);
        let note = notes.get(new).expect("a new note");
        assert_eq!(
            note.text,
            "> The first line\n> the second\n\n\
             [An \\[odd\\] page](https://www.example.org/a%20%28b%29)"
        );
        assert_eq!(note.source.as_ref(), Some(&page()));
        assert_eq!(page().name(), "example.org");
        assert_eq!(Source::new("file:///C:/a.html", "A file").name(), "A file");
        assert_eq!(note.title(), "The first line");
        assert_eq!(note.snippet(), "the second An [odd] page");

        let mine = notes.add("My thoughts\n\n\n", None, 6);
        let into = notes.add_page(Some(mine), &Source::new("https://b.example/", ""), 7);
        assert_eq!(into, mine);
        let note = notes.get(mine).expect("the note");
        assert_eq!(note.text, "My thoughts\n\n[b.example](https://b.example/)");
        assert_eq!(note.edited, 7);
        // Taken on no page: it began as the user's own.
        assert_eq!(note.source, None);

        // A note gone since is not written into: a new one is made.
        notes.remove(mine);
        let other = notes.add_page(Some(mine), &page(), 8);
        assert_ne!(other, mine);
    }

    #[test]
    fn a_deleted_note_comes_back_as_it_was_and_its_id_is_not_given_again() {
        let mut notes = Notes::default();
        notes.add("Keep", None, 1);
        let gone = notes.add("Gone", None, 2);
        let note = notes.remove(gone).expect("a note");
        let next = notes.add("Next", None, 3);
        assert_ne!(next, gone);
        notes.restore(note.clone());
        notes.restore(note.clone());
        assert_eq!(notes.len(), 3);
        assert_eq!(notes.get(gone), Some(&note));
        assert!(notes.remove(999).is_none());
    }

    #[test]
    fn what_is_saved_is_read_back_and_unknown_or_missing_fields_are_no_trouble() {
        let mut notes = Notes::default();
        notes.add("One", None, 1);
        notes.add_quote(None, "Two", &page(), 2);
        let written = serde_json::to_string(&notes).expect("written");
        let read: Notes = serde_json::from_str(&written).expect("read");
        assert_eq!(read, notes);

        // A later version's file, with what this one does not know.
        let later = r#"{
            "notes": [
                {"id": 4, "text": "Hi", "pinned": true, "colour": "red"},
                {"id": 7, "source": {"url": "https://a.example/", "favicon": "x"}}
            ],
            "folders": []
        }"#;
        let mut read: Notes = serde_json::from_str(later).expect("read");
        assert_eq!(read.len(), 2);
        assert_eq!(read.get(4).map(|note| note.text.as_str()), Some("Hi"));
        assert_eq!(
            read.get(7)
                .and_then(|note| note.source.as_ref())
                .map(Source::site),
            Some("a.example")
        );
        // Ids go on after the highest kept.
        assert_eq!(read.add("New", None, 9), 8);
        let empty: Notes = serde_json::from_str("{}").expect("read");
        assert!(empty.is_empty());
    }

    #[test]
    fn titles_and_snippets_are_read_without_markdown() {
        let note = |text: &str| Note {
            id: 1,
            text: text.into(),
            created: 0,
            edited: 0,
            source: None,
        };
        assert_eq!(
            note("\n\n## Plan **now**\n- one\n- [ ] two\n> `three`").title(),
            "Plan now"
        );
        assert_eq!(
            note("## Plan\n- one\n- [ ] two\n> `three`").snippet(),
            "one two three"
        );
        assert_eq!(note("   \n").title(), UNTITLED);
        assert!(note(" \n ").is_blank());
        let long = format!("Title\n{}", "word ".repeat(100));
        let snippet = note(&long).snippet();
        assert!(snippet.ends_with('\u{2026}') && snippet.chars().count() <= SNIPPET + 1);
    }

    #[test]
    fn the_link_under_a_place_is_found_in_markdown_or_written_out() {
        let text = "See [the docs](https://docs.example/a) and https://b.example/x.\nhttp:// alone";
        let at = |needle: &str| text.find(needle).expect("in the text");
        assert_eq!(
            link_at(text, at("the docs") + 2).as_deref(),
            Some("https://docs.example/a")
        );
        assert_eq!(
            link_at(text, at("docs.example")).as_deref(),
            Some("https://docs.example/a")
        );
        assert_eq!(
            link_at(text, at("b.example")).as_deref(),
            Some("https://b.example/x")
        );
        // Just past its end, where the caret stands after it.
        assert_eq!(
            link_at(text, at("b.example/x") + 11).as_deref(),
            Some("https://b.example/x")
        );
        assert_eq!(link_at(text, at("See")), None);
        assert_eq!(link_at(text, at("alone")), None);
        assert_eq!(link_at(text, at("http:// ")), None);
        assert_eq!(link_at(text, text.len() + 10), None);
        assert_eq!(link_at("javascript:alert(1)", 3), None);
        // Spaces of more than one byte part words as others do.
        let wide = "\u{a0}\u{2003}https://x.example/ b";
        let x = wide.find("x.example").expect("in the text");
        assert_eq!(link_at(wide, x).as_deref(), Some("https://x.example/"));
        assert_eq!(link_at(wide, wide.len()), None);
    }

    #[test]
    fn every_note_is_exported_newest_first_with_its_day_and_page() {
        let mut notes = Notes::default();
        notes.add("Older", None, 1_000);
        let rewritten = notes.add_quote(
            None,
            "Quote",
            &Source::new("https://b.example/", "B"),
            2_000,
        );
        notes.set_text(rewritten, "Rewritten", 3_000);
        notes.add_page(None, &Source::new("https://a.example/", "A"), 86_400_000);
        let clock = Clock {
            now: 86_400,
            utc_offset: 0,
        };
        assert_eq!(
            notes.to_markdown(&clock),
            "# Notes\n\n---\n\n[A](https://a.example/)\n\n_Edited 1970-01-02_\n\
             \n---\n\nRewritten\n\n_Edited 1970-01-01 · [B](https://b.example/)_\n\
             \n---\n\nOlder\n\n_Edited 1970-01-01_\n"
        );
    }
}
