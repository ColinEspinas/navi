//! Hiding parts of a document, and hearing which classes and ids it has.
//!
//! A script run in the document does both: it has the document adopt the
//! stylesheet it is given, and, where the application wants the names, it
//! gives a watcher that collects them as elements come. The page's own
//! document is reached through Chromium's developer tools protocol, which
//! brings answers back: the engine asks the watcher for names not told yet,
//! the page answers when it has some, and the engine asks again, giving the
//! rules those names led to. None of the protocol's domains is turned on for
//! it: a page finds none of the signs by which developer tools are told to
//! be open.
//!
//! So the page never calls the browser: it is asked, as often as the engine
//! chooses. A page that finds its watcher can take the names meant for the
//! browser, or add rules to its own document, and no more. What it answers
//! is its own word and is read as such: short, of names only, and no more
//! than a document may tell.
//!
//! This file builds what is sent and reads what comes back. Nothing in it
//! touches CEF.

use serde_json::{Value, json};

/// The script: a function of the stylesheet and of what to watch for.
const SCRIPT: &str = include_str!("hiding.js");

/// The script that replaces the user's styles in a document shown.
const RESTYLE: &str = include_str!("restyle.js");

/// The first of the numbers the requests made here go by. Those under it
/// are the other requests the engine makes of a page.
pub const FIRST_REQUEST: i32 = 1000;

const _: () = assert!(crate::background::REQUEST < FIRST_REQUEST);

/// How long a document waits after telling names before it tells more, in
/// milliseconds: short enough that what the names lead to is hidden before
/// it is noticed, long enough that a document that keeps changing does not
/// keep the browser busy.
const PAUSE: u32 = 25;

/// The most classes, and the most ids, read from what a document tells at
/// once.
const NAMES_AT_ONCE: usize = 2000;

/// The longest name read, in characters. The names the filter lists know
/// are far shorter.
const NAME_LIMIT: usize = 128;

/// The most names a document collects before it stops listening to itself.
const NAMES_IN_ALL: usize = 50_000;

/// The longest text a document may tell at once, in characters: the most
/// names of the greatest length, and what stands between them.
const TOLD_AT_ONCE: usize = 2 * NAMES_AT_ONCE * (NAME_LIMIT + 1);

/// The longest answer read, in bytes. A character of what was told takes
/// six at most as the protocol writes it, and little stands around them.
const ANSWER_LIMIT: usize = 6 * TOLD_AT_ONCE + 1024;

/// What a document may tell in all before it is no longer asked. Each
/// telling counts for its length and for [`TELLING`], so that neither many
/// small ones nor a few large ones go on for ever.
pub const TOLD_IN_ALL: usize = 8 * 1024 * 1024;

/// What a telling counts for besides its length.
const TELLING: usize = 1024;

/// Whether hiding is for the document at `url`: it is for those of the web,
/// not for the engine's own pages, files, or documents written in an
/// address.
pub fn is_for(url: &str) -> bool {
    let scheme = url.split_once(':').map_or("", |(scheme, _)| scheme);
    scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
}

/// The number of the request after `last`.
pub fn request_after(last: i32) -> i32 {
    // Under the numbers of the application's own calls.
    if (FIRST_REQUEST..crate::dev_tools::FIRST_CALL - 1).contains(&last) {
        last + 1
    } else {
        FIRST_REQUEST
    }
}

/// The script that hides what `stylesheet` names in the document it runs
/// in, as an expression, and has the document take `styles`, the CSS the
/// user adds to its looks, when there is any. With `watch`, its value is
/// the document's watcher.
///
/// Both go in as JSON strings, which are strings of JavaScript too,
/// whatever they hold: nothing of them is read as code.
pub fn script(stylesheet: &str, styles: &str, watch: bool) -> String {
    let watch = watch.then(|| {
        json!({
            "pause": PAUSE,
            "atOnce": NAMES_AT_ONCE,
            "longest": NAME_LIMIT,
            "inAll": NAMES_IN_ALL,
        })
    });
    format!(
        "({SCRIPT})({}, {}, {})",
        json!(stylesheet),
        json!(watch),
        json!(styles)
    )
}

/// The script that gives a document already shown `styles`, the CSS the
/// user adds to its looks now, in place of what it took as it loaded:
/// empty, it only takes that away. As for [`script`], the styles go in as
/// a JSON string.
pub fn restyle(styles: &str) -> String {
    format!("({RESTYLE})({})", json!(styles))
}

/// The message that starts hiding in a page's own document. Its answer
/// names the watcher: see [`watcher`].
pub fn start(request: i32, stylesheet: &str, styles: &str, watch: bool) -> String {
    json!({
        "id": request,
        "method": "Runtime.evaluate",
        "params": {
            "expression": script(stylesheet, styles, watch),
            // Nothing of it shows in the page's console, nor stops in the
            // developer tools the user may have open.
            "silent": true,
        },
    })
    .to_string()
}

