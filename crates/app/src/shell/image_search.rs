//! Searching with an image: from the command bar, where one was pasted or
//! dropped, and from the menu of an image in a page.
//!
//! Nothing of an image leaves the computer before the user takes a search:
//! it is read and shown in the bar without asking anybody. The search then
//! goes to the engine the user saw on its row, and to no other.

use super::Shell;
use crate::{
    command_bar::Listing,
    link_drop::ImageZone,
    pages::page_of,
    pictures::{self, Given, Ready},
};
use browser_core::{
    TabId,
    address::SearchEngine,
    image_search::{self, ImageRequest},
    session::Placement,
    suggest,
};
use gpui::{ClipboardItem, Context, Window};
use std::sync::Arc;

/// The search on `engine` with an image that is ready. By the address the
/// image has on the web when the engine takes one: nothing has to be sent.
/// But from a private tab, whose engine is told where the user found an
/// image only when it can be told nothing else.
fn request(
    engine: &SearchEngine,
    image: &Ready,
    words: &str,
    private: bool,
) -> Option<ImageRequest> {
    let how = engine.images()?;
    let by_address = || how.by_address(image.address.as_deref()?, words);
    let by_upload = || how.by_upload(&image.picture, words, &pictures::form_mark()?);
    match private {
        true => by_upload().or_else(by_address),
        false => by_address().or_else(by_upload),
    }
}

/// How long after a drop the window it was dragged from may still come
/// forward: seen within 30 ms, on a Mac.
const AFTER_DROP: std::time::Duration = std::time::Duration::from_millis(120);

impl Shell {
    /// Whether `zone` is under an image being carried.
    pub(super) fn image_is_over(&self, zone: ImageZone) -> bool {
        self.image_over == Some(zone)
    }

    pub(super) fn set_image_over(&mut self, over: Option<ImageZone>, cx: &mut Context<Self>) {
        if self.image_over == over {
            return;
        }
        self.image_over = over;
        let on_bar = over == Some(ImageZone::Bar);
        self.command_bar
            .update(cx, |bar, cx| bar.set_image_over(on_bar, cx));
        cx.notify();
    }

    /// An image was let go on a field: the command bar has it, open for
    /// words to go with it, or for another engine. `ours` says it comes out
    /// of a page of the browser: one known by its address only is then read
    /// as the page in view has it. The address of another program's image
    /// is fetched without anything of the user's.
    pub(super) fn image_dropped(
        &mut self,
        image: Given,
        ours: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_image_over(None, cx);
        if self.bar != Some(Listing::Places) {
            self.open_bar(Listing::Places, window, cx);
            // The address of the page in view is no word to search with.
            self.command_bar
                .update(cx, |bar, cx| bar.reset(Listing::Places, "", cx));
        }
        let page = self
            .session
            .in_view_id()
            .filter(|tab| ours && self.pages.has_page(*tab))
            .map(page_of);
        self.command_bar
            .update(cx, |bar, cx| bar.take_image(image, page, cx));
        if !ours {
            // The keys are still the other program's.
            cx.activate(true);
        }
        window.activate_window();
        self.settle(window, cx);
        // Dragged from another window, that one is brought forward as the
        // button is let go, now or a moment from now: the words typed next
        // would go to it. This one has the last say.
        cx.spawn_in(window, async move |shell, cx| {
            cx.background_executor().timer(AFTER_DROP).await;
            let _ = shell.update_in(cx, |shell, window, _| {
                if shell.bar == Some(Listing::Places) && !window.is_window_active() {
                    window.activate_window();
                }
            });
        })
        .detach();
    }

    /// Has the bar, which has an image, offer the searches with it. While
    /// the image is read there is nothing to offer yet.
    pub(super) fn offer_image_searches(&mut self, text: &str, cx: &mut Context<Self>) {
        // The words beside an image are not asked about.
        self.search_suggestions.forget();
        let offered = match self.command_bar.read(cx).image() {
            Some(image) => suggest::with_image(
                text,
                self.browser.read(cx).search(),
                image.address.is_some(),
            ),
            None => suggest::WithImage::default(),
        };
        self.command_bar.update(cx, |bar, cx| {
            bar.set_note(offered.cannot, cx);
            bar.offer(offered.rows, cx);
        });
    }

    /// Searches on `engine` with the image in the bar, in the tab in view.
    pub(super) fn search_with_image(
        &mut self,
        engine: &SearchEngine,
        words: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(image) = self.command_bar.read(cx).image().cloned() else {
            return;
        };
        let private =
            self.session.is_private() || self.session.in_view().is_some_and(|tab| tab.is_private());
        let Some(request) = request(engine, &image, words, private) else {
            return;
        };
        let (url, form) = parts(request);
        let tab = match self.session.in_view_id() {
            Some(tab) => tab,
            None => self.session.open_claimed(url.clone()),
        };
        if let Some((content_type, body)) = form {
            self.engine
                .send_form(page_of(tab), &url, &content_type, body);
        }
        self.go(&url);
    }

