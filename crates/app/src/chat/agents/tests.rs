//! The seam, tried against fake agents: each answers the lines the chat
//! writes as the real one does, with lines recorded from it where one could
//! be run without signing in.

use super::*;
use serde_json::json;
use std::{cell::RefCell, ffi::OsString, rc::Rc};

/// What Cursor's agent 2026.09.08 answered `initialize` with, run as
/// `cursor-agent acp`.
const CURSOR_INITIALIZED: &str = r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1,"agentCapabilities":{"loadSession":true,"mcpCapabilities":{"http":true,"sse":true},"promptCapabilities":{"audio":false,"embeddedContext":false,"image":true},"sessionCapabilities":{"list":{}}},"authMethods":[{"id":"cursor_login","name":"Cursor Login","description":"Authenticate using existing Cursor login credentials. Run 'agent login' first if not logged in."}]}}"#;

/// What a fake agent answers a line the chat wrote with.
type Answers = Box<dyn FnMut(&Value) -> Vec<Value>>;

/// The lines the chat wrote, and the agent's answers waiting to be heard.
#[derive(Default)]
struct Wire {
    written: Vec<Value>,
    ended: bool,
}

struct FakeProcess {
    wire: Rc<RefCell<Wire>>,
    answers: Rc<RefCell<Answers>>,
    heard: mpsc::UnboundedSender<Heard>,
}

impl Process for FakeProcess {
    fn send(&mut self, line: &str) -> io::Result<()> {
        assert!(!line.contains('\n'), "one line: {line}");
        let line: Value = serde_json::from_str(line).expect("the chat writes JSON");
        self.wire.borrow_mut().written.push(line.clone());
        for answer in (self.answers.borrow_mut())(&line) {
            let _ = self.heard.unbounded_send(Heard::Line(answer.to_string()));
        }
        Ok(())
    }

    fn end(&mut self) {
        self.wire.borrow_mut().ended = true;
    }
}

/// Runs a fake agent in place of the program, and keeps how it was run.
struct FakeRunner {
    wire: Rc<RefCell<Wire>>,
    answers: Rc<RefCell<Answers>>,
    launched: RefCell<Vec<Launch>>,
}

impl FakeRunner {
    fn new(answers: impl FnMut(&Value) -> Vec<Value> + 'static) -> Self {
        Self {
            wire: Rc::default(),
            answers: Rc::new(RefCell::new(Box::new(answers))),
            launched: RefCell::default(),
        }
    }

    fn written(&self) -> Vec<Value> {
        self.wire.borrow().written.clone()
    }
}

impl Runner for FakeRunner {
    fn start(
        &self,
        launch: &Launch,
    ) -> io::Result<(Box<dyn Process>, mpsc::UnboundedReceiver<Heard>)> {
        self.launched.borrow_mut().push(launch.clone());
        let (heard, hearing) = mpsc::unbounded();
        Ok((
            Box::new(FakeProcess {
                wire: self.wire.clone(),
                answers: self.answers.clone(),
                heard,
            }),
            hearing,
        ))
    }
}

/// Hears what the agent said until it has said all it had to.
fn hear_all(session: &mut Session, hearing: &mut mpsc::UnboundedReceiver<Heard>) -> Vec<Event> {
    let mut events = Vec::new();
    while let Ok(heard) = hearing.try_recv() {
        match heard {
            Heard::Line(line) => events.extend(session.heard(&line)),
            Heard::Ended(_) => break,
        }
    }
    events
}

fn setup(folder: &Path) -> Setup {
    Setup {
        navi: PathBuf::from("/apps/Navi.app/Contents/MacOS/Navi"),
        trying_profile: Some(folder.join("profile")),
        folder: folder.join("mods"),
        token: "0123456789abcdef-secret-token".into(),
    }
}

fn update(update: Value) -> Value {
    json!({ "jsonrpc": "2.0", "method": "session/update", "params": { "sessionId": "s1", "update": update } })
}

