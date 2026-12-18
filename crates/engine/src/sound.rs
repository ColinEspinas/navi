//! Finding out whether a page plays sound.
//!
//! Chromium knows when a page is heard, and CEF tells no more than when it
//! begins to be (see [`crate::PageEvent::Audible`]), and only for pages in
//! Alloy's style. So the engine asks the page, through Chromium's developer
//! tools protocol, at the moment the application wants to know, and reads
//! the answers here. Nothing in this file touches CEF.
//!
//! What is looked at:
//!
//! * The page's own document, and the document of each frame that runs apart
//!   from it, as the frames of other sites do (a video of another site
//!   embedded in the page is one). Each of those is a target of the protocol
//!   of its own: the page's session attaches to them for the look, and lets
//!   go of them after.
//! * In each of these documents, the media elements that play, unmuted and
//!   with some volume, whether they are in the document or not, and the
//!   audio contexts that run (Web Audio). An audio context may run in
//!   silence, which cannot be told from outside it: one that runs counts as
//!   sound.
//! * The frames that run with the document they are in, as those of the same
//!   site do, are reached from it: the media elements in their documents are
//!   looked at. Not what they hold outside their documents, nor their audio
//!   contexts: the protocol asks those of one context at a time, and telling
//!   the contexts apart would have it report every message the page logs.
//! * A frame that runs with its document but cannot be read from it, being
//!   of another origin of the same site or sandboxed, is out of reach. The
//!   frames out of reach of the documents are counted: when there are more
//!   of them than frames attached, some were not looked at, and the answer
//!   is that the engine cannot tell.
//!
//! A question that fails, or a frame that goes during the look, makes the
//! answer the same: the engine cannot tell. Who asks keeps a page awake when
//! it cannot be told, rather than cut a sound short.

use crate::Sound;
use serde_json::{Value, json};
use std::collections::HashMap;

/// The first number of the requests of a look, by which their answers are
/// told from the others'. They go up to [`LAST_REQUEST`], then start again.
pub const FIRST_REQUEST: i32 = 100;
const LAST_REQUEST: i32 = 999;

const _: () = assert!(crate::background::REQUEST < FIRST_REQUEST);
const _: () = assert!(LAST_REQUEST < crate::hiding::FIRST_REQUEST);

/// The number of the request after `last`.
pub fn request_after(last: i32) -> i32 {
    if (FIRST_REQUEST..LAST_REQUEST).contains(&last) {
        last + 1
    } else {
        FIRST_REQUEST
    }
}

/// What the objects a look asks about are kept under in the page, to be let
/// go of together.
const GROUP: &str = "navi-sound";

/// Says whether the media elements of a document, and of the frames read
/// from it, play: unmuted, with some volume. Counts the frames that cannot
/// be read from it.
const SCAN: &str = "(() => { \
     const plays = media => !media.paused && !media.ended && !media.muted && media.volume > 0; \
     let playing = false; let outOfReach = 0; \
     const look = frame => { \
       let document; \
       try { document = frame.document; } catch { outOfReach += 1; return; } \
       if (!document) return; \
       for (const media of document.querySelectorAll('video, audio')) playing ||= plays(media); \
       for (let i = 0; i < frame.frames.length; i += 1) look(frame.frames[i]); \
     }; \
     look(window); \
     return { playing, outOfReach }; })()";

/// What is looked for in a document: its media elements, or its audio
/// contexts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Media,
    Audio,
}

impl Kind {
    /// The prototype every object of the kind has, as an expression: the
    /// objects are found by it. Undefined where there is no such kind.
    fn prototype(self) -> &'static str {
        match self {
            Kind::Media => "HTMLMediaElement.prototype",
            Kind::Audio => {
                "typeof AudioContext === 'function' ? AudioContext.prototype : undefined"
            }
        }
    }

    /// Says, of an array of objects of the kind, whether one is heard.
    /// The prototypes of the kinds below it are among the objects, as that
    /// of the audio elements is among the media elements: what they are
    /// asked throws, and they are passed over.
    fn heard(self) -> &'static str {
        match self {
            Kind::Media => {
                "function () { return this.some(media => { try { \
                 return !media.paused && !media.ended && !media.muted && media.volume > 0; \
                 } catch { return false; } }); }"
            }
            Kind::Audio => {
                "function () { return this.some(context => { try { \
                 return context.state === 'running'; } catch { return false; } }); }"
            }
        }
    }
}

