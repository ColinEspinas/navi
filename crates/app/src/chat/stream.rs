//! What Claude Code says on its standard output when it runs headless with
//! `--output-format stream-json`: a JSON object a line, read here into what
//! the chat shows.
//!
//! The lines the chat makes use of:
//!
//! - `system`/`init`: the session started, with its model and whether the
//!   browser's tools connected;
//! - `stream_event`: pieces of the answer as they are written
//!   (`--include-partial-messages`): a message starts, its text grows;
//! - `assistant`: a block of the answer once written: text, or a call of a
//!   tool;
//! - `user`: what a tool answered;
//! - `result`: the turn ended, well or not, and what it cost.
//!
//! Anything else (hooks, status, retries, a line it does not know) is let
//! be: a newer Claude Code may say more than this reads.

use serde_json::Value;

/// One thing Claude Code said, as the chat takes it.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    /// The session started.
    Started {
        model: String,
        /// The browser's tools are there for Claude to use.
        tools_connected: bool,
    },
    /// A piece of text of the answer, as it is written, in the message
    /// named.
    Text { message: String, text: String },
    /// A whole block of text of the answer, once written.
    TextDone { message: String, text: String },
    /// Claude calls a tool.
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
    /// A request failed, and is tried again.
    Retrying { attempt: u64, error: String },
    /// The turn ended.
    Ended {
        failed: bool,
        /// The answer's last text, or why it failed.
        text: String,
        cost_usd: Option<f64>,
    },
}

/// Reads Claude Code's lines, one at a time: the pieces of text name the
/// message they belong to, which only the line that started it says.
#[derive(Default)]
pub struct Reader {
    message: String,
}