fn answer(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// An agent as Cursor's ACP server answered: it calls the tool titled `tool`, once it
/// is allowed, and says what it found.
fn reading_agent(tool: &'static str) -> impl FnMut(&Value) -> Vec<Value> {
    let mut prompt: Option<Value> = None;
    move |line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![serde_json::from_str(CURSOR_INITIALIZED).expect("JSON")],
            Some("session/new") => vec![answer(&id, json!({ "sessionId": "s1" }))],
            Some("session/prompt") => {
                prompt = Some(id);
                vec![
                    update(
                        json!({ "sessionUpdate": "agent_thought_chunk", "content": { "type": "text", "text": "hmm" } }),
                    ),
                    update(
                        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "Let me " } }),
                    ),
                    update(
                        json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "read it." } }),
                    ),
                    update(
                        json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": tool, "kind": "other", "status": "pending", "rawInput": {} }),
                    ),
                    json!({ "jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
                        "sessionId": "s1",
                        "toolCall": { "toolCallId": "c1", "title": tool, "rawInput": {} },
                        "options": [
                            { "optionId": "once", "name": "Allow", "kind": "allow_once" },
                            { "optionId": "always", "name": "Always allow", "kind": "allow_always" },
                            { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                        ],
                    } }),
                ]
            }
            Some("session/cancel") => match prompt.take() {
                Some(prompt) => vec![answer(&prompt, json!({ "stopReason": "cancelled" }))],
                None => vec![],
            },
            // The user's answer to the question.
            None if id == json!(7) => {
                let allowed = line.pointer("/result/outcome/optionId") != Some(&json!("no"))
                    && line.pointer("/result/outcome/outcome") == Some(&json!("selected"));
                let prompt = prompt.take().unwrap_or(Value::Null);
                if allowed {
                    vec![
                        update(
                            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "in_progress" }),
                        ),
                        update(
                            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "completed",
                            "content": [{ "type": "content", "content": { "type": "text", "text": "# Example Domain" } }] }),
                        ),
                        update(
                            json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "It is the example page." } }),
                        ),
                        answer(&prompt, json!({ "stopReason": "end_turn" })),
                    ]
                } else {
                    vec![
                        update(
                            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "c1", "status": "failed" }),
                        ),
                        answer(&prompt, json!({ "stopReason": "end_turn" })),
                    ]
                }
            }
            _ => vec![],
        }
    }
}

fn said(events: &[Event]) -> Vec<Said> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Said(said) => Some(said.clone()),
            _ => None,
        })
        .collect()
}

fn question(events: &[Event]) -> (Question, Ask) {
    events
        .iter()
        .find_map(|event| match event {
            Event::Asked(question, ask) => Some((question.clone(), ask.clone())),
            _ => None,
        })
        .expect("a question")
}

