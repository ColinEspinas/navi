//! The chat beside the page, run by the user's own coding agent (Claude
//! Code, or another through the Agent Client Protocol), or with their
//! Anthropic API key: see docs/adr/0002-chat-through-claude-code.md and
//! docs/adr/0007-chat-with-any-coding-agent.md.

mod agents;
mod api;
mod api_http;
mod api_key;
mod markdown;
mod mention;
mod panel;
mod stream;
mod transcript;

pub use agents::{AgentKind, claude_code::find as find_claude_code};
pub use api::{DEFAULT_MODEL, MODELS, QUICK_MODEL, ask_once, one_shot_request};
pub use api_http::{EngineTransport, answered, received};
pub use api_key::{ApiKeyStore, kept_where};
pub use mention::TabChoice;
pub use panel::{ActiveTab, Chat, ChatEvent, Here, Way, way};
