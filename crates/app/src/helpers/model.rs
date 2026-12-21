//! How a helper's question is answered: the way the user chose for the
//! helpers in the settings, apart from the chat's, behind one trait.
//!
//! - [`Agent`]: a coding agent of the user's, asked once through the Agent Client Protocol in a folder of its own,
//!   with none of the browser's tools: any tool of its own it asks for is
//!   refused, so it can do nothing but answer.
//! - [`Api`]: the Messages API with the user's key, through the engine's
//!   network stack.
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
use browser_core::settings::HELPERS_WITH_KEY;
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

/// The way the helpers go, by what the user chose for them (`choice`, as
/// [`Settings::helpers_agent`] holds it), whether the key is kept, and
/// whether an agent is installed: the one chosen while it is set up, or
/// else the first agent installed, then the key. `None` when nothing is
/// set up.
///
/// [`Settings::helpers_agent`]: browser_core::settings::Settings::helpers_agent
pub fn way(
    choice: Option<&str>,
    key_kept: bool,
    mut installed: impl FnMut(AgentKind) -> bool,
) -> Option<Way> {
    let chosen = match choice {
        Some(HELPERS_WITH_KEY) => key_kept.then_some(Way::ApiKey),
        Some(id) => AgentKind::of(id)
            .filter(|kind| installed(*kind))
            .map(Way::Agent),
        None => None,
    };
    chosen.or_else(|| {
        AgentKind::ALL
            .into_iter()
            .find(|kind| installed(*kind))
            .map(Way::Agent)
            .or(key_kept.then_some(Way::ApiKey))
    })
}

/// The API's model for the helpers: the one chosen, when it is one of the
/// API's, or the quickest.
pub fn api_model(chosen: Option<&str>) -> String {
    chosen
        .filter(|chosen| chat::MODELS.iter().any(|(id, _)| id == chosen))
        .unwrap_or(chat::QUICK_MODEL)
        .to_string()
}

/// The way to a model the helpers take now: `None` when there is none.
pub fn for_browser(browser: &Browser) -> Option<Rc<dyn Model>> {
    if cfg!(debug_assertions) && std::env::var_os(FAKE_VARIABLE).is_some() {
        return Some(Rc::new(Canned));
    }
    let settings = browser.settings();
    let store = ApiKeyStore::of(browser.profile());
    let mut found = Vec::new();
    let installed = |kind: AgentKind| match kind.find() {
        Some(program) => {
            found.push((kind, program));
            true
        }
        None => false,
    };
    let way = way(
        settings.helpers_agent.as_deref(),
        store.is_kept(),
        installed,
    );
    match way? {
        Way::Agent(kind) => {
            let (_, program) = found.into_iter().find(|(of, _)| *of == kind)?;
            Some(Rc::new(Agent {
                kind,
                program,
                model: settings.helpers_models.get(kind.id()).cloned(),
                folder: std::env::temp_dir().join("navi-helpers"),
            }))
        }
        Way::ApiKey => Some(Rc::new(Api {
            engine: browser.engine().clone(),
            store,
            model: api_model(
                settings
                    .helpers_models
                    .get(HELPERS_WITH_KEY)
                    .map(String::as_str),
            ),
        })),
    }
}

/// The chat's coding agent, asked once for each question.
pub struct Agent {
    kind: AgentKind,
    program: PathBuf,
    /// The model chosen for the helpers, by its value: the quickest the
    /// agent offers when none.
    model: Option<String>,
    /// Where it runs: a folder of its own, empty, so that no project's
    /// files go with the question.
    folder: PathBuf,
}

impl Model for Agent {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
        let (give, take) = oneshot::channel();
        let (kind, program, folder) = (self.kind, self.program.clone(), self.folder.clone());
        let model = self.model.clone();
        log::info!("helpers: {:?} goes to {}", question.kind, kind.name());
        let started = std::thread::Builder::new()
            .name("agent-helper".into())
            .spawn(move || {
                let answered = std::fs::create_dir_all(&folder)
                    .map_err(|error| format!("The helpers' folder couldn't be made: {error}"))
                    .and_then(|()| {
                        let brief = chat::Brief {
                            instructions: question.system,
                            question: Some(&question.text),
                            model: model.as_deref(),
                        };
                        chat::ask_agent(
                            &chat::Programs,
                            kind,
                            &program,
                            &folder,
                            &brief,
                            AGENT_TIME,
                        )
                        .map(|(answer, _)| answer)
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
    /// One of the API's models: the quickest unless the user chose.
    model: String,
}

impl Model for Api {
    fn ask(&self, question: Question) -> LocalBoxFuture<'static, Result<String, String>> {
        // The key is read from the system for this request alone.
        let key = self.store.read();
        let (engine, model) = (self.engine.clone(), self.model.clone());
        log::info!(
            "helpers: {:?} goes to the Messages API, for {model}",
            question.kind
        );
        async move {
            let key = key?.ok_or("No API key is saved.")?;
            let request = chat::one_shot_request(
                &model,
                question.system,
                &question.text,
                question.max_tokens,
                &key,
            );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_helpers_go_their_own_way_whatever_the_chat_runs() {
        let only = |kinds: &'static [AgentKind]| move |kind| kinds.contains(&kind);
        let both = &[AgentKind::Gemini, AgentKind::OpenCode];
        // Without a choice: the first installed, then the key.
        assert_eq!(
            way(None, true, only(both)),
            Some(Way::Agent(AgentKind::Gemini))
        );
        assert_eq!(way(None, true, only(&[])), Some(Way::ApiKey));
        assert_eq!(way(None, false, only(&[])), None);
        // The one chosen while it is set up; else the first that is.
        assert_eq!(
            way(Some("opencode"), true, only(both)),
            Some(Way::Agent(AgentKind::OpenCode))
        );
        assert_eq!(
            way(Some("codex"), true, only(both)),
            Some(Way::Agent(AgentKind::Gemini))
        );
        assert_eq!(
            way(Some(HELPERS_WITH_KEY), true, only(both)),
            Some(Way::ApiKey)
        );
        assert_eq!(
            way(Some(HELPERS_WITH_KEY), false, only(both)),
            Some(Way::Agent(AgentKind::Gemini))
        );
    }
}
