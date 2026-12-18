//! Translating pages, on the user's machine: the scripts run in a page to
//! tell its language and to translate it in place, and the page of the
//! browser's own that translates, with the files it loads.
//!
//! A page is translated by a script in it ([`START`]) that cuts its text
//! into units and hands them over as they come into view ([`NEXT`]); the
//! window sends them to its translator, a page that is never shown, where
//! Mozilla's Bergamot engine runs with the models of the pair of languages
//! ([`translate`]); what they became goes back to the page ([`apply`]).
//! Nothing of the page goes anywhere else. The models are downloaded the
//! first time the user translates from a language: see [`models`]. The
//! choice of Bergamot is told in `docs/adr/0004-translation-on-device.md`.

pub mod models;

use browser_core::translation::{
    Pair,
    listing::FileType,
    store::{ENGINE_FILE, Store},
};
use engine::{LocalAnswer, LocalFile};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

pub use models::Translations;

/// The origin of the translator's page and of its files: no server answers
/// it, the browser does, for that page alone.
pub const ORIGIN: &str = "https://translations.navi.invalid";

/// What tells the language of a page.
pub const SAMPLE: &str = include_str!("translation/sample.js");
/// What translates a page in place.
const TRANSLATE: &str = include_str!("translation/translate.js");
/// What waits for the next units of the page to translate.
pub const NEXT: &str = "globalThis[Symbol.for('navi.translate')]?.next() ?? { stopped: true }";
/// What shows the page as it was.
pub const STOP: &str = "void globalThis[Symbol.for('navi.translate')]?.stop()";

/// The translator's page and its scripts.
const TRANSLATOR_PAGE: &str = include_str!("translation/translator.html");
const TRANSLATOR: &str = include_str!("translation/translator.js");
/// What runs Mozilla's engine in a page, as Firefox has it: see
/// `vendor/bergamot/`.
const BERGAMOT: &str = include_str!("../../../vendor/bergamot/bergamot-translator.js");

/// The script that starts translating the page from `from` into `to`.
pub fn start(from: &str, to: &str) -> String {
    let pair = json!({ "from": from, "to": to });
    format!("({TRANSLATE})({pair})")
}

/// What a page told of its language, in answer to [`SAMPLE`].
#[derive(Debug, Default, Deserialize, PartialEq)]
pub struct Told {
    /// The language its root names: empty for none.
    #[serde(default)]
    pub lang: String,
    /// The start of its text.
    #[serde(default)]
    pub sample: String,
    /// Whether it is translated already.
    #[serde(default)]
    pub translated: bool,
}

/// What the page's answer to [`SAMPLE`] says.
pub fn told(value: Value) -> Told {
    serde_json::from_value(value).unwrap_or_default()
}

/// A unit of a page to translate: its text, which is markup when `html`.
#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Unit {
    pub id: u64,
    pub text: String,
    #[serde(default)]
    pub html: bool,
}

/// What the page's answer to [`NEXT`] says.
#[derive(Debug, PartialEq)]
pub enum Next {
    /// Units to translate: none when the page had nothing new to give.
    Units(Vec<Unit>),
    /// The page stopped translating: the user showed the original, or the
    /// page cannot be read.
    Stopped,
}

pub fn next(value: &Value) -> Next {
    if value.get("stopped").and_then(Value::as_bool) == Some(true) {
        return Next::Stopped;
    }
    match value.get("units") {
        Some(units) => serde_json::from_value(units.clone())
            .map(Next::Units)
            .unwrap_or(Next::Stopped),
        None => Next::Stopped,
    }
}

/// The script that puts back what each unit became.
pub fn apply(units: &[Unit], results: &[String]) -> String {
    let results: Vec<Value> = units
        .iter()
        .zip(results)
        .map(|(unit, text)| json!({ "id": unit.id, "text": text }))
        .collect();
    format!(
        "globalThis[Symbol.for('navi.translate')]?.apply({})",
        Value::Array(results)
    )
}

/// The models `route` goes through, as the translator takes them: the path
/// of each file under [`ORIGIN`], with the name the listing gave it.
/// `None` when one of them is not kept whole.
pub fn route_for(store: &Store, route: &[Pair]) -> Option<Value> {
    let mut steps = Vec::new();
    for pair in route {
        let model = store.model(pair)?;
        let mut files = serde_json::Map::new();
        for (kind, file) in &model.files {
            let file_type = file_type(kind)?;
            files.insert(
                kind.clone(),
                json!({
                    "path": format!("/models/{}/{}", pair.key(), file_type.file_name()),
                    "name": file.name,
                }),
            );
        }
        steps.push(json!({ "from": pair.from, "to": pair.to, "files": files }));
    }
    Some(Value::Array(steps))
}

fn file_type(key: &str) -> Option<FileType> {
    [
        FileType::Model,
        FileType::Lex,
        FileType::Vocab,
        FileType::Srcvocab,
        FileType::Trgvocab,
    ]
    .into_iter()
    .find(|kind| kind.key() == key)
}

/// The script that has the translator translate `units` through `route`
/// (see [`route_for`]): its value is what each became, in their order.
/// The translator's page may not be ready yet: then it waits a moment for
/// it, and fails when it never is.
pub fn translate(route: &Value, units: &[Unit]) -> String {
    let items: Vec<Value> = units
        .iter()
        .map(|unit| json!({ "text": unit.text, "html": unit.html }))
        .collect();
    format!(
        "(async () => {{ for (let tries = 0; typeof translate !== 'function' && tries < 100; tries++) \
         await new Promise((done) => setTimeout(done, 50)); \
         if (typeof translate !== 'function') throw new Error(`no translator at ${{location.href}}, \
         ${{document.readyState}}: ${{globalThis.translatorProblem ?? 'nothing said'}}`); \
         return translate({route}, {}); }})()",
        Value::Array(items)
    )
}

