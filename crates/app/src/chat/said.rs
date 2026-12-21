//! What the agent the chat talks to said, as the chat takes it: from a
//! coding agent through the Agent Client Protocol (see [`super::agents`]),
//! or from Claude through the Messages API with the user's key (see
//! [`super::api`]).

use serde_json::Value;

/// One thing the agent said, as the chat takes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// A piece of text of the answer, as it is written, in the message
    /// named.
    Text { message: String, text: String },
    /// A whole block of text of the answer, once written.
    TextDone { message: String, text: String },
    /// The agent calls a tool.
    ToolCalled {
        id: String,
        name: String,
        input: Value,
    },
    /// A tool answered.
    ToolAnswered {
        id: String,
        failed: bool,
        text: String,
    },
    /// The turn ended.
    Ended {
        failed: bool,
        /// The answer's last text, or why it failed.
        text: String,
        cost_usd: Option<f64>,
    },
}
