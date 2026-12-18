//! A page kept as a picture, and its address shown as a QR code: the sums
//! and the files, apart from what draws them.
//!
//! A capture is made by the engine's developer tools
//! (`Page.captureScreenshot`): of the area the user drew over the page, of
//! what of the page is in view, or of the whole page, cut at
//! [`MOST_PIXELS`]. What is in view comes as the screen shows it, pixel for
//! pixel, and an area is cut out of that: the engine's own clip does not
//! follow a page's zoom. The whole page is laid out past the view, in its
//! CSS pixels, which [`View`] says how the screen shows.

use base64::Engine as _;
use serde_json::{Value, json};

/// The most pixels a capture has across or down: a longer page is cut
/// there. Pictures larger than that are more than the engine draws at once.
pub const MOST_PIXELS: u32 = 16_384;

/// The fewest of the window's units an area drawn is across and down to be
/// one: less is a click, not an area.
pub const LEAST_AREA: f32 = 4.;

/// A rectangle over the page, in the window's units, from the page's top
/// left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Area {
    /// The area between two points the pointer went from and to, kept
    /// within a page of `size`.
    pub fn between(from: (f32, f32), to: (f32, f32), size: (f32, f32)) -> Self {
        let clamp = |value: f32, most: f32| value.clamp(0., most.max(0.));
        let (x0, y0) = (clamp(from.0, size.0), clamp(from.1, size.1));
        let (x1, y1) = (clamp(to.0, size.0), clamp(to.1, size.1));
        Self {
            x: x0.min(x1),
            y: y0.min(y1),
            width: (x1 - x0).abs(),
            height: (y1 - y0).abs(),
        }
    }

    /// Whether it is large enough to be captured: see [`LEAST_AREA`].
    pub fn is_area(&self) -> bool {
        self.width >= LEAST_AREA && self.height >= LEAST_AREA
    }

    /// The pixels across and down of its capture, at the window's `scale`.
    pub fn pixels(&self, scale: f32) -> (u32, u32) {
        let pixels = |length: f32| (length * scale).round().max(1.) as u32;
        (pixels(self.width), pixels(self.height))
    }
}

/// What a page says of how it is shown: how large its document is, and how
/// the screen shows its CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The size of the whole document, in CSS pixels.
    pub content_width: f64,
    pub content_height: f64,
    /// How many of the screen's pixels a CSS pixel of the page takes: the
    /// window's scale times the page's zoom.
    pub pixel_ratio: f64,
}

impl View {
    /// Reads what `Page.getLayoutMetrics` answered and the page's
    /// `devicePixelRatio`.
    pub fn read(metrics: &Value, pixel_ratio: f64) -> Option<Self> {
        let number = |pointer: &str| metrics.pointer(pointer).and_then(Value::as_f64);
        let pixel_ratio = Some(pixel_ratio).filter(|ratio| ratio.is_finite() && *ratio > 0.)?;
        Some(Self {
            content_width: number("/cssContentSize/width")?,
            content_height: number("/cssContentSize/height")?,
            pixel_ratio,
        })
    }
}

/// The part of a page's document to capture, in CSS pixels, and how much
/// to enlarge it: what `Page.captureScreenshot` calls a clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
}

/// What is captured of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shot {
    /// The area the user drew over it.
    Area(Area),
    /// What of it is in view.
    Visible,
    /// All of it, from its top, as far as [`MOST_PIXELS`].
    FullPage,
}

impl Shot {
    /// The parameters of `Page.captureScreenshot` that take this shot of a
    /// page shown as `view` says, in a window at `scale`, and whether the
    /// page was cut. The picture has the screen's pixels: a CSS pixel takes
    /// as many of them as it does on screen. An area is cut out of the
    /// picture of what is in view afterwards: see [`crop`].
    pub fn params(self, view: &View, scale: f32) -> (Value, bool) {
        let mut params = json!({ "format": "png" });
        let mut cut = false;
        match self {
            Shot::Visible | Shot::Area(_) => {}
            Shot::FullPage => {
                let (clip, was_cut) = full_page_clip(view, scale);
                cut = was_cut;
                params["clip"] = clip_json(clip);
                params["captureBeyondViewport"] = json!(true);
            }
        }
        (params, cut)
    }
}