/// What the translator's answer to [`translate`] says each unit became:
/// `None` when it is not as many texts.
pub fn translated(value: Value, units: &[Unit]) -> Option<Vec<String>> {
    let texts: Vec<String> = serde_json::from_value(value).ok()?;
    (texts.len() == units.len()).then_some(texts)
}

/// What answers the translator's page for each path of [`ORIGIN`]: the page
/// and its scripts, which are the program's, and the engine and the models
/// kept in `store`. Nothing else of the profile is reached: a model's path
/// names a pair of languages and one of its kinds of files.
pub fn files(store: Store) -> LocalAnswer {
    Arc::new(move |path: &str| match path {
        "/" => Some((LocalFile::Bytes(TRANSLATOR_PAGE.as_bytes()), "text/html")),
        "/translator.js" => Some((LocalFile::Bytes(TRANSLATOR.as_bytes()), "text/javascript")),
        "/bergamot-translator.js" => {
            Some((LocalFile::Bytes(BERGAMOT.as_bytes()), "text/javascript"))
        }
        _ => {
            if path == format!("/engine/{ENGINE_FILE}") {
                return Some((LocalFile::File(store.engine_path()), "application/wasm"));
            }
            let (key, name) = path.strip_prefix("/models/")?.split_once('/')?;
            let pair = Pair::of_key(key)?;
            let kind = [
                FileType::Model,
                FileType::Lex,
                FileType::Vocab,
                FileType::Srcvocab,
                FileType::Trgvocab,
            ]
            .into_iter()
            .find(|kind| kind.file_name() == name)?;
            Some((
                LocalFile::File(store.model_directory(&pair).join(kind.file_name())),
                "application/octet-stream",
            ))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_scripts_carry_what_they_are_given() {
        let script = start("fr", "en");
        assert!(script.starts_with("(// Translation, in the page"));
        assert!(script.ends_with(r#")({"from":"fr","to":"en"})"#));
        let units = [Unit {
            id: 3,
            text: "<b data-n=\"0\">Bonjour</b>".to_string(),
            html: true,
        }];
        assert_eq!(
            apply(&units, &["<b data-n=\"0\">Hello</b>".to_string()]),
            r#"globalThis[Symbol.for('navi.translate')]?.apply([{"id":3,"text":"<b data-n=\"0\">Hello</b>"}])"#
        );
        let call = translate(&json!([{ "from": "fr", "to": "en" }]), &units);
        assert!(
            call.contains(r#"return translate([{"from":"fr","to":"en"}], [{"#),
            "{call}"
        );
        assert!(
            call.contains(r#""text":"<b data-n=\"0\">Bonjour</b>""#),
            "{call}"
        );
        assert!(call.contains(r#""html":true"#), "{call}");
        assert!(call.ends_with("}]); })()"), "{call}");
    }

    #[test]
    fn what_the_page_gives_is_read() {
        assert_eq!(
            next(&json!({ "units": [{ "id": 1, "text": "Bonjour", "html": false }] })),
            Next::Units(vec![Unit {
                id: 1,
                text: "Bonjour".to_string(),
                html: false
            }])
        );
        assert_eq!(next(&json!({ "units": [] })), Next::Units(Vec::new()));
        assert_eq!(next(&json!({ "stopped": true })), Next::Stopped);
        assert_eq!(next(&Value::Null), Next::Stopped);
        assert_eq!(next(&json!({ "units": "odd" })), Next::Stopped);
        let page = told(json!({ "lang": "fr", "sample": "Bonjour", "translated": false }));
        assert_eq!(page.lang, "fr");
        assert_eq!(told(json!(42)), Told::default());
        let units = [Unit {
            id: 1,
            text: "a".to_string(),
            html: false,
        }];
        assert_eq!(
            translated(json!(["b"]), &units),
            Some(vec!["b".to_string()])
        );
        assert_eq!(translated(json!(["b", "c"]), &units), None);
        assert_eq!(translated(json!(null), &units), None);
    }

    #[test]
    fn the_translator_reaches_its_own_files_and_no_others() {
        let folder = tempfile::tempdir().expect("a folder");
        let store = Store::new(folder.path());
        let answer = files(store.clone());
        let path_of = |path: &str| match answer(path) {
            Some((LocalFile::File(file), _)) => Some(file),
            _ => None,
        };
        assert!(matches!(
            answer("/"),
            Some((LocalFile::Bytes(_), "text/html"))
        ));
        assert!(matches!(
            answer("/bergamot-translator.js"),
            Some((LocalFile::Bytes(_), _))
        ));
        assert_eq!(
            path_of("/engine/bergamot-translator.wasm"),
            Some(store.engine_path())
        );
        assert_eq!(
            path_of("/models/fr-en/model.bin"),
            Some(
                store
                    .model_directory(&Pair::new("fr", "en"))
                    .join("model.bin")
            )
        );
        assert!(answer("/models/fr-en/model.json").is_none());
        assert!(answer("/models/../../settings.json").is_none());
        assert!(answer("/models/fr-en/../../x/model.bin").is_none());
        assert!(answer("/models/xx-en/model.bin").is_none());
        assert!(answer("/engine/other.wasm").is_none());
        assert!(answer("/settings.json").is_none());
    }
}