#[test]
fn a_turn_with_an_acp_agent_reads_as_the_chat_shows_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent("read_page (navi MCP Server)"));
    let program = Path::new("/usr/local/bin/opencode");
    let (mut session, mut hearing) =
        Session::start(&runner, AgentKind::OpenCode, program, &setup(folder.path()))
            .expect("started");
    // Sent at once: the message waits for the session.
    session.send("What is this page?").expect("sent");
    let events = hear_all(&mut session, &mut hearing);

    let launched = runner.launched.borrow()[0].clone();
    assert_eq!(launched.program, program);
    assert_eq!(launched.arguments, vec![OsString::from("acp")]);
    assert_eq!(launched.folder, folder.path().join("mods"));

    let written = runner.written();
    let methods: Vec<&str> = written
        .iter()
        .filter_map(|line| line.get("method").and_then(Value::as_str))
        .collect();
    assert_eq!(methods, ["initialize", "session/new", "session/prompt"]);
    assert_eq!(written[0]["params"]["protocolVersion"], 1);
    assert_eq!(
        written[0]["params"]["clientCapabilities"]["terminal"],
        false
    );
    // The browser's tools, known by the chat's token, which goes on the
    // agent's input.
    let server = &written[1]["params"]["mcpServers"][0];
    assert_eq!(server["name"], "navi");
    assert_eq!(server["command"], "/apps/Navi.app/Contents/MacOS/Navi");
    assert_eq!(server["args"], json!(["mcp"]));
    assert!(
        server["env"].as_array().expect("env").contains(
            &json!({ "name": "NAVI_CHAT_TOKEN", "value": "0123456789abcdef-secret-token" })
        )
    );
    assert_eq!(
        written[1]["params"]["cwd"],
        json!(folder.path().join("mods"))
    );
    let prompt = &written[2]["params"];
    assert_eq!(prompt["sessionId"], "s1");
    assert!(
        prompt["prompt"][0]["text"]
            .as_str()
            .expect("instructions")
            .starts_with("You are in a chat panel inside Navi")
    );
    assert_eq!(prompt["prompt"][1]["text"], "What is this page?");

    // The browser's own tool, named as the browser's, is allowed once
    // without asking the user, as each of its calls is.
    assert!(!events.iter().any(|event| matches!(event, Event::Asked(..))));
    assert_eq!(
        runner.written()[3],
        json!({ "jsonrpc": "2.0", "id": 7, "result": { "outcome": { "outcome": "selected", "optionId": "once" } } })
    );
    assert_eq!(
        said(&events),
        vec![
            Said::Text {
                message: "acp-1".into(),
                text: "Let me ".into()
            },
            Said::Text {
                message: "acp-1".into(),
                text: "read it.".into()
            },
            Said::ToolCalled {
                id: "c1".into(),
                name: "read_page".into(),
                input: json!({})
            },
            Said::ToolAnswered {
                id: "c1".into(),
                failed: false,
                text: "# Example Domain".into()
            },
            Said::Text {
                message: "acp-1".into(),
                text: "It is the example page.".into()
            },
            Said::Ended {
                failed: false,
                text: String::new(),
                cost_usd: None
            },
        ]
    );

    // The next message goes on in the same session, without the
    // instructions again.
    session.send("And the next?").expect("sent");
    let prompt = runner.written().last().expect("a prompt").clone();
    assert_eq!(prompt["method"], "session/prompt");
    assert_eq!(prompt["params"]["prompt"].as_array().map(Vec::len), Some(1));
    session.end();
    assert!(runner.wire.borrow().ended);
}

#[test]
fn the_answers_the_user_gives_are_the_agent_s_options() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent("Write notes.md"));
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::Gemini,
        Path::new("/bin/gemini"),
        &setup(folder.path()),
    )
    .expect("started");
    assert_eq!(
        runner.launched.borrow()[0].arguments,
        vec![OsString::from("--acp")]
    );
    session.send("Read it").expect("sent");
    // A tool of the agent's own is the user's to allow.
    let (asked, ask) = question(&hear_all(&mut session, &mut hearing));
    assert!(asked.offers_always());
    assert_eq!(
        ask,
        Ask::Permission {
            tool: "Write notes.md".into(),
            input: json!({})
        }
    );
    session.answer(&asked, Answer::Deny).expect("answered");
    assert_eq!(
        runner.written().last().expect("the answer")["result"]["outcome"]["optionId"],
        "no"
    );
    let events = hear_all(&mut session, &mut hearing);
    assert!(matches!(
        &said(&events)[0],
        Said::ToolAnswered { failed: true, .. }
    ));
    // Answered twice, the second is not sent.
    let before = runner.written().len();
    session.answer(&asked, Answer::Allow).expect("nothing");
    assert_eq!(runner.written().len(), before);

    // Always, where the agent offers it; and a question without a way to
    // deny is withdrawn.
    let mut acp = acp::Acp::new(AgentKind::Gemini, &setup(folder.path()));
    let ask = |acp: &mut acp::Acp, options: Value| {
        let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": "q", "method": "session/request_permission",
            "params": { "sessionId": "s1", "toolCall": { "toolCallId": "c", "title": "Run ls" }, "options": options } }).to_string());
        question(&reading.events).0
    };
    let asked = ask(
        &mut acp,
        json!([{ "optionId": "a", "name": "Allow", "kind": "allow_once" }, { "optionId": "b", "name": "Always", "kind": "allow_always" }]),
    );
    let lines = acp.answer(&asked, Answer::AlwaysAllow);
    assert!(lines[0].contains(r#""optionId":"b""#));
    let asked = ask(
        &mut acp,
        json!([{ "optionId": "a", "name": "Allow", "kind": "allow_once" }]),
    );
    assert!(!asked.offers_always());
    let lines = acp.answer(&asked, Answer::Deny);
    assert!(lines[0].contains(r#""outcome":"cancelled""#));
}

#[test]
fn stopping_cancels_the_turn_and_its_questions() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent("Write notes.md"));
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::OpenCode,
        Path::new("/bin/opencode"),
        &setup(folder.path()),
    )
    .expect("started");
    session.send("Read it").expect("sent");
    let (asked, _) = question(&hear_all(&mut session, &mut hearing));
    session.interrupt().expect("stopped");
    let written = runner.written();
    let cancelled = &written[written.len() - 2];
    assert_eq!(cancelled["id"], 7);
    assert_eq!(cancelled["result"]["outcome"]["outcome"], "cancelled");
    assert_eq!(written[written.len() - 1]["method"], "session/cancel");
    assert_eq!(written[written.len() - 1]["params"]["sessionId"], "s1");
    // The turn ends as stopped, not failed.
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        said(&events).last(),
        Some(&Said::Ended {
            failed: false,
            text: String::new(),
            cost_usd: None
        })
    );
    // The user's answer, too late, isn't sent.
    let before = runner.written().len();
    session.answer(&asked, Answer::Allow).expect("nothing");
    assert_eq!(runner.written().len(), before);
}

