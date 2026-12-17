//! What the search engine suggests for the text in the command bar: what is
//! to be asked, what was asked, and what came back.
//!
//! Whether a text may be sent at all is not decided here: the shell hands
//! over the [`Question`] that the text makes, or none. From there on, this
//! is what keeps the engine from being asked more than it needs to be, and
//! the bar from showing what was suggested for another text:
//!
//! - a question is asked once the user stopped typing for a moment, so that
//!   not every key is sent;
//! - an answer counts only for the text the bar still holds, and what it
//!   suggested stays only while it completes what is typed since, until
//!   the engine answers for that: the list does not empty at every key;
//! - nothing is kept of a text that left the bar.

use browser_core::{search_suggestions::Question, suggest::Suggestion};
use engine::{FetchError, FetchId};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

/// How long the user has stopped typing for before the engine is asked.
pub const PAUSE: Duration = Duration::from_millis(150);

/// The fetches made here are numbered from this on. The blocker numbers the
/// fetches of its lists from one: the two never meet.
const FIRST_FETCH: u64 = 1 << 63;

/// How many fetches were made, by the command bars of every window: each
/// fetch has a number no other window's has, so the answer to it is told to
/// them all and taken by the one that asked.
static FETCHES: AtomicU64 = AtomicU64::new(0);

/// One wait for the user to stop typing, to hand back when it is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pause(u64);

#[derive(Default)]
pub struct SearchSuggestions {
    /// What the text in the bar asks, and how far the asking went. `None`
    /// when the bar is closed or its text may not be sent.
    asking: Option<Asking>,
    /// How many pauses were begun.
    pauses: u64,
}

struct Asking {
    question: Question,
    progress: Progress,
    /// What was suggested for an earlier text and still completes this
    /// one: shown until the engine answers for this one.
    earlier: Vec<Suggestion>,
}

enum Progress {
    /// The user may still be typing: this pause is waited out first.
    Pausing(Pause),
    /// The engine was asked, in this fetch.
    Fetching(FetchId),
    /// The rows made of the answer. None when the engine suggested nothing,
    /// or was not reached.
    Answered(Vec<Suggestion>),
}

impl SearchSuggestions {
    /// Whether `fetch` is one made here, and so one to hand to
    /// [`Self::fetched`].
    pub fn asked(fetch: FetchId) -> bool {
        fetch.0 >= FIRST_FETCH
    }

    /// The text in the bar now makes `question`, or none when it may not be
    /// sent. What was in hand for another text is forgotten: its answer, if
    /// one still comes, is not heard.
    ///
    /// Returns the pause to wait [`PAUSE`] for and then hand to
    /// [`Self::pause_over`]. `None` when there is nothing to wait for:
    /// nothing to ask, or the question is the one already in hand.
    pub fn typed(&mut self, question: Option<Question>) -> Option<Pause> {
        let Some(question) = question else {
            self.asking = None;
            return None;
        };
        if self
            .asking
            .as_ref()
            .is_some_and(|asking| asking.question == question)
        {
            return None;
        }
        self.pauses += 1;
        let pause = Pause(self.pauses);
        let earlier = self
            .rows()
            .iter()
            .filter(|row| question.is_completed_by(row))
            .cloned()
            .collect();
        self.asking = Some(Asking {
            question,
            progress: Progress::Pausing(pause),
            earlier,
        });
        Some(pause)
    }

    /// `pause` was waited out. Returns the fetch to make, and the question
    /// to make it with. `None` when the text changed or left the bar
    /// meanwhile: nothing is sent of it.
    pub fn pause_over(&mut self, pause: Pause) -> Option<(FetchId, &Question)> {
        let asking = self.asking.as_mut().filter(
            |asking| matches!(asking.progress, Progress::Pausing(waited) if waited == pause),
        )?;
        let fetch = FetchId(FIRST_FETCH + FETCHES.fetch_add(1, Ordering::Relaxed) + 1);
        asking.progress = Progress::Fetching(fetch);
        Some((fetch, &asking.question))
    }

    /// Takes what the engine fetched for `fetch`. Returns the rows it adds
    /// to those the bar shows: none for the answer to a text the bar no
    /// longer holds, for one that suggests nothing and for a fetch that
    /// failed. Either way, [`Self::rows`] are from then on the searches to
    /// show.
    pub fn fetched(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
    ) -> &[Suggestion] {
        let Some(asking) = self
            .asking
            .as_mut()
            .filter(|asking| matches!(asking.progress, Progress::Fetching(made) if made == fetch))
        else {
            return &[];
        };
        let engine = asking.question.engine().name.clone();
        let rows = match result {
            Ok(answer) => {
                let rows = asking.question.answered(&answer);
                log::debug!("{engine} suggests {} searches", rows.len());
                rows
            }
            // The bar goes on with the rows it has. The text is not asked
            // about again until it changes.
            Err(error) => {
                log::debug!("{engine} did not say what it suggests: {error}");
                Vec::new()
            }
        };
        asking.progress = Progress::Answered(rows);
        self.rows()
    }

