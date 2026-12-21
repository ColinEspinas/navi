//! How a helper's question reaches Claude: the chat's way, whichever the
//! user has, behind one trait.
//!
//! - [`ClaudeCode`]: the user's own Claude Code, run once for the question
//!   (`claude -p`), on the quickest model, with none of its tools and no
//!   MCP server: it can do nothing but answer.
//! - [`Api`]: the Messages API with the user's key, through the engine's
//!   network stack, as the chat's way in without Claude Code.
//! - [`Canned`]: answers made up here, for trying the helpers on screen
//!   without Claude. Only a debug build has it, when `NAVI_HELPERS_FAKE`
//!   is set.
//!
//! Nothing here is ever called unless the user turned a helper on: the
//! shell asks for a [`Claude`] only then.

use super::{Kind, Question};
use crate::{
    browser::Browser,
    chat::{self, ApiKeyStore, EngineTransport, Way},
};
use engine::Engine;
use futures::{FutureExt as _, channel::oneshot, future::LocalBoxFuture};
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    io::{Read as _, Write as _},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    rc::Rc,
    time::{Duration, Instant},
};

/// The model Claude Code is asked for: the quickest, by its alias.
const CLAUDE_CODE_MODEL: &str = "haiku";
/// How long Claude Code may take to answer before it is ended.
const CLAUDE_CODE_TIME: Duration = Duration::from_secs(60);
/// The most of what Claude Code writes that is read, in bytes.
const OUTPUT_AT_MOST: u64 = 256 * 1024;
/// Set in a debug build, the helpers answer with [`Canned`] answers.
const FAKE_VARIABLE: &str = "NAVI_HELPERS_FAKE";

/// What asks Claude a helper's question: the text it answers, or why there
/// is none.
pub trait Claude {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>>;
}

/// The way to Claude the chat would take now, for a helper: `None` when
/// there is none, Claude Code not installed and no key kept.
pub fn for_browser(browser: &Browser) -> Option<Rc<dyn Claude>> {
    if cfg!(debug_assertions) && std::env::var_os(FAKE_VARIABLE).is_some() {
        return Some(Rc::new(Canned));
    }
    let program = find_claude_code();
    let store = ApiKeyStore::of(browser.profile());
    let with_key = browser.settings().chat_with_key;
    // The helpers ask Claude alone: Claude Code, whichever agent the chat
    // runs, or the key.
    let claude_code = program.is_some().then_some(chat::AgentKind::ClaudeCode);
    match chat::way(with_key, store.is_kept(), claude_code)? {
        Way::Agent(_) => Some(Rc::new(ClaudeCode {
            program: program?,
            folder: std::env::temp_dir().join("navi-claude-helpers"),
        })),
        Way::ApiKey => Some(Rc::new(Api {
            engine: browser.engine().clone(),
            store,
        })),
    }
}

/// Where Claude Code is, looked for on the `PATH` of the user's shell as
/// far as it is read (see [`crate::user_path`]), then where its
/// installers put it.
pub fn find_claude_code() -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let mut also = Vec::new();
    if let Some(home) = chat::home() {
        also.push(home.join(".local").join("bin"));
        also.push(home.join(".claude").join("local"));
    }
    if cfg!(windows)
        && let Some(app_data) = std::env::var_os("APPDATA")
    {
        also.push(PathBuf::from(app_data).join("npm"));
    }
    chat::find_program(names, &also)
}

/// The user's Claude Code, run once for each question.
pub struct ClaudeCode {
    program: PathBuf,
    /// Where it runs: a folder of its own, empty, so that no project's
    /// files go with the question.
    folder: PathBuf,
}

/// The arguments Claude Code answers a helper's question with: printed
/// once as JSON, kept nowhere, with none of its tools, no MCP server, and
/// `system` in place of its own instructions. The question goes on its
/// standard input.
pub fn claude_code_arguments(system: &str) -> Vec<OsString> {
    [
        "-p",
        "--output-format",
        "json",
        "--no-session-persistence",
        "--disable-slash-commands",
        // No tool of its own: given as one word, the empty list is not
        // taken for the next argument.
        "--tools=",
        // No MCP server: none is named, and the user's are not loaded.
        "--strict-mcp-config",
        "--model",
        CLAUDE_CODE_MODEL,
        "--system-prompt",
        system,
    ]
    .into_iter()
    .map(OsString::from)
    .collect()
}

/// The answer in what Claude Code printed with `--output-format json`.
pub fn read_claude_code(printed: &str) -> Result<String, String> {
    let line = printed
        .lines()
        .rev()
        .find(|line| line.trim_start().starts_with('{'))
        .ok_or("Claude Code gave no answer.")?;
    let result: Value =
        serde_json::from_str(line.trim()).map_err(|_| "Claude Code's answer couldn't be read.")?;
    let failed = result.get("is_error").and_then(Value::as_bool) == Some(true)
        || result
            .get("subtype")
            .and_then(Value::as_str)
            .is_some_and(|subtype| subtype.starts_with("error"));
    let text = result
        .get("result")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    if failed {
        log::warn!("helpers: Claude Code failed: {text}");
        Err("Claude Code couldn't answer.".into())
    } else {
        Ok(text)
    }
}

impl Claude for ClaudeCode {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
        let (give, take) = oneshot::channel();
        let (program, folder) = (self.program.clone(), self.folder.clone());
        log::info!("helpers: {:?} goes to Claude Code", question.kind);
        let started = std::thread::Builder::new()
            .name("claude-helper".into())
            .spawn(move || {
                let _ = give.send(run(&program, &folder, &question));
            });
        async move {
            started.map_err(|error| format!("Claude Code couldn't be started: {error}"))?;
            take.await.map_err(|_| "Claude Code stopped.".to_string())?
        }
        .boxed_local()
    }
}