/// The part of the picture of a page of `page` units, `image` pixels, that
/// shows `area`: its left, top, width and height in pixels, within the
/// picture. The picture shows the page as the screen does, whatever its
/// zoom: a unit takes as many of its pixels across as down.
pub fn crop(area: Area, page: (f32, f32), image: (u32, u32)) -> (u32, u32, u32, u32) {
    let ratio = f64::from(image.0) / f64::from(page.0.max(1.));
    let pixel =
        |length: f32, most: u32| ((f64::from(length) * ratio).round().max(0.) as u32).min(most);
    let (left, top) = (pixel(area.x, image.0 - 1), pixel(area.y, image.1 - 1));
    let right = pixel(area.x + area.width, image.0).max(left + 1);
    let bottom = pixel(area.y + area.height, image.1).max(top + 1);
    (left, top, right - left, bottom - top)
}

/// The clip of the whole document, and whether it was cut to fit in
/// [`MOST_PIXELS`] across and down. The engine counts a clip in the
/// window's units, not in the page's CSS pixels: those are the page's zoom
/// times larger. The page is drawn zoomed all the same, so the clip is not
/// enlarged.
pub fn full_page_clip(view: &View, scale: f32) -> (Clip, bool) {
    let zoom = view.pixel_ratio / f64::from(scale.max(0.01));
    let most = f64::from(MOST_PIXELS) / view.pixel_ratio;
    let (width, height) = (view.content_width.max(1.), view.content_height.max(1.));
    let units = |css: f64| (css.min(most) * zoom).floor().max(1.);
    let clip = Clip {
        x: 0.,
        y: 0.,
        width: units(width),
        height: units(height),
        scale: 1.,
    };
    (clip, width > most || height > most)
}

fn clip_json(clip: Clip) -> Value {
    json!({
        "x": clip.x,
        "y": clip.y,
        "width": clip.width,
        "height": clip.height,
        "scale": clip.scale,
    })
}

/// The picture in the answer to `Page.captureScreenshot`, as PNG.
pub fn picture_of(answer: &str) -> Result<Vec<u8>, String> {
    let answer: Value =
        serde_json::from_str(answer).map_err(|error| format!("unreadable answer: {error}"))?;
    let data = answer
        .get("data")
        .and_then(Value::as_str)
        .ok_or("the answer has no picture")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|error| format!("the picture is not base64: {error}"))?;
    if png_size(&bytes).is_none() {
        return Err("the picture is not a PNG".into());
    }
    Ok(bytes)
}

/// The width and height of a PNG, from its header.
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() < 24 || !bytes.starts_with(SIGNATURE) || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let number =
        |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((number(16), number(20))).filter(|(width, height)| *width > 0 && *height > 0)
}

/// The name a capture is saved under: what it is of, and when it was
/// taken, as `example.com 2026-12-18 14.03.22.png`.
pub fn file_name(site: &str, stamp: &str) -> String {
    // What no system takes in a file name is a dash, as the port after a
    // host's colon; a name of nothing but dots and dashes is none.
    let site: String = site
        .chars()
        .filter(|c| !c.is_control())
        .map(|c| if r#"<>:"/\|?*"#.contains(c) { '-' } else { c })
        .collect();
    let site = site.trim_matches(|c: char| c == '.' || c == '-' || c.is_whitespace());
    if site.is_empty() {
        format!("Capture {stamp}.png")
    } else {
        format!("{site} {stamp}.png")
    }
}

/// A side of the page's corner a piece of the dimming around an area is
/// at, for it to be rounded as the page is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Corners {
    pub top_left: bool,
    pub top_right: bool,
    pub bottom_right: bool,
    pub bottom_left: bool,
}

/// One rectangle of the dimming over the page around the area drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub area: Area,
    /// The corners of the page it has, which are rounded as the page's.
    pub corners: Corners,
}

