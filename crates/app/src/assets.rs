//! The files the browser brings to GPUI besides fndn's: the marks of the
//! coding agents the chat runs, each its maker's.

use gpui::{AssetSource, SharedString};
use std::borrow::Cow;

/// The marks of the agents, by their path among the assets.
const AGENTS: &[(&str, &[u8])] = &[
    (
        "agents/claude.svg",
        include_bytes!("../assets/agents/claude.svg"),
    ),
    (
        "agents/gemini.svg",
        include_bytes!("../assets/agents/gemini.svg"),
    ),
    (
        "agents/cursor.svg",
        include_bytes!("../assets/agents/cursor.svg"),
    ),
    (
        "agents/opencode.svg",
        include_bytes!("../assets/agents/opencode.svg"),
    ),
    (
        "agents/openai.svg",
        include_bytes!("../assets/agents/openai.svg"),
    ),
];

/// fndn's assets, and the browser's own.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        if let Some((_, bytes)) = AGENTS.iter().find(|(at, _)| *at == path) {
            return Ok(Some(Cow::Borrowed(bytes)));
        }
        fndn::Assets.load(path)
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        fndn::Assets.list(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_has_its_mark() {
        for kind in crate::chat::AgentKind::ALL {
            let path = kind.logo().path();
            let loaded = Assets.load(&path).expect("loaded").expect("there");
            assert!(
                std::str::from_utf8(&loaded).expect("text").contains("<svg"),
                "{path}"
            );
        }
    }
}
