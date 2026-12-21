//! Helpers: small things the user's own agent does beside the chat, each
//! turned on alone in the settings and off until then.
//!
//! - Tidy tab titles ([`tab_titles`]): a long title gets a short tab name.
//! - Tidy download names ([`download_names`]): a file with a name that
//!   says nothing is offered a better one, never renamed by itself.
//! - Summarize links: a peek can be summed up in three points.
//!
//! Each question goes the chat's way, as the user has it ([`model`]):
//! the coding agent they chose, asked once with none of the browser's tools
//! and none of its own, or the Messages API with their key. What each sends is in [`prompts`], and
//! said in the settings. Nothing is sent from a private tab, and nothing
//! at all while a helper is off.

pub mod download_names;
pub mod model;
pub mod prompts;
pub mod tab_titles;

pub use download_names::{DownloadNames, Source, says_nothing};

/// Which helper asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    TabTitles,
    DownloadName,
    Summary,
}

/// What a helper asks: its instructions, and the data, as JSON.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub kind: Kind,
    pub system: &'static str,
    pub text: String,
    pub max_tokens: u32,
}

/// What the user does with what a helper offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperAsk {
    /// Rename this download as offered.
    RenameDownload(browser_core::downloads::DownloadId),
    /// Keep this download's name: the offer goes.
    KeepDownloadName(browser_core::downloads::DownloadId),
}

#[cfg(test)]
pub mod test_model {
    //! A model for the tests: it answers what it is given, in order, and
    //! keeps what it was asked.

    use super::{Question, model::Model};
    use futures::{FutureExt as _, future::LocalBoxFuture};
    use std::cell::RefCell;

    #[derive(Default)]
    pub struct Scripted {
        answers: RefCell<Vec<Result<String, String>>>,
        asked: RefCell<Vec<Question>>,
    }

    impl Scripted {
        pub fn answering(answers: &[&str]) -> Self {
            Self {
                answers: RefCell::new(answers.iter().map(|a| Ok(a.to_string())).collect()),
                asked: RefCell::default(),
            }
        }

        pub fn asked(&self) -> Vec<Question> {
            self.asked.borrow().clone()
        }

        /// Asks as [`Model::ask`] does.
        pub fn ask_now(
            &self,
            question: Question,
        ) -> LocalBoxFuture<'static, Result<String, String>> {
            self.ask(question)
        }
    }

    impl Model for Scripted {
        fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
            self.asked.borrow_mut().push(question);
            let mut answers = self.answers.borrow_mut();
            let answer = if answers.is_empty() {
                Err("nothing more".to_string())
            } else {
                answers.remove(0)
            };
            async move { answer }.boxed_local()
        }
    }
}