    /// The searches to show for the text in the bar: what the engine
    /// suggested for it, and until it answered, what it suggested before
    /// that still completes the text.
    pub fn rows(&self) -> &[Suggestion] {
        match &self.asking {
            Some(Asking {
                progress: Progress::Answered(rows),
                ..
            }) => rows,
            Some(asking) => &asking.earlier,
            None => &[],
        }
    }

    /// The bar closed: nothing is kept of what was typed in it, and nothing
    /// more is asked or heard about it.
    pub fn forget(&mut self) {
        self.asking = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{
        address::{Destination, Search},
        mods::Mods,
    };

    /// The engines the browser comes with, as it starts.
    fn shipped() -> Search {
        Mods::shipped().search("ddg")
    }

    fn question(typed: &str) -> Option<Question> {
        Some(Question::of(typed, &shipped()).expect("text that may be sent"))
    }

    fn answer(searches: &[&str]) -> Result<Vec<u8>, FetchError> {
        let searches: Vec<String> = searches.iter().map(|one| format!("\"{one}\"")).collect();
        Ok(format!("[\"\", [{}]]", searches.join(", ")).into_bytes())
    }

    fn search(query: &str) -> Suggestion {
        Suggestion::Go(Destination::Search {
            query: query.into(),
            engine: shipped().chosen().clone(),
        })
    }

    /// Types `typed` and waits the pause out: the fetch that asks about it.
    fn ask(suggestions: &mut SearchSuggestions, typed: &str) -> FetchId {
        let pause = suggestions.typed(question(typed)).expect("a new question");
        let (fetch, _) = suggestions.pause_over(pause).expect("a question to ask");
        fetch
    }

    #[test]
    fn what_still_completes_the_text_stays_until_the_engine_answers_for_it() {
        let mut suggestions = SearchSuggestions::default();
        let fetch = ask(&mut suggestions, "rust la");
        suggestions.fetched(
            fetch,
            answer(&["rust language", "rust labs", "rust lang book"]),
        );

        // One more letter: what no longer completes the text goes at once.
        let pause = suggestions
            .typed(question("rust lan"))
            .expect("a new question");
        let kept = [search("rust language"), search("rust lang book")];
        assert_eq!(suggestions.rows(), kept);
        let (fetch, _) = suggestions.pause_over(pause).expect("a question to ask");
        assert_eq!(suggestions.rows(), kept);
        // And a letter more, before the engine answered: of what was kept.
        let pause = suggestions
            .typed(question("rust lang"))
            .expect("a new question");
        assert_eq!(suggestions.rows(), kept);
        // The answer to the text in between is not heard.
        suggestions.fetched(fetch, answer(&["rust lane"]));
        assert_eq!(suggestions.rows(), kept);

        // The engine's answer takes their place, even one that is empty.
        let (fetch, _) = suggestions.pause_over(pause).expect("a question to ask");
        suggestions.fetched(fetch, answer(&[]));
        assert_eq!(suggestions.rows(), []);
    }

    #[test]
    fn the_engine_is_asked_once_the_user_stopped_typing() {
        let mut suggestions = SearchSuggestions::default();
        let pause = suggestions.typed(question("rust")).expect("a new question");
        assert_eq!(suggestions.rows(), []);
        let (fetch, asked) = suggestions.pause_over(pause).expect("a question to ask");
        assert!(SearchSuggestions::asked(fetch));
        assert_eq!(asked.url(), "https://duckduckgo.com/ac/?q=rust&type=list");
        assert_eq!(suggestions.rows(), []);

        assert_eq!(
            suggestions.fetched(fetch, answer(&["rust book", "rust lang"])),
            [search("rust book"), search("rust lang")]
        );
        assert_eq!(
            suggestions.rows(),
            [search("rust book"), search("rust lang")]
        );
    }

    #[test]
    fn what_is_typed_on_the_way_to_a_text_is_not_sent() {
        let mut suggestions = SearchSuggestions::default();
        let first = suggestions.typed(question("ru")).expect("a new question");
        let second = suggestions.typed(question("rus")).expect("a new question");
        let third = suggestions.typed(question("rust")).expect("a new question");
        assert!(suggestions.pause_over(first).is_none());
        assert!(suggestions.pause_over(second).is_none());
        let (_, asked) = suggestions.pause_over(third).expect("a question to ask");
        assert_eq!(asked.url(), "https://duckduckgo.com/ac/?q=rust&type=list");
    }

    #[test]
    fn a_text_is_asked_about_once() {
        let mut suggestions = SearchSuggestions::default();
        let pause = suggestions.typed(question("rust")).expect("a new question");
        // The bar offers its rows again for the same text, or for the same
        // text with a blank after it.
        assert_eq!(suggestions.typed(question("rust")), None);
        assert_eq!(suggestions.typed(question("rust ")), None);
        let (fetch, _) = suggestions.pause_over(pause).expect("a question to ask");
        assert!(suggestions.pause_over(pause).is_none());
        assert_eq!(suggestions.typed(question("rust")), None);

        suggestions.fetched(fetch, answer(&["rust book"]));
        assert_eq!(suggestions.typed(question("rust")), None);
        assert_eq!(suggestions.rows(), [search("rust book")]);
        // An answer that comes twice adds nothing.
        assert_eq!(suggestions.fetched(fetch, answer(&["rust lang"])), []);
        assert_eq!(suggestions.rows(), [search("rust book")]);
    }

    #[test]
    fn the_answer_to_an_older_text_is_not_heard() {
        let mut suggestions = SearchSuggestions::default();
        let older = ask(&mut suggestions, "rus");
        let pause = suggestions.typed(question("rust")).expect("a new question");
        // While the pause for the newer text is waited out.
        assert_eq!(suggestions.fetched(older, answer(&["russia"])), []);
        assert_eq!(suggestions.rows(), []);
        // And while the newer text is asked about.
        let (newer, _) = suggestions.pause_over(pause).expect("a question to ask");
        assert_ne!(older, newer);
        assert_eq!(suggestions.fetched(older, answer(&["russia"])), []);
        assert_eq!(suggestions.rows(), []);

        assert_eq!(
            suggestions.fetched(newer, answer(&["rust book"])),
            [search("rust book")]
        );
        // Nor after the newer one was answered.
        assert_eq!(suggestions.fetched(older, answer(&["russia"])), []);
        assert_eq!(suggestions.rows(), [search("rust book")]);
    }

    #[test]
    fn what_was_suggested_goes_with_the_text_it_was_for() {
        let mut suggestions = SearchSuggestions::default();
        let fetch = ask(&mut suggestions, "rust");
        suggestions.fetched(fetch, answer(&["rust book"]));
        assert!(suggestions.typed(question("rusty")).is_some());
        assert_eq!(suggestions.rows(), []);
        suggestions.forget();
        let fetch = ask(&mut suggestions, "rust");
        suggestions.fetched(fetch, answer(&["rust book"]));
        assert!(suggestions.typed(question("rusty")).is_some());
        // Typed again, the text is asked about again.
        assert!(suggestions.typed(question("rust")).is_some());
        assert_eq!(suggestions.rows(), []);
    }

    #[test]
    fn a_text_that_may_not_be_sent_ends_the_asking() {
        let mut suggestions = SearchSuggestions::default();
        let pause = suggestions.typed(question("exa")).expect("a new question");
        // The text became an address, or the tab in view is private.
        assert_eq!(suggestions.typed(None), None);
        assert!(suggestions.pause_over(pause).is_none());

        let fetch = ask(&mut suggestions, "exa");
        assert_eq!(suggestions.typed(None), None);
        assert_eq!(suggestions.fetched(fetch, answer(&["example"])), []);
        assert_eq!(suggestions.rows(), []);
    }

    #[test]
    fn nothing_is_kept_once_the_bar_closed() {
        let mut suggestions = SearchSuggestions::default();
        let pause = suggestions.typed(question("rust")).expect("a new question");
        suggestions.forget();
        assert!(suggestions.pause_over(pause).is_none());

        let fetch = ask(&mut suggestions, "rust");
        suggestions.forget();
        assert_eq!(suggestions.fetched(fetch, answer(&["rust book"])), []);
        assert_eq!(suggestions.rows(), []);

        let fetch = ask(&mut suggestions, "rust");
        suggestions.fetched(fetch, answer(&["rust book"]));
        suggestions.forget();
        assert_eq!(suggestions.rows(), []);
        // The bar opened again on the same text asks again.
        assert!(suggestions.typed(question("rust")).is_some());
    }

    #[test]
    fn a_fetch_that_failed_suggests_nothing() {
        let mut suggestions = SearchSuggestions::default();
        for error in [
            FetchError::Network,
            FetchError::Status(429),
            FetchError::TooLarge,
        ] {
            let fetch = ask(&mut suggestions, "rust");
            assert_eq!(suggestions.fetched(fetch, Err(error)), []);
            assert_eq!(suggestions.rows(), []);
            // The same text is not asked about over and over.
            assert_eq!(suggestions.typed(question("rust")), None);
            suggestions.forget();
        }
        // Nor does an answer that is not one.
        let fetch = ask(&mut suggestions, "rust");
        assert_eq!(
            suggestions.fetched(fetch, Ok(b"<html>Too many requests".to_vec())),
            []
        );
    }

    #[test]
    fn its_fetches_are_never_the_blockers() {
        let mut suggestions = SearchSuggestions::default();
        let first = ask(&mut suggestions, "rust");
        let second = ask(&mut suggestions, "rusty");
        assert_ne!(first, second);
        assert!(SearchSuggestions::asked(first) && SearchSuggestions::asked(second));
        // The blocker counts its own from one.
        assert!(!SearchSuggestions::asked(FetchId(1)));
        assert!(!SearchSuggestions::asked(FetchId(4096)));
        // One that is not from here changes nothing.
        suggestions.fetched(FetchId(1), answer(&["rust book"]));
        assert_eq!(suggestions.rows(), []);
    }
}
