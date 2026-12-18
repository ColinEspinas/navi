//! What decides whether a client may act: the user's word for it, kept by
//! its name, and how often it may call.

use std::time::{Duration, Instant};

/// How many calls a client may make in a burst.
const BURST: f64 = 30.;
/// How many calls a second a client may go on making.
const PER_SECOND: f64 = 10.;

/// Lets calls through at a pace: a burst, then so many a second.
#[derive(Clone, Debug)]
pub struct Limiter {
    tokens: f64,
    at: Instant,
}

impl Limiter {
    pub fn new(now: Instant) -> Self {
        Self {
            tokens: BURST,
            at: now,
        }
    }

    /// Whether a call made `now` goes through.
    pub fn allows(&mut self, now: Instant) -> bool {
        let elapsed = now.saturating_duration_since(self.at).as_secs_f64();
        self.at = now;
        self.tokens = (self.tokens + elapsed * PER_SECOND).min(BURST);
        if self.tokens >= 1. {
            self.tokens -= 1.;
            true
        } else {
            false
        }
    }
}

/// How long after its last call a client is still said to be using the
/// browser.
pub const ACTING_FOR: Duration = Duration::from_secs(12);

/// The name of a client as the user reads it: `claude-code` is Claude
/// Code. A name the client gave in words is kept as it is.
pub fn display_name(name: &str) -> String {
    let name = name.trim();
    if name.contains(' ') || name.chars().any(|c| c.is_ascii_uppercase()) {
        return name.to_string();
    }
    match name {
        "claude-ai" | "claude-desktop" => return "Claude".to_string(),
        "" => return "An AI tool".to_string(),
        _ => {}
    }
    name.split(['-', '_'])
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Who acts, as the bar over the window says it: Claude, of every client
/// of Claude's, or the client's name.
pub fn actor(name: &str) -> String {
    let shown = display_name(name);
    if shown.to_ascii_lowercase().contains("claude") {
        "Claude".to_string()
    } else {
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_goes_through_then_the_pace_holds() {
        let start = Instant::now();
        let mut limiter = Limiter::new(start);
        let through = (0..100).filter(|_| limiter.allows(start)).count();
        assert_eq!(through, BURST as usize);
        assert!(!limiter.allows(start));
        assert!(limiter.allows(start + Duration::from_millis(150)));
        assert!(!limiter.allows(start + Duration::from_millis(150)));
    }

    #[test]
    fn clients_are_named_in_words() {
        assert_eq!(display_name("claude-code"), "Claude Code");
        assert_eq!(display_name("claude-ai"), "Claude");
        assert_eq!(display_name("Cursor"), "Cursor");
        assert_eq!(display_name("my_agent"), "My Agent");
        assert_eq!(display_name(""), "An AI tool");
        assert_eq!(actor("claude-code"), "Claude");
        assert_eq!(actor("Claude"), "Claude");
        assert_eq!(actor("cursor-vscode"), "Cursor Vscode");
    }
}
