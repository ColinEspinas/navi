//! A clip of the "What's new" page: an animated WebP, played while it is in
//! view.
//!
//! GPUI plays an animated picture by itself, and reads every frame of it
//! first: a clip of a window, 1400 pixels wide, is then 4 MB a frame, and
//! hundreds for a few seconds. It also goes on playing scrolled out of
//! view. A clip here is read a frame at a time, away from the window's
//! thread, and holds the one it shows and the one after it. It stops when
//! less than half of it is in view, when the window is not the one in use,
//! and when the user pauses it; it goes on from the same frame. Where the
//! user asked their system for less motion it shows its first frame, and
//! plays only when asked to.

use fndn::{ActiveTheme as _, Button, ButtonSize, IconName, Shape};
use gpui::{
    AnyElement, App, Bounds, Context, Corners, ElementId, Entity, IntoElement, ObjectFit,
    ParentElement as _, Pixels, RenderImage, Styled as _, StyledImage as _, Subscription, Task,
    Window, canvas, div, img, prelude::FluentBuilder as _,
};
use image::{Frame, RgbaImage};
use image_webp::{DecodingError, WebPDecoder};
use std::{
    io::Cursor,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// The shortest a frame shows: one written with no time would have the
/// clip read as fast as it can be.
const SHORTEST: Duration = Duration::from_millis(16);

/// Reads the frames of a clip, one after the other, and again from the
/// first after the last.
struct Reader {
    decoder: WebPDecoder<Cursor<&'static [u8]>>,
}

impl Reader {
    /// `None` for what is not an animated WebP.
    fn new(bytes: &'static [u8]) -> Option<Self> {
        let decoder = WebPDecoder::new(Cursor::new(bytes)).ok()?;
        decoder.is_animated().then_some(Self { decoder })
    }

    /// The next frame, as GPUI draws it, and how long it shows.
    fn next(&mut self) -> Option<(RenderImage, Duration)> {
        let mut pixels = vec![0; self.decoder.output_buffer_size()?];
        let lasts = match self.decoder.read_frame(&mut pixels) {
            Err(DecodingError::NoMoreFrames) => {
                self.decoder.reset_animation();
                self.decoder.read_frame(&mut pixels)
            }
            read => read,
        }
        .inspect_err(|error| log::warn!("a clip of the notes is not read: {error}"))
        .ok()?;
        let (width, height) = self.decoder.dimensions();
        // GPUI takes blue first.
        let pixels = if self.decoder.has_alpha() {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
            pixels
        } else {
            let mut opaque = Vec::with_capacity(pixels.len() / 3 * 4);
            for pixel in pixels.as_chunks::<3>().0 {
                opaque.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
            opaque
        };
        let frame = Frame::new(RgbaImage::from_raw(width, height, pixels)?);
        let lasts = Duration::from_millis(lasts.into()).max(SHORTEST);
        Some((RenderImage::new(vec![frame]), lasts))
    }
}

/// Whether `bytes` are a clip, and not a still picture.
pub fn is_clip(bytes: &[u8]) -> bool {
    WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|decoder| decoder.is_animated())
}

/// A clip on a page, for as long as it is drawn there.
struct Clip {
    reader: Option<Arc<Mutex<Reader>>>,
    shown: Option<Arc<RenderImage>>,
    in_view: bool,
    /// What the user asked with its button. Until then it plays, or does
    /// not where less motion is asked for.
    asked: Option<bool>,
    /// Reads and shows the frames. None while it is stopped.
    playing: Option<Task<()>>,
    _released: Subscription,
}

impl Clip {
    fn new(bytes: &'static [u8], window: &Window, cx: &mut Context<Self>) -> Self {
        Self {
            reader: Reader::new(bytes).map(|reader| Arc::new(Mutex::new(reader))),
            shown: None,
            in_view: false,
            asked: None,
            playing: None,
            // The last frame leaves the window's textures with the clip.
            _released: cx.on_release_in(window, |clip, window, _| {
                if let Some(shown) = clip.shown.take() {
                    let _ = window.drop_image(shown);
                }
            }),
        }
    }

    /// Whether it is to play when it can: what its button shows.
    fn plays(&self, cx: &App) -> bool {
        self.asked.unwrap_or(!cx.theme().reduced_motion())
    }

    /// Whether it goes on after the frame it shows.
    fn goes_on(&self, window: &Window, cx: &App) -> bool {
        self.in_view && window.is_window_active() && self.plays(cx)
    }

    /// Told at each drawing whether it is in view. Starts it when it is to
    /// play, and to show its first frame in any case.
    fn seen(&mut self, in_view: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.in_view = in_view;
        let first = in_view && self.shown.is_none();
        if self.playing.is_none() && (first || self.goes_on(window, cx)) {
            self.play(window, cx);
        }
    }

    fn play(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reader) = self.reader.clone() else {
            return;
        };
        self.playing = Some(cx.spawn_in(window, async move |clip, cx| {
            let mut due = Instant::now();
            loop {
                let reader = reader.clone();
                let read = cx
                    .background_executor()
                    .spawn(
                        async move { reader.lock().unwrap_or_else(PoisonError::into_inner).next() },
                    )
                    .await;
                // One that cannot be read stays at the frame before, and is
                // not tried again: `playing` stays as it is.
                let Some((image, lasts)) = read else {
                    return;
                };
                let now = Instant::now();
                if due > now {
                    cx.background_executor().timer(due - now).await;
                }
                // Late, it does not hurry to catch up.
                due = due.max(now) + lasts;
                let goes_on = clip.update_in(cx, |clip, window, cx| {
                    if let Some(before) = clip.shown.replace(Arc::new(image)) {
                        let _ = window.drop_image(before);
                    }
                    cx.notify();
                    let goes_on = clip.goes_on(window, cx);
                    if !goes_on {
                        clip.playing = None;
                    }
                    goes_on
                });
                if !matches!(goes_on, Ok(true)) {
                    return;
                }
            }
        }));
    }

    /// Its button was pressed.
    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.asked = Some(!self.plays(cx));
        cx.notify();
    }
}

