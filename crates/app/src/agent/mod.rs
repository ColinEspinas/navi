//! AI tools controlling the browser: Claude Code, Claude Desktop or any
//! client of the Model Context Protocol, through `navi mcp`.
//!
//! - [`tools`]: what an agent may do, as tools with their schemas.
//! - [`driver`]: doing it in the browser that runs. A chat inside the
//!   browser calls it the same way, without the rest.
//! - [`mcp`] and [`relay`]: `navi mcp`, the protocol on standard input and
//!   output, each call handed to the browser over [`link`].
//! - [`service`]: the browser's side of the link: listening while the user
//!   allows it, asking the user, showing who acts, stopping it.
//!
//! Off unless the user turns it on in the settings. Private windows and
//! tabs are never reached, nor the cookies, the passwords, the history as
//! a whole or the settings.

mod consent;
pub mod driver;
mod keys;
mod link;
mod mcp;
mod mods;
mod relay;
mod service;
mod snapshot;
pub mod tools;

pub use consent::display_name;
pub use driver::{AgentTab, AgentWindow, Step};
pub use relay::CHAT_TOKEN;
pub use service::{Agent, Asks, ChatLink, answered};
pub use tools::{Ask, ToolCall};

/// Serves `navi mcp` until its client leaves, and says how it ended.
pub fn serve_mcp() -> i32 {
    relay::serve()
}

/// How the browser is added to the MCP servers of `kind`, the program that
/// runs now on the profile when it is one for trying: what to do with it,
/// and the line to run or the settings to add.
pub fn setup_line(
    kind: crate::chat::AgentKind,
    profile: Option<&std::path::Path>,
) -> (&'static str, String) {
    use crate::chat::AgentKind;
    use serde_json::json;
    let program = std::env::current_exe()
        .map(|program| program.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "navi".into());
    let profile = profile.map(|profile| profile.display().to_string());
    let env = |flag: &str| {
        profile
            .as_ref()
            .map(|profile| format!(" {flag} BROWSER_PROFILE=\"{profile}\""))
            .unwrap_or_default()
    };
    let environment = profile
        .as_ref()
        .map(|profile| json!({ "BROWSER_PROFILE": profile }));
    match kind {
        AgentKind::ClaudeCode => (
            "Run this once in a terminal. For Claude Desktop, add the same command to its MCP servers.",
            format!(
                "claude mcp add --scope user{} navi -- \"{program}\" mcp",
                env("--env")
            ),
        ),
        AgentKind::Gemini => (
            "Run this once in a terminal.",
            format!(
                "gemini mcp add --scope user{} navi \"{program}\" mcp",
                env("-e")
            ),
        ),
        AgentKind::Codex => (
            "Run this once in a terminal.",
            format!("codex mcp add{} navi -- \"{program}\" mcp", env("--env")),
        ),
        AgentKind::Cursor => {
            let mut server = json!({ "command": program, "args": ["mcp"] });
            if let Some(environment) = environment {
                server["env"] = environment;
            }
            (
                "Add this to ~/.cursor/mcp.json.",
                json!({ "mcpServers": { "navi": server } }).to_string(),
            )
        }
        AgentKind::OpenCode => {
            let mut server = json!({ "type": "local", "command": [program, "mcp"] });
            if let Some(environment) = environment {
                server["environment"] = environment;
            }
            (
                "Add this to ~/.config/opencode/opencode.json.",
                json!({ "mcp": { "navi": server } }).to_string(),
            )
        }
    }
}

#[cfg(test)]
mod setup_tests {
    use super::setup_line;
    use crate::chat::AgentKind;
    use std::path::Path;

    #[test]
    fn each_agent_is_told_how_to_add_the_browser() {
        let program = std::env::current_exe()
            .expect("this program")
            .to_string_lossy()
            .into_owned();
        let profile = Some(Path::new("/tmp/try"));
        let (_, claude) = setup_line(AgentKind::ClaudeCode, profile);
        assert_eq!(
            claude,
            format!(
                "claude mcp add --scope user --env BROWSER_PROFILE=\"/tmp/try\" navi -- \"{program}\" mcp"
            )
        );
        let (_, gemini) = setup_line(AgentKind::Gemini, None);
        assert_eq!(
            gemini,
            format!("gemini mcp add --scope user navi \"{program}\" mcp")
        );
        let (_, codex) = setup_line(AgentKind::Codex, None);
        assert_eq!(codex, format!("codex mcp add navi -- \"{program}\" mcp"));
        let (how, cursor) = setup_line(AgentKind::Cursor, profile);
        assert!(how.contains("~/.cursor/mcp.json"));
        let cursor: serde_json::Value = serde_json::from_str(&cursor).expect("JSON");
        assert_eq!(cursor["mcpServers"]["navi"]["command"], program);
        assert_eq!(cursor["mcpServers"]["navi"]["args"][0], "mcp");
        assert_eq!(
            cursor["mcpServers"]["navi"]["env"]["BROWSER_PROFILE"],
            "/tmp/try"
        );
        let (how, opencode) = setup_line(AgentKind::OpenCode, None);
        assert!(how.contains("opencode.json"));
        let opencode: serde_json::Value = serde_json::from_str(&opencode).expect("JSON");
        assert_eq!(opencode["mcp"]["navi"]["type"], "local");
        assert_eq!(opencode["mcp"]["navi"]["command"][1], "mcp");
        assert!(opencode["mcp"]["navi"].get("environment").is_none());
    }
}
