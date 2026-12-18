//! What the shell draws to capture a page and to share its address: the
//! layer over the page where an area is drawn, the card of the capture
//! taken, and the card of the page's QR code. Each is drawn over the whole
//! page, which it is given the size of, and asks the shell for what the
//! user does in it (see [`Ask`]).
//!
//! The layer dims the page around the area being drawn, which shows its
//! size in the picture's pixels, and has a bar at the top for the other
//! shots: what is in view, or the whole page. The cards stand over the
//! page's corners, as fndn's toast and popover do.

use crate::{
    capture::{self, Area, Corners, QUIET_ZONE, Qr},
    page_area,
    tab_face::tool,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Spinner, Toast,
    elevation,
    motion::{self, Timing},
    tokens, tooltip_chip,
};
use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Div, FontWeight, Image, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _,
    Pixels, Point, SharedString, Styled as _, StyledImage as _, Window, canvas, div, fill, img,
    point, prelude::FluentBuilder as _, px, size,
};
use gpui::{InteractiveElement as _, Rgba, rgb};
use std::{rc::Rc, sync::Arc};

/// How far from the page's edges what stands over its corners is: as the
/// find bar is, past the room of the page's scroll bar on its side.
const CORNER_EDGE: f32 = tokens::SPACE_2;
const CORNER_SIDE: f32 = tokens::SPACE_2 + 16.;
/// The width of the card of a capture.
const CARD_WIDTH: f32 = 296.;
/// The tallest its picture is shown.
const THUMBNAIL_HEIGHT: f32 = 176.;
/// The shortest, for a picture as wide as a line.
const THUMBNAIL_LEAST: f32 = 64.;
/// The width of the card of a QR code.
const QR_CARD_WIDTH: f32 = 248.;
/// The side the QR code is drawn in, its quiet zone with it.
const QR_SIDE: f32 = 200.;
/// The height of the bar over the page while an area is drawn: a pill of
/// small buttons, as fndn's selection actions are.
const BAR_HEIGHT: f32 = 36.;
/// The lines of the address the QR card shows at most.
const ADDRESS_LINES: usize = 3;

/// What the user asks of the layer or of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Capture what of the page is in view.
    Visible,
    /// Capture the whole page.
    FullPage,
    /// Put the layer away without capturing.
    Cancel,
    /// Keep the capture as a file in the downloads.
    Save,
    /// Put the capture on the clipboard.
    Copy,
    /// Show the file saved in its folder.
    Show,
    /// Put the card of the capture away.
    Close,
    /// Keep the QR code as a file in the downloads.
    SaveQr,
    /// Show the QR code's file in its folder.
    ShowQr,
    /// Put the card of the QR code away.
    CloseQr,
}

pub type AskHandler = Rc<dyn Fn(Ask, &mut Window, &mut App)>;
/// Told where the pointer is over the page, from its top left corner, as
/// it is pressed, moved while pressed, and let go.
pub type PointerHandler = Rc<dyn Fn(Pointer, (f32, f32), &mut Window, &mut App)>;
/// Told where a card is each time it is drawn.
pub type BoundsHandler = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Pressed,
    Moved,
    Released,
}

fn asked(
    on_ask: &AskHandler,
    ask: Ask,
) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + use<> {
    let on_ask = on_ask.clone();
    move |_, window, cx| on_ask(ask, window, cx)
}

/// The layer over a page while an area of it is drawn to capture.
pub struct CaptureLayer {
    /// Where the page is in the window.
    pub page: Bounds<Pixels>,
    /// The area drawn so far, from the page's corner.
    pub area: Option<Area>,
    /// The size of the area's picture, in pixels.
    pub pixels: Option<(u32, u32)>,
    /// A shot was asked for and is being taken.
    pub busy: bool,
    /// From 0, not there, to 1, there.
    pub shown: f32,
    pub on_pointer: PointerHandler,
    pub on_ask: AskHandler,
}