#[test]
fn an_agent_no_one_signed_in_to_says_how_to_sign_in() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(|line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![serde_json::from_str(CURSOR_INITIALIZED).expect("JSON")],
            Some("session/new") => vec![json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32000, "message": "Authentication required" } })],
            _ => vec![],
        }
    });
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::OpenCode,
        Path::new("/bin/opencode"),
        &setup(folder.path()),
    )
    .expect("started");
    session.send("hi").expect("sent");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        said(&events),
        vec![Said::Ended {
            failed: true,
            text: "opencode isn't signed in. Sign in, then try again.".into(),
            cost_usd: None
        }]
    );
    // Nothing was prompted.
    assert!(
        !runner
            .written()
            .iter()
            .any(|line| line["method"] == "session/prompt")
    );
}

#[test]
fn what_the_chat_doesn_t_serve_is_refused_and_what_it_can_t_read_let_be() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::Gemini, &setup(folder.path()));
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":3,"method":"fs/read_text_file","params":{"sessionId":"s1","path":"/etc/passwd"}}"#);
    assert!(reading.events.is_empty());
    let reply: Value = serde_json::from_str(&reading.replies[0]).expect("JSON");
    assert_eq!(reply["id"], 3);
    assert_eq!(reply["error"]["code"], -32601);
    for line in [
        "",
        "not json",
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s1","update":{"sessionUpdate":"plan","entries":[]}}}"#,
        r#"{"jsonrpc":"2.0","method":"future/thing","params":{}}"#,
        r#"{"jsonrpc":"2.0","id":99,"result":{}}"#,
    ] {
        assert_eq!(acp.read(line), Reading::default(), "{line}");
    }
    // An agent that speaks another version is not gone on with.
    let opening = acp.open();
    assert!(opening[0].contains(r#""method":"initialize""#));
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":2}}"#);
    assert!(reading.replies.is_empty());
    assert!(matches!(
        &said(&reading.events)[0],
        Said::Ended { failed: true, text, .. } if text.contains("another version")
    ));
}

#[test]
fn a_stop_reason_that_isn_t_the_end_says_why() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::Codex, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    acp.read(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"x"}}"#);
    let ended = |acp: &mut acp::Acp, answer: &str| {
        let line = acp.prompt("go").pop().expect("a prompt");
        let id: Value = serde_json::from_str::<Value>(&line).expect("JSON")["id"].clone();
        said(
            &acp.read(
                &json!({ "jsonrpc": "2.0", "id": id, "result": { "stopReason": answer } })
                    .to_string(),
            )
            .events,
        )
    };
    assert!(
        matches!(&ended(&mut acp, "refusal")[0], Said::Ended { failed: true, text, .. } if text == "Codex declined to answer this.")
    );
    assert!(matches!(
        &ended(&mut acp, "max_tokens")[0],
        Said::Ended { failed: true, .. }
    ));
    assert!(matches!(
        &ended(&mut acp, "end_turn")[0],
        Said::Ended { failed: false, .. }
    ));
}

