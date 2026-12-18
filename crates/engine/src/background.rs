//! Reading the colour a page paints behind its content.
//!
//! The engine asks the page through Chromium's developer tools protocol and
//! reads the answer here. Nothing in this file touches CEF.

/// The request's number, by which its answer is told from the others'.
pub const REQUEST: i32 = 2;

/// The colours of the document's root and of its body, as the page computes
/// them, then the colour of the canvas under them, separated by bars. A
/// document paints its root's background behind everything, its body's when
/// the root has none, and the canvas when neither has one: white, or
/// Chromium's dark grey for a document that uses a dark colour scheme, by
/// its style or by its `color-scheme` meta element.
const EXPRESSION: &str = "(() => { const color = element => element ? \
     getComputedStyle(element).backgroundColor : ''; \
     const meta = document.querySelector('meta[name=\"color-scheme\" i]'); \
     const styled = getComputedStyle(document.documentElement).colorScheme; \
     const scheme = styled !== 'normal' ? styled : meta ? meta.content : ''; \
     const dark = /\\bdark\\b/.test(scheme) && (!/\\blight\\b/.test(scheme) \
     || matchMedia('(prefers-color-scheme: dark)').matches); \
     return color(document.documentElement) + '|' + color(document.body) + '|' \
     + (dark ? 'rgb(18, 18, 18)' : 'rgb(255, 255, 255)'); })()";

/// The message that asks a page for its background.
pub fn request() -> String {
    serde_json::json!({
        "id": REQUEST,
        "method": "Runtime.evaluate",
        "params": { "expression": EXPRESSION, "returnByValue": true },
    })
    .to_string()
}

/// The background in a page's answer, as red, green and blue. `Ok(None)` when
/// the page names no colour of its own; `Err` when the answer is not one.
pub fn read(answer: &[u8]) -> Result<Option<[u8; 3]>, Unreadable> {
    let answer: serde_json::Value = serde_json::from_slice(answer).map_err(|_| Unreadable)?;
    let colors = answer
        .pointer("/result/value")
        .and_then(|value| value.as_str())
        .ok_or(Unreadable)?;
    Ok(colors.split('|').find_map(color))
}

/// The page's answer was not what was asked for: it was replaced while it
/// answered, or it is not a document.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

/// A colour as a style sheet computes it: `rgb(12, 34, 56)` or
/// `rgba(12, 34, 56, 0.5)`. `None` for a colour that shows nothing, and for
/// the rarer notations, which are treated as no colour at all.
fn color(text: &str) -> Option<[u8; 3]> {
    let channels = text
        .trim()
        .strip_prefix("rgba(")
        .or_else(|| text.trim().strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let mut channels = channels
        .split(',')
        .map(|channel| channel.trim().parse::<f32>());
    let mut next = || channels.next()?.ok();
    let rgb = [next()?, next()?, next()?];
    let alpha = next().unwrap_or(1.);
    (alpha > 0.).then(|| rgb.map(|channel| channel.round().clamp(0., 255.) as u8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(value: &str) -> Vec<u8> {
        serde_json::json!({ "result": { "type": "string", "value": value } })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn the_root_s_colour_is_the_background() {
        assert_eq!(
            read(&answer("rgb(13, 17, 23)|rgb(255, 255, 255)")),
            Ok(Some([13, 17, 23]))
        );
    }

    #[test]
    fn a_root_without_colour_leaves_it_to_the_body() {
        assert_eq!(
            read(&answer("rgba(0, 0, 0, 0)|rgb(250, 250, 250)")),
            Ok(Some([250, 250, 250]))
        );
    }

    #[test]
    fn a_page_may_name_no_colour() {
        assert_eq!(read(&answer("rgba(0, 0, 0, 0)|rgba(0, 0, 0, 0)")), Ok(None));
        assert_eq!(read(&answer("|")), Ok(None));
    }

    #[test]
    fn a_page_without_colour_shows_its_canvas() {
        assert_eq!(
            read(&answer("rgba(0, 0, 0, 0)|rgba(0, 0, 0, 0)|rgb(18, 18, 18)")),
            Ok(Some([18, 18, 18]))
        );
    }

    #[test]
    fn a_translucent_colour_counts_for_its_colour() {
        assert_eq!(
            read(&answer("rgba(10, 20, 30, 0.5)|")),
            Ok(Some([10, 20, 30]))
        );
    }

    #[test]
    fn other_notations_are_no_colour() {
        assert_eq!(read(&answer("color(srgb 1 1 1)|oklch(0.5 0 0)")), Ok(None));
    }

    #[test]
    fn an_answer_that_is_not_one_is_refused() {
        assert_eq!(read(b"not json"), Err(Unreadable));
        assert_eq!(read(br#"{"result":{"type":"undefined"}}"#), Err(Unreadable));
    }

    #[test]
    fn the_request_is_one_message() {
        let request: serde_json::Value =
            serde_json::from_str(&request()).expect("the request is JSON");
        assert_eq!(request["id"], REQUEST);
        assert_eq!(request["method"], "Runtime.evaluate");
    }
}
