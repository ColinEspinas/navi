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

/// The line that adds the browser to Claude Code: the program that runs
/// now, and the profile when it is one for trying.
pub fn setup_line(profile: Option<&std::path::Path>) -> String {
    let program = std::env::current_exe()
        .map(|program| program.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "navi".into());
    let profile = profile
        .map(|profile| format!(" --env BROWSER_PROFILE=\"{}\"", profile.display()))
        .unwrap_or_default();
    format!("claude mcp add{profile} navi -- \"{program}\" mcp")
}