    /// Searches on `engine` with the image at `url` of the page of `tab`, in
    /// a new tab. The image is read as the page has it, once it is needed:
    /// an engine that takes its address needs nothing else.
    pub(super) fn search_page_image(
        &mut self,
        tab: TabId,
        engine: Arc<SearchEngine>,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let private = self.session.tab(tab).is_some_and(|tab| tab.is_private());
        let by_address = engine
            .images()
            .filter(|how| !private || how.upload.is_none())
            .and_then(|how| how.by_address(&url, ""));
        if let Some(request) = by_address {
            return self.open_image_search(tab, request);
        }
        let ours = self.engine.clone();
        cx.spawn_in(window, async move |shell, cx| {
            let image = pictures::read(Given::Address(url), Some(page_of(tab)), &ours, cx).await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                let request = image.and_then(|image| request(&engine, &image, "", private));
                match request {
                    // The tab may have closed since: the user is done with it.
                    Some(_) if shell.session.tab(tab).is_none() => {}
                    Some(request) => {
                        shell.open_image_search(tab, request);
                        shell.settle(window, cx);
                    }
                    None => shell.tell_in_view("This image can't be read", cx),
                }
            });
        })
        .detach();
    }

    /// Puts the image at `url` of the page of `tab` on the clipboard, once
    /// it is read as the page has it.
    pub(super) fn copy_page_image(&mut self, tab: TabId, url: String, cx: &mut Context<Self>) {
        let engine = self.engine.clone();
        cx.spawn(async move |shell, cx| {
            let image = pictures::to_copy(&url, page_of(tab), &engine, cx).await;
            let _ = shell.update(cx, |shell, cx| {
                let told = match image {
                    Some(image) => {
                        cx.write_to_clipboard(ClipboardItem::new_image(&image));
                        "Image copied"
                    }
                    None => "This image can't be read",
                };
                shell.tell_in_view(told, cx);
            });
        })
        .detach();
    }

    fn open_image_search(&mut self, from: TabId, request: ImageRequest) {
        let (url, form) = parts(request);
        let tab = self
            .session
            .open(url.clone(), Placement::OpenedBy(from), true);
        if let Some((content_type, body)) = form {
            self.engine
                .send_form(page_of(tab), &url, &content_type, body);
        }
    }

    /// What the menu of the image at `url` offers to search it on.
    pub(super) fn image_engines(
        &self,
        url: &str,
        cx: &gpui::App,
    ) -> crate::page_menu::ImageEngines {
        let search = self.browser.read(cx).search();
        let on_the_web = image_search::is_public(url);
        crate::page_menu::ImageEngines {
            settled: search.for_images(on_the_web).cloned(),
            taking: search.taking_image(on_the_web),
        }
    }
}

/// Where a request goes, and the form it sends there if it sends one.
fn parts(request: ImageRequest) -> (String, Option<(String, Vec<u8>)>) {
    match request {
        ImageRequest::Address(url) => (url, None),
        ImageRequest::Form {
            url,
            content_type,
            body,
        } => (url, Some((content_type, body))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::{
        address::EngineEntry,
        image_search::{ImageSearch, Picture, Upload},
    };
    use gpui::{Image, ImageFormat};

    #[test]
    fn an_image_is_sent_by_its_address_where_it_can_but_from_a_private_tab() {
        let entry = |upload: bool, address: bool| EngineEntry {
            name: "Site".into(),
            bang: "s".into(),
            url: "https://site.example/?q=%s".into(),
            suggestions: None,
            images: Some(ImageSearch {
                upload: upload.then(|| Upload {
                    url: "https://site.example/up".into(),
                    field: "image".into(),
                    base64: false,
                    fields: Default::default(),
                }),
                address: address.then(|| "https://site.example/by?url=%s".into()),
                words: None,
            }),
        };
        let image = |address: Option<&str>| Ready {
            picture: Arc::new(Picture {
                bytes: vec![1],
                mime: "image/png",
                name: "a.png".into(),
                size: (1, 1),
                original: (1, 1),
            }),
            name: "a.png".into(),
            thumb: Arc::new(Image::from_bytes(ImageFormat::Png, Vec::new())),
            address: address.map(str::to_string),
        };
        let sends_form = |upload, by, address, private| {
            let engine = SearchEngine::of(&entry(upload, by)).expect("an engine");
            request(&engine, &image(address), "", private)
                .map(|request| matches!(request, ImageRequest::Form { .. }))
        };
        let web = Some("https://a.com/a.png");
        assert_eq!(sends_form(true, true, web, false), Some(false));
        assert_eq!(sends_form(true, true, web, true), Some(true));
        assert_eq!(sends_form(true, true, None, false), Some(true));
        assert_eq!(sends_form(false, true, web, true), Some(false));
        assert_eq!(sends_form(false, true, None, false), None);
    }
}