/// What a request of a look asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// That the frames of other sites be attached.
    Attaching,
    /// What [`SCAN`] finds.
    Scanning,
    /// The prototype of a kind.
    Prototype(Kind),
    /// The objects of a kind.
    Objects(Kind),
    /// Whether one of them is heard.
    Heard(Kind),
}

/// A request of a look that has not been answered.
#[derive(Clone, Debug)]
struct Awaited {
    /// The session of the frame it was sent to: `None` for the page's own.
    session: Option<String>,
    step: Step,
}

/// A look for sound in a page, from its first requests until its answer.
#[derive(Debug, Default)]
pub struct Listening {
    awaited: HashMap<i32, Awaited>,
    /// The sessions of the frames attached for the look.
    attached: Vec<String>,
    /// How many frames the documents could not read.
    out_of_reach: usize,
    playing: bool,
    /// Something was not answered as asked.
    unsure: bool,
}

/// What the page's session is sent after a message, and the answer once
/// there is one.
#[derive(Debug, Default, PartialEq)]
pub struct Heard {
    pub send: Vec<String>,
    pub sound: Option<Sound>,
}

impl Listening {
    /// Starts a look: the requests to send to the page's session, each
    /// numbered by `next`.
    pub fn start(next: &mut impl FnMut() -> i32) -> (Self, Vec<String>) {
        let mut listening = Self::default();
        let send = listening.look_in(None, next);
        (listening, send)
    }

    /// Asks a document for what plays in it, and has the frames of other
    /// sites in it attached.
    fn look_in(&mut self, session: Option<&str>, next: &mut impl FnMut() -> i32) -> Vec<String> {
        let mut send = Vec::new();
        let mut ask = |listening: &mut Self, step: Step, method: &str, params: Value| {
            let id = next();
            listening.awaited.insert(
                id,
                Awaited {
                    session: session.map(str::to_string),
                    step,
                },
            );
            send.push(request(id, session, method, params));
        };
        ask(
            self,
            Step::Attaching,
            "Target.setAutoAttach",
            json!({
                "autoAttach": true,
                "waitForDebuggerOnStart": false,
                "flatten": true,
                "filter": [{ "type": "iframe" }],
            }),
        );
        ask(
            self,
            Step::Scanning,
            "Runtime.evaluate",
            json!({ "expression": SCAN, "returnByValue": true }),
        );
        for kind in [Kind::Media, Kind::Audio] {
            ask(
                self,
                Step::Prototype(kind),
                "Runtime.evaluate",
                json!({ "expression": kind.prototype(), "objectGroup": GROUP }),
            );
        }
        send
    }

    /// Takes in a message of the page's session. `None` when it is not one
    /// of the look's, to be heard by whoever else listens.
    pub fn heard(&mut self, message: &[u8], next: &mut impl FnMut() -> i32) -> Option<Heard> {
        let message: Value = serde_json::from_slice(message).ok()?;
        let send = if let Some(id) = message.get("id").and_then(Value::as_i64) {
            let awaited = self.awaited.remove(&i32::try_from(id).ok()?)?;
            let (step, unsure) = (awaited.step, self.unsure);
            let send = self.answered(awaited, &message, next);
            if self.unsure && !unsure {
                log::debug!("a look for sound cannot tell from the answer to {step:?}: {message}");
            }
            send
        } else {
            match message.get("method").and_then(Value::as_str)? {
                "Target.attachedToTarget" => {
                    let session = message.pointer("/params/sessionId")?.as_str()?;
                    self.attached.push(session.to_string());
                    self.look_in(Some(session), next)
                }
                "Target.detachedFromTarget" => {
                    let session = message.pointer("/params/sessionId")?.as_str()?;
                    if !self.attached.iter().any(|attached| attached == session) {
                        return None;
                    }
                    // The frame went during the look: what it was asked is
                    // not answered, and what it held is not known.
                    self.awaited
                        .retain(|_, awaited| awaited.session.as_deref() != Some(session));
                    self.unsure = true;
                    Vec::new()
                }
                _ => return None,
            }
        };
        Some(Heard {
            send,
            sound: self.sound(),
        })
    }