#[test]
fn claude_code_goes_through_its_adapter_as_every_agent_does() {
    let folder = tempfile::tempdir().expect("a folder");
    // As claude-agent-acp answers: the tool's own name in its `_meta`, a
    // title for people.
    let runner = FakeRunner::new(move |line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        let asks = |id: u64, name: &str, title: &str| {
            json!({ "jsonrpc": "2.0", "id": id, "method": "session/request_permission", "params": {
                "sessionId": "s1",
                "toolCall": { "toolCallId": format!("t{id}"), "title": title, "rawInput": {},
                    "_meta": { "claudeCode": { "toolName": name } } },
                "options": [
                    { "optionId": "allow", "name": "Allow", "kind": "allow_once" },
                    { "optionId": "reject", "name": "Reject", "kind": "reject_once" },
                ],
            } })
        };
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![answer(&id, json!({ "protocolVersion": 1 }))],
            Some("session/new") => vec![answer(&id, json!({ "sessionId": "s1" }))],
            Some("session/prompt") => vec![
                update(
                    json!({ "sessionUpdate": "tool_call", "toolCallId": "t1", "name": "mcp__navi__read_page", "title": "Read page", "status": "pending" }),
                ),
                asks(1, "mcp__navi__read_page", "Read page"),
            ],
            None if id == json!(1) => vec![
                update(
                    json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1", "status": "completed", "rawOutput": "# Example Domain" }),
                ),
                asks(2, "Bash", "Run ls"),
                // A bare name could be a tool of its own: it is asked.
                asks(3, "read_page", "read_page"),
            ],
            _ => vec![],
        }
    });
    let program = Path::new("/usr/local/bin/claude-agent-acp");
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::ClaudeCode,
        program,
        &setup(folder.path()),
    )
    .expect("started");
    let launched = runner.launched.borrow()[0].clone();
    assert_eq!(launched.program, program);
    assert!(launched.arguments.is_empty());
    assert_eq!(
        launched.environment,
        vec![(
            "NAVI_CHAT_TOKEN".to_string(),
            OsString::from("0123456789abcdef-secret-token")
        )]
    );

    session.send("What is this page?").expect("sent");
    let events = hear_all(&mut session, &mut hearing);
    let written = runner.written();
    assert_eq!(written[1]["params"]["mcpServers"][0]["name"], "navi");
    assert!(
        written[2]["params"]["prompt"][0]["text"]
            .as_str()
            .expect("instructions")
            .starts_with("You are in a chat panel inside Navi")
    );
    assert_eq!(
        written[3],
        json!({ "jsonrpc": "2.0", "id": 1, "result": { "outcome": { "outcome": "selected", "optionId": "allow" } } })
    );
    assert_eq!(
        said(&events)[..2],
        [
            Said::ToolCalled {
                id: "t1".into(),
                name: "read_page".into(),
                input: json!({})
            },
            Said::ToolAnswered {
                id: "t1".into(),
                failed: false,
                text: "# Example Domain".into()
            },
        ]
    );
    let asked: Vec<Ask> = events
        .iter()
        .filter_map(|event| match event {
            Event::Asked(_, ask) => Some(ask.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        asked,
        [
            Ask::Permission {
                tool: "Run ls".into(),
                input: json!({})
            },
            Ask::Permission {
                tool: "read_page".into(),
                input: json!({})
            },
        ]
    );
    drop(session);
    assert!(runner.wire.borrow().ended);
}

#[test]
fn no_agent_is_given_the_token_among_its_arguments() {
    let folder = tempfile::tempdir().expect("a folder");
    let setup = setup(folder.path());
    for kind in AgentKind::ALL {
        let launch = kind.launch(Path::new("/bin/agent"), &setup);
        assert!(
            launch
                .arguments
                .iter()
                .all(|argument| !argument.to_string_lossy().contains(&setup.token)),
            "{kind:?}"
        );
        assert!(
            launch
                .environment
                .iter()
                .any(|(name, value)| name == "NAVI_CHAT_TOKEN" && *value == *setup.token),
            "{kind:?}"
        );
    }
}

#[test]
fn agents_are_named_in_the_settings_by_their_id() {
    for kind in AgentKind::ALL {
        assert_eq!(AgentKind::of(kind.id()), Some(kind));
        assert!(kind.signed_out().starts_with(kind.name()));
    }
    assert_eq!(AgentKind::of("emacs"), None);
}

#[test]
fn the_browser_s_tools_are_known_by_the_names_agents_give_them() {
    for (title, name) in [
        ("read_page", Some("read_page")),
        ("mcp__navi__click", Some("click")),
        ("navi__open_tab", Some("open_tab")),
        ("navi/list_tabs", Some("list_tabs")),
        ("read_page (navi MCP Server)", Some("read_page")),
        ("ask_user", Some("ask_user")),
        // A shell command that names a tool is not the tool.
        ("Run read_page", None),
        ("rm -rf read_page", None),
        ("other__read_page", None),
    ] {
        let shown = acp::shown_name(title);
        match name {
            Some(name) => assert_eq!(shown, name, "{title}"),
            None => assert_eq!(shown, title, "{title}"),
        }
    }
}

#[test]
fn a_helper_s_question_is_answered_with_no_tool() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(|line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![serde_json::from_str(CURSOR_INITIALIZED).expect("JSON")],
            Some("session/new") => vec![answer(&id, json!({ "sessionId": "s1" }))],
            Some("session/prompt") => vec![
                update(
                    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "{\"name\":" } }),
                ),
                // It tries a tool of its own: refused.
                json!({ "jsonrpc": "2.0", "id": 9, "method": "session/request_permission", "params": {
                    "sessionId": "s1",
                    "toolCall": { "toolCallId": "c", "title": "Run curl example.com" },
                    "options": [
                        { "optionId": "yes", "name": "Allow", "kind": "allow_once" },
                        { "optionId": "no", "name": "Reject", "kind": "reject_once" },
                    ],
                } }),
                update(
                    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": " \"Invoice\"}" } }),
                ),
                answer(&id, json!({ "stopReason": "end_turn" })),
            ],
            _ => vec![],
        }
    });
    let answered = ask(
        &runner,
        AgentKind::OpenCode,
        Path::new("/bin/opencode"),
        folder.path(),
        &Brief {
            instructions: "Name the file.",
            question: Some("{\"file\":\"IMG_2381.pdf\"}"),
            model: None,
        },
        Duration::from_secs(5),
    )
    .map(|(answer, _)| answer);
    assert_eq!(answered, Ok("{\"name\": \"Invoice\"}".to_string()));
    let launched = runner.launched.borrow()[0].clone();
    assert_eq!(launched.arguments, vec![OsString::from("acp")]);
    assert_eq!(launched.folder, folder.path());
    // No token: it is given nothing of the browser's.
    assert!(launched.environment.is_empty());
    let written = runner.written();
    assert_eq!(written[1]["params"]["mcpServers"], json!([]));
    let prompt = &written[2]["params"]["prompt"];
    assert_eq!(prompt[0]["text"], "Name the file.");
    assert_eq!(prompt[1]["text"], "{\"file\":\"IMG_2381.pdf\"}");
    assert_eq!(
        written[3]["result"]["outcome"],
        json!({ "outcome": "selected", "optionId": "no" })
    );
    assert!(runner.wire.borrow().ended);
}

