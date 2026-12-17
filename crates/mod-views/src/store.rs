//! A view's store: values kept under keys, between one start of the
//! browser and the next. The browser keeps it as one JSON object, in the
//! profile; this says what it holds and how much.

use serde_json::{Map, Value};

/// The most a store holds, written as JSON.
pub const LARGEST: usize = 64 * 1024;

/// What `stored` keeps under `key`, as JSON.
pub(crate) fn get(stored: Option<&str>, key: &str) -> Option<String> {
    let kept = read(stored);
    kept.get(key).map(Value::to_string)
}

/// What the store holds once `value`, written as JSON, is kept under `key`:
/// nothing kept there when it is none. Refused when it would hold more
/// than [`LARGEST`].
pub(crate) fn set(stored: Option<&str>, key: &str, value: Option<&str>) -> Result<String, String> {
    let mut kept = read(stored);
    match value {
        Some(value) => {
            let value: Value = serde_json::from_str(value).map_err(|error| error.to_string())?;
            kept.insert(key.to_string(), value);
        }
        None => {
            kept.remove(key);
        }
    }
    let json = Value::Object(kept).to_string();
    if json.len() > LARGEST {
        return Err(format!("the store holds at most {} KiB", LARGEST / 1024));
    }
    Ok(json)
}

/// The store as it is written: an object, empty when it is nothing that
/// can be read as one.
fn read(stored: Option<&str>) -> Map<String, Value> {
    match stored.map(serde_json::from_str::<Value>) {
        Some(Ok(Value::Object(kept))) => kept,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_kept_under_a_key_is_found_under_it() {
        let stored = set(None, "count", Some("3")).expect("kept");
        assert_eq!(get(Some(&stored), "count").as_deref(), Some("3"));
        assert_eq!(get(Some(&stored), "other"), None);
        let stored = set(Some(&stored), "count", None).expect("forgotten");
        assert_eq!(get(Some(&stored), "count"), None);
    }

    #[test]
    fn a_store_that_cannot_be_read_holds_nothing() {
        assert_eq!(get(Some("not json"), "count"), None);
        assert_eq!(get(Some("[1, 2]"), "count"), None);
    }

    #[test]
    fn a_store_holds_no_more_than_its_size() {
        let long = format!("\"{}\"", "a".repeat(LARGEST));
        let refused = set(None, "long", Some(&long)).expect_err("too much");
        assert!(refused.contains("64 KiB"), "{refused}");
    }
}
