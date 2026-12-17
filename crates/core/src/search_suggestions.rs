//! What the chosen search engine suggests for what is typed in the command
//! bar: whether it may be asked at all, at which address, and what its
//! answer says.
//!
//! Asking sends what is typed to the engine before the user chose to search
//! for it. So a question is only made of text that Enter would search for
//! there, and the shell only asks it for a user who turned this on.

use crate::{
    address::{self, Destination, Search, SearchEngine},
    suggest::Suggestion,
};
use serde_json::Value;
use std::sync::Arc;

/// The longest text an engine is asked about, and the longest search taken
/// from its answer. A longer text was pasted more likely than typed, and is
/// nothing an engine completes.
const LENGTH: usize = 100;
/// How many searches are taken from an answer.
const SEARCHES: usize = 5;

/// What a search engine is asked: what it suggests for a query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    query: String,
    engine: Arc<SearchEngine>,
    url: String,
}

impl Question {
    /// The question that `typed` makes for the engine Enter would search
    /// on: the one a bang names, or the one a plain search goes to in
    /// `search`. `None` when nothing may be sent:
    ///
    /// - nothing is typed, or blanks only;
    /// - the text is an address: where the user goes is not the engine's to
    ///   know;
    /// - a word that starts with `!` is not yet a bang: it ends the text, and
    ///   may still become another one (`!g` on its way to `!gh`), or it
    ///   names no engine. The text is meant for a site, and it is not yet
    ///   known which. Two bangs say no more which;
    /// - a word is written as a path, an address with a name to sign in by,
    ///   or a mail address is: it names a place or a person, whatever Enter
    ///   would make of it;
    /// - the text is longer than an engine completes;
    /// - the engine is not known to suggest anything.
    pub fn of(typed: &str, search: &Search) -> Option<Self> {
        // A bang is settled once something follows it: a space at least.
        let bangs: Vec<&str> = typed
            .split_whitespace()
            .filter(|word| word.starts_with('!'))
            .collect();
        let settled = match bangs.as_slice() {
            [] => true,
            [bang] => !typed.ends_with(bang) && search.with_bang(&bang[1..]).is_some(),
            _ => false,
        };
        if !settled {
            return None;
        }
        let typed = typed.trim();
        if typed.chars().count() > LENGTH {
            return None;
        }
        if typed.contains(['/', '\\', '@']) {
            return None;
        }
        let Destination::Search { query, engine } = address::resolve(typed, search)? else {
            return None;
        };
        // A bang with nothing to search for is searched for itself, on the
        // chosen engine: that is not where the user means to go.
        if let [bang] = bangs.as_slice()
            && search.with_bang(&bang[1..]) != Some(&engine)
        {
            return None;
        }
        let url = engine.suggestions_url_for(&query)?;
        Some(Self { query, engine, url })
    }

    /// The address the question is asked at.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// The engine that is asked.
    pub fn engine(&self) -> &Arc<SearchEngine> {
        &self.engine
    }

    /// Whether `row`, suggested for an earlier text, still completes this
    /// one: it is a search on the engine asked that begins with what is
    /// typed now, and says more.
    pub fn is_completed_by(&self, row: &Suggestion) -> bool {
        let Suggestion::Go(Destination::Search { query, engine }) = row else {
            return false;
        };
        let (typed, suggested) = (self.query.to_lowercase(), query.to_lowercase());
        *engine == self.engine && suggested != typed && suggested.starts_with(&typed)
    }

    /// The searches that `answer` suggests, as rows of the command bar, in
    /// the order the engine gave them. Each is a search on the engine that
    /// was asked, whatever it suggested: an answer sends the user nowhere
    /// else.
    ///
    /// The answer is read as OpenSearch has suggestions written, the query
    /// and then the searches: `["ru", ["rust", "ruby"]]`, with whatever the
    /// engine adds after them. Anything else suggests nothing. The search
    /// that was typed is left out, as it has its row already, and so are
    /// blanks and what no row could show.
    pub fn answered(&self, answer: &[u8]) -> Vec<Suggestion> {
        let typed = self.query.to_lowercase();
        let mut searches: Vec<String> = Vec::new();
        for suggested in suggested(answer).unwrap_or_default() {
            let search = suggested.trim();
            let said = search.to_lowercase();
            let shown = !search.is_empty()
                && search.chars().count() <= LENGTH
                && !search.chars().any(char::is_control);
            let new = said != typed && searches.iter().all(|kept| kept.to_lowercase() != said);
            if shown && new {
                searches.push(search.to_string());
            }
            if searches.len() == SEARCHES {
                break;
            }
        }
        searches
            .into_iter()
            .map(|query| {
                Suggestion::Go(Destination::Search {
                    query,
                    engine: self.engine.clone(),
                })
            })
            .collect()
    }
}

