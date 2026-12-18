//! Pages of the browser's own whose files are on the machine: what one page
//! may load from an origin of its own, answered by the application without
//! going on the network.
//!
//! The application names, for one page, an origin (`https://….invalid`,
//! which no server answers) and what answers each path under it: bytes it
//! holds, or a file. A request of that page for that origin is answered
//! here; the same address asked for by any other page goes to the network
//! as any address does, and finds nothing there. The page translating text
//! is one: its engine and models are files of the profile (see
//! `browser_core::translation`).

use crate::PageId;
use cef::*;
use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    os::raw::c_int,
    path::PathBuf,
    sync::{Arc, Mutex},
};

/// What answers a path of a page's own origin.
#[derive(Clone, Debug)]
pub enum LocalFile {
    /// These bytes, of the program's own.
    Bytes(&'static [u8]),
    /// The file at this path, read as it is asked for.
    File(PathBuf),
}

/// What answers each path of a page's origin, with the type of its content:
/// `None` for a path it does not have. Called on CEF's network thread.
pub type Answer = Arc<dyn Fn(&str) -> Option<(LocalFile, &'static str)> + Send + Sync>;

/// The pages that load from an origin of their own: the origin, and what
/// answers its paths.
static SERVED: Mutex<Option<HashMap<PageId, (String, Answer)>>> = Mutex::new(None);

/// Has `page` load what it asks of `origin` from what `answer` gives, until
/// it closes or is told otherwise.
pub(crate) fn serve(page: PageId, origin: &str, answer: Answer) {
    let origin = origin.trim_end_matches('/').to_string();
    SERVED
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(page, (origin, answer));
}

/// `page` loads nothing of its own any more.
pub(crate) fn forget(page: PageId) {
    if let Some(served) = SERVED
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .as_mut()
    {
        served.remove(&page);
    }
}

/// The path `url` asks of `origin`, without its query: `None` for an
/// address of another origin.
fn path_of<'a>(url: &'a str, origin: &str) -> Option<&'a str> {
    let rest = url.strip_prefix(origin)?;
    if !(rest.is_empty() || rest.starts_with(['/', '?', '#'])) {
        return None;
    }
    let path = rest.split(['?', '#']).next().unwrap_or("");
    Some(if path.is_empty() { "/" } else { path })
}

/// What answers the request of `page` for `url`, when it is one of the
/// page's own origin. Called on CEF's network thread.
pub(crate) fn handler_for(page: PageId, url: &str) -> Option<ResourceRequestHandler> {
    let (origin, answer) = SERVED
        .lock()
        .unwrap_or_else(|lock| lock.into_inner())
        .as_ref()?
        .get(&page)
        .cloned()?;
    let path = path_of(url, &origin)?;
    let found = answer(path);
    log::debug!(
        "{page:?} loads {path} of its own: {}",
        if found.is_some() {
            "found"
        } else {
            "not found"
        }
    );
    Some(LocalRequest::new(Arc::new(Mutex::new(found))))
}

