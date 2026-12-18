//! What the shell draws to capture a page: the layer over the page where
//! an area is drawn, and the card of the capture taken. Each is drawn over
//! the whole
//! page, which it is given the size of, and asks the shell for what the
//! user does in it (see [`Ask`]).
//!
//! The layer dims the page around the area being drawn, which shows its
//! size in the picture's pixels, and has a bar at the top for the other
//! shots: what is in view, or the whole page. The cards stand over the
//! page's corners, as fndn's toast and popover do.

use crate::{
    capture::{self, Area, Corners},
    page_area,
    tab_face::tool,
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, IconName, Spinner, Toast,
    elevation, motion, tokens, tooltip_chip,
};
use gpui::InteractiveElement as _;
use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Div, Image, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit, ParentElement as _, Pixels, Point,
    SharedString, Styled as _, StyledImage as _, Window, canvas, div, img,
    prelude::FluentBuilder as _, px,
};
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
/// The height of the bar over the page while an area is drawn: a pill of
/// small buttons, as fndn's selection actions are.
const BAR_HEIGHT: f32 = 36.;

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
                .icon(IconName::FolderOpen)
                .size(ButtonSize::Sm)
                .tooltip("Show in folder", None::<SharedString>)
                .on_click(asked(on_ask, Ask::Show))
        } else {
            Button::new("capture-save")
                .label("Save")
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
                    .h(px(thumbnail_height))
                    .overflow_hidden()
                    .rounded_t(px(tokens::RADIUS_CARD))
                    .bg(colors.inset)
                    .border_b_1()
                    .border_color(colors.line)
                    .child(
                        img(self.thumbnail.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .py(px(6.))
                    .pl(px(tokens::SPACE_3))
                    .pr(px(6.))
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
