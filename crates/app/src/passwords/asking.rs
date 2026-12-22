//! What the passwords ask of the web: whether some are in known breaches,
//! and where a site has its user change their password. Requests of the
//! browser's own, with no cookie: see [`feed_fetch::send`].

use crate::feed_fetch;
use browser_core::passwords::{
    LoginOrigin, change_password,
    health::{self, Question},
};
use engine::{Engine, Request};
use futures::{FutureExt as _, StreamExt as _};
use gpui::BackgroundExecutor;
use std::{collections::BTreeMap, rc::Rc, time::Duration};

/// The most of an answer taken: one of the service's is some 40 KB.
const LARGEST: usize = 1024 * 1024;
/// How many questions are asked at once.
const AT_ONCE: usize = 6;
/// How long a site is given to say where it changes passwords: the user
/// waits for the page.
const PATIENCE: Duration = Duration::from_secs(4);
const REDIRECTS: usize = 5;

/// Asks the service of breaches about `questions`, and gives those it
/// answered, each with whether its password was found.
pub async fn breaches(
    engine: Rc<Engine>,
    executor: BackgroundExecutor,
    questions: Vec<Question>,
) -> Vec<(Question, bool)> {
    let mut by_prefix: BTreeMap<String, Vec<Question>> = BTreeMap::new();
    for question in questions {
        by_prefix
            .entry(question.prefix.clone())
            .or_default()
            .push(question);
    }
    let answers = futures::stream::iter(by_prefix)
        .map(|(prefix, questions)| {
            let (engine, executor) = (&engine, &executor);
            async move {
                let request = Request {
                    method: "GET".into(),
                    url: format!("{}{prefix}", health::RANGE),
                    // Hides how many the service knows, which would tell
                    // the question from the size of the answer.
                    headers: vec![("Add-Padding".into(), "true".into())],
                    body: None,
                    limit: LARGEST,
                };
                let answer = feed_fetch::send(engine, executor, request).await;
                match answer {
                    Ok(answer) if answer.status == 200 => {
                        let answer = String::from_utf8_lossy(&answer.body);
                        questions
                            .into_iter()
                            .map(|question| {
                                let found = question.is_in(&answer);
                                (question, found)
                            })
                            .collect()
                    }
                    Ok(answer) => {
                        log::warn!("the service of breaches answered {}", answer.status);
                        Vec::new()
                    }
                    Err(why) => {
                        log::warn!("the service of breaches was not asked: {why}");
                        Vec::new()
                    }
                }
            }
        })
        .buffer_unordered(AT_ONCE);
    answers.collect::<Vec<Vec<_>>>().await.concat()
}

/// The page to open for the user to change their password on `origin`.
pub async fn change_page(
    engine: Rc<Engine>,
    executor: BackgroundExecutor,
    origin: LoginOrigin,
) -> String {
    let asked = {
        let (engine, executor) = (&engine, &executor);
        let origin = &origin;
        async move {
            futures::join!(
                status(engine, executor, change_password::well_known(origin)),
                status(engine, executor, change_password::missing(origin)),
            )
        }
    };
    let late = executor.timer(PATIENCE).fuse();
    let asked = asked.fuse();
    futures::pin_mut!(late, asked);
    let (well_known, missing) = futures::select! {
        answers = asked => answers,
        _ = late => (None, None),
    };
    change_password::page(&origin, well_known, missing)
}

/// The status `url` is answered with, after its redirects.
async fn status(engine: &Engine, executor: &BackgroundExecutor, mut url: String) -> Option<u16> {
    for _ in 0..=REDIRECTS {
        let request = Request {
            method: "GET".into(),
            url: url.clone(),
            headers: Vec::new(),
            body: None,
            limit: LARGEST,
        };
        let answer = feed_fetch::send(engine, executor, request).await.ok()?;
        if !matches!(answer.status, 301 | 302 | 303 | 307 | 308) {
            return Some(answer.status);
        }
        let (_, location) = answer.headers.iter().find(|(name, _)| name == "location")?;
        let next = url::Url::parse(&url).ok()?.join(location).ok()?;
        if !matches!(next.scheme(), "http" | "https") {
            return None;
        }
        url = next.into();
    }
    None
}