/// The dimming over a page of `size` around `area`, which is left clear:
/// the rows above and under it across the whole page, and what is beside
/// it. Each corner of the page is in one piece, which rounds it. With no
/// area, the whole page is dimmed.
pub fn dimming(size: (f32, f32), area: Option<Area>) -> Vec<Piece> {
    let (width, height) = size;
    let Some(area) = area.filter(|area| area.width > 0. && area.height > 0.) else {
        return vec![Piece {
            area: Area {
                x: 0.,
                y: 0.,
                width,
                height,
            },
            corners: Corners {
                top_left: true,
                top_right: true,
                bottom_right: true,
                bottom_left: true,
            },
        }];
    };
    let (top, bottom) = (area.y, area.y + area.height);
    let (left, right) = (area.x, area.x + area.width);
    // A row the area reaches the edge of has no piece above or under it:
    // the corners there go to the pieces beside the area.
    let above = top > 0.;
    let under = bottom < height;
    let pieces = [
        Piece {
            area: Area {
                x: 0.,
                y: 0.,
                width,
                height: top,
            },
            corners: Corners {
                top_left: true,
                top_right: true,
                ..Corners::default()
            },
        },
        Piece {
            area: Area {
                x: 0.,
                y: bottom,
                width,
                height: height - bottom,
            },
            corners: Corners {
                bottom_left: true,
                bottom_right: true,
                ..Corners::default()
            },
        },
        Piece {
            area: Area {
                x: 0.,
                y: top,
                width: left,
                height: area.height,
            },
            corners: Corners {
                top_left: !above,
                bottom_left: !under,
                ..Corners::default()
            },
        },
        Piece {
            area: Area {
                x: right,
                y: top,
                width: width - right,
                height: area.height,
            },
            corners: Corners {
                top_right: !above,
                bottom_right: !under,
                ..Corners::default()
            },
        },
    ];
    pieces
        .into_iter()
        .filter(|piece| piece.area.width > 0. && piece.area.height > 0.)
        .collect()
}

/// A QR code: its modules, row by row, dark or light, `width` to a side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qr {
    pub width: usize,
    pub dark: Vec<bool>,
}

/// The light modules around a QR code, on each side, that a reader needs
/// to find it.
pub const QUIET_ZONE: usize = 4;

impl Qr {
    /// The code of `text`, at the medium level of correction: a quarter
    /// of it can be lost and still read. `None` for a text too long for
    /// any code.
    pub fn of(text: &str) -> Option<Self> {
        let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
        let dark = code
            .to_colors()
            .into_iter()
            .map(|color| color == qrcode::Color::Dark)
            .collect();
        Some(Self {
            width: code.width(),
            dark,
        })
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.width && y < self.width && self.dark[y * self.width + x]
    }

    /// The dark runs of a row: where each starts, and how many modules it
    /// takes. A run is drawn as one rectangle.
    pub fn runs(&self, y: usize) -> Vec<(usize, usize)> {
        let mut runs = Vec::new();
        let mut x = 0;
        while x < self.width {
            if self.is_dark(x, y) {
                let start = x;
                while x < self.width && self.is_dark(x, y) {
                    x += 1;
                }
                runs.push((start, x - start));
            } else {
                x += 1;
            }
        }
        runs
    }