/// The watcher in the answer to [`start`], by the name the protocol gives
/// it. `None` when the document gave none.
pub fn watcher(answer: &[u8]) -> Option<String> {
    if answer.len() > ANSWER_LIMIT {
        return None;
    }
    let answer: Value = serde_json::from_slice(answer).ok()?;
    let name = answer.pointer("/result/objectId")?.as_str()?;
    Some(name.to_string())
}

/// The message that gives a document more rules, `stylesheet`, and asks its
/// watcher for names not told yet. The answer comes when the document has
/// some, which may be never: see [`Told::read`].
pub fn ask(request: i32, watcher: &str, stylesheet: &str) -> String {
    // A page can change everything its scripts reach, the watcher's doings
    // included, but not this function, nor what a text is or how long. So
    // the answer is a text of a bounded length whatever the page does.
    let asking = format!(
        "async function(css) {{ \
           const told = await this.next(css); \
           return typeof told === 'string' && told.length <= {TOLD_AT_ONCE} ? told : ''; \
         }}"
    );
    json!({
        "id": request,
        "method": "Runtime.callFunctionOn",
        "params": {
            "objectId": watcher,
            "functionDeclaration": asking,
            "arguments": [{ "value": stylesheet }],
            "awaitPromise": true,
            "returnByValue": true,
            "silent": true,
        },
    })
    .to_string()
}

/// Classes and ids a document told it has.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Told {
    pub classes: Vec<String>,
    pub ids: Vec<String>,
    /// What the telling counts for, towards [`TOLD_IN_ALL`].
    pub weight: usize,
}

impl Told {
    /// Reads the answer to [`ask`]: the classes on a line, then the ids,
    /// with spaces between the names. What is not a name is left out, and so
    /// is what comes after the most names read at once.
    pub fn read(answer: &[u8]) -> Result<Self, Unreadable> {
        if answer.len() > ANSWER_LIMIT {
            return Err(Unreadable);
        }
        let answer: Value = serde_json::from_slice(answer).map_err(|_| Unreadable)?;
        // The watcher failed, or something a page put in its place did.
        if answer.get("exceptionDetails").is_some() {
            return Err(Unreadable);
        }
        let told = answer
            .pointer("/result/value")
            .and_then(Value::as_str)
            .ok_or(Unreadable)?;
        let (classes, ids) = told.split_once('\n').ok_or(Unreadable)?;
        let names = |line: &str| -> Vec<String> {
            line.split(' ')
                .filter(|name| is_name(name))
                .take(NAMES_AT_ONCE)
                .map(str::to_string)
                .collect()
        };
        Ok(Self {
            classes: names(classes),
            ids: names(ids),
            weight: told.len() + TELLING,
        })
    }

    /// Whether no name was read.
    pub fn is_empty(&self) -> bool {
        self.classes.is_empty() && self.ids.is_empty()
    }
}

/// The answer is not a telling of names: the document is gone, or the page
/// meddled with its watcher.
#[derive(Debug, PartialEq, Eq)]
pub struct Unreadable;

