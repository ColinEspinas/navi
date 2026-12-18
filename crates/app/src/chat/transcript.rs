//! The conversation as the chat shows it: what the user asked, with the
//! tabs they shared, and what came back, as text and as steps taken in the
//! browser, while it comes.

use super::stream::Said;
use crate::agent::Ask;
use serde_json::Value;

/// The prefix Claude Code gives the tools of the browser's MCP server.
const NAVI_TOOLS: &str = "mcp__navi__";

/// The most of a page's text attached to a message, in characters.
pub const SHARED_AT_MOST: usize = 30_000;

/// The conversation.
#[derive(Default)]
pub struct Transcript {
    pub turns: Vec<Turn>,
}

/// A tab whose page went with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedTab {
    pub title: String,
    pub url: String,
}

/// One message of the user's and what came of it.
pub struct Turn {
    pub asked: String,
    pub shared: Vec<SharedTab>,
    pub parts: Vec<Part>,
    pub state: TurnState,
    /// The mods Claude wrote to in this turn, by id, once written.
    pub mods_changed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TurnState {
    /// It goes on.
    Running,
    Done,
    /// The user stopped it.
    Stopped,
    /// It could not go on, for this reason.
    Failed(String),
}

/// A part of an answer, in the order it came.
pub enum Part {
    Text {
        text: String,
        /// The message of Claude's it is of: its pieces are put together
        /// until the whole of it arrives.
        message: String,
        done: bool,
    },
    Step(Step),
    /// The user is asked to allow something.
    Asked(Asking),
}

/// A tool Claude used in the browser.
pub struct Step {
    pub id: String,
    /// The tool's name, without its server's prefix.
    pub tool: String,
    /// What was done, as the user reads it.
    pub label: String,
    pub input: Value,
    pub answer: Option<(bool, String)>,
}

/// A question put to the user in the chat, and their answer once given.
pub struct Asking {
    pub number: u64,
    pub ask: Ask,
    pub answer: Option<bool>,
}

impl Transcript {
    /// The user sent a message.
    pub fn ask(&mut self, asked: String, shared: Vec<SharedTab>) {
        self.turns.push(Turn {
            asked,
            shared,
            parts: Vec::new(),
            state: TurnState::Running,
            mods_changed: Vec::new(),
        });
    }

    /// Whether a turn goes on.
    pub fn is_running(&self) -> bool {
        self.turns
            .last()
            .is_some_and(|turn| turn.state == TurnState::Running)
    }

    /// The turn that goes on, if one does.
    fn running(&mut self) -> Option<&mut Turn> {
        self.turns
            .last_mut()
            .filter(|turn| turn.state == TurnState::Running)
    }

    /// Takes in what Claude Code said, into the turn under way.
    pub fn hear(&mut self, said: Said) {
        // A click names what it clicked, as the last reading of the page
        // has it.
        let clicked = match &said {
            Said::ToolCalled { name, input, .. } if name.ends_with("__click") => input
                .get("ref")
                .and_then(Value::as_u64)
                .and_then(|target| self.element_named(target)),
            _ => None,
        };
        let Some(turn) = self.running() else {
            return;
        };
        match said {
            Said::Started { .. } | Said::Retrying { .. } => {}
            Said::Text { message, text } => match turn.parts.last_mut() {
                Some(Part::Text {
                    text: was,
                    message: of,
                    done: false,
                }) if *of == message => was.push_str(&text),
                _ => turn.parts.push(Part::Text {
                    text,
                    message,
                    done: false,
                }),
            },
            Said::TextDone { message, text } => {
                // The whole of a block written in pieces takes their place.
                let streamed = turn.parts.iter_mut().rev().find_map(|part| match part {
                    Part::Text {
                        message: of,
                        done: done @ false,
                        text: was,
                    } if *of == message => Some((was, done)),
                    _ => None,
                });
                match streamed {
                    Some((was, done)) => {
                        *was = text;
                        *done = true;
                    }
                    None if !text.trim().is_empty() => turn.parts.push(Part::Text {
                        text,
                        message,
                        done: true,
                    }),
                    None => {}
                }
            }
            Said::ToolCalled { id, name, input } => {
                let tool = name.strip_prefix(NAVI_TOOLS).unwrap_or(&name).to_string();
                // A question to the user shows as itself.
                if tool == "ask_user" {
                    return;
                }
                turn.parts.push(Part::Step(Step {
                    label: match clicked {
                        Some(name) => format!("Clicked {}", quoted(&name)),
                        None => label(&tool, &input),
                    },
                    id,
                    tool,
                    input,
                    answer: None,
                }));
            }
            Said::ToolAnswered { id, failed, text } => {
                let step = turn.parts.iter_mut().find_map(|part| match part {
                    Part::Step(step) if step.id == id => Some(step),
                    _ => None,
                });
                if let Some(step) = step {
                    if step.tool == "write_mod_file"
                        && !failed
                        && let Some(id) = step.input.get("id").and_then(Value::as_str)
                        && !turn.mods_changed.iter().any(|changed| changed == id)
                    {
                        turn.mods_changed.push(id.to_string());
                    }
                    step.answer = Some((failed, text));
                }
            }
            Said::Ended { failed, text, .. } => {
                let answered = turn
                    .parts
                    .iter()
                    .any(|part| matches!(part, Part::Text { .. }));
                for part in &mut turn.parts {
                    if let Part::Text { done, .. } = part {
                        *done = true;
                    }
                }
                turn.state = if failed {
                    TurnState::Failed(if text.trim().is_empty() {
                        "Claude couldn't answer.".to_string()
                    } else {
                        text
                    })
                } else {
                    // An answer not written in pieces arrives whole here.
                    if !answered && !text.trim().is_empty() {
                        turn.parts.push(Part::Text {
                            text,
                            message: String::new(),
                            done: true,
                        });
                    }
                    TurnState::Done
                };
            }
        }
    }

