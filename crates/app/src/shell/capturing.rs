//! Capturing the page in view as a picture, and showing its address as a
//! QR code.
//!
//! The capture command lays a layer over the page, where the user draws
//! the area to capture, or asks for what of the page is in view, or for
//! the whole of it. The picture is taken by the engine's developer tools
//! (see [`crate::capture`]), and shown in a card over the page's corner,
//! to save in the downloads or to copy. Nothing of a capture is kept but
//! the file the user saves: a private tab's is not even listed with the
//! downloads.
//!
//! The QR code of the page's address stands in a card of its own, with a
//! button that saves it as a picture.

use super::{Shell, pages};
use crate::{
    capture::{self, Area, Qr, Shot, View},
    capture_card::{
        Ask, AskHandler, BoundsHandler, CaptureCard, CaptureLayer, Pointer, PointerHandler, QrCard,
    },
    page_calls,
    pages::Over,
};
use browser_core::{TabId, address, calendar::Clock};
use fndn::{
    motion::{self, Timing},
    tokens,
};
use gpui::{
    AnyElement, App, ClipboardItem, Context, Image, ImageFormat, SharedString, WeakEntity, Window,
    px,
};
use serde_json::{Value, json};
use std::{path::PathBuf, rc::Rc, sync::Arc};

/// The widest a capture's thumbnail is made: twice the card's width, for
/// a screen at twice the scale.
const THUMBNAIL_WIDTH: u32 = 600;
/// The pixels of a module of the QR code saved as a picture.
const QR_FILE_MODULE: usize = 8;

/// What a window shows to capture its pages and share their addresses.
#[derive(Default)]
pub(super) struct Capturing {
    /// The layer over the page, while an area is drawn.
    selecting: Option<Selecting>,
    /// The layer as it was last drawn, while it fades.
    selecting_last: Option<(TabId, Option<Area>, bool)>,
    card: Option<Card>,
    qr: Option<QrShown>,
    /// Counts what was opened: what is told of one put away since is not
    /// heard.
    turn: u64,
}

struct Selecting {
    tab: TabId,
    /// Where the pointer was pressed, and where it is now, from the
    /// page's corner, while an area is drawn.
    from: Option<(f32, f32)>,
    to: (f32, f32),
    /// A shot was asked for and is being taken.
    busy: bool,
}

struct Card {
    tab: TabId,
    turn: u64,
    png: Arc<Vec<u8>>,
    thumbnail: Arc<Image>,
    pixels: (u32, u32),
    /// What the picture is of, for the name of its file.
    site: String,
    private: bool,
    saved: Option<PathBuf>,
    note: Option<SharedString>,
    showing: bool,
}

struct QrShown {
    tab: TabId,
    turn: u64,
    url: String,
    qr: Option<Rc<Qr>>,
    private: bool,
    saved: Option<PathBuf>,
    note: Option<SharedString>,
    showing: bool,
}

impl Capturing {
    /// Whether the layer is over a page: the shell has the pointer and the
    /// keys.
    pub(super) fn is_selecting(&self) -> bool {
        self.selecting.is_some()
    }
}

impl Shell {
    /// Lays the layer that captures over the page in view.
    pub(super) fn start_capture(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.session.in_view().filter(|tab| tab.has_working_page()) else {
            return;
        };
        if tab.built_in().is_some() {
            return;
        }
        let tab = tab.id();
        self.capturing.turn += 1;
        self.capturing.selecting = Some(Selecting {
            tab,
            from: None,
            to: (0., 0.),
            busy: false,
        });
        // A new capture takes the place of the last one.
        if let Some(card) = &mut self.capturing.card {
            card.showing = false;
        }
        self.pages.set_overlay(Over::Capture, None, 1.);
        self.bar = None;
        self.keyboard = None;
        cx.notify();
    }

    /// Takes the layer away without capturing.
    fn cancel_capture(&mut self) {
        if self.capturing.selecting.take().is_some() {
            self.capturing.turn += 1;
            self.keyboard = None;
        }
    }

    /// Escape puts away what is open here, the last opened first. Whether
    /// there was something.
    pub(super) fn capture_escaped(&mut self) -> bool {
        if self.capturing.selecting.is_some() {
            self.cancel_capture();
            return true;
        }
        if let Some(qr) = self.capturing.qr.as_mut().filter(|qr| qr.showing) {
            qr.showing = false;
            self.pages.set_overlay(Over::QrCode, None, 1.);
            return true;
        }
        if let Some(card) = self.capturing.card.as_mut().filter(|card| card.showing) {
            card.showing = false;
            self.pages.set_overlay(Over::Capture, None, 1.);
            return true;
        }
        false
    }

