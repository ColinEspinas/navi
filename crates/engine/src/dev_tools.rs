//! Calls of the developer tools protocol the application makes of a page:
//! see [`crate::Engine::call_dev_tools`].
//!
//! The engine makes calls of its own through the same session (the
//! background, the sound, what to hide), each kind under its own numbers.
//! The application's go by the numbers from [`FIRST_CALL`] up, which no
//! other kind reaches. The engine keeps which of the application's calls
//! each number stands for until it is answered; a call whose page closes
//! first is never answered, and its caller does not wait on it for ever.

use crate::{DevToolsCall, Event};
use std::{cell::RefCell, collections::HashMap};

/// The first of the numbers the application's calls go by.
pub const FIRST_CALL: i32 = 1_000_000_000;

const _: () = assert!(crate::hiding::FIRST_REQUEST < FIRST_CALL);

/// The most calls waiting for their answer at once: a page that answers
/// none is not let to fill the memory with them.
const WAITING_AT_MOST: usize = 4096;

/// The parameters of a call: kept out of the log, as they may hold what the
/// user types.
#[derive(Clone)]
pub struct Params(pub String);

impl std::fmt::Debug for Params {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{} bytes>", self.0.len())
    }
}

#[derive(Default)]
struct Calls {
    /// The number of the last call sent.
    last: i32,
    /// The application's calls by the number they were sent under.
    waiting: HashMap<i32, DevToolsCall>,
}

thread_local! {
    // CEF tells the answers on the thread the engine runs on.
    static CALLS: RefCell<Calls> = RefCell::new(Calls::default());
}

/// Whether the message numbered `id` is one of the application's calls.
pub fn is_call(id: i32) -> bool {
    id >= FIRST_CALL
}

/// The number after `last` for a call.
fn number_after(last: i32) -> i32 {
    if (FIRST_CALL..i32::MAX).contains(&last) {
        last + 1
    } else {
        FIRST_CALL
    }
}

/// The message that makes `call`, to send in the page's session, or why it
/// cannot be sent. The parameters are a JSON object.
pub fn message(call: DevToolsCall, method: &str, params: &str) -> Result<String, String> {
    if serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(params).is_err() {
        return Err("the parameters are not a JSON object".into());
    }
    let id = CALLS.with_borrow_mut(|calls| {
        if calls.waiting.len() >= WAITING_AT_MOST {
            return None;
        }
        calls.last = number_after(calls.last);
        calls.waiting.insert(calls.last, call);
        Some(calls.last)
    });
    let Some(id) = id else {
        return Err("too many calls wait for their answer".into());
    };
    // The method goes in as a JSON string, whatever it holds.
    let method = serde_json::Value::String(method.to_string());
    Ok(format!(
        r#"{{"id":{id},"method":{method},"params":{params}}}"#
    ))
}

/// Takes in the answer to the message numbered `id`, which is one of the
/// application's calls: the result as JSON, or the error the page gave.
pub fn answered(id: i32, success: bool, result: Option<&[u8]>) -> Option<Event> {
    let call = CALLS.with_borrow_mut(|calls| calls.waiting.remove(&id))?;
    let text = result
        .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default();
    Some(Event::DevToolsAnswered(
        call,
        if success {
            Ok(text)
        } else {
            Err(error_message(&text))
        },
    ))
}

/// Forgets a call that could not be sent, numbered `id` in `message`.
pub fn not_sent(message: &str) {
    let id = serde_json::from_str::<serde_json::Value>(message)
        .ok()
        .and_then(|value| value.get("id")?.as_i64())
        .and_then(|id| i32::try_from(id).ok());
    if let Some(id) = id {
        CALLS.with_borrow_mut(|calls| calls.waiting.remove(&id));
    }
}

/// What the protocol says went wrong, from the error it answers with.
fn error_message(error: &str) -> String {
    serde_json::from_str::<serde_json::Value>(error)
        .ok()
        .and_then(|value| value.get("message")?.as_str().map(str::to_string))
        .unwrap_or_else(|| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_calls_stay_above_the_engines_own() {
        assert_eq!(number_after(0), FIRST_CALL);
        assert_eq!(number_after(FIRST_CALL), FIRST_CALL + 1);
        assert_eq!(number_after(i32::MAX), FIRST_CALL);
        assert!(!is_call(crate::hiding::FIRST_REQUEST));
        assert!(is_call(FIRST_CALL));
    }

    #[test]
    fn a_call_is_answered_once_under_its_own_name() {
        let sent = message(DevToolsCall(7), "Runtime.evaluate", r#"{"expression":"1"}"#)
            .expect("a message");
        let value: serde_json::Value = serde_json::from_str(&sent).expect("JSON");
        assert_eq!(value["method"], "Runtime.evaluate");
        assert_eq!(value["params"]["expression"], "1");
        let id = i32::try_from(value["id"].as_i64().expect("a number")).expect("small");
        assert!(is_call(id));
        let Some(Event::DevToolsAnswered(call, Ok(result))) =
            answered(id, true, Some(br#"{"result":{}}"#))
        else {
            panic!("the call is answered");
        };
        assert_eq!(call, DevToolsCall(7));
        assert_eq!(result, r#"{"result":{}}"#);
        assert!(answered(id, true, None).is_none());
    }

    #[test]
    fn an_error_is_told_in_the_protocols_words() {
        let sent = message(DevToolsCall(8), "DOM.focus", "{}").expect("a message");
        let value: serde_json::Value = serde_json::from_str(&sent).expect("JSON");
        let id = i32::try_from(value["id"].as_i64().expect("a number")).expect("small");
        let Some(Event::DevToolsAnswered(_, Err(error))) = answered(
            id,
            false,
            Some(br#"{"code":-32000,"message":"No node with given id found"}"#),
        ) else {
            panic!("the call fails");
        };
        assert_eq!(error, "No node with given id found");
    }

    #[test]
    fn parameters_that_are_no_object_are_refused() {
        assert!(message(DevToolsCall(9), "DOM.focus", "[]").is_err());
        assert!(message(DevToolsCall(9), "DOM.focus", "{").is_err());
    }
}