impl CaptureLayer {
    pub fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let colors = cx.theme().colors();
        let page = self.page;
        let size_of = (f32::from(page.size.width), f32::from(page.size.height));
        let radius = page_area::RADIUS;
        let scrim = motion::faded(colors.scrim, self.shown);
        let pieces = capture::dimming(size_of, self.area);
        let dim = pieces.into_iter().map(move |piece| {
            let Corners {
                top_left,
                top_right,
                bottom_right,
                bottom_left,
            } = piece.corners;
            let round = |on: bool| px(if on { radius } else { 0. });
            div()
                .absolute()
                .left(px(piece.area.x))
                .top(px(piece.area.y))
                .w(px(piece.area.width))
                .h(px(piece.area.height))
                .rounded_tl(round(top_left))
                .rounded_tr(round(top_right))
                .rounded_br(round(bottom_right))
                .rounded_bl(round(bottom_left))
                .bg(scrim)
        });
        // The area keeps a line around it, and says its size beside its
        // bottom right corner: under it, or inside it at the page's foot.
        let outline = self
            .area
            .filter(|area| area.width > 0. && area.height > 0.)
            .map(|area| {
                div()
                    .absolute()
                    .left(px(area.x - 1.))
                    .top(px(area.y - 1.))
                    .w(px(area.width + 2.))
                    .h(px(area.height + 2.))
                    .border_1()
                    .border_color(motion::faded(colors.on_accent, self.shown))
            });
        let label = self
            .area
            .zip(self.pixels)
            .filter(|(area, _)| area.is_area())
            .map(|(area, (w, h))| {
                const LABEL_ROOM: f32 = 28.;
                let below = area.y + area.height + tokens::SPACE_1;
                let top = if below + LABEL_ROOM > size_of.1 {
                    (area.y + area.height - LABEL_ROOM).max(area.y)
                } else {
                    below
                };
                div()
                    .absolute()
                    .top(px(top))
                    .right(px((size_of.0 - area.x - area.width).max(0.)))
                    .child(tooltip_chip(format!("{w} × {h}"), None, cx))
            });
        let on_pointer = self.on_pointer.clone();
        let origin = page.origin;
        let at = move |position: Point<Pixels>| {
            let at = position - origin;
            (f32::from(at.x), f32::from(at.y))
        };
        // The pointer is followed as it is moved and let go wherever it is,
        // over the page or past its edge, once it was pressed in it.
        let followed = canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                let moved = on_pointer.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.pressed_button == Some(MouseButton::Left)
                    {
                        moved(Pointer::Moved, at(event.position), window, cx);
                    }
                });
                let released = on_pointer.clone();
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                        released(Pointer::Released, at(event.position), window, cx);
                    }
                });
            },
        )
        .absolute()
        .size_full();
        let pressed = self.on_pointer.clone();
        div()
            .id("capture-layer")
            .absolute()
            .left(page.origin.x)
            .top(page.origin.y)
            .w(page.size.width)
            .h(page.size.height)
            // The page leaves the pointer to it: nothing under it hears.
            .occlude()
            .when(!self.busy, |layer| layer.cursor(CursorStyle::Crosshair))
            .on_mouse_down(
                MouseButton::Left,
                move |event: &MouseDownEvent, window, cx| {
                    pressed(Pointer::Pressed, at(event.position), window, cx);
                },
            )
            .children(dim)
            .children(outline)
            .children(label)
            .child(followed)
            .child(self.bar(window, cx))
            .into_any_element()
    }

    /// The bar at the top of the page: what to do, the other shots, and
    /// the way out.
    fn bar(&self, _: &mut Window, cx: &mut App) -> Div {
        let colors = cx.theme().colors();
        let on_ask = &self.on_ask;
        let separator = || {
            div()
                .flex_none()
                .w(px(1.))
                .h(px(16.))
                .mx(px(2.))
                .bg(colors.line)
        };
        let status = |text: &'static str| {
            div()
                .flex()
                .items_center()
                .h(px(28.))
                .px(px(10.))
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_2)
                .whitespace_nowrap()
                .child(text)
        };
        let content = div()
            .id("capture-bar")
            .flex()
            .items_center()
            .gap(px(2.))
            .h(px(BAR_HEIGHT))
            .p(px(4.))
            .rounded(px(BAR_HEIGHT / 2.))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .font_family(cx.theme().font_family())
            .opacity(self.shown)
            .elevated_around(px(BAR_HEIGHT / 2.), elevation(cx.theme().shadows().overlay))
            // Pressed, it is the bar's, not the start of an area.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .map(|bar| {
                if self.busy {
                    bar.child(
                        div()
                            .pl(px(8.))
                            .child(Spinner::new("capture-busy").size(px(14.))),
                    )
                    .child(status("Capturing…"))
                } else {
                    bar.child(status("Drag to capture an area"))
                        .child(separator())
                        .child(
                            Button::new("capture-visible")
                                .label("Visible area")
                                .icon(IconName::FrameCorners)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .on_click(asked(on_ask, Ask::Visible)),
                        )
                        .child(
                            Button::new("capture-full-page")
                                .label("Full page")
                                .icon(IconName::ArrowsOutSimple)
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .on_click(asked(on_ask, Ask::FullPage)),
                        )
                        .child(separator())
                        .child(
                            tool("capture-cancel", IconName::X)
                                .tooltip("Cancel", Some(SharedString::from("Esc")))
                                .on_click(asked(on_ask, Ask::Cancel)),
                        )
                }
            });
        // It comes from just above its place, as a popup from its trigger.
        div()
            .absolute()
            .top(px(tokens::SPACE_3) - motion::popup_shift(self.shown, cx))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(content)
    }
}