#[test]
fn a_helper_s_question_fails_plainly() {
    let folder = tempfile::tempdir().expect("a folder");
    // An agent that never answers is ended in time.
    let silent = FakeRunner::new(|_| vec![]);
    let answered = ask(
        &silent,
        AgentKind::Gemini,
        Path::new("/bin/gemini"),
        folder.path(),
        &Brief {
            instructions: "s",
            question: Some("q"),
            model: None,
        },
        Duration::from_millis(60),
    )
    .map(|(answer, _)| answer);
    assert_eq!(answered, Err("Gemini CLI took too long to answer.".into()));
    assert!(silent.wire.borrow().ended);
    // One no one signed in to says how to.
    let signed_out = FakeRunner::new(|line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![answer(&id, json!({ "protocolVersion": 1 }))],
            Some("session/new") => vec![json!({ "jsonrpc": "2.0", "id": id,
                "error": { "code": -32000, "message": "Authentication required" } })],
            _ => vec![],
        }
    });
    let answered = ask(
        &signed_out,
        AgentKind::ClaudeCode,
        Path::new("/bin/claude-agent-acp"),
        folder.path(),
        &Brief {
            instructions: "s",
            question: Some("q"),
            model: None,
        },
        Duration::from_secs(5),
    )
    .map(|(answer, _)| answer);
    assert_eq!(answered, Err(AgentKind::ClaudeCode.signed_out()));
}

