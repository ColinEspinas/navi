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
        profile_folder: folder.to_path_buf(),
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

/// An agent as Cursor's answers: it reads the page with the browser's tool,
/// once the user allowed it, and says what it found.
fn reading_agent() -> impl FnMut(&Value) -> Vec<Value> {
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
                        json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "read_page (navi MCP Server)", "kind": "other", "status": "pending", "rawInput": {} }),
                    ),
                    json!({ "jsonrpc": "2.0", "id": 7, "method": "session/request_permission", "params": {
                        "sessionId": "s1",
                        "toolCall": { "toolCallId": "c1", "title": "read_page (navi MCP Server)", "rawInput": {} },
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
            Event::Asked(..) => None,
        })
        .collect()
}

fn question(events: &[Event]) -> (Question, Ask) {
    events
        .iter()
        .find_map(|event| match event {
            Event::Asked(question, ask) => Some((question.clone(), ask.clone())),
            Event::Said(_) => None,
        })
        .expect("a question")
}

#[test]
fn a_turn_with_an_acp_agent_reads_as_the_chat_shows_it() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(reading_agent());
    let program = Path::new("/usr/local/bin/cursor-agent");
    let (mut session, mut hearing) =
        Session::start(&runner, AgentKind::Cursor, program, &setup(folder.path()))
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
        ]
    );
    let (asked, ask) = question(&events);
    assert!(asked.offers_always());
    assert_eq!(
        ask,
        Ask::Permission {
            tool: "read_page (navi MCP Server)".into(),
            input: json!({})
        }
    );

    session.answer(&asked, Answer::Allow).expect("answered");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        runner.written().last().expect("the answer")["result"],
        json!({ "outcome": { "outcome": "selected", "optionId": "once" } })
    );
    assert_eq!(
        said(&events),
        vec![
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
    let runner = FakeRunner::new(reading_agent());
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
    let (asked, _) = question(&hear_all(&mut session, &mut hearing));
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
    let runner = FakeRunner::new(reading_agent());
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
        AgentKind::Cursor,
        Path::new("/bin/cursor-agent"),
        &setup(folder.path()),
    )
    .expect("started");
    session.send("hi").expect("sent");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        said(&events),
        vec![Said::Ended {
            failed: true,
            text: "Cursor isn't signed in. Run `cursor-agent login` in a terminal and sign in, then send your message again.".into(),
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
fn claude_code_goes_through_the_seam_as_it_ran_before() {
    let folder = tempfile::tempdir().expect("a folder");
    let runner = FakeRunner::new(|line| match line["type"].as_str() {
        Some("user") => vec![
            json!({"type":"system","subtype":"init","mcp_servers":[{"name":"navi","status":"connected"}],"model":"claude-haiku-4-5"}),
            json!({"type":"assistant","message":{"id":"msg_01","content":[{"type":"text","text":"Hello."}]},"parent_tool_use_id":null}),
            json!({"type":"result","subtype":"success","is_error":false,"result":"Hello.","total_cost_usd":0.01}),
        ],
        Some("control_request") => vec![
            json!({"type":"result","subtype":"error_during_execution","is_error":true,"result":"Invalid API key · Please run /login"}),
        ],
        _ => vec![],
    });
    let (mut session, mut hearing) = Session::start(
        &runner,
        AgentKind::ClaudeCode,
        Path::new("/bin/claude"),
        &setup(folder.path()),
    )
    .expect("started");
    let launched = runner.launched.borrow()[0].clone();
    // Its MCP settings are a file of the profile's, removed when it ends.
    let config = folder.path().join("chat-mcp-01234567.json");
    let at = launched
        .arguments
        .iter()
        .position(|argument| argument == "--mcp-config")
        .expect("--mcp-config");
    assert_eq!(launched.arguments[at + 1], config.as_os_str());
    let written: Value =
        serde_json::from_str(&std::fs::read_to_string(&config).expect("written")).expect("JSON");
    assert_eq!(written["mcpServers"]["navi"]["args"], json!(["mcp"]));
    assert!(!written.to_string().contains("secret-token"));
    assert_eq!(
        launched.environment,
        vec![(
            "NAVI_CHAT_TOKEN".to_string(),
            OsString::from("0123456789abcdef-secret-token")
        )]
    );
    // Nothing is written before the first message.
    assert!(runner.written().is_empty());

    session.send("hi").expect("sent");
    assert_eq!(runner.written()[0]["type"], "user");
    assert_eq!(runner.written()[0]["message"]["content"][0]["text"], "hi");
    let events = hear_all(&mut session, &mut hearing);
    assert_eq!(
        said(&events),
        vec![
            Said::Started {
                model: "claude-haiku-4-5".into(),
                tools_connected: true
            },
            Said::TextDone {
                message: "msg_01".into(),
                text: "Hello.".into()
            },
            Said::Ended {
                failed: false,
                text: "Hello.".into(),
                cost_usd: Some(0.01)
            },
        ]
    );
    session.interrupt().expect("stopped");
    assert_eq!(
        runner.written()[1]["request"]["subtype"],
        json!("interrupt")
    );
    // Said for a developer, it reads for the user.
    let events = hear_all(&mut session, &mut hearing);
    assert!(matches!(
        &said(&events)[0],
        Said::Ended { failed: true, text, .. } if text.starts_with("Claude Code isn't signed in.")
    ));
    drop(session);
    assert!(!config.exists());
    assert!(runner.wire.borrow().ended);
}

#[test]
fn no_agent_is_given_the_token_among_its_arguments() {
    let folder = tempfile::tempdir().expect("a folder");
    let setup = setup(folder.path());
    for kind in AgentKind::ALL {
        let launch = kind
            .launch(Path::new("/bin/agent"), &setup)
            .expect("a launch");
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
        for made in launch.made {
            let _ = std::fs::remove_file(made);
        }
    }
}

#[test]
fn agents_are_named_in_the_settings_by_their_id() {
    for kind in AgentKind::ALL {
        assert_eq!(AgentKind::of(kind.id()), Some(kind));
        assert!(kind.signed_out().starts_with(kind.name()));
        assert!(kind.install_url().starts_with("https://"));
    }
    assert_eq!(AgentKind::of("emacs"), None);
    // A choice holds even when it isn't installed: the chat says how to set
    // it up rather than run another.
    let (kind, _) = chosen(Some("codex")).expect("chosen");
    assert_eq!(kind, AgentKind::Codex);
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
