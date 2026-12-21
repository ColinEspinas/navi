//! How a helper's question is answered: the chat's way, whichever the
//! user has, behind one trait.
//!
//! - [`Agent`]: the coding agent the chat runs, as the user chose it,
//!   asked once through the Agent Client Protocol in a folder of its own,
//!   with none of the browser's tools: any tool of its own it asks for is
//!   refused, so it can do nothing but answer.
//! - [`Api`]: the Messages API with the user's key, through the engine's
//!   network stack, as the chat's way in without an agent.
//! - [`Canned`]: answers made up here, for trying the helpers on screen
//!   without a model. Only a debug build has it, when `NAVI_HELPERS_FAKE`
//!   is set.
//!
//! Nothing here is ever called unless the user turned a helper on: the
//! shell asks for a [`Model`] only then.

use super::{Kind, Question};
use crate::{
    browser::Browser,
    chat::{self, AgentKind, ApiKeyStore, EngineTransport, Way},
};
use engine::Engine;
use futures::{FutureExt as _, channel::oneshot, future::LocalBoxFuture};
use serde_json::{Value, json};
use std::{path::PathBuf, rc::Rc, time::Duration};

/// How long an agent may take to start and answer before it is ended.
const AGENT_TIME: Duration = Duration::from_secs(90);
/// Set in a debug build, the helpers answer with [`Canned`] answers.
const FAKE_VARIABLE: &str = "NAVI_HELPERS_FAKE";

/// What answers a helper's question: the text it answers, or why there is
/// none.
pub trait Model {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>>;
}

/// The way to a model the chat would take now, for a helper: `None` when
/// there is none, no agent installed and no key kept.
pub fn for_browser(browser: &Browser) -> Option<Rc<dyn Model>> {
    if cfg!(debug_assertions) && std::env::var_os(FAKE_VARIABLE).is_some() {
        return Some(Rc::new(Canned));
    }
    let settings = browser.settings();
    let store = ApiKeyStore::of(browser.profile());
    let installed = chat::chosen_agent(settings.chat_agent.as_deref())
        .and_then(|(kind, program)| Some((kind, program?)));
    match chat::way(
        settings.chat_with_key,
        store.is_kept(),
        installed.as_ref().map(|(kind, _)| *kind),
    )? {
        Way::Agent(_) => {
            let (kind, program) = installed?;
            Some(Rc::new(Agent {
                kind,
                program,
                folder: std::env::temp_dir().join("navi-helpers"),
            }))
        }
        Way::ApiKey => Some(Rc::new(Api {
            engine: browser.engine().clone(),
            store,
        })),
    }
}

/// The chat's coding agent, asked once for each question.
pub struct Agent {
    kind: AgentKind,
    program: PathBuf,
    /// Where it runs: a folder of its own, empty, so that no project's
    /// files go with the question.
    folder: PathBuf,
}

impl Model for Agent {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
        let (give, take) = oneshot::channel();
        let (kind, program, folder) = (self.kind, self.program.clone(), self.folder.clone());
        log::info!("helpers: {:?} goes to {}", question.kind, kind.name());
        let started = std::thread::Builder::new()
            .name("agent-helper".into())
            .spawn(move || {
                let answered = std::fs::create_dir_all(&folder)
                    .map_err(|error| format!("The helpers' folder couldn't be made: {error}"))
                    .and_then(|()| {
                        chat::ask_agent(
                            &chat::Programs,
                            kind,
                            &program,
                            &folder,
                            question.system,
                            &question.text,
                            AGENT_TIME,
                        )
                    });
                if let Err(error) = &answered {
                    log::warn!("helpers: {} couldn't answer: {error}", kind.name());
                }
                let _ = give.send(answered);
            });
        async move {
            started.map_err(|error| format!("{} couldn't be started: {error}", kind.name()))?;
            take.await
                .map_err(|_| format!("{} stopped.", kind.name()))?
        }
        .boxed_local()
    }
}

/// The Messages API, with the user's key.
pub struct Api {
    engine: Rc<Engine>,
    store: ApiKeyStore,
}

impl Model for Api {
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

/// Answers made up from the question, for trying the helpers without a
/// model: the first words of each title, the page's title for a file,
/// the first sentences of a page.
pub struct Canned;

impl Model for Canned {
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
