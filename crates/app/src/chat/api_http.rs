//! The chat's requests to the Messages API, sent through the engine's own
//! network stack: the system's proxy and certificates, none of the user's
//! cookies. The answer streams back piece by piece as the engine tells it.

use super::api::{ENDPOINT, HttpRequest, Piece, Transport};
use engine::{Answer, Engine, FetchError, FetchId};
use futures::channel::mpsc;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// The first id of the chat's requests: apart from those of the views of
/// mods, of the blocker's lists and of the updates.
const FIRST_STREAM: u64 = (1 << 62) + (1 << 42);
/// The most of an answer taken, in bytes: a long answer is far less.
const ANSWER_AT_MOST: usize = 64 * 1024 * 1024;

thread_local! {
    /// The requests under way, by id, each with where its pieces go, and
    /// the last number given to one.
    static STREAMS: RefCell<(u64, HashMap<FetchId, mpsc::UnboundedSender<Piece>>)> =
        RefCell::new((0, HashMap::new()));
}

/// Sends the chat's requests with the engine.
pub struct EngineTransport {
    engine: Rc<Engine>,
    /// The request under way, which stopping the turn gives up.
    current: Rc<Cell<Option<FetchId>>>,
}

impl EngineTransport {
    pub fn new(engine: Rc<Engine>, current: Rc<Cell<Option<FetchId>>>) -> Self {
        Self { engine, current }
    }
}

impl Transport for EngineTransport {
    fn send(&mut self, request: HttpRequest) -> mpsc::UnboundedReceiver<Piece> {
        let (give, take) = mpsc::unbounded();
        let id = STREAMS.with_borrow_mut(|(last, streams)| {
            *last += 1;
            let id = FetchId(FIRST_STREAM + *last);
            streams.insert(id, give);
            id
        });
        self.current.set(Some(id));
        self.engine.stream(
            id,
            engine::Request {
                method: "POST".into(),
                url: ENDPOINT.into(),
                headers: request.headers,
                body: Some(request.body),
                limit: ANSWER_AT_MOST,
            },
        );
        take
    }
}

/// Gives up the request `current` names, if one is under way.
pub fn give_up(engine: &Engine, current: &Cell<Option<FetchId>>) {
    if let Some(id) = current.take() {
        let waiting = STREAMS.with_borrow_mut(|(_, streams)| streams.remove(&id));
        if waiting.is_some() {
            engine.cancel_fetch(id);
        }
    }
}

/// Takes in a piece of an answer: whether the request was the chat's.
pub fn received(id: FetchId, status: u16, bytes: Vec<u8>) -> bool {
    STREAMS.with_borrow(|(_, streams)| match streams.get(&id) {
        Some(give) => {
            let _ = give.unbounded_send(Piece::Received(status, bytes));
            true
        }
        None => id.0 > FIRST_STREAM && id.0 < FIRST_STREAM + (1 << 40),
    })
}

/// Takes in the end of an answer: whether the request was the chat's.
pub fn answered(id: FetchId, result: &Result<Answer, FetchError>) -> bool {
    let Some(give) = STREAMS.with_borrow_mut(|(_, streams)| streams.remove(&id)) else {
        return id.0 > FIRST_STREAM && id.0 < FIRST_STREAM + (1 << 40);
    };
    let _ = give.unbounded_send(Piece::Ended(match result {
        Ok(answer) => Ok(answer.status),
        Err(error) => Err(error.to_string()),
    }));
    true
}
