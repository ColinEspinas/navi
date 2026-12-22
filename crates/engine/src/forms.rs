//! Forms the application sends a page off with: a search with an image,
//! whose site takes the image as a page of its own would send it.
//!
//! CEF has a call to load a request with a body, but it makes the page in
//! the tab send it, and Chromium refuses it whenever that page is of another
//! site. So the page is sent to the form's address as to any other, by the
//! browser itself, and the request is made into the form's on its way out,
//! before anything has left for the network. What answers is then a page
//! like any: a redirect is followed without the form, and going back or
//! reloading does not send it again.
//!
//! A form is kept for one page and one address, and is given once.

use crate::PageId;
use cef::*;
use std::{
    collections::HashMap,
    os::raw::c_int,
    sync::{Mutex, MutexGuard},
};

/// A form to be sent.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Form {
    pub content_type: String,
    pub body: Vec<u8>,
}

/// The form each page is to be sent off with, and the address it is for.
/// Read on CEF's network thread.
static WAITING: Mutex<Option<HashMap<PageId, (String, Form)>>> = Mutex::new(None);

fn waiting() -> MutexGuard<'static, Option<HashMap<PageId, (String, Form)>>> {
    WAITING.lock().unwrap_or_else(|lock| lock.into_inner())
}

/// An address as a request says it.
fn written(url: &str) -> String {
    url::Url::parse(url).map_or_else(|_| url.to_string(), String::from)
}

/// Has the next load of `url` in `page` send `form`.
pub(crate) fn hold(page: PageId, url: &str, form: Form) {
    waiting()
        .get_or_insert_with(HashMap::new)
        .insert(page, (written(url), form));
}

/// `page` is sent to `url`: a form held for anywhere else is not to be sent
/// any more.
pub(crate) fn sent_to(page: PageId, url: &str) {
    if let Some(waiting) = waiting().as_mut()
        && waiting
            .get(&page)
            .is_some_and(|(address, _)| *address != written(url))
    {
        waiting.remove(&page);
    }
}

/// `page` closed.
pub(crate) fn forget(page: PageId) {
    if let Some(waiting) = waiting().as_mut() {
        waiting.remove(&page);
    }
}

/// The form `page` is to send to `url`, which it is given once.
fn take(page: PageId, url: &str) -> Option<Form> {
    let mut waiting = waiting();
    let waiting = waiting.as_mut()?;
    if waiting.get(&page)?.0 != url {
        return None;
    }
    waiting.remove(&page).map(|(_, form)| form)
}

/// What makes `request`, the fetching of the page in the tab, send the form
/// held for it: `None` leaves the request as it is. Called on CEF's network
/// thread.
pub(crate) fn handler_for(page: PageId, request: &Request) -> Option<ResourceRequestHandler> {
    if request.resource_type() != ResourceType::MAIN_FRAME {
        return None;
    }
    let form = take(page, &CefString::from(&request.url()).to_string())?;
    log::debug!("{page:?} sends a form of {} bytes", form.body.len());
    Some(SendsForm::new(form))
}

wrap_resource_request_handler! {
    struct SendsForm {
        form: Form,
    }

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            let (Some(request), Some(mut data), Some(mut element)) =
                (request, post_data_create(), post_data_element_create())
            else {
                // Without the form, the address answers nothing of use.
                return ReturnValue::CANCEL;
            };
            let body = &self.form.body;
            element.set_to_bytes(body.len(), body.as_ptr());
            data.add_element(Some(&mut element));
            request.set_method(Some(&CefString::from("POST")));
            request.set_post_data(Some(&mut data));
            request.set_header_by_name(
                Some(&CefString::from("Content-Type")),
                Some(&CefString::from(self.form.content_type.as_str())),
                1 as c_int,
            );
            ReturnValue::CONTINUE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(body: &str) -> Form {
        Form {
            content_type: "multipart/form-data; boundary=M".into(),
            body: body.into(),
        }
    }

    #[test]
    fn a_form_goes_once_to_its_own_address_from_its_own_page() {
        let (page, other) = (PageId(9_001), PageId(9_002));
        // Written as a request writes it.
        hold(page, "https://Site.example", form("a"));
        assert!(take(other, "https://site.example/").is_none());
        assert!(take(page, "https://elsewhere.example/").is_none());
        assert!(take(page, "https://site.example/").is_some_and(|sent| sent == form("a")));
        assert!(take(page, "https://site.example/").is_none());
    }

    #[test]
    fn a_page_sent_elsewhere_or_closed_sends_no_form() {
        let page = PageId(9_003);
        hold(page, "https://site.example/up", form("a"));
        sent_to(page, "https://site.example/up");
        assert!(take(page, "https://site.example/up").is_some());
        hold(page, "https://site.example/up", form("a"));
        sent_to(page, "https://b.example/");
        assert!(take(page, "https://site.example/up").is_none());
        hold(page, "https://site.example/up", form("a"));
        forget(page);
        assert!(take(page, "https://site.example/up").is_none());
    }
}
