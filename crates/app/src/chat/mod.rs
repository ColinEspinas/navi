//! The chat with Claude beside the page, run by the user's own Claude
//! Code: see docs/adr/0002-chat-through-claude-code.md.

mod claude_code;
mod markdown;
mod mention;
mod panel;
mod stream;
mod transcript;

pub use mention::TabChoice;
pub use panel::{ActiveTab, Chat, ChatEvent, Here};