/// How far the picture sits inside the capture card's edge.
const INSET: f32 = 4.;

/// The card of a capture just taken, over the page's bottom corner.
pub struct CaptureCard {
    pub page: Bounds<Pixels>,
    /// The picture, made small.
    pub thumbnail: Arc<Image>,
    /// The size of the picture, in pixels.
    pub pixels: (u32, u32),
    /// What was just done, said in place of its size.
    pub note: Option<SharedString>,
    /// The file it was saved to, which the card shows in its folder.
    pub saved: bool,
    /// It is on show, or on its way out.
    pub showing: bool,
    pub on_ask: AskHandler,
    pub on_bounds: BoundsHandler,
}

impl CaptureCard {
    /// The card, or nothing once it has left.
    pub fn render(self, key: u64, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        let shown = motion::follow_from(
            ("capture-card-shown", key),
            0.,
            if self.showing { 1. } else { 0. },
            Toast::timing(self.showing),
            window,
            cx,
        );
        if shown <= 0. {
            return None;
        }
        let colors = cx.theme().colors();
        let on_ask = &self.on_ask;
        let (width, height) = self.pixels;
        let thumbnail_height = (CARD_WIDTH * height as f32 / width.max(1) as f32)
            .clamp(THUMBNAIL_LEAST, THUMBNAIL_HEIGHT);
        let said: SharedString = self
            .note
            .clone()
            .unwrap_or_else(|| format!("{width} × {height}").into());
        let keep = if self.saved {
            Button::new("capture-show")
                .label("Show")
                .variant(ButtonVariant::Ghost)
                .icon(IconName::FolderOpen)
                .size(ButtonSize::Sm)
                .tooltip("Show in folder", None::<SharedString>)
                .on_click(asked(on_ask, Ask::Show))
        } else {
            Button::new("capture-save")
                .label("Save")
                .variant(ButtonVariant::Ghost)
                .icon(IconName::DownloadSimple)
                .size(ButtonSize::Sm)
                .tooltip("Save to Downloads", None::<SharedString>)
                .on_click(asked(on_ask, Ask::Save))
        };
        let on_bounds = self.on_bounds.clone();
        let card = div()
            .id("capture-card")
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .w(px(CARD_WIDTH))
            // The picture sits inside the card's edge, its corners nested in
            // the card's: GPUI clips to rectangles, so a picture taken to the
            // edge would show its square corners past the card's round ones.
            .p(px(INSET))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .font_family(cx.theme().font_family())
            .elevated_around(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().overlay),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .h(px(thumbnail_height - INSET))
                    .rounded(px(tokens::RADIUS_CARD - INSET))
                    .bg(colors.inset)
                    .child(
                        img(self.thumbnail.clone())
                            .size_full()
                            .rounded(px(tokens::RADIUS_CARD - INSET))
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .pt(px(INSET))
                    .pl(px(tokens::SPACE_3 - INSET))
                    .pr(px(2.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .child(said),
                    )
                    .child(
                        Button::new("capture-copy")
                            .label("Copy")
                            .icon(IconName::Copy)
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Sm)
                            .on_click(asked(on_ask, Ask::Copy)),
                    )
                    .child(keep)
                    .child(
                        tool("capture-close", IconName::X)
                            .tooltip("Close", Some(SharedString::from("Esc")))
                            .on_click(asked(on_ask, Ask::Close)),
                    ),
            );
        // It travels in from the page's foot, as a toast does, and goes back.
        Some(
            div()
                .absolute()
                .left(self.page.origin.x)
                .top(self.page.origin.y)
                .w(self.page.size.width)
                .h(self.page.size.height)
                .child(
                    div()
                        .absolute()
                        .bottom(px(CORNER_EDGE - Toast::arrival(shown, cx)))
                        .right(px(CORNER_SIDE))
                        .opacity(shown)
                        .child(card),
                )
                .into_any_element(),
        )
    }
}

/// The card of the QR code of a page's address, over the page's corner.
pub struct QrCard {
    pub page: Bounds<Pixels>,
    pub qr: Option<Rc<Qr>>,
    /// The address, as the user reads it.
    pub address: SharedString,
    pub saved: bool,
    pub note: Option<SharedString>,
    pub showing: bool,
    pub on_ask: AskHandler,
    pub on_bounds: BoundsHandler,
}

