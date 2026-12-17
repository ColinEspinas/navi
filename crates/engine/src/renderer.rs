//! What the engine does in its renderer processes, those that run the
//! pages: it hears the login forms of the documents and fills them. See
//! [`crate::logins`] for the channel and why a page cannot speak through
//! it for another.
//!
//! This code runs in a renderer, never in the application's process: what
//! it knows is that process's, and it tells the browser by messages only.

use crate::logins;
use cef::*;
use std::{cell::RefCell, collections::HashMap, os::raw::c_int};

thread_local! {
    /// The function that fills a document's login, by the frame whose
    /// document it is, for as long as the document's context lives. It is
    /// the script's own, kept out of the page's reach.
    static FILLERS: RefCell<HashMap<String, V8Value>> = RefCell::new(HashMap::new());
}

fn text(text: CefStringUserfree) -> String {
    CefString::from(&text).to_string()
}

wrap_render_process_handler! {
    pub struct RendererSide;

    impl RenderProcessHandler {
        /// A document's context is made, before any script of it runs:
        /// the script that hears its login forms goes in first.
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
            let Some(reporter) = v8_value_create_function(
                Some(&CefString::from("report")),
                Some(&mut Reporter::new()),
            ) else {
                return;
            };
            let mut made = None;
            let mut failed = None;
            context.eval(
                Some(&CefString::from(logins::SCRIPT)),
                Some(&CefString::from(logins::SCRIPT_NAME)),
                1,
                Some(&mut made),
                Some(&mut failed),
            );
            let Some(made) = made.filter(|made| made.is_function() != 0) else {
                return;
            };
            let heard = made.execute_function_with_context(
                Some(context),
                None,
                Some(&[Some(reporter)]),
            );
            let filler = heard
                .and_then(|heard| heard.value_bykey(Some(&CefString::from("fill"))))
                .filter(|fill| fill.is_function() != 0);
            if let Some(filler) = filler {
                let frame = text(frame.identifier());
                FILLERS.with_borrow_mut(|fillers| fillers.insert(frame, filler));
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
            }
        }

        /// The browser asks a frame to fill its login with what the user
        /// chose.
        fn on_process_message_received(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> c_int {
            let Some(message) = message else { return 0 };
            if text(message.name()) != logins::FILL {
                return 0;
            }
            let (Some(frame), Some(arguments)) = (frame, message.argument_list()) else {
                return 1;
            };
            let filler = FILLERS.with_borrow(|fillers| fillers.get(&text(frame.identifier())).cloned());
            let (Some(filler), Some(mut context)) = (filler, frame.v8_context()) else {
                return 1;
            };
            let argument = |at: usize| {
                v8_value_create_string(Some(&CefString::from(text(arguments.string(at)).as_str())))
            };
            filler.execute_function_with_context(
                Some(&mut context),
                None,
                Some(&[argument(0), argument(1), argument(2)]),
            );
            1
        }
    }
}

// The function the script reports with: it sends what it is given to the
// browser, as the word of the frame whose document calls it.
wrap_v8_handler! {
    struct Reporter;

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
            let Some(mut message) = process_message_create(Some(&CefString::from(logins::REPORT)))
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
