//! The browser's side of what plays in pages: what their frames tell, put
//! together and told to the application; the media they are asked to play
//! or pause; muting; picture in picture; and Chromium's word that a page
//! sounds. See [`crate::media`] for the channel.

use crate::{
    MediaControl, PageEvent, PageId,
    backend::{browser_of, send_page},
    media::{self, Frames},
};
use cef::*;
use serde_json::json;
use std::{cell::RefCell, collections::HashMap};

thread_local! {
    /// What the frames of each page told, on CEF's thread.
    static PAGES: RefCell<HashMap<PageId, Frames>> = RefCell::new(HashMap::new());
}

/// The number of the developer tools requests that show a video in picture
/// in picture or bring it back. Their answers are not waited for.
const PICTURE_REQUEST: i32 = 3;
const _: () = assert!(PICTURE_REQUEST != crate::background::REQUEST);
const _: () = assert!(PICTURE_REQUEST < crate::sound::FIRST_REQUEST);

fn text(text: CefStringUserfree) -> String {
    CefString::from(&text).to_string()
}

/// A message came from a frame of `page`. `true` when it was one of those
/// about media.
pub fn heard(page: PageId, frame: Option<&Frame>, message: &ProcessMessage) -> bool {
    if text(message.name()) != media::REPORT {
        return false;
    }
    let (Some(frame), Some(arguments)) = (frame, message.argument_list()) else {
        return true;
    };
    let Some(told) = media::read(&text(arguments.string(0))) else {
        log::debug!("a frame of {page:?} told something of its media that is not read");
        return true;
    };
    let identifier = text(frame.identifier());
    let main = frame.is_main() != 0;
    let changed =
        PAGES.with_borrow_mut(|pages| pages.entry(page).or_default().told(&identifier, main, told));
    if let Some(media) = changed {
        log::debug!("{page:?} plays: {media:?}");
        send_page(page, PageEvent::Media(media));
    }
    true
}

/// A frame of `page` takes another document: what it told is over. The
/// page's own taking another is [`forget`].
pub fn frame_loads(page: PageId, frame: &Frame) {
    let identifier = text(frame.identifier());
    let changed = PAGES.with_borrow_mut(|pages| pages.get_mut(&page)?.forget(&identifier));
    if let Some(media) = changed {
        send_page(page, PageEvent::Media(media));
    }
}

/// A page takes another document, or closes: what its frames told is over.
/// The application is told, unless the page is gone.
pub fn forget(page: PageId, closed: bool) {
    let had = PAGES.with_borrow_mut(|pages| pages.remove(&page));
    let played = had.is_some_and(|frames| !frames.with(|_| true).is_empty());
    if played && !closed {
        send_page(page, PageEvent::Media(crate::Media::default()));
    }
}

/// Has the frames of `page` that have media of the kind play or pause it.
pub fn control(page: PageId, control: MediaControl) {
    let (action, frames) = PAGES.with_borrow(|pages| {
        let Some(frames) = pages.get(&page) else {
            return ("", Vec::new());
        };
        match control {
            MediaControl::Pause => ("pause", frames.with(|media| media.playing)),
            MediaControl::Play => ("play", frames.with(|media| media.paused)),
        }
    });
    let Some(browser) = browser_of(page) else {
        return;
    };
    for identifier in frames {
        let Some(frame) = browser.frame_by_identifier(Some(&CefString::from(identifier.as_str())))
        else {
            continue;
        };
        let Some(mut message) = process_message_create(Some(&CefString::from(media::CONTROL)))
        else {
            return;
        };
        if let Some(list) = message.argument_list() {
            list.set_string(0, Some(&CefString::from(action)));
        }
        frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
    }
}

/// Mutes the browser of a page, or lets it be heard.
pub fn mute(browser: &Browser, muted: bool) {
    if let Some(host) = browser.host() {
        host.set_audio_muted(i32::from(muted));
        log::debug!("a page is muted: {}", host.is_audio_muted() != 0);
    }
}

/// Shows the video of `page` in picture in picture or brings it back from
/// there, as if the user had asked the page: through the developer tools
/// protocol, which can say so.
pub fn picture_in_picture(page: PageId, enter: bool) {
    let Some(host) = browser_of(page).and_then(|browser| browser.host()) else {
        return;
    };
    let expression = if enter {
        media::PICTURE_IN_PICTURE
    } else {
        media::LEAVE_PICTURE_IN_PICTURE
    };
    let request = json!({
        "id": PICTURE_REQUEST,
        "method": "Runtime.evaluate",
        "params": {
            "expression": expression,
            "userGesture": true,
            "awaitPromise": false,
            "returnByValue": true,
        },
    });
    host.send_dev_tools_message(Some(request.to_string().as_bytes()));
}

// Chromium's word that a page sounds. CEF asks a page's audio handler how
// to capture its sound each time the page begins to be heard, and captures
// nothing when told not to: the page is heard as before. Chromium does not
// ask when the sound ends. Only pages in Alloy's style are asked.
wrap_audio_handler! {
    pub struct PageAudio {
        page: PageId,
    }

    impl AudioHandler {
        fn audio_parameters(
            &self,
            _browser: Option<&mut Browser>,
            _params: Option<&mut AudioParameters>,
        ) -> std::os::raw::c_int {
            log::debug!("{:?} is heard", self.page);
            send_page(self.page, PageEvent::Audible);
            0
        }
    }
}