    /// The name of element `target` in the last reading of a page.
    fn element_named(&self, target: u64) -> Option<String> {
        let page = self
            .turns
            .iter()
            .rev()
            .flat_map(|turn| turn.parts.iter().rev())
            .find_map(|part| match part {
                Part::Step(Step {
                    tool,
                    answer: Some((false, page)),
                    ..
                }) if tool == "read_page" => Some(page),
                _ => None,
            })?;
        element_name(page, target)
    }

    /// The user is asked something in the turn that goes on.
    pub fn put(&mut self, number: u64, ask: Ask) {
        if let Some(turn) = self.running() {
            turn.parts.push(Part::Asked(Asking {
                number,
                ask,
                answer: None,
            }));
        }
    }

    /// The user answered question `number`.
    pub fn answer(&mut self, number: u64, allowed: bool) {
        for turn in &mut self.turns {
            for part in &mut turn.parts {
                if let Part::Asked(asking) = part
                    && asking.number == number
                {
                    asking.answer = Some(allowed);
                }
            }
        }
    }

    /// The turn that went on ends: stopped by the user, or failed.
    pub fn end(&mut self, state: TurnState) {
        if let Some(turn) = self.running() {
            for part in &mut turn.parts {
                if let Part::Text { done, .. } = part {
                    *done = true;
                }
            }
            turn.state = state;
        }
    }
}

/// The host of an address, as the user reads it.
fn site(url: &str) -> String {
    browser_core::address::site_of(url).to_string()
}

/// What a text given to a tool reads as in a step: quoted, and cut.
fn quoted(text: &str) -> String {
    let text = text.trim();
    let mut cut: String = text.chars().take(40).collect();
    if cut.len() < text.len() {
        cut.push('…');
    }
    format!("“{cut}”")
}

/// What a step did, in words, from its tool and its input.
pub fn label(tool: &str, input: &Value) -> String {
    let text = |key: &str| input.get(key).and_then(Value::as_str).unwrap_or_default();
    match tool {
        "list_tabs" => "Looked at the open tabs".into(),
        "open_tab" => format!("Opened {}", site(text("url"))),
        "activate_tab" => "Switched tabs".into(),
        "close_tab" => "Closed a tab".into(),
        "list_windows" => "Looked at the windows".into(),
        "move_tab" => match input.get("window").filter(|window| !window.is_null()) {
            Some(_) => "Moved a tab to another window".into(),
            None => "Moved a tab to a new window".into(),
        },
        "navigate" => format!("Went to {}", site(text("url"))),
        "go_back" => "Went back".into(),
        "go_forward" => "Went forward".into(),
        "reload" => "Reloaded the page".into(),
        "read_page" => "Read the page".into(),
        "find_in_page" => format!("Looked for {}", quoted(text("text"))),
        "screenshot" => "Looked at the page".into(),
        "click" => "Clicked on the page".into(),
        "type" => format!("Typed {}", quoted(text("text"))),
        "select_option" => format!("Chose {}", quoted(text("value"))),
        "press_key" => format!("Pressed {}", text("key")),
        "scroll" => "Scrolled the page".into(),
        "wait_for" => "Waited for the page".into(),
        "list_commands" => "Looked at the commands".into(),
        "run_command" => {
            let name = text("name");
            match browser_core::Command::named(name) {
                Some(command) => format!("Ran {}", quoted(command.label())),
                None => format!("Ran {}", quoted(name)),
            }
        }
        "list_spaces" => "Looked at the spaces".into(),
        "switch_space" => "Switched spaces".into(),
        "list_mods" => "Looked at the mods".into(),
        "mod_guide" => "Read the guide to mods".into(),
        "read_mod" => format!("Read the mod {}", text("id")),
        "write_mod_file" => format!("Wrote {}/{}", text("id"), text("path")),
        "check_mod" => format!("Checked the mod {}", text("id")),
        other => format!("Used {other}"),
    }
}

/// The name `read_page` gave element `target` of a page: its line reads
/// `[12] button "Send"`.
fn element_name(page: &str, target: u64) -> Option<String> {
    let numbered = format!("[{target}] ");
    let line = page
        .lines()
        .map(str::trim_start)
        .find(|line| line.starts_with(&numbered))?;
    let start = line.find('"')? + 1;
    let end = line[start..].find('"')? + start;
    let name = line[start..end].trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// The message Claude Code is given: the pages shared, each in a tag that
/// says it is content, then what the user wrote.
pub fn with_pages(text: &str, pages: &[(SharedTab, String)]) -> String {
    let mut message = String::new();
    for (tab, page) in pages {
        let mut kept: String = page.chars().take(SHARED_AT_MOST).collect();
        if page.chars().nth(SHARED_AT_MOST).is_some() {
            kept.push('…');
        }
        let page = kept;
        let attribute = |value: &str| value.replace('"', "'").replace(['\n', '\r'], " ");
        message.push_str(&format!(
            "<shared_tab title=\"{}\" url=\"{}\">\n{}\n</shared_tab>\n\n",
            attribute(&tab.title),
            attribute(&tab.url),
            page.trim()
        ));
    }
    message.push_str(text.trim());
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text_of(turn: &Turn) -> Vec<String> {
        turn.parts
            .iter()
            .map(|part| match part {
                Part::Text { text, done, .. } => format!("{text}{}", if *done { "" } else { "…" }),
                Part::Step(step) => format!("[{}]", step.label),
                Part::Asked(asking) => format!("?{}", asking.number),
            })
            .collect()
    }

    #[test]
    fn pieces_of_text_grow_then_give_way_to_the_whole_block() {
        let mut transcript = Transcript::default();
        transcript.ask("hi".into(), vec![]);
        let piece = |text: &str| Said::Text {
            message: "m1".into(),
            text: text.into(),
        };
        transcript.hear(piece("Hel"));
        transcript.hear(piece("lo"));
        assert_eq!(text_of(&transcript.turns[0]), vec!["Hello…"]);
        transcript.hear(Said::TextDone {
            message: "m1".into(),
            text: "Hello.".into(),
        });
        transcript.hear(Said::ToolCalled {
            id: "t1".into(),
            name: "mcp__navi__read_page".into(),
            input: json!({}),
        });
        transcript.hear(Said::Text {
            message: "m2".into(),
            text: "Done".into(),
        });
        transcript.hear(Said::Ended {
            failed: false,
            text: "Done".into(),
            cost_usd: None,
        });
        assert_eq!(
            text_of(&transcript.turns[0]),
            vec!["Hello.", "[Read the page]", "Done"]
        );
        assert_eq!(transcript.turns[0].state, TurnState::Done);
        assert!(!transcript.is_running());
        // What comes after the turn ended is not its.
        transcript.hear(piece("late"));
        assert_eq!(transcript.turns[0].parts.len(), 3);
    }

    #[test]
    fn an_answer_not_written_in_pieces_arrives_whole() {
        let mut transcript = Transcript::default();
        transcript.ask("hi".into(), vec![]);
        transcript.hear(Said::Ended {
            failed: false,
            text: "All of it.".into(),
            cost_usd: Some(0.01),
        });
        assert_eq!(text_of(&transcript.turns[0]), vec!["All of it."]);
    }

    #[test]
    fn a_mod_written_is_told_once_its_tool_answered_well() {
        let mut transcript = Transcript::default();
        transcript.ask("make a mod".into(), vec![]);
        for (id, path) in [("a", "mod.json"), ("b", "views/clock.js")] {
            transcript.hear(Said::ToolCalled {
                id: id.into(),
                name: "mcp__navi__write_mod_file".into(),
                input: json!({ "id": "clock", "path": path, "content": "{}" }),
            });
        }
        assert!(transcript.turns[0].mods_changed.is_empty());
        transcript.hear(Said::ToolAnswered {
            id: "a".into(),
            failed: false,
            text: "Wrote it.".into(),
        });
        transcript.hear(Said::ToolAnswered {
            id: "b".into(),
            failed: false,
            text: "Wrote it.".into(),
        });
        assert_eq!(transcript.turns[0].mods_changed, vec!["clock"]);
        assert_eq!(
            text_of(&transcript.turns[0]),
            vec!["[Wrote clock/mod.json]", "[Wrote clock/views/clock.js]"]
        );
    }

    #[test]
    fn questions_are_put_and_answered_in_the_turn() {
        let mut transcript = Transcript::default();
        transcript.ask("buy it".into(), vec![]);
        // The model's call of ask_user is shown as the question itself.
        transcript.hear(Said::ToolCalled {
            id: "q".into(),
            name: "mcp__navi__ask_user".into(),
            input: json!({ "question": "Buy" }),
        });
        transcript.put(1, Ask::Action("Buy 1 book on shop.example".into()));
        assert_eq!(text_of(&transcript.turns[0]), vec!["?1"]);
        transcript.answer(1, false);
        let Part::Asked(asking) = &transcript.turns[0].parts[0] else {
            panic!("a question");
        };
        assert_eq!(asking.answer, Some(false));
        transcript.end(TurnState::Stopped);
        assert_eq!(transcript.turns[0].state, TurnState::Stopped);
    }

    #[test]
    fn steps_are_told_in_words() {
        assert_eq!(
            label("open_tab", &json!({ "url": "https://www.example.com/a" })),
            "Opened example.com"
        );
        assert_eq!(
            label("press_key", &json!({ "key": "Enter" })),
            "Pressed Enter"
        );
        assert_eq!(
            label("run_command", &json!({ "name": "reload" })),
            "Ran “Reload”"
        );
        assert_eq!(
            label("type", &json!({ "text": "a".repeat(60) })),
            format!("Typed “{}…”", "a".repeat(40))
        );
        assert_eq!(label("teleport", &json!({})), "Used teleport");
    }

    #[test]
    fn a_click_names_what_the_page_reading_called_it() {
        let mut transcript = Transcript::default();
        transcript.ask("send it".into(), vec![]);
        transcript.hear(Said::ToolCalled {
            id: "r".into(),
            name: "mcp__navi__read_page".into(),
            input: json!({}),
        });
        transcript.hear(Said::ToolAnswered {
            id: "r".into(),
            failed: false,
            text: "# Mail\n  [1] textbox \"To\"\n  [12] button \"Send\"\n".into(),
        });
        for (id, target) in [("c", 12), ("d", 7)] {
            transcript.hear(Said::ToolCalled {
                id: id.into(),
                name: "mcp__navi__click".into(),
                input: json!({ "ref": target }),
            });
        }
        assert_eq!(
            text_of(&transcript.turns[0]),
            vec![
                "[Read the page]",
                "[Clicked “Send”]",
                "[Clicked on the page]"
            ]
        );
    }

    #[test]
    fn shared_pages_go_first_in_tags_that_say_they_are_content() {
        let tab = SharedTab {
            title: "A \"quoted\" title".into(),
            url: "https://a.example/".into(),
        };
        let message = with_pages(" Summarize this ", &[(tab, "Page text".into())]);
        assert_eq!(
            message,
            "<shared_tab title=\"A 'quoted' title\" url=\"https://a.example/\">\nPage text\n</shared_tab>\n\nSummarize this"
        );
        let long = "x".repeat(SHARED_AT_MOST + 10);
        let tab = SharedTab {
            title: "t".into(),
            url: "u".into(),
        };
        let message = with_pages("q", &[(tab, long)]);
        assert!(message.len() < SHARED_AT_MOST + 100);
        assert_eq!(with_pages("just this", &[]), "just this");
    }
}
