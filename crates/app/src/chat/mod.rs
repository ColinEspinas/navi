//! The chat beside the page, run by the user's own coding agent (Claude
//! Code, Gemini CLI, Cursor, opencode or Codex, every one through the Agent
//! Client Protocol), or with their Anthropic API key: see docs/adr/0002-chat-through-claude-code.md and
//! docs/adr/0007-chat-with-any-coding-agent.md.

mod agents;
mod api;
mod api_http;
mod api_key;
mod chats;
mod installs;
mod instructions;
mod markdown;
mod mention;
mod panel;
mod said;
mod transcript;

pub use agents::install::{saved as agent_saved, saving as agent_saving};
pub use agents::{AgentKind, Brief, ConfigOption, System as Programs, ask as ask_agent, quickest};
pub use api::{MODELS, QUICK_MODEL, ask_once, one_shot_request};
pub use api_http::{EngineTransport, answered, received};
pub use api_key::{ApiKeyStore, kept_where};
pub use chats::Chats;
pub use installs::{AgentSetup, Installs, InstallsEvent};
pub use mention::TabChoice;
pub use panel::{ActiveTab, ChatEvent, Here, Way, way_among, without_shared_prefix};