#[test]
fn the_model_and_effort_an_agent_offers_are_read_and_set() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::ClaudeCode, &setup(folder.path()));
    acp.open();
    // Nothing to set before the session is there.
    assert!(acp.set_option("model", "haiku").is_empty());
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": 1, "result": { "sessionId": "s1", "configOptions": [
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "default",
          "options": [{ "value": "default", "name": "Default (Opus)" }, { "value": "haiku", "name": "Haiku" }] },
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "medium",
          "options": [{ "group": "levels", "name": "Levels", "options": [{ "value": "low", "name": "Low" }, { "value": "medium", "name": "Medium" }] }] },
        { "id": "fast", "name": "Fast", "type": "boolean", "currentValue": false },
    ] } }).to_string());
    // The session is there, then its options.
    assert_eq!(reading.events.first(), Some(&Event::Ready));
    let Some(Event::Options(options)) = reading.events.get(1) else {
        panic!("options: {:?}", reading.events);
    };
    assert_eq!(options.len(), 2, "a switch isn't a select");
    assert_eq!(options[0].category.as_deref(), Some("model"));
    assert_eq!(options[0].current, "default");
    assert_eq!(
        options[1].choices,
        vec![
            ("low".into(), "Low".into()),
            ("medium".into(), "Medium".into())
        ]
    );
    let line: Value = serde_json::from_str(&acp.set_option("model", "haiku")[0]).expect("JSON");
    assert_eq!(line["method"], "session/set_config_option");
    assert_eq!(
        line["params"],
        json!({ "sessionId": "s1", "configId": "model", "value": "haiku" })
    );
    // The answer, and an update the agent sends by itself, give the options
    // as they stand.
    let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": line["id"], "result": { "configOptions": [
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "haiku",
          "options": [{ "value": "haiku", "name": "Haiku" }] }] } }).to_string());
    assert!(matches!(&reading.events[0], Event::Options(options) if options[0].current == "haiku"));
    let reading = acp.read(
        &update(json!({ "sessionUpdate": "config_option_update", "configOptions": [] }))
            .to_string(),
    );
    assert_eq!(reading.events, vec![Event::Options(Vec::new())]);
    // A refusal leaves things as they were, and says them again for what
    // showed the change.
    let line: Value = serde_json::from_str(&acp.set_option("model", "nope")[0]).expect("JSON");
    let reading = acp.read(&json!({ "jsonrpc": "2.0", "id": line["id"], "error": { "code": -32602, "message": "no" } }).to_string());
    assert_eq!(reading.events, vec![Event::Options(Vec::new())]);
    assert!(reading.replies.is_empty());
}