    /// The code as a black on white PNG, `module` pixels to a module, with
    /// its quiet zone.
    pub fn png(&self, module: usize) -> Vec<u8> {
        let module = module.max(1);
        let side = (self.width + 2 * QUIET_ZONE) * module;
        let mut pixels = vec![0xff_u8; side * side];
        for y in 0..self.width {
            for (start, length) in self.runs(y) {
                let top = (y + QUIET_ZONE) * module;
                let left = (start + QUIET_ZONE) * module;
                for row in top..top + module {
                    pixels[row * side + left..row * side + left + length * module].fill(0);
                }
            }
        }
        let mut bytes = Vec::new();
        let side = u32::try_from(side).unwrap_or(u32::MAX);
        let mut encoder = png::Encoder::new(&mut bytes, side, side);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        // Writing to memory fails only for a size PNG cannot hold, which a
        // QR code never has.
        let written = encoder.write_header().and_then(|mut writer| {
            writer.write_image_data(&pixels)?;
            writer.finish()
        });
        match written {
            Ok(()) => bytes,
            Err(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(pixel_ratio: f64) -> View {
        View {
            content_width: 1280.,
            content_height: 5000.,
            pixel_ratio,
        }
    }

    #[test]
    fn an_area_is_drawn_either_way_and_kept_on_the_page() {
        let area = Area::between((300., 200.), (100., 50.), (800., 600.));
        assert_eq!(
            area,
            Area {
                x: 100.,
                y: 50.,
                width: 200.,
                height: 150.
            }
        );
        let past = Area::between((700., 500.), (900., -20.), (800., 600.));
        assert_eq!(
            past,
            Area {
                x: 700.,
                y: 0.,
                width: 100.,
                height: 500.
            }
        );
        assert!(area.is_area());
        assert!(!Area::between((10., 10.), (12., 300.), (800., 600.)).is_area());
        assert_eq!(area.pixels(1.25), (250, 188));
    }

    #[test]
    fn an_area_is_cut_out_of_the_picture_of_the_view() {
        let area = Area {
            x: 100.,
            y: 50.,
            width: 200.,
            height: 150.,
        };
        // A page of 1000 by 800 units, on a screen at 1.25.
        assert_eq!(crop(area, (1000., 800.), (1250, 1000)), (125, 63, 250, 187));
        // The same at 1: a unit is a pixel.
        assert_eq!(crop(area, (1000., 800.), (1000, 800)), (100, 50, 200, 150));
        // An area at the edge stays in the picture, and is a pixel at least.
        let edge = Area {
            x: 999.6,
            y: 0.,
            width: 0.2,
            height: 800.,
        };
        assert_eq!(crop(edge, (1000., 800.), (1000, 800)), (999, 0, 1, 800));
    }

    #[test]
    fn a_full_page_is_cut_where_the_picture_would_be_too_large() {
        let (clip, cut) = full_page_clip(&view(1.), 1.);
        assert_eq!(
            (clip.width, clip.height, clip.scale, cut),
            (1280., 5000., 1., false)
        );
        // At 4 screen pixels to a CSS pixel, 5000 are 20000: too many. On a
        // screen at 2, the page is zoomed to 200 %: a CSS pixel is two of the
        // window's units.
        let (clip, cut) = full_page_clip(&view(4.), 2.);
        assert_eq!(
            (clip.width, clip.height, clip.scale, cut),
            (2560., 8192., 1., true)
        );
        // Zoomed to 175 % on a screen at 1.25, as seen on one.
        let (clip, cut) = full_page_clip(&view(2.1875), 1.25);
        assert_eq!((clip.width, clip.height, cut), (2240., 8750., false));
        let (params, cut) = Shot::FullPage.params(&view(1.), 1.);
        assert!(!cut);
        assert_eq!(params["captureBeyondViewport"], json!(true));
        assert_eq!(params["clip"]["height"], json!(5000.));
        let (params, _) = Shot::Visible.params(&view(1.), 1.);
        assert_eq!(params, json!({ "format": "png" }));
    }

    #[test]
    fn the_view_is_read_from_the_layout_metrics() {
        let metrics = json!({
            "cssVisualViewport": { "pageX": 0, "pageY": 640.5, "scale": 1, "zoom": 1 },
            "cssContentSize": { "x": 0, "y": 0, "width": 1264, "height": 9000 },
        });
        let view = View::read(&metrics, 1.25).expect("a view");
        assert_eq!(
            (view.content_width, view.content_height, view.pixel_ratio),
            (1264., 9000., 1.25)
        );
        assert!(View::read(&metrics, 0.).is_none());
        assert!(View::read(&json!({}), 1.).is_none());
    }

    #[test]
    fn a_picture_is_read_from_the_answer() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(3, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("a picture");
        let png = png.into_inner();
        let data = base64::engine::general_purpose::STANDARD.encode(&png);
        let answer = json!({ "data": data }).to_string();
        assert_eq!(picture_of(&answer), Ok(png.clone()));
        assert_eq!(png_size(&png), Some((3, 2)));
        assert!(picture_of(r#"{"data":"aGVsbG8="}"#).is_err());
        assert!(picture_of("{}").is_err());
    }

    #[test]
    fn a_capture_is_named_after_its_site_and_time() {
        assert_eq!(
            file_name("example.com", "2026-12-18 14.03.22"),
            "example.com 2026-12-18 14.03.22.png"
        );
        assert_eq!(
            file_name("", "2026-12-18 14.03.22"),
            "Capture 2026-12-18 14.03.22.png"
        );
        assert_eq!(file_name("127.0.0.1:8731", "x"), "127.0.0.1-8731 x.png");
        assert_eq!(file_name("a:b/..", "x"), "a-b x.png");
        assert_eq!(file_name(":/..", "x"), "Capture x.png");
    }

    #[test]
    fn the_page_is_dimmed_around_the_area_and_keeps_its_corners() {
        let size = (800., 600.);
        // No area yet: all of it, every corner.
        let all = dimming(size, None);
        assert_eq!(all.len(), 1);
        assert!(all[0].corners.bottom_left && all[0].corners.top_right);
        // An area inside: four pieces, the corners above and under it.
        let inside = Area {
            x: 100.,
            y: 100.,
            width: 200.,
            height: 100.,
        };
        let pieces = dimming(size, Some(inside));
        assert_eq!(pieces.len(), 4);
        let covered: f32 = pieces
            .iter()
            .map(|piece| piece.area.width * piece.area.height)
            .sum();
        assert_eq!(covered, 800. * 600. - 200. * 100.);
        assert!(pieces[0].corners.top_left && !pieces[2].corners.top_left);
        // An area from the top left corner: the piece beside it takes the
        // top right corner.
        let corner = Area {
            x: 0.,
            y: 0.,
            width: 200.,
            height: 100.,
        };
        let pieces = dimming(size, Some(corner));
        assert_eq!(pieces.len(), 2);
        assert!(pieces[1].corners.top_right);
        assert!(pieces[0].corners.bottom_left && pieces[0].corners.bottom_right);
    }

    #[test]
    fn an_address_is_encoded_and_read_back() {
        let url = "https://example.com/a/page?with=query#and-fragment";
        let qr = Qr::of(url).expect("a code");
        // Version 3 holds 42 bytes at medium correction, version 4 62.
        assert_eq!(qr.width, 33);
        assert_eq!(qr.dark.len(), qr.width * qr.width);
        // Read back from its picture, as a phone would.
        let png = qr.png(4);
        let decoder = png::Decoder::new(std::io::Cursor::new(png));
        let mut reader = decoder.read_info().expect("a PNG");
        let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader.next_frame(&mut pixels).expect("its pixels");
        let (width, height) = (info.width as usize, info.height as usize);
        let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
            pixels[y * width + x]
        });
        let grids = image.detect_grids();
        assert_eq!(grids.len(), 1);
        let (_, read) = grids[0].decode().expect("readable");
        assert_eq!(read, url);
        // An address too long for any code has none.
        assert!(Qr::of(&"a".repeat(4000)).is_none());
    }

    #[test]
    fn a_row_is_drawn_as_its_dark_runs() {
        let qr = Qr {
            width: 5,
            dark: [
                [true, true, false, true, false],
                [false; 5],
                [true; 5],
                [false, false, false, false, true],
                [true, false, true, false, true],
            ]
            .concat(),
        };
        assert_eq!(qr.runs(0), [(0, 2), (3, 1)]);
        assert!(qr.runs(1).is_empty());
        assert_eq!(qr.runs(2), [(0, 5)]);
        assert_eq!(qr.runs(3), [(4, 1)]);
        assert_eq!(qr.runs(4), [(0, 1), (2, 1), (4, 1)]);
    }
}