/// How much of `bounds` shows through `clip`, from 0 to 1.
fn share_in_view(bounds: Bounds<Pixels>, clip: Bounds<Pixels>) -> f32 {
    let whole = f32::from(bounds.size.width) * f32::from(bounds.size.height);
    let shown = bounds.intersect(&clip).size;
    let shown = f32::from(shown.width).max(0.) * f32::from(shown.height).max(0.);
    if whole > 0. { shown / whole } else { 0. }
}

/// A clip as the page shows it: what fills the place of its picture, and
/// the button that pauses it and plays it again, for the page to put where
/// it covers nothing.
pub fn clip(
    id: impl Into<ElementId>,
    bytes: &'static [u8],
    corners: Corners<Pixels>,
    window: &mut Window,
    cx: &mut App,
) -> (AnyElement, AnyElement) {
    let id = id.into();
    let clip: Entity<Clip> =
        window.use_keyed_state(id.clone(), cx, |window, cx| Clip::new(bytes, window, cx));
    let (shown, plays) = {
        let clip = clip.read(cx);
        (clip.shown.clone(), clip.plays(cx))
    };
    let watched = clip.clone();
    let picture = div()
        .relative()
        .size_full()
        .when_some(shown, |place, shown| {
            place.child(
                img(shown)
                    .size_full()
                    .object_fit(ObjectFit::Contain)
                    .rounded_tl(corners.top_left)
                    .rounded_tr(corners.top_right)
                    .rounded_br(corners.bottom_right)
                    .rounded_bl(corners.bottom_left),
            )
        })
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let share = share_in_view(bounds, window.content_mask().bounds);
                    watched.update(cx, |clip, cx| clip.seen(share >= 0.5, window, cx));
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element();
    let (icon, says) = match plays {
        true => (IconName::Pause, "Pause"),
        false => (IconName::Play, "Play"),
    };
    let button = Button::new(ElementId::from((id, "play")))
        .icon(icon)
        .size(ButtonSize::Sm)
        .shape(Shape::Rounded)
        .tooltip(says, None::<gpui::SharedString>)
        .on_click(move |_, _, cx| clip.update(cx, |clip, cx| clip.toggle(cx)))
        .into_any_element();
    (picture, button)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    /// Two frames of one pixel, red then blue, 100 ms each.
    const TWO_FRAMES: &[u8] = include_bytes!("../tests/fixtures/two-frames.webp");

    #[test]
    fn a_clip_is_read_a_frame_at_a_time_and_again() {
        let mut reader = Reader::new(TWO_FRAMES).expect("an animated WebP");
        let mut read = || {
            let (image, lasts) = reader.next().expect("a frame");
            assert_eq!(lasts, Duration::from_millis(100));
            let pixel = image.as_bytes(0).expect("its pixels");
            // Blue first, as GPUI takes it.
            pixel[2] > pixel[0]
        };
        assert_eq!([read(), read(), read()], [true, false, true]);
    }

    #[test]
    fn a_still_picture_is_no_clip() {
        assert!(is_clip(TWO_FRAMES));
        assert!(!is_clip(b"not a picture"));
        let mut still = Cursor::new(Vec::new());
        image::RgbaImage::new(2, 2)
            .write_to(&mut still, image::ImageFormat::WebP)
            .expect("a WebP is written");
        assert!(!is_clip(still.get_ref()));
    }

    #[test]
    fn what_is_in_view_is_told_by_its_share() {
        let at = |y: f32, height: f32| Bounds {
            origin: point(px(0.), px(y)),
            size: size(px(100.), px(height)),
        };
        assert_eq!(share_in_view(at(0., 100.), at(0., 500.)), 1.);
        assert_eq!(share_in_view(at(-50., 100.), at(0., 500.)), 0.5);
        assert_eq!(share_in_view(at(600., 100.), at(0., 500.)), 0.);
        assert_eq!(share_in_view(at(0., 0.), at(0., 500.)), 0.);
    }
}
