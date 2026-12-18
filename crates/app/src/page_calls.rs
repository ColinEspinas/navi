//! Scripts the shell runs in a page and waits on: those of the restyle
//! panel's picker and of reader view, and what has a web panel ask sites
//! for their mobile version.
//!
//! They go through the developer tools protocol as the tools of AI agents
//! do ([`Engine::call_dev_tools`]), under numbers of their own from
//! [`FIRST_CALL`] up, which the agents' never reach. A script may answer at
//! once or much later, when the user did something in the page: a call
//! has no time limit. A page that goes elsewhere answers with an error,
//! and one that closes never answers: its caller is dropped with the
//! window, or waits on nothing more.

use engine::{DevToolsCall, Engine, PageId};
use futures::channel::oneshot;
use serde_json::{Value, json};
use std::{cell::RefCell, collections::HashMap, future::Future};

/// The first number of the calls made here.
const FIRST_CALL: u64 = 1 << 62;

/// Where the answer to a call made here goes: the value the script gave,
/// or why there is none.
type Answer = oneshot::Sender<Result<String, String>>;

thread_local! {
    /// The calls waiting for their answer, and the last number given.
    static CALLS: RefCell<(u64, HashMap<u64, Answer>)> = RefCell::new((FIRST_CALL, HashMap::new()));
}

/// Whether `call` is one made here.
pub fn is_ours(call: DevToolsCall) -> bool {
    call.0 >= FIRST_CALL
}

/// Takes in the answer to a call made here.
pub fn answered(call: DevToolsCall, result: Result<String, String>) {
    let waiting = CALLS.with_borrow_mut(|(_, waiting)| waiting.remove(&call.0));
    if let Some(waiting) = waiting {
        let _ = waiting.send(result);
    }
}

/// Runs `expression` in the page's own document and gives its value, once
/// the promise it may give has settled. An error says why there is none:
/// the script threw, or the page went elsewhere or closed meanwhile.
pub fn evaluate(
    engine: &Engine,
    page: PageId,
    expression: &str,
) -> impl Future<Output = Result<Value, String>> + use<> {
    let params = json!({
        "expression": expression,
        "returnByValue": true,
        "awaitPromise": true,
        // Nothing of it shows in the page's console, nor stops in the
        // developer tools the user may have open.
        "silent": true,
    });
    let answer = call(engine, page, "Runtime.evaluate", &params);
    async move { value_of(&answer.await?) }
}

/// Calls `method` of the protocol in the page, with `params`, and gives
/// its answer as the protocol writes it, or why there is none.
pub fn call(
    engine: &Engine,
    page: PageId,
    method: &str,
    params: &Value,
) -> impl Future<Output = Result<String, String>> + use<> {
    let (give, take) = oneshot::channel();
    let id = CALLS.with_borrow_mut(|(last, waiting)| {
        *last += 1;
        waiting.insert(*last, give);
        *last
    });
    engine.call_dev_tools(page, DevToolsCall(id), method, &params.to_string());
    async move { take.await.map_err(|_| "the page closed".to_string())? }
}

/// The value in the protocol's answer to an evaluation.
fn value_of(answer: &str) -> Result<Value, String> {
    let answer: Value =
        serde_json::from_str(answer).map_err(|error| format!("unreadable answer: {error}"))?;
    if let Some(thrown) = answer.get("exceptionDetails") {
        let said = thrown
            .pointer("/exception/description")
            .or_else(|| thrown.get("text"))
            .and_then(Value::as_str)
            .unwrap_or("an error");
        return Err(format!("the script failed: {said}"));
    }
    Ok(answer
        .pointer("/result/value")
        .cloned()
        .unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_value_of_an_evaluation_is_read_out_of_the_answer() {
        assert_eq!(
            value_of(r#"{"result":{"type":"object","value":{"a":1}}}"#),
            Ok(json!({"a": 1}))
        );
        assert_eq!(
            value_of(r#"{"result":{"type":"undefined"}}"#),
            Ok(Value::Null)
        );
        let thrown = r#"{"result":{},"exceptionDetails":{"text":"Uncaught","exception":{"description":"TypeError: x"}}}"#;
        assert_eq!(
            value_of(thrown),
            Err("the script failed: TypeError: x".to_string())
        );
    }

    #[test]
    fn the_calls_made_here_are_told_from_the_agents() {
        assert!(is_ours(DevToolsCall(FIRST_CALL + 1)));
        assert!(!is_ours(DevToolsCall(1)));
    }
}
