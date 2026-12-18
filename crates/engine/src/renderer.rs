//! What the engine does in its renderer processes, those that run the
//! pages: it hears the login forms of the documents and fills them, hears
//! the forms that may ask for an address or a card and fills them, and
//! hears what their media elements play and plays or pauses them. See
//! [`crate::logins`] for the channel and why a page cannot speak through
//! it for another, [`crate::autofill`] and [`crate::media`].
//!
//! This code runs in a renderer, never in the application's process: what
//! it knows is that process's, and it tells the browser by messages only.

use crate::{autofill, logins, media};
use cef::*;
use std::{cell::RefCell, collections::HashMap, os::raw::c_int};

thread_local! {
    /// The function that fills a document's login, by the frame whose
    /// document it is, for as long as the document's context lives. It is
    /// the script's own, kept out of the page's reach.
    static FILLERS: RefCell<HashMap<String, V8Value>> = RefCell::new(HashMap::new());
    /// The function that fills a document's form with an address or a
    /// card, by frame, as [`FILLERS`].
    static FORM_FILLERS: RefCell<HashMap<String, V8Value>> = RefCell::new(HashMap::new());
    /// The function that plays or pauses a document's media, by frame, as
    /// [`FILLERS`].
    static CONTROLS: RefCell<HashMap<String, V8Value>> = RefCell::new(HashMap::new());
}

/// Runs `script`, a function of the engine's, in `context` with
/// `reporter`, and gives back its function named `name`.
fn run(
    context: &mut V8Context,
    script: &str,
    script_name: &str,
    reporter: V8Value,
    name: &str,
) -> Option<V8Value> {
    let mut made = None;
    let mut failed = None;
    context.eval(
        Some(&CefString::from(script)),
        Some(&CefString::from(script_name)),
        1,
        Some(&mut made),
        Some(&mut failed),
    );
    let made = made.filter(|made| made.is_function() != 0)?;
    let heard = made.execute_function_with_context(Some(context), None, Some(&[Some(reporter)]));
    heard
        .and_then(|heard| heard.value_bykey(Some(&CefString::from(name))))
        .filter(|function| function.is_function() != 0)
}

fn text(text: CefStringUserfree) -> String {
    CefString::from(&text).to_string()
}

