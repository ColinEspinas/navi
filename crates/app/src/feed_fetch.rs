//! What the live folders fetch: their feeds, the pages that name them, and
//! the icons of their sites.
//!
//! Each fetch is a request of the browser's own, sent with
//! [`Engine::request`]: no cookie goes with it and none it is given is
//! kept, it goes through the system's proxy, and nothing is left in the
//! cache the pages use. It carries the headers that ask for a feed, and,
//! to fetch a feed again, those that ask the server to answer only if the
//! feed changed (`If-None-Match`, `If-Modified-Since`). The engine follows
//! no redirect: it is followed here, a few times at most. A fetch that is
//! not answered in time is given up.

use engine::{Answer, Engine, FetchError, FetchId, Request};
use futures::{FutureExt as _, channel::oneshot};
use gpui::BackgroundExecutor;
use std::{cell::RefCell, collections::HashMap, time::Duration};

/// The first id of these fetches: apart from those of the chat, of the
/// views of mods, of the updates and of the translation models.
const FIRST_FETCH: u64 = (1 << 62) + (1 << 44);
/// How many ids are kept for them.
const IDS: u64 = 1 << 40;
/// The most of an answer taken: a feed of a few hundred items is far less.
const LARGEST: usize = 4 * 1024 * 1024;
/// How long an answer is waited for.
const PATIENCE: Duration = Duration::from_secs(30);
/// How many redirects are followed.
const REDIRECTS: usize = 5;
/// What is asked for when a feed is: the kinds of feed first, then a page
/// that may name one.
const ACCEPT_FEED: &str = "application/rss+xml, application/atom+xml, application/feed+json, \
    application/xml;q=0.9, text/xml;q=0.9, application/json;q=0.8, text/html;q=0.7, */*;q=0.5";

/// Where the answer to a fetch goes.
type Waiter = oneshot::Sender<Result<Answer, FetchError>>;

thread_local! {
    /// The fetches under way, by id, each with where its answer goes, and
    /// the last number given to one.
    static WAITING: RefCell<(u64, HashMap<FetchId, Waiter>)> = RefCell::new((0, HashMap::new()));
}

/// What answered a fetch, after its redirects.
#[derive(Debug)]
pub struct Fetched {
    /// The address that answered.
    pub url: String,
    /// 200, or 304 when it was asked whether the feed changed and it did
    /// not.
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Fetched {
    /// The value of the header `name`, in lower case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn is_unchanged(&self) -> bool {
        self.status == 304
    }
}

/// What is asked of the server besides the address.
#[derive(Clone, Debug, Default)]
pub struct Asking {
    /// What the feed was answered with last: its `ETag` and its
    /// `Last-Modified`.
    pub etag: Option<String>,
    pub modified: Option<String>,
    /// The content looked for is an icon, not a feed.
    pub icon: bool,
    /// The most of the answer taken, when it is not a feed's or an icon's.
    pub largest: Option<usize>,
}

/// Fetches `url`, following its redirects. An answer other than a success,
/// or than "not changed" when that was asked, is a failure, told in a few
/// words the user can read.
pub async fn get(
    engine: &Engine,
    executor: &BackgroundExecutor,
    url: &str,
    asking: &Asking,
) -> Result<Fetched, String> {
    let mut url = url.to_string();
    for _ in 0..=REDIRECTS {
        let mut headers = vec![(
            "Accept".to_string(),
            match asking.icon {
                true => "image/*".to_string(),
                false => ACCEPT_FEED.to_string(),
            },
        )];
        if let Some(etag) = &asking.etag {
            headers.push(("If-None-Match".into(), etag.clone()));
        }
        if let Some(modified) = &asking.modified {
            headers.push(("If-Modified-Since".into(), modified.clone()));
        }
        log::debug!("a live folder fetches {url}");
        let answer = send(
            engine,
            executor,
            Request {
                method: "GET".into(),
                url: url.clone(),
                headers,
                body: None,
                limit: asking.largest.unwrap_or(LARGEST),
            },
        )
        .await?;
        match answer.status {
            301 | 302 | 303 | 307 | 308 => {
                let location = answer
                    .headers
                    .iter()
                    .find(|(key, _)| key == "location")
                    .map(|(_, value)| value.as_str())
                    .ok_or("The server sent nowhere")?;
                url = url::Url::parse(&url)
                    .and_then(|base| base.join(location))
                    .map_err(|_| "The server sent nowhere")?
                    .to_string();
                if !url.starts_with("https://") && !url.starts_with("http://") {
                    return Err("The server sent elsewhere than the web".into());
                }
            }
            200..=299 | 304 => {
                return Ok(Fetched {
                    url,
                    status: answer.status,
                    headers: answer.headers,
                    body: answer.body,
                });
            }
            status => return Err(refused(status)),
        }
    }
    Err("Too many redirects".into())
}

/// The few words that say why a server's answer is no feed.
fn refused(status: u16) -> String {
    match status {
        401 | 403 => format!("The server refused ({status})"),
        404 | 410 => format!("Not found ({status})"),
        429 => "The server asks to wait (429)".to_string(),
        500..=599 => format!("The server failed ({status})"),
        status => format!("The server answered {status}"),
    }
}

/// Sends `request` and waits for its answer, or gives it up. The passwords
/// ask theirs this way too.
pub(crate) async fn send(
    engine: &Engine,
    executor: &BackgroundExecutor,
    request: Request,
) -> Result<Answer, String> {
    let (give, take) = oneshot::channel();
    let id = WAITING.with_borrow_mut(|(last, waiting)| {
        *last += 1;
        let id = FetchId(FIRST_FETCH + *last);
        waiting.insert(id, give);
        id
    });
    engine.request(id, request);
    let late = executor.timer(PATIENCE).fuse();
    let mut take = take.fuse();
    futures::pin_mut!(late);
    let answer = futures::select! {
        answer = take => answer.ok(),
        _ = late => None,
    };
    match answer {
        Some(Ok(answer)) => Ok(answer),
        Some(Err(FetchError::TooLarge)) => Err("Too large".into()),
        Some(Err(_)) => Err("Couldn't reach the server".into()),
        None => {
            if WAITING
                .with_borrow_mut(|(_, waiting)| waiting.remove(&id))
                .is_some()
            {
                engine.cancel_fetch(id);
            }
            Err("No answer in time".into())
        }
    }
}

/// Takes in what answered a request: whether it was one of these.
pub fn answered(id: FetchId, result: &Result<Answer, FetchError>) -> bool {
    if id.0 <= FIRST_FETCH || id.0 >= FIRST_FETCH + IDS {
        return false;
    }
    if let Some(give) = WAITING.with_borrow_mut(|(_, waiting)| waiting.remove(&id)) {
        let _ = give.send(result.clone());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_answers_are_taken() {
        assert!(!answered(FetchId(1), &Err(FetchError::Network)));
        assert!(!answered(FetchId(FIRST_FETCH), &Err(FetchError::Network)));
        assert!(answered(
            FetchId(FIRST_FETCH + 1),
            &Err(FetchError::Network)
        ));
        assert!(!answered(
            FetchId(FIRST_FETCH + IDS),
            &Err(FetchError::Network)
        ));
    }

    #[test]
    fn a_refusal_is_told_in_a_few_words() {
        assert_eq!(refused(404), "Not found (404)");
        assert_eq!(refused(503), "The server failed (503)");
        assert_eq!(refused(418), "The server answered 418");
    }
}