/// A file being sent: what is left of it, and its type.
enum Sending {
    Bytes(&'static [u8]),
    File(File),
}

/// What a request of a page's own origin was answered with, as it is read.
struct Answering {
    /// What is sent, with its type; `None` for a path the origin does not
    /// have, answered as not found.
    sending: Option<(Sending, &'static str)>,
    length: i64,
}

// The handler of one request of a page's own origin: it hands it to an
// answer read here, and to nothing on the network.
wrap_resource_request_handler! {
    struct LocalRequest {
        found: Arc<Mutex<Option<(LocalFile, &'static str)>>>,
    }

    impl ResourceRequestHandler {
        /// The request goes on, to the answer below: left to CEF's default,
        /// it would be cancelled.
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CONTINUE
        }

        fn resource_handler(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let found = self.found.lock().unwrap_or_else(|lock| lock.into_inner()).take();
            let answering = match found {
                Some((LocalFile::Bytes(bytes), mime)) => Answering {
                    length: bytes.len() as i64,
                    sending: Some((Sending::Bytes(bytes), mime)),
                },
                Some((LocalFile::File(path), mime)) => match File::open(&path) {
                    Ok(file) => Answering {
                        length: file.metadata().map_or(-1, |meta| meta.len() as i64),
                        sending: Some((Sending::File(file), mime)),
                    },
                    Err(error) => {
                        log::debug!("{} cannot be read: {error}", path.display());
                        Answering { sending: None, length: 0 }
                    }
                },
                None => Answering { sending: None, length: 0 },
            };
            Some(LocalResponse::new(Arc::new(Mutex::new(answering))))
        }
    }
}

// Sends what a request of a page's own origin is answered with, from the
// network thread, at once.
wrap_resource_handler! {
    struct LocalResponse {
        answering: Arc<Mutex<Answering>>,
    }

    impl ResourceHandler {
        fn open(
            &self,
            _request: Option<&mut Request>,
            handle_request: Option<&mut c_int>,
            _callback: Option<&mut Callback>,
        ) -> c_int {
            // Answered here and now: nothing to wait for.
            if let Some(handle_request) = handle_request {
                *handle_request = 1;
            }
            1
        }

        fn response_headers(
            &self,
            response: Option<&mut Response>,
            response_length: Option<&mut i64>,
            _redirect_url: Option<&mut CefString>,
        ) {
            let answering = self.answering.lock().unwrap_or_else(|lock| lock.into_inner());
            if let Some(response) = response {
                match &answering.sending {
                    Some((_, mime)) => {
                        response.set_status(200);
                        response.set_status_text(Some(&CefString::from("OK")));
                        response.set_mime_type(Some(&CefString::from(*mime)));
                    }
                    None => {
                        response.set_status(404);
                        response.set_status_text(Some(&CefString::from("Not Found")));
                        response.set_mime_type(Some(&CefString::from("text/plain")));
                    }
                }
                // What a page of the browser's own loads is not kept in
                // the cache the pages share.
                response.set_header_by_name(
                    Some(&CefString::from("Cache-Control")),
                    Some(&CefString::from("no-store")),
                    1,
                );
            }
            if let Some(length) = response_length {
                *length = answering.length;
            }
        }

        fn read(
            &self,
            data_out: *mut u8,
            bytes_to_read: c_int,
            bytes_read: Option<&mut c_int>,
            _callback: Option<&mut ResourceReadCallback>,
        ) -> c_int {
            let mut answering = self.answering.lock().unwrap_or_else(|lock| lock.into_inner());
            let wanted = usize::try_from(bytes_to_read).unwrap_or(0);
            if data_out.is_null() || wanted == 0 {
                return 0;
            }
            // SAFETY: CEF hands a buffer of `bytes_to_read` bytes, which it
            // keeps for the length of this call.
            let out = unsafe { std::slice::from_raw_parts_mut(data_out, wanted) };
            let read = match answering.sending.as_mut() {
                Some((Sending::Bytes(bytes), _)) => {
                    let read = bytes.len().min(wanted);
                    out[..read].copy_from_slice(&bytes[..read]);
                    *bytes = &bytes[read..];
                    read
                }
                Some((Sending::File(file), _)) => file.read(out).unwrap_or(0),
                None => 0,
            };
            if let Some(bytes_read) = bytes_read {
                *bytes_read = c_int::try_from(read).unwrap_or(0);
            }
            // Nothing more read: the answer is whole.
            c_int::from(read > 0)
        }

        fn cancel(&self) {
            self.answering.lock().unwrap_or_else(|lock| lock.into_inner()).sending = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_addresses_of_the_origin_are_its_paths() {
        let origin = "https://translations.navi.invalid";
        assert_eq!(
            path_of("https://translations.navi.invalid/", origin),
            Some("/")
        );
        assert_eq!(
            path_of("https://translations.navi.invalid", origin),
            Some("/")
        );
        assert_eq!(
            path_of(
                "https://translations.navi.invalid/models/fr-en/model.bin?x=1",
                origin
            ),
            Some("/models/fr-en/model.bin")
        );
        assert_eq!(
            path_of("https://translations.navi.invalid.evil.example/", origin),
            None
        );
        assert_eq!(path_of("http://translations.navi.invalid/", origin), None);
        assert_eq!(path_of("https://example.com/", origin), None);
    }
}