#[test]
fn a_helper_s_model_and_effort_are_set_before_it_is_asked() {
    let folder = tempfile::tempdir().expect("a folder");
    let options = json!([
        { "id": "model", "name": "Model", "category": "model", "type": "select", "currentValue": "opus",
          "options": [{ "value": "opus", "name": "Opus" }, { "value": "haiku", "name": "Haiku" }] },
        { "id": "effort", "name": "Effort", "category": "thought_level", "type": "select", "currentValue": "high",
          "options": [{ "value": "low", "name": "Low" }, { "value": "high", "name": "High" }] },
    ]);
    let given = options.clone();
    let runner = FakeRunner::new(move |line| {
        let id = line.get("id").cloned().unwrap_or(Value::Null);
        match line.get("method").and_then(Value::as_str) {
            Some("initialize") => vec![answer(&id, json!({ "protocolVersion": 1 }))],
            Some("session/new") => {
                vec![answer(
                    &id,
                    json!({ "sessionId": "s1", "configOptions": given }),
                )]
            }
            Some("session/set_config_option") => {
                vec![answer(&id, json!({ "configOptions": given }))]
            }
            Some("session/prompt") => vec![
                update(
                    json!({ "sessionUpdate": "agent_message_chunk", "content": { "type": "text", "text": "ok" } }),
                ),
                answer(&id, json!({ "stopReason": "end_turn" })),
            ],
            _ => vec![],
        }
    });
    let brief = Brief {
        instructions: "s",
        question: Some("q"),
        model: None,
    };
    let (answered, offered) = ask(
        &runner,
        AgentKind::ClaudeCode,
        Path::new("/bin/claude-agent-acp"),
        folder.path(),
        &brief,
        Duration::from_secs(5),
    )
    .expect("answered");
    assert_eq!(answered, "ok");
    assert_eq!(offered.len(), 2);
    let methods: Vec<String> = runner
        .written()
        .iter()
        .filter_map(|line| line["method"].as_str().map(str::to_string))
        .collect();
    // The quickest model and the lowest effort, both before the question.
    assert_eq!(
        methods,
        [
            "initialize",
            "session/new",
            "session/set_config_option",
            "session/set_config_option",
            "session/prompt"
        ]
    );
    let set: Vec<Value> = runner
        .written()
        .iter()
        .filter(|line| line["method"] == "session/set_config_option")
        .map(|line| line["params"].clone())
        .collect();
    assert_eq!(set[0]["configId"], "model");
    assert_eq!(set[0]["value"], "haiku");
    assert_eq!(set[1]["configId"], "effort");
    assert_eq!(set[1]["value"], "low");
}

#[test]
fn the_quickest_model_is_found_by_its_name() {
    let choices = |names: &[&str]| -> Vec<(String, String)> {
        names
            .iter()
            .map(|name| (name.to_lowercase().replace(' ', "-"), name.to_string()))
            .collect()
    };
    assert_eq!(
        quickest(&choices(&["Default (Opus)", "Sonnet", "Haiku"])),
        Some("haiku".to_string())
    );
    assert_eq!(
        quickest(&choices(&["Gemini 3 Pro", "Gemini 3 Flash"])),
        Some("gemini-3-flash".to_string())
    );
    assert_eq!(quickest(&choices(&["Big Pickle", "Iceman"])), None);
}

#[test]
fn models_listed_the_older_way_are_read_and_set() {
    let folder = tempfile::tempdir().expect("a folder");
    let mut acp = acp::Acp::new(AgentKind::OpenCode, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(
        &json!({ "jsonrpc": "2.0", "id": 1, "result": { "sessionId": "s1",
        "models": { "currentModelId": "auto", "availableModels": [
            { "modelId": "auto", "name": "Auto" }, { "modelId": "fast-1", "name": "Fast 1" }] } } })
        .to_string(),
    );
    let Some(Event::Options(options)) = reading.events.get(1) else {
        panic!("options: {:?}", reading.events);
    };
    assert_eq!(options[0].id, acp::SESSION_MODEL);
    assert_eq!(options[0].category.as_deref(), Some("model"));
    assert_eq!(options[0].current, "auto");
    assert_eq!(quickest(&options[0].choices), Some("fast-1".to_string()));
    let line: Value =
        serde_json::from_str(&acp.set_option(acp::SESSION_MODEL, "fast-1")[0]).expect("JSON");
    assert_eq!(line["method"], "session/set_model");
    assert_eq!(
        line["params"],
        json!({ "sessionId": "s1", "modelId": "fast-1" })
    );
    let reading =
        acp.read(&json!({ "jsonrpc": "2.0", "id": line["id"], "result": {} }).to_string());
    assert!(
        matches!(&reading.events[0], Event::Options(options) if options[0].current == "fast-1")
    );
    // An agent that lists none offers no choice.
    let mut acp = acp::Acp::new(AgentKind::OpenCode, &setup(folder.path()));
    acp.open();
    acp.read(r#"{"jsonrpc":"2.0","id":0,"result":{"protocolVersion":1}}"#);
    let reading = acp.read(r#"{"jsonrpc":"2.0","id":1,"result":{"sessionId":"s1"}}"#);
    assert_eq!(reading.events, vec![Event::Ready]);
}