/// Runs Claude Code once on `question`, waiting for it on this thread.
fn run(program: &Path, folder: &Path, question: &Question) -> Result<String, String> {
    std::fs::create_dir_all(folder)
        .map_err(|error| format!("Claude Code's folder couldn't be made: {error}"))?;
    let mut command = Command::new(program);
    command
        .args(claude_code_arguments(question.system))
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    // Claude Code installed through npm is a script that `node` runs. On
    // this thread, the shell's PATH is waited for.
    crate::user_path::give(&mut command, crate::user_path::path());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Claude Code couldn't be started: {error}"))?;
    if let Some(mut input) = child.stdin.take() {
        // Closed once written: Claude Code answers when its input ends.
        let _ = input.write_all(question.text.as_bytes());
    }
    let output = child.stdout.take().ok_or("Claude Code gave no output.")?;
    let reading = std::thread::spawn(move || {
        let mut printed = String::new();
        let _ = output.take(OUTPUT_AT_MOST).read_to_string(&mut printed);
        printed
    });
    let deadline = Instant::now() + CLAUDE_CODE_TIME;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Claude Code took too long to answer.".into());
            }
        }
    }
    let printed = reading.join().unwrap_or_default();
    read_claude_code(&printed)
}

/// The Messages API, with the user's key.
pub struct Api {
    engine: Rc<Engine>,
    store: ApiKeyStore,
}

impl Claude for Api {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
        // The key is read from the system for this request alone.
        let key = self.store.read();
        let engine = self.engine.clone();
        log::info!(
            "helpers: {:?} goes to the Messages API, for {}",
            question.kind,
            chat::QUICK_MODEL
        );
        async move {
            let key = key?.ok_or("No API key is saved.")?;
            let request =
                chat::one_shot_request(question.system, &question.text, question.max_tokens, &key);
            drop(key);
            let mut transport = EngineTransport::new(engine, Rc::default());
            chat::ask_once(&mut transport, request).await
        }
        .boxed_local()
    }
}

/// Answers made up from the question, for trying the helpers without
/// Claude: the first words of each title, the page's title for a file,
/// the first sentences of a page.
pub struct Canned;

impl Claude for Canned {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
        log::info!(
            "helpers: {:?} is answered by the canned answers",
            question.kind
        );
        let sent: Value = serde_json::from_str(&question.text).unwrap_or(Value::Null);
        let words = |text: &str, most: usize| -> String {
            text.split(['—', '–', '|', '·'])
                .next()
                .unwrap_or_default()
                .split_whitespace()
                .filter(|word| !word.starts_with('(') && !word.contains('@'))
                .take(most)
                .collect::<Vec<_>>()
                .join(" ")
        };
        let answer = match question.kind {
            Kind::TabTitles => {
                let names: Vec<Value> = sent
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|tab| {
                        json!({
                            "id": tab["id"],
                            "name": words(tab["title"].as_str().unwrap_or_default(), 3),
                        })
                    })
                    .collect();
                json!({ "names": names })
            }
            Kind::DownloadName => {
                json!({ "name": words(sent["page_title"].as_str().unwrap_or_default(), 5) })
            }
            Kind::Summary => {
                let text = sent["text"].as_str().unwrap_or_default();
                let points: Vec<String> = text
                    .split(". ")
                    .filter(|sentence| sentence.split_whitespace().count() > 3)
                    .take(3)
                    .map(|sentence| words(sentence, 16))
                    .collect();
                json!({ "points": points })
            }
        };
        async move {
            // As long as a quick answer takes: the waiting shows.
            waited(Duration::from_millis(900)).await;
            Ok(answer.to_string())
        }
        .boxed_local()
    }
}

/// A future that is ready after `time`, waited for on a thread of its own.
fn waited(time: Duration) -> impl std::future::Future<Output = ()> {
    let (give, take) = oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(time);
        let _ = give.send(());
    });
    async move {
        let _ = take.await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_answers_with_no_tool_and_no_server() {
        let arguments: Vec<String> = claude_code_arguments("Be brief.")
            .into_iter()
            .map(|argument| argument.to_string_lossy().into_owned())
            .collect();
        let after = |flag: &str| -> &str {
            let at = arguments.iter().position(|a| a == flag).expect(flag);
            &arguments[at + 1]
        };
        assert!(arguments.contains(&"--tools=".to_string()));
        assert!(arguments.contains(&"--strict-mcp-config".to_string()));
        assert!(arguments.contains(&"--no-session-persistence".to_string()));
        assert!(
            !arguments
                .iter()
                .any(|a| a == "--mcp-config" || a == "--allowedTools")
        );
        assert_eq!(after("--model"), "haiku");
        assert_eq!(after("--output-format"), "json");
        assert_eq!(after("--system-prompt"), "Be brief.");
    }

    #[test]
    fn what_claude_code_printed_is_read() {
        assert_eq!(
            read_claude_code(
                "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"{\\\"a\\\":1}\"}\n"
            ),
            Ok("{\"a\":1}".to_string())
        );
        assert!(
            read_claude_code(
                "{\"type\":\"result\",\"subtype\":\"error_max_turns\",\"result\":\"\"}"
            )
            .is_err()
        );
        assert!(read_claude_code("{\"is_error\":true,\"result\":\"Not logged in\"}").is_err());
        assert!(read_claude_code("").is_err());
        assert!(read_claude_code("not json").is_err());
    }
}
