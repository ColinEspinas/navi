//! The browser's side of the forms of pages that may ask for an address or
//! a card: what their frames tell, placed in the page and told to the
//! application, and the filling of one with what the user chose. See
//! [`crate::autofill`] for the channel.
//!
//! Every frame names itself only by being the one a message came from: its
//! origin is read from the address the browser committed for it.

use crate::{
    FormFill, FrameId, LoginFrame, PageEvent, PageId,
    autofill::{self, Report},
    backend::{browser_of, send_page},
    login_forms, logins,
};
use cef::*;

fn text(text: CefStringUserfree) -> String {
    CefString::from(&text).to_string()
}

/// A message came from a frame of `page`. `true` when it was one of those
/// about forms.
pub fn heard(
    page: PageId,
    browser: Option<&Browser>,
    frame: Option<&Frame>,
    message: &ProcessMessage,
) -> bool {
    if text(message.name()) != autofill::REPORT {
        return false;
    }
    let (Some(browser), Some(frame), Some(arguments)) = (browser, frame, message.argument_list())
    else {
        return true;
    };
    // The origin is the browser's word for the frame, not the page's.
    let Some(origin) = logins::origin_of(&text(frame.url())) else {
        return true;
    };
    let kind = text(arguments.string(0));
    let what = text(arguments.string(1));
    log::trace!("a frame of {page:?} told of its forms: {kind}");
    let Some(report) = autofill::read(&kind, &what) else {
        log::debug!("{page:?} told something of its forms that is not read: {kind}");
        return true;
    };
    let at = LoginFrame {
        frame: FrameId(text(frame.identifier())),
        origin,
    };
    match report {
        Report::Focus {
            fields,
            focused,
            place,
        } => {
            let placed = move |bounds| {
                send_page(
                    page,
                    PageEvent::FormFieldEntered {
                        at,
                        fields,
                        focused,
                        bounds,
                    },
                );
            };
            login_forms::place_in_page(page, browser, frame.clone(), place, Box::new(placed));
        }
        Report::Leave => send_page(page, PageEvent::FormFieldLeft),
        Report::Submit(fields) => send_page(page, PageEvent::FormSent { at, fields }),
    }
    true
}

/// Has the frame `at` names fill the form the user was last in with
/// `fills`, if its document is still of `at`'s origin.
pub fn fill(page: PageId, at: &LoginFrame, fills: &[FormFill]) {
    let Some(frame) = browser_of(page).and_then(|browser| {
        browser.frame_by_identifier(Some(&CefString::from(at.frame.0.as_str())))
    }) else {
        log::debug!("{page:?} no longer has the frame its form was filled for");
        return;
    };
    if frame.is_valid() == 0 || logins::origin_of(&text(frame.url())).as_ref() != Some(&at.origin) {
        log::info!("a form was not filled: its frame went to another origin");
        return;
    }
    let Some(mut message) = process_message_create(Some(&CefString::from(autofill::FILL))) else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_string(
            0,
            Some(&CefString::from(autofill::fills_json(fills).as_str())),
        );
        list.set_string(1, Some(&CefString::from(at.origin.as_str())));
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}
