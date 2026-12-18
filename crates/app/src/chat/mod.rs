//! The chat with Claude beside the page, run by the user's own Claude
//! Code, or with their API key: see docs/adr/0002-chat-through-claude-code.md.

mod api;
mod api_http;
mod api_key;
mod claude_code;
mod markdown;
mod mention;
mod panel;
mod stream;
mod transcript;

pub use api::{DEFAULT_MODEL, MODELS, QUICK_MODEL, ask_once, one_shot_request};
pub use api_http::{EngineTransport, answered, received};
pub use api_key::{ApiKeyStore, kept_where};
pub use claude_code::find as find_claude_code;
pub use mention::TabChoice;
pub use panel::{ActiveTab, Chat, ChatEvent, Here, Way, way};