    /// Takes in the answer to a request, and says what to ask next.
    fn answered(
        &mut self,
        awaited: Awaited,
        message: &Value,
        next: &mut impl FnMut() -> i32,
    ) -> Vec<String> {
        let session = awaited.session.as_deref();
        let result = message
            .get("result")
            .filter(|result| result.get("exceptionDetails").is_none());
        let Some(result) = result else {
            // A frame that cannot have others attached has none attached,
            // which the count of the frames out of reach answers for.
            if awaited.step != Step::Attaching {
                self.unsure = true;
            }
            return Vec::new();
        };
        let mut ask = |step: Step, method: &str, params: Value| {
            let id = next();
            self.awaited.insert(
                id,
                Awaited {
                    session: session.map(str::to_string),
                    step,
                },
            );
            vec![request(id, session, method, params)]
        };
        match awaited.step {
            Step::Attaching => Vec::new(),
            Step::Scanning => {
                let found = result.pointer("/result/value");
                let playing = found
                    .and_then(|found| found.get("playing"))
                    .and_then(Value::as_bool);
                let out_of_reach = found
                    .and_then(|found| found.get("outOfReach"))
                    .and_then(Value::as_u64);
                match (playing, out_of_reach) {
                    (Some(playing), Some(out_of_reach)) => {
                        self.playing |= playing;
                        self.out_of_reach += usize::try_from(out_of_reach).unwrap_or(usize::MAX);
                    }
                    _ => self.unsure = true,
                }
                Vec::new()
            }
            Step::Prototype(kind) => {
                match result.pointer("/result/objectId").and_then(Value::as_str) {
                    Some(prototype) => ask(
                        Step::Objects(kind),
                        "Runtime.queryObjects",
                        json!({ "prototypeObjectId": prototype, "objectGroup": GROUP }),
                    ),
                    // A document without audio contexts has none to run.
                    None if kind == Kind::Audio => Vec::new(),
                    None => {
                        self.unsure = true;
                        Vec::new()
                    }
                }
            }
            Step::Objects(kind) => {
                match result.pointer("/objects/objectId").and_then(Value::as_str) {
                    Some(objects) => ask(
                        Step::Heard(kind),
                        "Runtime.callFunctionOn",
                        json!({
                            "objectId": objects,
                            "functionDeclaration": kind.heard(),
                            "returnByValue": true,
                        }),
                    ),
                    None => {
                        self.unsure = true;
                        Vec::new()
                    }
                }
            }
            Step::Heard(_) => {
                match result.pointer("/result/value").and_then(Value::as_bool) {
                    Some(heard) => self.playing |= heard,
                    None => self.unsure = true,
                }
                Vec::new()
            }
        }
    }

    /// The answer, once there is one: as soon as something is heard, and
    /// otherwise once every request is answered.
    fn sound(&self) -> Option<Sound> {
        if self.playing {
            return Some(Sound::Playing);
        }
        if !self.awaited.is_empty() {
            return None;
        }
        Some(if self.unsure || self.out_of_reach > self.attached.len() {
            Sound::Unknown
        } else {
            Sound::Silent
        })
    }

    /// The requests that let go of what the look took, once it has its
    /// answer: the frames attached for it, and the objects asked about.
    pub fn ending(&self, next: &mut impl FnMut() -> i32) -> Vec<String> {
        let mut send: Vec<String> = self
            .attached
            .iter()
            .map(|session| {
                request(
                    next(),
                    None,
                    "Target.detachFromTarget",
                    json!({ "sessionId": session }),
                )
            })
            .collect();
        send.push(request(
            next(),
            None,
            "Target.setAutoAttach",
            json!({ "autoAttach": false, "waitForDebuggerOnStart": false }),
        ));
        send.push(request(
            next(),
            None,
            "Runtime.releaseObjectGroup",
            json!({ "objectGroup": GROUP }),
        ));
        send
    }
}