/// Whether a text can be the name of a class or an id: not empty, not long,
/// and without the spaces and line ends that stand between names.
fn is_name(text: &str) -> bool {
    !text.is_empty()
        && text.chars().take(NAME_LIMIT + 1).count() <= NAME_LIMIT
        && !text
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(message: &str) -> Value {
        serde_json::from_str(message).expect("a message is JSON")
    }

    /// The answer a document gives when its watcher tells `told`.
    fn telling(told: &str) -> Vec<u8> {
        json!({ "result": { "type": "string", "value": told } })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn hiding_is_for_documents_of_the_web_only() {
        assert!(is_for("https://news.example/today"));
        assert!(is_for("http://news.example/"));
        assert!(is_for("HTTPS://news.example/"));
        for url in [
            "about:blank",
            "about:settings",
            "chrome://version/",
            "devtools://devtools/bundled/devtools_app.html",
            "file:///C:/page.html",
            "data:text/html,<p class=advert>",
            "blob:https://news.example/1b2c",
            "view-source:https://news.example/",
            "httpsx://news.example/",
            "news.example",
            "",
        ] {
            assert!(!is_for(url), "{url}");
        }
    }

    #[test]
    fn the_script_is_the_function_called_with_the_stylesheet() {
        let stylesheet = ".advert { display: none !important; }\n";
        let script = script(stylesheet, "", false);
        let arguments = script
            .strip_prefix(&format!("({SCRIPT})("))
            .and_then(|rest| rest.strip_suffix(", null, \"\")"))
            .expect("the function, then what it is called with");
        assert_eq!(value(arguments), Value::from(stylesheet));
    }

    #[test]
    fn a_stylesheet_stays_a_text_whatever_it_holds() {
        // What would end a string, a call or a script if it were read as
        // code, and the line ends JavaScript once refused in a string.
        let stylesheet = "a[href=\"x\"] {}\n'); alert(1); ('\\\n</script>\u{2028}\u{2029}\0`${x}`";
        let script = script(stylesheet, "", false);
        let arguments = script
            .strip_prefix(&format!("({SCRIPT})("))
            .and_then(|rest| rest.strip_suffix(", null, \"\")"))
            .expect("the function, then what it is called with");
        // One JSON string, which says the stylesheet again to the letter.
        assert_eq!(value(arguments), Value::from(stylesheet));
        // Nothing in it ends the string early: no quote stands bare, and no
        // line ends in it.
        let inside = &arguments[1..arguments.len() - 1];
        assert!(!inside.replace("\\\\", "").replace("\\\"", "").contains('"'));
        assert!(!inside.contains(['\n', '\r', '\0']));
    }

    #[test]
    fn a_watcher_is_asked_for_with_what_bounds_it() {
        let script = script("", "", true);
        let limits = script
            .strip_prefix(&format!("({SCRIPT})(\"\", "))
            .and_then(|rest| rest.strip_suffix(", \"\")"))
            .expect("the function, then what it is called with");
        assert_eq!(
            value(limits),
            json!({
                "pause": PAUSE,
                "atOnce": NAMES_AT_ONCE,
                "longest": NAME_LIMIT,
                "inAll": NAMES_IN_ALL,
            })
        );
    }

    #[test]
    fn styles_come_last_and_stay_a_text() {
        let styles = "body { background: red }\n'); alert(1); ('</script>";
        let script = script("", styles, false);
        let arguments = script
            .strip_prefix(&format!("({SCRIPT})(\"\", null, "))
            .and_then(|rest| rest.strip_suffix(')'))
            .expect("the function, then what it is called with");
        assert_eq!(value(arguments), Value::from(styles));
    }

    #[test]
    fn styles_given_again_stay_a_text() {
        let styles = "body { color: red }\n'); alert(1); ('</script>";
        let arguments = restyle(styles)
            .strip_prefix(&format!("({RESTYLE})("))
            .and_then(|rest| rest.strip_suffix(')'))
            .map(str::to_string)
            .expect("the function, then what it is called with");
        assert_eq!(value(&arguments), Value::from(styles));
        assert_eq!(restyle(""), format!("({RESTYLE})(\"\")"));
    }

    #[test]
    fn hiding_starts_with_one_message_that_enables_nothing() {
        let stylesheet = ".advert { display: none !important; }\n";
        let message = value(&start(1003, stylesheet, "", true));
        assert_eq!(message["id"], 1003);
        assert_eq!(message["method"], "Runtime.evaluate");
        assert_eq!(
            message["params"]["expression"],
            script(stylesheet, "", true)
        );
        assert_eq!(message["params"]["silent"], true);
        // The watcher comes back by name, not as a copy of itself.
        assert_eq!(message["params"].get("returnByValue"), None);
    }

    #[test]
    fn the_watcher_is_named_in_the_answer_to_the_start() {
        let answer = br#"{"result":{"type":"object","className":"Object","description":"Object","objectId":"-71.2.1"}}"#;
        assert_eq!(watcher(answer), Some("-71.2.1".to_string()));
        // Without one: nothing to watch for, or not a document for it.
        assert_eq!(
            watcher(br#"{"result":{"type":"object","subtype":"null","value":null}}"#),
            None
        );
        assert_eq!(watcher(br#"{"result":{"type":"undefined"}}"#), None);
        assert_eq!(watcher(b"not json"), None);
    }

    #[test]
    fn rules_are_given_as_an_argument_and_not_as_code() {
        let stylesheet = "'); alert(1); ('\n.advert { display: none !important; }\n";
        let message = value(&ask(1004, "-71.2.1", stylesheet));
        assert_eq!(message["id"], 1004);
        assert_eq!(message["method"], "Runtime.callFunctionOn");
        let params = &message["params"];
        assert_eq!(params["objectId"], "-71.2.1");
        assert_eq!(params["arguments"], json!([{ "value": stylesheet }]));
        assert_eq!(params["awaitPromise"], true);
        assert_eq!(params["returnByValue"], true);
        let asking = params["functionDeclaration"]
            .as_str()
            .expect("the function is a text");
        assert!(!asking.contains("alert"));
        // The function bounds what comes back.
        assert!(asking.contains(&format!("told.length <= {TOLD_AT_ONCE}")));
    }

    #[test]
    fn what_a_document_tells_is_read_as_classes_then_ids() {
        let text = "article advert advert-wide\nmain top-banner";
        assert_eq!(
            Told::read(&telling(text)),
            Ok(Told {
                classes: vec![
                    "article".to_string(),
                    "advert".to_string(),
                    "advert-wide".to_string()
                ],
                ids: vec!["main".to_string(), "top-banner".to_string()],
                weight: text.len() + TELLING,
            })
        );
        // Of one kind only.
        let classes = Told::read(&telling("advert\n")).expect("classes alone");
        assert_eq!(classes.classes, ["advert"]);
        assert!(classes.ids.is_empty());
        let ids = Told::read(&telling("\ntop-banner")).expect("ids alone");
        assert!(ids.classes.is_empty());
        assert_eq!(ids.ids, ["top-banner"]);
    }

    #[test]
    fn what_is_not_a_name_is_left_out() {
        let long = "x".repeat(NAME_LIMIT + 1);
        let longest = "é".repeat(NAME_LIMIT);
        let told = Told::read(&telling(&format!(
            "advert  {long} {longest} tab\there bell\u{7} wide\u{a0}gap\ntop\nbanner main"
        )))
        .expect("a telling");
        assert_eq!(told.classes, ["advert".to_string(), longest]);
        // What follows the classes' line is the ids', line ends and all.
        assert_eq!(told.ids, ["main"]);
    }

    #[test]
    fn no_more_names_are_read_at_once_than_a_document_may_tell() {
        let many: Vec<String> = (0..NAMES_AT_ONCE + 10)
            .map(|number| format!("c{number}"))
            .collect();
        let line = many.join(" ");
        let told = Told::read(&telling(&format!("{line}\n{line}"))).expect("a telling");
        assert_eq!(told.classes.len(), NAMES_AT_ONCE);
        assert_eq!(told.ids.len(), NAMES_AT_ONCE);
        assert_eq!(told.classes[..], many[..NAMES_AT_ONCE]);
        // It counts for all it told, read or not.
        assert_eq!(told.weight, 2 * line.len() + 1 + TELLING);
    }

    #[test]
    fn a_telling_counts_for_something_even_when_it_tells_nothing() {
        let told = Told::read(&telling("\n")).expect("a telling");
        assert!(told.is_empty());
        assert_eq!(told.weight, 1 + TELLING);
        // So a document that tells nothing over and over is done with too.
        assert!(TOLD_IN_ALL / told.weight < 10_000);
    }

    #[test]
    fn an_answer_that_is_not_a_telling_is_refused() {
        // What the asking function gives for anything but a short text.
        assert_eq!(Told::read(&telling("")), Err(Unreadable));
        // No line for the ids.
        assert_eq!(Told::read(&telling("advert top-banner")), Err(Unreadable));
        assert_eq!(Told::read(b"not json"), Err(Unreadable));
        assert_eq!(
            Told::read(br#"{"result":{"type":"undefined"}}"#),
            Err(Unreadable)
        );
        assert_eq!(
            Told::read(br#"{"result":{"type":"number","value":12}}"#),
            Err(Unreadable)
        );
        // The watcher threw, or was replaced by something that did.
        assert_eq!(
            Told::read(
                br#"{"result":{"type":"string","value":"advert\n"},"exceptionDetails":{"exceptionId":1,"text":"Uncaught"}}"#
            ),
            Err(Unreadable)
        );
    }

    #[test]
    fn an_answer_longer_than_any_telling_is_not_read() {
        let mut answer = telling("advert\n");
        answer.resize(ANSWER_LIMIT + 1, b' ');
        assert_eq!(Told::read(&answer), Err(Unreadable));
        assert_eq!(watcher(&answer), None);
        // The longest telling there can be fits.
        let name = "x".repeat(NAME_LIMIT);
        let line = vec![name; NAMES_AT_ONCE].join(" ");
        let longest = format!("{line}\n{line}");
        assert!(longest.len() <= TOLD_AT_ONCE);
        assert!(telling(&longest).len() <= ANSWER_LIMIT);
        let told = Told::read(&telling(&longest)).expect("the longest telling");
        assert_eq!(told.classes.len(), NAMES_AT_ONCE);
    }

    #[test]
    fn requests_are_numbered_from_the_first_and_start_over_after_the_last() {
        assert_eq!(request_after(0), FIRST_REQUEST);
        assert_eq!(request_after(FIRST_REQUEST), FIRST_REQUEST + 1);
        assert_eq!(request_after(i32::MAX), FIRST_REQUEST);
        assert_eq!(
            request_after(crate::dev_tools::FIRST_CALL - 1),
            FIRST_REQUEST
        );
    }
}