wrap_render_process_handler! {
    pub struct RendererSide;

    impl RenderProcessHandler {
        /// A document's context is made, before any script of it runs:
        /// the scripts that hear its login forms and its media go in first.
        fn on_context_created(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            context: Option<&mut V8Context>,
        ) {
            let (Some(frame), Some(context)) = (frame, context) else {
                return;
            };
            if logins::origin_of(&text(frame.url())).is_none() {
                return;
            }
            let identifier = text(frame.identifier());
            let reporter = v8_value_create_function(
                Some(&CefString::from("report")),
                Some(&mut Reporter::new(logins::REPORT)),
            );
            let filler = reporter.and_then(|reporter| {
                run(context, logins::SCRIPT, logins::SCRIPT_NAME, reporter, "fill")
            });
            if let Some(filler) = filler {
                FILLERS.with_borrow_mut(|fillers| fillers.insert(identifier.clone(), filler));
            }
            let reporter = v8_value_create_function(
                Some(&CefString::from("report")),
                Some(&mut Reporter::new(autofill::REPORT)),
            );
            let filler = reporter.and_then(|reporter| {
                run(context, autofill::SCRIPT, autofill::SCRIPT_NAME, reporter, "fill")
            });
            if let Some(filler) = filler {
                FORM_FILLERS.with_borrow_mut(|fillers| fillers.insert(identifier.clone(), filler));
            }
            let reporter = v8_value_create_function(
                Some(&CefString::from("report")),
                Some(&mut MediaReporter::new()),
            );
            let control = reporter.and_then(|reporter| {
                run(context, media::SCRIPT, media::SCRIPT_NAME, reporter, "control")
            });
            if let Some(control) = control {
                CONTROLS.with_borrow_mut(|controls| controls.insert(identifier, control));
            }
        }

        fn on_context_released(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _context: Option<&mut V8Context>,
        ) {
            if let Some(frame) = frame {
                let frame = text(frame.identifier());
                FILLERS.with_borrow_mut(|fillers| fillers.remove(&frame));
                FORM_FILLERS.with_borrow_mut(|fillers| fillers.remove(&frame));
                CONTROLS.with_borrow_mut(|controls| controls.remove(&frame));
            }
        }

        /// The browser asks a frame to fill its login or its form with what
        /// the user chose, or to play or pause its media.
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> c_int {
            let Some(message) = message else { return 0 };
            let name = text(message.name());
            if name == media::CONTROL {
                let (Some(frame), Some(arguments)) = (frame, message.argument_list()) else {
                    return 1;
                };
                let control = CONTROLS.with_borrow(|controls| controls.get(&text(frame.identifier())).cloned());
                let (Some(control), Some(mut context)) = (control, frame.v8_context()) else {
                    return 1;
                };
                let action = v8_value_create_string(Some(&CefString::from(text(arguments.string(0)).as_str())));
                control.execute_function_with_context(Some(&mut context), None, Some(&[action]));
                return 1;
            }
            let fillers = match name.as_str() {
                logins::FILL => &FILLERS,
                autofill::FILL => &FORM_FILLERS,
                _ => return 0,
            };
            let (Some(frame), Some(arguments)) = (frame, message.argument_list()) else {
                return 1;
            };
            let filler = fillers.with_borrow(|fillers| fillers.get(&text(frame.identifier())).cloned());
            let (Some(filler), Some(mut context)) = (filler, frame.v8_context()) else {
                return 1;
            };
            let argument = |at: usize| {
                v8_value_create_string(Some(&CefString::from(text(arguments.string(at)).as_str())))
            };
            let given: Vec<Option<V8Value>> = (0..arguments.size().min(3)).map(argument).collect();
            filler.execute_function_with_context(Some(&mut context), None, Some(&given));
            1
        }
    }
}

// The function a script reports with: it sends what it is given to the
// browser, under the name of the script's messages, as the word of the
// frame whose document calls it.
wrap_v8_handler! {
    struct Reporter {
        channel: &'static str,
    }

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let Some([Some(kind), Some(what)]) = arguments else {
                return 1;
            };
            if kind.is_string() == 0 || what.is_string() == 0 {
                return 1;
            }
            let Some(frame) = v8_context_get_current_context().and_then(|context| context.frame())
            else {
                return 1;
            };
            let Some(mut message) = process_message_create(Some(&CefString::from(self.channel)))
            else {
                return 1;
            };
            if let Some(list) = message.argument_list() {
                list.set_string(0, Some(&CefString::from(text(kind.string_value()).as_str())));
                list.set_string(1, Some(&CefString::from(text(what.string_value()).as_str())));
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}

// The function the media script reports with: it sends what it is given to
// the browser, as the word of the frame whose document calls it.
wrap_v8_handler! {
    struct MediaReporter;

    impl V8Handler {
        fn execute(
            &self,
            _name: Option<&CefString>,
            _object: Option<&mut V8Value>,
            arguments: Option<&[Option<V8Value>]>,
            _retval: Option<&mut Option<V8Value>>,
            _exception: Option<&mut CefString>,
        ) -> c_int {
            let Some([Some(what)]) = arguments else {
                return 1;
            };
            if what.is_string() == 0 {
                return 1;
            }
            let Some(frame) = v8_context_get_current_context().and_then(|context| context.frame())
            else {
                return 1;
            };
            let Some(mut message) = process_message_create(Some(&CefString::from(media::REPORT)))
            else {
                return 1;
            };
            if let Some(list) = message.argument_list() {
                list.set_string(0, Some(&CefString::from(text(what.string_value()).as_str())));
            }
            frame.send_process_message(ProcessId::BROWSER, Some(&mut message));
            1
        }
    }
}