/// A request of the protocol, to the page's own session or, with `session`,
/// to that of a frame attached to it.
fn request(id: i32, session: Option<&str>, method: &str, params: Value) -> String {
    let mut request = json!({ "id": id, "method": method, "params": params });
    if let Some(session) = session {
        request["sessionId"] = json!(session);
    }
    request.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers requests from the first, as the engine does.
    fn numbers() -> impl FnMut() -> i32 {
        let mut last = 0;
        move || {
            last = request_after(last);
            last
        }
    }

    /// The requests in `sent`, read back: number, session and method.
    fn read(sent: &[String]) -> Vec<(i32, Option<String>, String)> {
        sent.iter()
            .map(|request| {
                let request: Value = serde_json::from_str(request).expect("a request is JSON");
                (
                    request["id"].as_i64().expect("a number") as i32,
                    request["sessionId"].as_str().map(str::to_string),
                    request["method"].as_str().expect("a method").to_string(),
                )
            })
            .collect()
    }

    /// The number of the request of `sent` to `session` with `method`, which
    /// `expression` is part of when there is one.
    fn id_of(sent: &[String], session: Option<&str>, method: &str, expression: &str) -> i32 {
        sent.iter()
            .map(|request| serde_json::from_str::<Value>(request).expect("JSON"))
            .find(|request| {
                request["sessionId"].as_str() == session
                    && request["method"] == method
                    && request["params"]["expression"]
                        .as_str()
                        .unwrap_or_default()
                        .contains(expression)
            })
            .and_then(|request| request["id"].as_i64())
            .expect("the request was sent") as i32
    }

    fn answer(id: i32, result: Value) -> Vec<u8> {
        json!({ "id": id, "result": result })
            .to_string()
            .into_bytes()
    }

    /// Answers the questions about one document, sent in `sent` to
    /// `session`: what the scan finds, then whether objects of each kind are
    /// heard. Gives back the last thing heard.
    fn answer_document(
        listening: &mut Listening,
        next: &mut impl FnMut() -> i32,
        sent: &[String],
        session: Option<&str>,
        scanned: Value,
        media: bool,
        audio: Option<bool>,
    ) -> Heard {
        let scan = id_of(sent, session, "Runtime.evaluate", "outOfReach");
        let mut heard = listening
            .heard(
                &answer(scan, json!({ "result": { "value": scanned } })),
                next,
            )
            .expect("the scan is the look's");
        for (kind, plays) in [(Kind::Media, Some(media)), (Kind::Audio, audio)] {
            let prototype = id_of(sent, session, "Runtime.evaluate", kind.prototype());
            let Some(plays) = plays else {
                heard = listening
                    .heard(
                        &answer(prototype, json!({ "result": { "type": "undefined" } })),
                        next,
                    )
                    .expect("the look's");
                continue;
            };
            heard = listening
                .heard(
                    &answer(prototype, json!({ "result": { "objectId": "prototype" } })),
                    next,
                )
                .expect("the look's");
            let (objects, ..) = read(&heard.send)[0].clone();
            heard = listening
                .heard(
                    &answer(objects, json!({ "objects": { "objectId": "array" } })),
                    next,
                )
                .expect("the look's");
            let (call, ..) = read(&heard.send)[0].clone();
            heard = listening
                .heard(&answer(call, json!({ "result": { "value": plays } })), next)
                .expect("the look's");
        }
        heard
    }

    #[test]
    fn a_page_with_nothing_playing_is_silent_once_all_is_answered() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let methods: Vec<String> = read(&sent).into_iter().map(|(.., method)| method).collect();
        assert_eq!(
            methods,
            [
                "Target.setAutoAttach",
                "Runtime.evaluate",
                "Runtime.evaluate",
                "Runtime.evaluate"
            ]
        );
        let heard = answer_document(
            &mut listening,
            &mut next,
            &sent,
            None,
            json!({ "playing": false, "outOfReach": 0 }),
            false,
            Some(false),
        );
        // The frames are attached yet: no answer before that.
        assert_eq!(heard.sound, None);
        let attach = read(&sent)[0].0;
        let heard = listening
            .heard(&answer(attach, json!({})), &mut next)
            .expect("the look's");
        assert_eq!(heard.sound, Some(Sound::Silent));
    }

    #[test]
    fn a_media_element_heard_answers_at_once() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let scan = id_of(&sent, None, "Runtime.evaluate", "outOfReach");
        let heard = listening
            .heard(
                &answer(
                    scan,
                    json!({ "result": { "value": { "playing": true, "outOfReach": 0 } } }),
                ),
                &mut next,
            )
            .expect("the look's");
        assert_eq!(heard.sound, Some(Sound::Playing));
    }

    #[test]
    fn an_audio_context_that_runs_counts_as_sound() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let heard = answer_document(
            &mut listening,
            &mut next,
            &sent,
            None,
            json!({ "playing": false, "outOfReach": 0 }),
            false,
            Some(true),
        );
        assert_eq!(heard.sound, Some(Sound::Playing));
    }

    #[test]
    fn a_frame_of_another_site_is_attached_and_looked_in() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let heard = answer_document(
            &mut listening,
            &mut next,
            &sent,
            None,
            json!({ "playing": false, "outOfReach": 1 }),
            false,
            None,
        );
        assert_eq!(heard.sound, None);
        let attached = json!({
            "method": "Target.attachedToTarget",
            "params": {
                "sessionId": "frame",
                "targetInfo": { "type": "iframe" },
                "waitingForDebugger": false,
            },
        });
        let heard = listening
            .heard(attached.to_string().as_bytes(), &mut next)
            .expect("the look's");
        let in_frame = heard.send;
        assert!(
            read(&in_frame)
                .iter()
                .all(|(_, session, _)| session.as_deref() == Some("frame"))
        );
        let attach = read(&sent)[0].0;
        let heard = listening
            .heard(&answer(attach, json!({})), &mut next)
            .expect("the look's");
        assert_eq!(heard.sound, None);
        // The video in the frame plays, out of its document.
        let heard = answer_document(
            &mut listening,
            &mut next,
            &in_frame,
            Some("frame"),
            json!({ "playing": false, "outOfReach": 0 }),
            true,
            None,
        );
        assert_eq!(heard.sound, Some(Sound::Playing));
        // What was attached is let go of.
        let ending = read(&listening.ending(&mut next));
        assert_eq!(ending[0].2, "Target.detachFromTarget");
        assert!(ending.iter().all(|(_, session, _)| session.is_none()));
    }

    #[test]
    fn a_frame_out_of_reach_and_not_attached_cannot_be_told() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let attach = read(&sent)[0].0;
        // The page cannot have frames attached: none is.
        let failed = json!({ "id": attach, "error": { "code": -32000 } });
        listening.heard(failed.to_string().as_bytes(), &mut next);
        let heard = answer_document(
            &mut listening,
            &mut next,
            &sent,
            None,
            json!({ "playing": false, "outOfReach": 1 }),
            false,
            Some(false),
        );
        assert_eq!(heard.sound, Some(Sound::Unknown));
    }

    #[test]
    fn without_frames_a_page_that_cannot_have_any_attached_is_still_told() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let attach = read(&sent)[0].0;
        let failed = json!({ "id": attach, "error": { "code": -32000 } });
        listening.heard(failed.to_string().as_bytes(), &mut next);
        let heard = answer_document(
            &mut listening,
            &mut next,
            &sent,
            None,
            json!({ "playing": false, "outOfReach": 0 }),
            false,
            None,
        );
        assert_eq!(heard.sound, Some(Sound::Silent));
    }

    #[test]
    fn a_question_that_fails_cannot_be_told() {
        let mut next = numbers();
        let (mut listening, sent) = Listening::start(&mut next);
        let scan = id_of(&sent, None, "Runtime.evaluate", "outOfReach");
        let thrown = json!({ "result": { "type": "object" }, "exceptionDetails": {} });
        listening.heard(&answer(scan, thrown), &mut next);
        let attach = read(&sent)[0].0;
        listening.heard(&answer(attach, json!({})), &mut next);
        for kind in [Kind::Media, Kind::Audio] {
            let prototype = id_of(&sent, None, "Runtime.evaluate", kind.prototype());
            listening.heard(
                &answer(prototype, json!({ "result": { "type": "undefined" } })),
                &mut next,
            );
        }
        assert_eq!(listening.sound(), Some(Sound::Unknown));
    }

    #[test]
    fn a_frame_that_goes_during_the_look_cannot_be_told() {
        let mut next = numbers();
        let (mut listening, _) = Listening::start(&mut next);
        let attached = json!({
            "method": "Target.attachedToTarget",
            "params": { "sessionId": "frame", "targetInfo": { "type": "iframe" } },
        });
        listening.heard(attached.to_string().as_bytes(), &mut next);
        let detached = json!({
            "method": "Target.detachedFromTarget",
            "params": { "sessionId": "frame" },
        });
        assert!(
            listening
                .heard(detached.to_string().as_bytes(), &mut next)
                .is_some()
        );
        assert!(listening.unsure);
    }

    #[test]
    fn what_is_not_the_look_s_is_left_to_others() {
        let mut next = numbers();
        let (mut listening, _) = Listening::start(&mut next);
        assert_eq!(listening.heard(&answer(2, json!({})), &mut next), None);
        assert_eq!(
            listening.heard(br#"{"method":"Page.loadEventFired"}"#, &mut next),
            None
        );
        assert_eq!(listening.heard(b"not json", &mut next), None);
    }

    #[test]
    fn the_numbers_stay_between_the_others() {
        assert_eq!(request_after(0), FIRST_REQUEST);
        assert_eq!(request_after(FIRST_REQUEST), FIRST_REQUEST + 1);
        assert_eq!(request_after(LAST_REQUEST), FIRST_REQUEST);
    }
}
