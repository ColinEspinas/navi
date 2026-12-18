//! The languages the user reads and writes: what sites are told of them, and
//! what spelling is checked in.
//!
//! Left as it comes, Chromium tells every site that the user reads English
//! and checks spelling in English only, whatever the system says. The
//! application says which languages they are.
//!
//! What sites are told is one of the settings CEF starts with, and one each
//! storage of pages is made with: the engine has no other way to it. The
//! preference Chromium keeps the languages in (`intl.accept_languages`) can
//! be set while it runs, and neither the requests nor the pages' scripts
//! follow it. So it holds for a whole run. What spelling is checked in is a
//! preference that is followed at once.

use crate::privacy::{Setting, set_preference};
use std::sync::{Mutex, OnceLock};

/// The languages spelling is checked in
/// (components/spellcheck/browser/pref_names.h).
pub(crate) const SPELLED: &str = "spellcheck.dictionaries";

/// The languages spelling is checked in now: given to each profile as it
/// is made (see [`crate::privacy::prepare_profile`]).
static SPELLED_NOW: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// What sites are told, as CEF takes it: see [`told`].
static TOLD: OnceLock<String> = OnceLock::new();

/// What CEF's settings take for the languages sites are told, the preferred
/// first: their names with commas between them. Empty for none, which
/// leaves Chromium's own: English.
pub fn told(languages: &[String]) -> String {
    languages.join(",")
}

/// What sites are told for the whole run, as [`configure`] was given it,
/// for a storage of pages made after the engine started.
pub(crate) fn told_now() -> &'static str {
    TOLD.get().map_or("", String::as_str)
}

/// Keeps the languages sites are told, and those to check spelling in, from
/// the start. Called once, before CEF starts.
pub fn configure(told_languages: &[String], spelled: &[String]) {
    let _ = TOLD.set(told(told_languages));
    *SPELLED_NOW.lock().unwrap_or_else(|lock| lock.into_inner()) = spelled.to_vec();
}

/// The languages spelling is checked in now.
pub(crate) fn spelled() -> Vec<String> {
    SPELLED_NOW
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .clone()
}

/// Has Chromium check spelling in these languages, from the next word on,
/// in every profile the pages use. It keeps them in each. On the main
/// thread.
pub fn check_spelling_in(languages: &[String]) {
    *SPELLED_NOW.lock().unwrap_or_else(|lock| lock.into_inner()) = languages.to_vec();
    set_preference(SPELLED, Setting::List(languages));
}
