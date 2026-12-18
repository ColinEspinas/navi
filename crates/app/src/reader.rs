//! The scripts of reader view, run in a page through [`crate::page_calls`]:
//! the one that tells the page's blocks of text, for the browser to weigh
//! whether it has an article, and the one that shows the article alone.
//!
//! Reader view is drawn by the page itself, over its own document: the tab
//! keeps its address, its history and its page, and leaves reader view as
//! it leaves the page. See `docs/adr/0002-restyle-and-reader-view.md`.

use browser_core::reader::{Readable, ReaderLook, WORDS_A_MINUTE};
use serde_json::Value;

/// Mozilla's Readability, which takes an article out of a document.
const READABILITY: &str = include_str!("../../../vendor/readability/Readability.js");
/// What shows the article, over the page.
const READER: &str = include_str!("reader.js");
/// What tells the page's blocks of text.
pub const BLOCKS: &str = include_str!("reader_blocks.js");
/// What waits for the next thing the user does in reader view.
pub const NEXT: &str = "globalThis[Symbol.for('navi.reader')]?.next() ?? { closed: true }";
/// What leaves reader view.
pub const CLOSE: &str = "void globalThis[Symbol.for('navi.reader')]?.close()";

/// The script that shows the page's article alone, set as `look` says: its
/// value says whether there was one.
pub fn open(look: &ReaderLook) -> String {
    let look = serde_json::to_string(look).unwrap_or_else(|_| "{}".to_string());
    // Readability says itself to a `module` when there is one: the page's
    // own is not given it.
    format!(
        "(() => {{ const module = undefined;\n{READABILITY}\n;return ({READER})(Readability, {look}, {WORDS_A_MINUTE});\n}})()"
    )
}

/// The script that gives the text of the page's article, as reader view
/// would show it, with its title: `{ title, text }`. A page with no
/// article gives the text of its whole body. The page is left as it is:
/// Readability reads a copy of its document.
pub fn article_text(at_most: usize) -> String {
    format!(
        "(() => {{ const module = undefined;\n{READABILITY}\n;\
         let article = null;\
         try {{ article = new Readability(document.cloneNode(true)).parse(); }} catch (_) {{}}\
         const text = (article && article.textContent) || (document.body ? document.body.innerText : '');\
         return {{ title: (article && article.title) || document.title || '', \
                   text: text.replace(/\\s+/g, ' ').trim().slice(0, {at_most}) }};\n}})()"
    )
}

/// The title and the text in the page's answer to [`article_text`].
pub fn article(value: &Value) -> Option<(String, String)> {
    let text = value.get("text")?.as_str()?.trim();
    let title = value.get("title").and_then(Value::as_str).unwrap_or("");
    (!text.is_empty()).then(|| (title.trim().to_string(), text.to_string()))
}

/// Whether the page's answer to [`open`] says it showed an article.
pub fn opened(value: &Value) -> bool {
    value.get("opened").and_then(Value::as_bool) == Some(true)
}

/// What the page's answer to [`BLOCKS`] says.
pub fn readable(value: Value) -> Readable {
    serde_json::from_value(value).unwrap_or_default()
}

/// What the user did in reader view.
#[derive(Debug, PartialEq)]
pub enum Done {
    /// They set it otherwise.
    Look(ReaderLook),
    /// They left it.
    Closed,
}

/// What the page's answer to [`NEXT`] says the user did: `None` for what
/// cannot be read, which ends the waiting as leaving does.
pub fn done(value: &Value) -> Option<Done> {
    if value.get("closed").and_then(Value::as_bool) == Some(true) {
        return Some(Done::Closed);
    }
    let look = value.get("look")?;
    serde_json::from_value::<ReaderLook>(look.clone())
        .ok()
        .map(|look| Done::Look(look.sane()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::reader::{ReaderFont, ReaderTheme};
    use serde_json::json;

    #[test]
    fn the_script_carries_readability_and_the_look() {
        let script = open(&ReaderLook::default());
        assert!(script.contains("function Readability(doc, options)"));
        assert!(script.contains(r#""font":"serif""#));
        assert!(script.contains("230"));
        assert!(script.starts_with("(() => { const module = undefined;"));
        assert!(script.ends_with("})()"));
    }

    #[test]
    fn the_article_s_text_is_read_from_a_copy_of_the_page() {
        let script = article_text(500);
        assert!(script.contains("document.cloneNode(true)"));
        assert!(script.contains(".slice(0, 500)"));
        assert_eq!(
            article(&json!({ "title": " T ", "text": " Words. " })),
            Some(("T".into(), "Words.".into()))
        );
        assert_eq!(article(&json!({ "title": "T", "text": "  " })), None);
        assert_eq!(article(&Value::Null), None);
    }

    #[test]
    fn what_the_user_did_is_read_from_the_page() {
        assert_eq!(done(&json!({ "closed": true })), Some(Done::Closed));
        let look = done(
            &json!({ "look": { "font": "sans", "size": 99, "width": "wide", "theme": "dark" } }),
        );
        let Some(Done::Look(look)) = look else {
            panic!("a look: {look:?}")
        };
        assert_eq!(look.font, ReaderFont::Sans);
        assert_eq!(look.theme, ReaderTheme::Dark);
        assert_eq!(look.size, 28);
        assert_eq!(done(&json!({ "look": "red" })), None);
        assert_eq!(done(&Value::Null), None);
        assert!(opened(&json!({ "opened": true })));
        assert!(!opened(&json!({ "opened": false })));
    }

    #[test]
    fn blocks_a_page_tells_are_weighed() {
        let told = json!({ "blocks": [
            { "names": " ", "length": 900, "inListItem": false, "visible": true }
        ] });
        assert!(readable(told).has_article());
        assert!(!readable(json!("nonsense")).has_article());
    }
}
