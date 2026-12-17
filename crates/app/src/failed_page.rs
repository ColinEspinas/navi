//! What stands in the page area in place of a page that could not be
//! loaded: why, who was not reached, and the one thing to do about it here,
//! which is to try again. The address that failed stays in the address
//! field, where a mistake in it is corrected.
//!
//! It is made as what is said of a page that stopped working is (see
//! `stopped_page`), and the page area sets it in the same place. It shows
//! what it is given and reports the press of its button as an [`Intent`].

use crate::{
    navigation::shortcut,
    shell::{Intent, IntentHandler},
};
use browser_core::{Command, Keymap, address, session::LoadFailure};
use fndn::{Button, ButtonSize, ButtonVariant, EmptyState, EmptyStateSize, IconName, Kbd, Shape};
use gpui::{App, IntoElement, RenderOnce, SharedString, Window, prelude::FluentBuilder as _};

/// The most letters of an address the hint spells out: an address without a
/// site may be as long as a document.
const NAMED_AT_MOST: usize = 64;

#[derive(IntoElement)]
pub struct FailedPage {
    failure: LoadFailure,
    /// Who was not reached, as the hint names them.
    who: String,
    /// The keys that reload, shown beside the button that tries again.
    reload: Option<SharedString>,
    on_intent: IntentHandler,
}

impl FailedPage {
    /// `url` is the address that could not be loaded.
    pub fn new(failure: LoadFailure, url: &str, keymap: &Keymap, on_intent: IntentHandler) -> Self {
        Self {
            failure,
            who: who(url),
            reload: shortcut(keymap, Command::Reload),
            on_intent,
        }
    }
}

/// Who an address leads to, as the hint names them: its site, with the port
/// when it has one, and never what the address carries to sign in with. An
/// address without a site, such as a file's, names itself, cut short where
/// it is long.
pub fn who(url: &str) -> String {
    let named = match address::site_of(url) {
        "" => address::display(url),
        site => site,
    };
    if named.is_empty() {
        return "this address".into();
    }
    match named.char_indices().nth(NAMED_AT_MOST) {
        Some((cut, _)) => format!("{}…", &named[..cut]),
        None => named.into(),
    }
}

/// What is said of a page that could not be loaded: what happened, then,
/// naming `who` was not reached, what can be done. Nothing of what the
/// engine calls the error is said, and no way is offered around a site that
/// could not be trusted.
pub fn words(failure: LoadFailure, who: &str) -> (&'static str, String) {
    match failure {
        LoadFailure::NoConnection => (
            "There is no connection",
            format!("Without one, {who} cannot be reached. Check the network, then try again."),
        ),
        LoadFailure::UnknownName => (
            "This site was not found",
            format!("Nothing is known by the name {who}. Check the address for a mistake."),
        ),
        LoadFailure::Refused => (
            "This site refused the connection",
            format!(
                "Nothing at {who} takes connections. The site may be down: try again in a moment."
            ),
        ),
        LoadFailure::TimedOut => (
            "This site took too long to answer",
            format!(
                "No answer came from {who} in time. The site may be busy: try again in a moment."
            ),
        ),
        LoadFailure::Untrusted => (
            "This site's certificate is not trusted",
            format!("Nothing proves that what answered is {who}, so the page was not loaded."),
        ),
        LoadFailure::NotAllowed => (
            "This address is not allowed",
            format!("The browser does not go to {who} this way. Check how the address is written."),
        ),
        LoadFailure::Other => (
            "This page could not be loaded",
            format!("Something went wrong on the way to {who}. Try again in a moment."),
        ),
    }
}

impl RenderOnce for FailedPage {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (title, hint) = words(self.failure, &self.who);
        let on_intent = self.on_intent;
        EmptyState::new(title)
            .size(EmptyStateSize::Block)
            .icon(IconName::Globe)
            .hint(hint)
            .action(
                Button::new("failed-page-try-again")
                    .label("Try again")
                    .variant(ButtonVariant::Outline)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| {
                        on_intent(Intent::Run(Command::Reload), window, cx)
                    }),
            )
            .when_some(self.reload, |message, keys| message.action(Kbd::new(keys)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [LoadFailure; 7] = [
        LoadFailure::NoConnection,
        LoadFailure::UnknownName,
        LoadFailure::Refused,
        LoadFailure::TimedOut,
        LoadFailure::Untrusted,
        LoadFailure::NotAllowed,
        LoadFailure::Other,
    ];

    #[test]
    fn each_reason_is_told_apart() {
        let titles: std::collections::HashSet<_> = ALL
            .iter()
            .map(|failure| words(*failure, "a.example").0)
            .collect();
        assert_eq!(titles.len(), ALL.len());
    }

    #[test]
    fn what_is_said_is_plain_and_names_who_was_not_reached() {
        for failure in ALL {
            let (title, hint) = words(failure, "a.example:8080");
            // A title is a few words, not a sentence that stops.
            assert!(!title.ends_with('.'), "{title}");
            assert!(hint.contains("a.example:8080"), "{hint}");
            assert!(hint.ends_with('.'), "{hint}");
            for text in [title, hint.as_str()] {
                assert!(!text.contains('!'), "{text}");
                // Keys are shown as keys, never written into the sentence.
                assert!(!text.contains("Ctrl") && !text.contains("F5"), "{text}");
                // The engine's words for it are for the log.
                for word in ["ERR_", "DNS", "TLS", "SSL", "HTTP", "Chromium"] {
                    assert!(!text.contains(word), "{text}");
                }
            }
        }
    }

    #[test]
    fn the_hint_says_what_can_be_done_about_it() {
        let hint = |failure| words(failure, "a.example").1.to_lowercase();
        // Trying again, named as the button is, where it may help.
        for failure in [
            LoadFailure::NoConnection,
            LoadFailure::Refused,
            LoadFailure::TimedOut,
            LoadFailure::Other,
        ] {
            assert!(hint(failure).contains("try again"), "{failure:?}");
        }
        // Correcting the address, where the address is what is wrong.
        for failure in [LoadFailure::UnknownName, LoadFailure::NotAllowed] {
            assert!(hint(failure).contains("address"), "{failure:?}");
        }
        // Nothing, where going on would be giving in.
        let untrusted = hint(LoadFailure::Untrusted);
        for way_around in ["anyway", "continue", "proceed", "try again"] {
            assert!(!untrusted.contains(way_around), "{untrusted}");
        }
    }

    #[test]
    fn a_site_is_named_with_its_port_and_without_what_signs_in() {
        assert_eq!(who("https://www.a.example/path?q=1"), "a.example");
        assert_eq!(who("http://localhost:6000/"), "localhost:6000");
        assert_eq!(who("https://me:secret@a.example/"), "a.example");
    }

    #[test]
    fn an_address_without_a_site_names_itself_cut_short() {
        assert_eq!(who("file:///C:/notes/a.html"), "file:///C:/notes/a.html");
        let long = format!("data:text/html,{}", "é".repeat(200));
        let named = who(&long);
        assert_eq!(named.chars().count(), NAMED_AT_MOST + 1);
        assert!(named.starts_with("data:text/html,é") && named.ends_with('…'));
        assert_eq!(who(""), "this address");
    }
}