fn text_of(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The text of a tool's answer: a string, or blocks of which the text ones
/// are kept.
fn answer_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(blocks)) => blocks
            .iter()
            .filter_map(|block| match block.get("type")?.as_str()? {
                "text" => block.get("text")?.as_str().map(str::to_string),
                "image" => Some("[a picture]".to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

impl Reader {
    /// What `line` says, in order: an answer's message may hold more than
    /// one block.
    pub fn read(&mut self, line: &str) -> Vec<Said> {
        let Ok(line) = serde_json::from_str::<Value>(line.trim()) else {
            return Vec::new();
        };
        // What a sub-agent says is its own run's, not the answer's.
        if line
            .get("parent_tool_use_id")
            .is_some_and(|parent| !parent.is_null())
        {
            return Vec::new();
        }
        match line.get("type").and_then(Value::as_str) {
            Some("system") => self.system(&line),
            Some("stream_event") => self.event(line.get("event").unwrap_or(&Value::Null)),
            Some("assistant") => Self::assistant(&line),
            Some("user") => Self::tool_answers(&line),
            Some("result") => vec![Said::Ended {
                failed: line
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || line
                        .get("subtype")
                        .and_then(Value::as_str)
                        .is_some_and(|subtype| subtype.starts_with("error")),
                text: line
                    .get("result")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .or_else(|| {
                        line.get("errors").and_then(Value::as_array).map(|errors| {
                            errors
                                .iter()
                                .filter_map(Value::as_str)
                                .collect::<Vec<_>>()
                                .join(" ")
                        })
                    })
                    .unwrap_or_default(),
                cost_usd: line.get("total_cost_usd").and_then(Value::as_f64),
            }],
            _ => Vec::new(),
        }
    }

    fn system(&mut self, line: &Value) -> Vec<Said> {
        match line.get("subtype").and_then(Value::as_str) {
            Some("init") => vec![Said::Started {
                model: text_of(line.get("model")),
                tools_connected: line
                    .get("mcp_servers")
                    .and_then(Value::as_array)
                    .is_some_and(|servers| {
                        servers.iter().any(|server| {
                            server.get("name").and_then(Value::as_str) == Some("navi")
                                && server.get("status").and_then(Value::as_str) == Some("connected")
                        })
                    }),
            }],
            Some("api_retry") => vec![Said::Retrying {
                attempt: line.get("attempt").and_then(Value::as_u64).unwrap_or(1),
                error: text_of(line.get("error")),
            }],
            _ => Vec::new(),
        }
    }

    fn event(&mut self, event: &Value) -> Vec<Said> {
        match event.get("type").and_then(Value::as_str) {
            Some("message_start") => {
                self.message = text_of(event.pointer("/message/id"));
                Vec::new()
            }
            Some("content_block_delta") => {
                let delta = event.get("delta").unwrap_or(&Value::Null);
                if delta.get("type").and_then(Value::as_str) != Some("text_delta") {
                    return Vec::new();
                }
                let text = text_of(delta.get("text"));
                if text.is_empty() {
                    return Vec::new();
                }
                vec![Said::Text {
                    message: self.message.clone(),
                    text,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn assistant(line: &Value) -> Vec<Said> {
        let message = text_of(line.pointer("/message/id"));
        let Some(blocks) = line.pointer("/message/content").and_then(Value::as_array) else {
            return Vec::new();
        };
        blocks
            .iter()
            .filter_map(|block| match block.get("type")?.as_str()? {
                "text" => Some(Said::TextDone {
                    message: message.clone(),
                    text: text_of(block.get("text")),
                }),
                "tool_use" => Some(Said::ToolCalled {
                    id: text_of(block.get("id")),
                    name: text_of(block.get("name")),
                    input: block.get("input").cloned().unwrap_or(Value::Null),
                }),
                _ => None,
            })
            .collect()
    }

    fn tool_answers(line: &Value) -> Vec<Said> {
        let Some(blocks) = line.pointer("/message/content").and_then(Value::as_array) else {
            return Vec::new();
        };
        blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
            .map(|block| Said::ToolAnswered {
                id: text_of(block.get("tool_use_id")),
                failed: block
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                text: answer_text(block.get("content")),
            })
            .collect()
    }
}

/// The line that gives Claude Code the user's message.
pub fn user_message(text: &str) -> String {
    serde_json::json!({
        "type": "user",
        "message": { "role": "user", "content": [{ "type": "text", "text": text }] },
    })
    .to_string()
}

/// The line that asks Claude Code to stop the turn under way, keeping the
/// conversation.
pub fn interrupt(request: u64) -> String {
    serde_json::json!({
        "type": "control_request",
        "request_id": format!("navi-{request}"),
        "request": { "subtype": "interrupt" },
    })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Lines as Claude Code 2.1 writes them, cut to what is read (a real
    /// `init` holds much more).
    const RECORDED: &[&str] = &[
        r#"{"type":"system","subtype":"init","cwd":"C:\\mods","session_id":"2f23","tools":["mcp__navi__read_page"],"mcp_servers":[{"name":"navi","status":"connected","source":"dynamic"}],"model":"claude-haiku-4-5","permissionMode":"default","apiKeySource":"none","claude_code_version":"2.1.350"}"#,
        r#"{"type":"system","subtype":"status","status":"requesting","session_id":"2f23"}"#,
        r#"{"type":"stream_event","event":{"type":"message_start","message":{"id":"msg_01","type":"message","role":"assistant","content":[]}},"session_id":"2f23","parent_tool_use_id":null}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}},"session_id":"2f23","parent_tool_use_id":null}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Let me "}},"session_id":"2f23","parent_tool_use_id":null}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"read it."}},"session_id":"2f23","parent_tool_use_id":null}"#,
        r#"{"type":"assistant","message":{"id":"msg_01","role":"assistant","content":[{"type":"text","text":"Let me read it."}]},"parent_tool_use_id":null,"session_id":"2f23"}"#,
        r#"{"type":"stream_event","event":{"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{}"}},"session_id":"2f23","parent_tool_use_id":null}"#,
        r#"{"type":"assistant","message":{"id":"msg_01","role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"mcp__navi__read_page","input":{}}]},"parent_tool_use_id":null,"session_id":"2f23"}"#,
        r##"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":[{"type":"text","text":"# Example Domain"}],"is_error":false}]},"parent_tool_use_id":null,"session_id":"2f23"}"##,
        r#"{"type":"result","subtype":"success","is_error":false,"duration_ms":2310,"num_turns":2,"result":"It is the example page.","session_id":"2f23","total_cost_usd":0.0123}"#,
    ];

    #[test]
    fn a_recorded_turn_reads_as_the_chat_shows_it() {
        let mut reader = Reader::default();
        let said: Vec<Said> = RECORDED.iter().flat_map(|line| reader.read(line)).collect();
        assert_eq!(
            said,
            vec![
                Said::Started {
                    model: "claude-haiku-4-5".into(),
                    tools_connected: true
                },
                Said::Text {
                    message: "msg_01".into(),
                    text: "Let me ".into()
                },
                Said::Text {
                    message: "msg_01".into(),
                    text: "read it.".into()
                },
                Said::TextDone {
                    message: "msg_01".into(),
                    text: "Let me read it.".into()
                },
                Said::ToolCalled {
                    id: "toolu_1".into(),
                    name: "mcp__navi__read_page".into(),
                    input: json!({})
                },
                Said::ToolAnswered {
                    id: "toolu_1".into(),
                    failed: false,
                    text: "# Example Domain".into()
                },
                Said::Ended {
                    failed: false,
                    text: "It is the example page.".into(),
                    cost_usd: Some(0.0123)
                },
            ]
        );
    }

    #[test]
    fn a_failed_turn_says_why() {
        let mut reader = Reader::default();
        // As Claude Code ends a turn whose model it couldn't reach.
        let said = reader.read(
            r#"{"type":"result","subtype":"success","is_error":true,"result":"There's an issue with the selected model.","total_cost_usd":0,"api_error_status":404}"#,
        );
        assert_eq!(
            said,
            vec![Said::Ended {
                failed: true,
                text: "There's an issue with the selected model.".into(),
                cost_usd: Some(0.)
            }]
        );
        let said = reader.read(
            r#"{"type":"result","subtype":"error_during_execution","is_error":false,"errors":["Aborted."]}"#,
        );
        assert!(matches!(&said[0], Said::Ended { failed: true, text, .. } if text == "Aborted."));
    }

    #[test]
    fn what_is_not_the_answer_is_let_be() {
        let mut reader = Reader::default();
        for line in [
            "",
            "not json",
            r#"{"type":"system","subtype":"hook_started"}"#,
            r#"{"type":"control_response","response":{"subtype":"success","request_id":"navi-1"}}"#,
            // A sub-agent's words.
            r#"{"type":"assistant","message":{"id":"m","content":[{"type":"text","text":"x"}]},"parent_tool_use_id":"toolu_9"}"#,
            r#"{"type":"future_kind","what":1}"#,
        ] {
            assert!(reader.read(line).is_empty(), "{line}");
        }
        assert_eq!(
            reader.read(r#"{"type":"system","subtype":"api_retry","attempt":2,"max_retries":10,"retry_delay_ms":500,"error_status":529,"error":"overloaded"}"#),
            vec![Said::Retrying {
                attempt: 2,
                error: "overloaded".into()
            }]
        );
    }

    #[test]
    fn a_tool_s_answer_as_a_plain_string_or_with_a_picture() {
        let mut reader = Reader::default();
        let said = reader.read(
            r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"a","type":"tool_result","content":"plain","is_error":true},{"tool_use_id":"b","type":"tool_result","content":[{"type":"image","source":{}},{"type":"text","text":"shot"}]}]}}"#,
        );
        assert_eq!(
            said,
            vec![
                Said::ToolAnswered {
                    id: "a".into(),
                    failed: true,
                    text: "plain".into()
                },
                Said::ToolAnswered {
                    id: "b".into(),
                    failed: false,
                    text: "[a picture]\nshot".into()
                },
            ]
        );
    }

    #[test]
    fn the_lines_sent_are_one_json_object_each() {
        let sent: Value = serde_json::from_str(&user_message("hi\nthere")).expect("JSON");
        assert_eq!(sent["type"], "user");
        assert_eq!(sent["message"]["content"][0]["text"], "hi\nthere");
        assert!(!user_message("a\nb").contains('\n'));
        let stop: Value = serde_json::from_str(&interrupt(3)).expect("JSON");
        assert_eq!(stop["request"]["subtype"], "interrupt");
        assert_eq!(stop["request_id"], "navi-3");
    }
}
