//! The languages the user reads and writes: what sites are told of them, and
//! what spelling is checked in.
//!
//! Left as it comes, Chromium tells every site that the user reads English
//! and checks spelling in English only, whatever the system says. The
//! application says which languages they are.
//!
//! What sites are told is one of the settings CEF starts with, and the
//! engine has no other way to it: the preference Chromium keeps the
//! languages in (`intl.accept_languages`) can be set while it runs, and
//! neither the requests nor the pages' scripts follow it. So it holds for a
//! whole run. What spelling is checked in is a preference that is followed
//! at once.

use crate::privacy::{Setting, set_preference};
use std::sync::Mutex;

/// The languages spelling is checked in
/// (components/spellcheck/browser/pref_names.h).
const SPELLED: &str = "spellcheck.dictionaries";

/// The languages spelling is checked in when the engine starts: there is no
/// profile to set them in before CEF's context is there.
static SPELLED_AT_START: Mutex<Option<Vec<String>>> = Mutex::new(None);

/// What CEF's settings take for the languages sites are told, the preferred
/// first: their names with commas between them. Empty for none, which
/// leaves Chromium's own: English.
pub fn told(languages: &[String]) -> String {
    languages.join(",")
}

/// Keeps the languages to check spelling in from the start. Called once,
/// before CEF starts.
pub fn configure(spelled: &[String]) {
    *SPELLED_AT_START
        .lock()
        .unwrap_or_else(|lock| lock.into_inner()) = Some(spelled.to_vec());
}

/// Sets the languages kept by [`configure`]. On the main thread, once CEF's
/// context is initialized.
pub fn set_at_start() {
    let spelled = SPELLED_AT_START
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .take();
    if let Some(spelled) = spelled {
        check_spelling_in(&spelled);
    }
}

/// Has Chromium check spelling in these languages, from the next word on.
/// It keeps them in the profile. On the main thread.
pub fn check_spelling_in(languages: &[String]) {
    set_preference(SPELLED, Setting::List(languages));
}