impl QrCard {
    /// The card, or nothing once it has left.
    pub fn render(self, key: u64, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
        // It comes as a popover does, and goes faster.
        let shown = motion::follow_from(
            ("qr-card-shown", key),
            0.,
            if self.showing { 1. } else { 0. },
            if self.showing {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        if shown <= 0. {
            return None;
        }
        let colors = cx.theme().colors();
        let on_ask = &self.on_ask;
        let on_bounds = self.on_bounds.clone();
        let code = match self.qr {
            Some(qr) => qr_tile(qr).into_any_element(),
            None => div()
                .py(px(tokens::SPACE_4))
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_2)
                .child("This address is too long for a QR code.")
                .into_any_element(),
        };
        let keep = if self.saved {
            Button::new("qr-show")
                .label("Show in folder")
                .icon(IconName::FolderOpen)
                .size(ButtonSize::Sm)
                .on_click(asked(on_ask, Ask::ShowQr))
        } else {
            Button::new("qr-save")
                .label("Save image")
                .icon(IconName::DownloadSimple)
                .size(ButtonSize::Sm)
                .on_click(asked(on_ask, Ask::SaveQr))
        };
        let card = div()
            .id("qr-card")
            .occlude()
            .relative()
            .flex()
            .flex_col()
            .w(px(QR_CARD_WIDTH))
            .rounded(px(tokens::RADIUS_CARD))
            .bg(colors.surface)
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .font_family(cx.theme().font_family())
            .elevated_around(
                px(tokens::RADIUS_CARD),
                elevation(cx.theme().shadows().raised),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, cx| on_bounds(bounds, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .py(px(6.))
                    .pl(px(tokens::SPACE_3))
                    .pr(px(6.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Scan to open"),
                    )
                    .child(
                        tool("qr-close", IconName::X)
                            .tooltip("Close", Some(SharedString::from("Esc")))
                            .on_click(asked(on_ask, Ask::CloseQr)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .px(px(tokens::SPACE_3))
                    .child(code)
                    .child(
                        div()
                            .w_full()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .text_center()
                            .line_clamp(ADDRESS_LINES)
                            .child(self.address),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_2))
                    .p(px(tokens::SPACE_3))
                    .child(keep)
                    .children(self.note.map(|note| {
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(colors.ink_2)
                            .child(note)
                    })),
            );
        Some(
            div()
                .absolute()
                .left(self.page.origin.x)
                .top(self.page.origin.y)
                .w(self.page.size.width)
                .h(self.page.size.height)
                .child(
                    div()
                        .absolute()
                        .top(px(CORNER_EDGE) - motion::popup_shift(shown, cx))
                        .right(px(CORNER_SIDE))
                        .opacity(shown)
                        .child(card),
                )
                .into_any_element(),
        )
    }
}

/// The QR code, dark on a light tile whatever the theme: a reader needs
/// the contrast, and the quiet zone around it. Each module takes a whole
/// number of the screen's pixels, so that its edges stay sharp.
fn qr_tile(qr: Rc<Qr>) -> impl IntoElement {
    const LIGHT: u32 = 0xffffff;
    const DARK: u32 = 0x000000;
    let modules = qr.width + 2 * QUIET_ZONE;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let scale = window.scale_factor();
            let device = (QR_SIDE * scale / modules as f32).floor().max(1.);
            let module = device / scale;
            let side = module * modules as f32;
            // Set on the screen's pixels, in the middle of its room.
            let snap = |length: f32| (length * scale).round() / scale;
            let left = snap(f32::from(bounds.origin.x) + (QR_SIDE - side) / 2.);
            let top = snap(f32::from(bounds.origin.y) + (QR_SIDE - side) / 2.);
            let dark: Rgba = rgb(DARK);
            window.paint_quad(
                fill(
                    Bounds::new(point(px(left), px(top)), size(px(side), px(side))),
                    rgb(LIGHT),
                )
                .corner_radii(px(tokens::RADIUS_CHIP)),
            );
            for y in 0..qr.width {
                for (start, length) in qr.runs(y) {
                    let origin = point(
                        px(left + (start + QUIET_ZONE) as f32 * module),
                        px(top + (y + QUIET_ZONE) as f32 * module),
                    );
                    let extent = size(px(length as f32 * module), px(module));
                    window.paint_quad(fill(Bounds::new(origin, extent), dark));
                }
            }
        },
    )
    .flex_none()
    .size(px(QR_SIDE))
}