    /// Whether the shell keeps the keys from the page, for the layer.
    pub(super) fn capture_takes_keys(&self) -> bool {
        self.capturing.is_selecting()
    }

    /// The pointer pressed, moved or let go over the layer, at `at` from
    /// the page's corner.
    fn capture_pointer(
        &mut self,
        pointer: Pointer,
        at: (f32, f32),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(selecting) = self.capturing.selecting.as_mut().filter(|it| !it.busy) else {
            return;
        };
        let tab = selecting.tab;
        match pointer {
            Pointer::Pressed => {
                selecting.from = Some(at);
                selecting.to = at;
            }
            Pointer::Moved if selecting.from.is_some() => selecting.to = at,
            Pointer::Moved => return,
            Pointer::Released => {
                let Some(from) = selecting.from.take() else {
                    return;
                };
                let Some(page) = self.pages.placed_at(tab) else {
                    return;
                };
                let size = (f32::from(page.size.width), f32::from(page.size.height));
                let area = Area::between(from, at, size);
                // A click is not an area: the layer waits for one.
                if area.is_area() {
                    self.shoot(Shot::Area(area), window, cx);
                }
            }
        }
        cx.notify();
    }

    /// Has the page in view take the shot, and shows it in the card.
    fn shoot(&mut self, shot: Shot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(selecting) = self.capturing.selecting.as_mut() else {
            return;
        };
        selecting.busy = true;
        let tab = selecting.tab;
        let turn = self.capturing.turn;
        let scale = window.scale_factor();
        let page = pages::page_of(tab);
        let Some(shown) = self.session.tab(tab) else {
            return;
        };
        let site = address::site_of(shown.url()).to_string();
        let private = shown.is_private();
        // An area is cut out of the picture of what is in view, which is of
        // the page as placed.
        let cut_out = match shot {
            Shot::Area(area) => {
                let Some(placed) = self.pages.placed_at(tab) else {
                    return;
                };
                let size = (f32::from(placed.size.width), f32::from(placed.size.height));
                Some((area, size))
            }
            Shot::Visible | Shot::FullPage => None,
        };
        let engine = self.engine.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |shell, cx| {
            let metrics = page_calls::call(&engine, page, "Page.getLayoutMetrics", &json!({}));
            let ratio = page_calls::evaluate(&engine, page, "devicePixelRatio");
            let taken = async {
                let metrics: Value = serde_json::from_str(&metrics.await?)
                    .map_err(|error| format!("unreadable metrics: {error}"))?;
                let ratio = ratio.await?.as_f64().unwrap_or(f64::from(scale));
                let view = View::read(&metrics, ratio).ok_or("the page told no metrics")?;
                let (params, cut) = shot.params(&view, scale);
                let answer =
                    page_calls::call(&engine, page, "Page.captureScreenshot", &params).await?;
                // The picture is read and made small away from the windows.
                let made = executor
                    .spawn(async move { picture_and_thumbnail(&answer, cut_out) })
                    .await?;
                Ok::<_, String>((made, cut))
            }
            .await;
            let _ = shell.update(cx, |shell, cx| {
                shell.captured(tab, turn, taken, site, private, cx);
            });
        })
        .detach();
    }

    /// The page took the shot, or could not.
    fn captured(
        &mut self,
        tab: TabId,
        turn: u64,
        taken: Result<(Made, bool), String>,
        site: String,
        private: bool,
        cx: &mut Context<Self>,
    ) {
        if self.capturing.turn != turn {
            return;
        }
        self.capturing.selecting = None;
        self.keyboard = None;
        match taken {
            Ok(((png, thumbnail, pixels), cut)) => {
                // The page went on past the most a picture holds: the card
                // says so in place of the size, which is all it has room for.
                let note = cut.then(|| SharedString::from("Page cut short"));
                self.capturing.card = Some(Card {
                    tab,
                    turn,
                    png: Arc::new(png),
                    thumbnail: Arc::new(thumbnail),
                    pixels,
                    site,
                    private,
                    saved: None,
                    note,
                    showing: true,
                });
            }
            Err(error) => {
                log::warn!("the page could not be captured: {error}");
                self.tell(tab, "Couldn't capture the page", cx);
            }
        }
        cx.notify();
    }

    /// Does what the user asked of the layer or of a card.
    fn capture_asked(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Visible => self.shoot(Shot::Visible, window, cx),
            Ask::FullPage => self.shoot(Shot::FullPage, window, cx),
            Ask::Cancel => self.cancel_capture(),
            Ask::Copy => {
                if let Some(card) = &mut self.capturing.card {
                    let image = Image::from_bytes(ImageFormat::Png, card.png.to_vec());
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    card.note = Some("Copied".into());
                }
            }
            Ask::Save => self.save_capture(cx),
            Ask::Show => {
                if let Some(saved) = self
                    .capturing
                    .card
                    .as_ref()
                    .and_then(|card| card.saved.as_ref())
                {
                    cx.reveal_path(saved);
                }
            }
            Ask::Close => {
                if let Some(card) = &mut self.capturing.card {
                    card.showing = false;
                }
                self.pages.set_overlay(Over::Capture, None, 1.);
            }
            Ask::SaveQr => self.save_qr(cx),
            Ask::ShowQr => {
                if let Some(saved) = self.capturing.qr.as_ref().and_then(|qr| qr.saved.as_ref()) {
                    cx.reveal_path(saved);
                }
            }
            Ask::CloseQr => {
                if let Some(qr) = &mut self.capturing.qr {
                    qr.showing = false;
                }
                self.pages.set_overlay(Over::QrCode, None, 1.);
            }
        }
        self.settle(window, cx);
        cx.notify();
    }

    /// Writes the capture in the downloads folder, and lists it there,
    /// unless it is a private tab's.
    fn save_capture(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &self.capturing.card else {
            return;
        };
        let stamp = clock().stamp(clock().now);
        let name = capture::file_name(&card.site, &stamp);
        let bytes = card.png.clone();
        let (private, turn) = (card.private, card.turn);
        self.write_saved(name, bytes, private, cx, move |shell, written| {
            let Some(card) = shell
                .capturing
                .card
                .as_mut()
                .filter(|card| card.turn == turn)
            else {
                return;
            };
            match written {
                Ok(path) => {
                    card.note = Some("Saved".into());
                    card.saved = Some(path);
                }
                Err(()) => card.note = Some("Couldn't save the file".into()),
            }
        });
    }

    /// Writes the QR code as a picture in the downloads folder.
    fn save_qr(&mut self, cx: &mut Context<Self>) {
        let Some(shown) = &self.capturing.qr else {
            return;
        };
        let Some(qr) = &shown.qr else {
            return;
        };
        let site = address::site_of(&shown.url);
        let name = if site.is_empty() {
            "QR code.png".to_string()
        } else {
            capture::file_name(site, "QR code")
        };
        let bytes = Arc::new(qr.png(QR_FILE_MODULE));
        let (private, turn) = (shown.private, shown.turn);
        self.write_saved(name, bytes, private, cx, move |shell, written| {
            let Some(qr) = shell.capturing.qr.as_mut().filter(|qr| qr.turn == turn) else {
                return;
            };
            match written {
                Ok(path) => {
                    qr.note = Some("Saved".into());
                    qr.saved = Some(path);
                }
                Err(()) => qr.note = Some("Couldn't save the file".into()),
            }
        });
    }

    /// Writes `bytes` in the downloads folder under `name`, or the next
    /// name free, away from the windows; lists the file with the
    /// downloads unless it is `private`; and tells `done` where it went.
    fn write_saved(
        &mut self,
        name: String,
        bytes: Arc<Vec<u8>>,
        private: bool,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Shell, Result<PathBuf, ()>) + 'static,
    ) {
        let path = self.browser.read(cx).place_saved_file(&name);
        let size = bytes.len() as u64;
        let writing = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                if let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                // Never over a file that is there: a name taken since it
                // was chosen is not written.
                let mut file = std::fs::File::create_new(&path)?;
                std::io::Write::write_all(&mut file, &bytes)?;
                file.sync_all()
            }
        });
        cx.spawn(async move |shell, cx| {
            let written = writing.await;
            let _ = shell.update(cx, |shell, cx| {
                let written = match written {
                    Ok(()) => {
                        if !private {
                            let listed = path.clone();
                            shell.browser.update(cx, |browser, cx| {
                                browser.add_saved_file(listed, size, cx);
                            });
                        }
                        Ok(path)
                    }
                    Err(error) => {
                        log::error!("a file could not be saved in the downloads: {error}");
                        Err(())
                    }
                };
                done(shell, written);
                cx.notify();
            });
        })
        .detach();
    }

    /// Shows the QR code of the address of the page in view, or puts it
    /// away when it shows.
    pub(super) fn toggle_qr_code(&mut self, cx: &mut Context<Self>) {
        let in_view = self.session.in_view().map(|tab| tab.id());
        if let Some(qr) = self.capturing.qr.as_mut().filter(|qr| qr.showing)
            && Some(qr.tab) == in_view
        {
            qr.showing = false;
            self.pages.set_overlay(Over::QrCode, None, 1.);
            return;
        }
        let Some(tab) = self.session.in_view() else {
            return;
        };
        let url = tab.url().to_string();
        let (tab, private) = (tab.id(), tab.is_private());
        // A phone opens an address of the web, not a file of this computer
        // nor a page of the browser's own.
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return self.tell(tab, "Only web addresses can be shared", cx);
        }
        self.capturing.turn += 1;
        self.capturing.qr = Some(QrShown {
            tab,
            turn: self.capturing.turn,
            qr: Qr::of(&url).map(Rc::new),
            url,
            private,
            saved: None,
            note: None,
            showing: true,
        });
        self.bar = None;
        cx.notify();
    }

    /// Goes to `tab` and lays the layer that captures over its page, as
    /// its menu asks.
    pub(super) fn capture_tab(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.session.activate(tab);
        self.start_capture(cx);
    }

    /// Goes to `tab` and shows the QR code of its address, as its menu
    /// asks.
    pub(super) fn share_tab_as_qr_code(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.session.activate(tab);
        let showing = self
            .capturing
            .qr
            .as_ref()
            .is_some_and(|qr| qr.showing && qr.tab == tab);
        if !showing {
            self.toggle_qr_code(cx);
        }
    }

    /// What is drawn over the page in view to capture it and share it: the
    /// layer, the card of the capture, the card of the QR code. What is
    /// for a tab no longer in view, or a page gone elsewhere, goes.
    pub(super) fn capture_layers(
        &mut self,
        shell: WeakEntity<Shell>,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<AnyElement> {
        let in_view = self
            .session
            .in_view()
            .filter(|tab| tab.has_working_page())
            .map(|tab| (tab.id(), tab.url().to_string()));
        let in_view_id = in_view.as_ref().map(|(tab, _)| *tab);
        if self
            .capturing
            .selecting
            .as_ref()
            .is_some_and(|selecting| Some(selecting.tab) != in_view_id)
        {
            self.cancel_capture();
        }
        if self
            .capturing
            .card
            .as_ref()
            .is_some_and(|card| Some(card.tab) != in_view_id)
        {
            self.capturing.card = None;
            self.pages.set_overlay(Over::Capture, None, 1.);
        }
        if self.capturing.qr.as_ref().is_some_and(|qr| {
            in_view
                .as_ref()
                .is_none_or(|(tab, url)| *tab != qr.tab || *url != qr.url)
        }) {
            self.capturing.qr = None;
            self.pages.set_overlay(Over::QrCode, None, 1.);
        }

        let on_ask: AskHandler = Rc::new({
            let shell = shell.clone();
            move |ask, window, cx| {
                let _ = shell.update(cx, |shell, cx| shell.capture_asked(ask, window, cx));
            }
        });
        let mut layers = Vec::new();

        // The layer comes as the command bar's dimming does, and goes
        // faster.
        let selecting = self.capturing.selecting.as_ref().map(|selecting| {
            let area = selecting.from.map(|from| {
                let size = self
                    .pages
                    .placed_at(selecting.tab)
                    .map(|page| (f32::from(page.size.width), f32::from(page.size.height)))
                    .unwrap_or_default();
                Area::between(from, selecting.to, size)
            });
            (selecting.tab, area, selecting.busy)
        });
        if selecting.is_some() {
            self.capturing.selecting_last = selecting;
        }
        let shown = motion::follow_from(
            "capture-layer-shown",
            0.,
            if selecting.is_some() { 1. } else { 0. },
            if selecting.is_some() {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        if shown <= 0. {
            self.capturing.selecting_last = None;
        }
        if let Some((tab, area, busy)) = self.capturing.selecting_last
            && let Some(page) = self.pages.placed_at(tab).filter(|_| shown > 0.)
        {
            let on_pointer: PointerHandler = Rc::new({
                let shell = shell.clone();
                move |pointer, at, window, cx| {
                    let _ = shell.update(cx, |shell, cx| {
                        shell.capture_pointer(pointer, at, window, cx)
                    });
                }
            });
            let scale = window.scale_factor();
            layers.push(
                CaptureLayer {
                    page,
                    area,
                    pixels: area.map(|area| area.pixels(scale)),
                    busy,
                    shown,
                    on_pointer,
                    on_ask: on_ask.clone(),
                }
                .render(window, cx),
            );
        }

        if let Some(card) = &self.capturing.card
            && let Some(page) = self.pages.placed_at(card.tab)
        {
            let turn = card.turn;
            let on_bounds: BoundsHandler = Rc::new({
                let shell = shell.clone();
                move |bounds, window, cx| {
                    let scale = window.scale_factor();
                    let _ = shell.update(cx, |shell: &mut Shell, _| {
                        let showing = shell
                            .capturing
                            .card
                            .as_ref()
                            .is_some_and(|card| card.turn == turn && card.showing);
                        if showing {
                            let overlay = Some((bounds, px(tokens::RADIUS_CARD)));
                            shell.pages.set_overlay(Over::Capture, overlay, scale);
                        }
                    });
                }
            });
            let drawn = CaptureCard {
                page,
                thumbnail: card.thumbnail.clone(),
                pixels: card.pixels,
                note: card.note.clone(),
                saved: card.saved.is_some(),
                showing: card.showing,
                on_ask: on_ask.clone(),
                on_bounds,
            }
            .render(turn, window, cx);
            // Once it has left, the card is let go, with its picture.
            if drawn.is_none() && !card.showing {
                self.capturing.card = None;
            }
            layers.extend(drawn);
        }

        if let Some(qr) = &self.capturing.qr
            && let Some(page) = self.pages.placed_at(qr.tab)
        {
            let turn = qr.turn;
            let on_bounds: BoundsHandler = Rc::new(move |bounds, window, cx| {
                let scale = window.scale_factor();
                let _ = shell.update(cx, |shell: &mut Shell, _| {
                    let showing = shell
                        .capturing
                        .qr
                        .as_ref()
                        .is_some_and(|qr| qr.turn == turn && qr.showing);
                    if showing {
                        let overlay = Some((bounds, px(tokens::RADIUS_CARD)));
                        shell.pages.set_overlay(Over::QrCode, overlay, scale);
                    }
                });
            });
            let drawn = QrCard {
                page,
                qr: qr.qr.clone(),
                address: address::display(&qr.url).to_string().into(),
                saved: qr.saved.is_some(),
                note: qr.note.clone(),
                showing: qr.showing,
                on_ask,
                on_bounds,
            }
            .render(turn, window, cx);
            if drawn.is_none() && !qr.showing {
                self.capturing.qr = None;
            }
            layers.extend(drawn);
        }
        layers
    }
}

/// A capture's picture, its thumbnail, and its size in pixels.
type Made = (Vec<u8>, Image, (u32, u32));

/// Reads the picture in the answer to `Page.captureScreenshot`, and makes
/// a thumbnail of it for the card.
fn picture_and_thumbnail(
    answer: &str,
    cut_out: Option<(Area, (f32, f32))>,
) -> Result<Made, String> {
    let png = capture::picture_of(answer)?;
    let decoded = image::load_from_memory_with_format(&png, image::ImageFormat::Png)
        .map_err(|error| format!("the picture could not be read: {error}"))?;
    let (png, decoded) = match cut_out {
        None => (png, decoded),
        Some((area, page)) => {
            let (x, y, width, height) =
                capture::crop(area, page, (decoded.width(), decoded.height()));
            let area = decoded.crop_imm(x, y, width, height);
            (png_of(&area)?, area)
        }
    };
    let pixels = (decoded.width(), decoded.height());
    let width = pixels.0.min(THUMBNAIL_WIDTH);
    // No taller than it would be shown at that width, and kept whole.
    let height = (u64::from(pixels.1) * u64::from(width) / u64::from(pixels.0.max(1)))
        .clamp(1, u64::from(capture::MOST_PIXELS)) as u32;
    let small = decoded.resize(width, height, image::imageops::FilterType::Triangle);
    Ok((
        png,
        Image::from_bytes(ImageFormat::Png, png_of(&small)?),
        pixels,
    ))
}

/// A picture, as PNG.
fn png_of(picture: &image::DynamicImage) -> Result<Vec<u8>, String> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|error| format!("the picture could not be made: {error}"))?;
    Ok(bytes.into_inner())
}

/// The time it is where the user is.
fn clock() -> Clock {
    Clock {
        now: crate::system::now(),
        utc_offset: crate::system::utc_offset(),
    }
}