/// The searches listed in an answer. `None` when it is not written as
/// OpenSearch has it.
fn suggested(answer: &[u8]) -> Option<Vec<String>> {
    let parts: Vec<Value> = serde_json::from_slice(answer).ok()?;
    let [Value::String(_), Value::Array(suggested), ..] = parts.as_slice() else {
        return None;
    };
    suggested
        .iter()
        .map(|search| search.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The engines the browser comes with, a plain search going to the one
    /// with this bang.
    fn search(chosen: &str) -> Search {
        crate::mods::Mods::shipped().search(chosen)
    }

    fn question(typed: &str) -> Option<Question> {
        Question::of(typed, &search("ddg"))
    }

    fn engine(bang: &str) -> Arc<SearchEngine> {
        search(bang).chosen().clone()
    }

    /// The searches an answer to `typed` suggests.
    fn searches(typed: &str, answer: &str) -> Vec<String> {
        question(typed)
            .expect("text that may be sent")
            .answered(answer.as_bytes())
            .into_iter()
            .map(|row| match row {
                Suggestion::Go(Destination::Search { query, engine }) => {
                    assert_eq!(engine, super::tests::engine("ddg"));
                    query
                }
                other => panic!("{other:?} is not a search"),
            })
            .collect()
    }

    #[test]
    fn words_are_asked_about_at_the_chosen_engine() {
        assert_eq!(
            question(" rust book ").map(|question| question.url().to_string()),
            Some("https://duckduckgo.com/ac/?q=rust+book&type=list".into())
        );
        let asked = Question::of("café", &search("g")).expect("text that may be sent");
        assert_eq!(*asked.engine(), engine("g"));
        assert_eq!(
            asked.url(),
            "https://www.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&q=caf%C3%A9"
        );
    }

    #[test]
    fn nothing_typed_is_not_asked_about() {
        assert_eq!(question(""), None);
        assert_eq!(question("  \t "), None);
    }

    #[test]
    fn an_address_is_never_sent() {
        for typed in [
            "example.com",
            "example.com/account?token=1",
            "https://intranet.example/",
            "localhost:3000",
            "192.168.1.10",
            "file:///C:/notes.html",
            "about:blank",
        ] {
            assert_eq!(question(typed), None, "{typed}");
        }
    }

    #[test]
    fn what_names_a_place_or_a_person_is_not_sent() {
        // Enter would search for each of these: they are still not the
        // engine's to know before that.
        assert_eq!(question("C:\\Users\\ada\\notes.txt"), None);
        assert_eq!(question("notes for ada@example.org"), None);
        assert_eq!(question("ada:secret@intranet"), None);
        assert_eq!(question("~/projects/browser readme"), None);
        assert!(question("rust: the book").is_some());
    }

    #[test]
    fn a_text_with_a_bang_is_asked_about_at_the_site_it_names_once_it_is_settled() {
        let asked = |typed: &str| question(typed).map(|asked| asked.engine().bang.clone());
        // Something follows the bang: it is the site the search goes to.
        assert_eq!(asked("!w rust"), Some("w".into()));
        assert_eq!(asked("rust !w lang"), Some("w".into()));
        assert_eq!(asked("rust !w "), Some("w".into()));
        assert_eq!(asked("!g rust"), Some("g".into()));
        assert_eq!(
            question("!w rust").expect("asked").url(),
            engine("w")
                .suggestions_url_for("rust")
                .expect("it suggests")
        );
        for typed in [
            // Still being typed: `!g` is on its way to `!gh`.
            "tokio select !g",
            "tokio select !",
            "!w",
            // No bang the browser knows, but one the user means.
            "!nope cats",
            // Which one is meant is not known.
            "!w !g rust",
            // Nothing to search for yet.
            "!w ",
            // A site that suggests nothing is not asked, nor another for it.
            "!gh tokio",
        ] {
            assert_eq!(question(typed), None, "{typed}");
        }
        // A mark that starts no word is only a mark.
        assert!(question("hello world!").is_some());
    }

    #[test]
    fn a_text_too_long_to_complete_is_not_sent() {
        let longest = "é".repeat(LENGTH);
        assert!(question(&longest).is_some());
        assert_eq!(question(&format!("{longest}é")), None);
        // The blanks around it are not part of it.
        assert!(question(&format!("  {longest}  ")).is_some());
    }

    #[test]
    fn an_engine_that_suggests_nothing_is_not_asked() {
        for bang in ["gh", "yt", "mdn", "crates", "npm"] {
            assert_eq!(Question::of("rust", &search(bang)), None, "{bang}");
        }
    }

    #[test]
    fn an_answer_suggests_searches_on_the_engine_asked() {
        let asked = Question::of("ru", &search("w")).expect("text that may be sent");
        assert_eq!(
            asked.answered(br#"["ru", ["Rust", "Ruby"]]"#),
            [
                Suggestion::Go(Destination::Search {
                    query: "Rust".into(),
                    engine: engine("w")
                }),
                Suggestion::Go(Destination::Search {
                    query: "Ruby".into(),
                    engine: engine("w")
                }),
            ]
        );
    }

    #[test]
    fn what_an_engine_adds_to_its_answer_is_left() {
        // As Google answers.
        assert_eq!(
            searches(
                "café pa",
                r#"["café pa",["café paris","café pascal"],[],{"google:suggestsubtypes":[[512],[512]]}]"#
            ),
            ["café paris", "café pascal"]
        );
        // As Wikipedia answers.
        assert_eq!(
            searches(
                "rust",
                r#"["rust",["Rust (programming language)"],[""],["https://en.wikipedia.org/wiki/Rust_(programming_language)"]]"#
            ),
            ["Rust (programming language)"]
        );
    }

    #[test]
    fn a_search_suggested_earlier_may_still_complete_what_is_typed() {
        let asked = question("rust lan").expect("text that may be sent");
        let row = |query: &str, bang: &str| {
            Suggestion::Go(Destination::Search {
                query: query.into(),
                engine: engine(bang),
            })
        };
        assert!(asked.is_completed_by(&row("Rust Language", "ddg")));
        assert!(!asked.is_completed_by(&row("rust labs", "ddg")));
        // What is typed has its own row.
        assert!(!asked.is_completed_by(&row("rust lan", "ddg")));
        // Another engine's searches are not this one's.
        assert!(!asked.is_completed_by(&row("rust language", "g")));
    }

    #[test]
    fn what_was_typed_is_not_suggested_again() {
        assert_eq!(
            searches(
                "Rust Book",
                r#"["rust book", ["rust book", "rust book pdf"]]"#
            ),
            ["rust book pdf"]
        );
        // Nor is a search suggested twice.
        assert_eq!(
            searches("ru", r#"["ru", ["rust", "Rust", " rust ", "ruby"]]"#),
            ["rust", "ruby"]
        );
    }

    #[test]
    fn what_no_row_could_show_is_left_out() {
        let long = "a".repeat(LENGTH + 1);
        let answer = format!(r#"["a", ["", "   ", "a\nb", "{long}", " apple "]]"#);
        assert_eq!(searches("a", &answer), ["apple"]);
    }

    #[test]
    fn no_more_searches_are_taken_than_the_bar_has_room_for() {
        let answer = r#"["a", ["a1", "a2", "a3", "a4", "a5", "a6", "a7"]]"#;
        assert_eq!(searches("a", answer), ["a1", "a2", "a3", "a4", "a5"]);
        // What is left out does not count.
        let answer = r#"["a", ["a", "", "a1", "a2", "a3", "a4", "a5", "a6"]]"#;
        assert_eq!(searches("a", answer), ["a1", "a2", "a3", "a4", "a5"]);
    }

    #[test]
    fn anything_but_an_answer_suggests_nothing() {
        for answer in [
            "",
            "not found",
            "<!DOCTYPE html><title>Error</title>",
            "null",
            "{}",
            r#"{"rust": ["rust book"]}"#,
            "[]",
            r#"["rust"]"#,
            r#"["rust", "rust book"]"#,
            r#"[["rust book"], "rust"]"#,
            r#"[1, ["rust book"]]"#,
            // One search that is not text spoils the list.
            r#"["rust", ["rust book", 3]]"#,
            r#"["rust", [["rust book"]]]"#,
            // Cut short on its way.
            r#"["rust", ["rust book", "rust b"#,
            // As a script and not as data.
            r#"window.suggested(["rust", ["rust book"]])"#,
        ] {
            assert_eq!(searches("rust", answer), [""; 0], "{answer}");
        }
        // Text that is not UTF-8.
        let asked = question("caf").expect("text that may be sent");
        assert_eq!(asked.answered(b"[\"caf\", [\"caf\xE9\"]]"), []);
    }
}
