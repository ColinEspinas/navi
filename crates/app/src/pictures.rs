//! Images the user searches with: found in what they paste, drop or point
//! at, and made ready to be sent.
//!
//! What is sent is never the file itself. As Chrome does for the same
//! search, the image is read, made smaller when it is large, and written
//! anew: a site has all it needs to know the image, the search is quick on
//! a slow line, and what a photo says beside its picture, the place and the
//! time it was taken and by whom, stays on the computer.
//!
//! Reading and writing an image takes a moment: it is done away from the
//! thread that draws the window. See [`read`].

use browser_core::image_search::{self, Picture};
use engine::{Bitmap, Engine, FetchId, PageId};
use futures::{FutureExt as _, channel::oneshot, select_biased};
use gpui::{AsyncApp, ClipboardEntry, ClipboardItem, Image, ImageFormat, SharedString};
use image::{DynamicImage, ImageDecoder as _, ImageReader, Limits, RgbaImage, codecs, imageops};
use std::{
    cell::RefCell,
    collections::HashMap,
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// The first id of the images read from pages: apart from those of every
/// other request of the browser's.
const FIRST_READ: u64 = (1 << 62) + (1 << 46);
/// How long an image of a page, or of the web, is waited for.
const PATIENCE: Duration = Duration::from_secs(20);
/// The largest file read: a photo is a tenth of it.
const LARGEST_FILE: u64 = 100 * 1024 * 1024;
/// The largest image fetched from the web.
const LARGEST_FETCH: usize = 30 * 1024 * 1024;
/// The largest image read, in points along a side.
const LARGEST_SIDE: u32 = 20_000;
/// An image is made smaller when it has more points than this and a side
/// longer than that, which then becomes its longest: Chrome's measures.
const MOST_POINTS: u64 = 1_000_000;
const LONGEST_SIDE: u32 = 1000;
/// How well a photo is kept.
const JPEG_QUALITY: u8 = 80;
/// The measures of the small picture on the chip, at twice its size.
pub const THUMB: (f32, f32) = (27., 18.);
/// The files that are images, by their extension.
const EXTENSIONS: [&str; 13] = [
    "png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "tif", "tiff", "ico", "heic", "heif",
    "avif",
];
/// What an image without a name is called.
const UNNAMED: &str = "Image";

/// An image as the user gave it.
#[derive(Clone, PartialEq)]
pub enum Given {
    File(PathBuf),
    /// Its content, with the name and the address it is known to have.
    Content {
        bytes: Vec<u8>,
        name: Option<String>,
        address: Option<String>,
    },
    /// Its address, on the web or in the page in view.
    Address(String),
}

/// An image ready to be searched with.
#[derive(Clone)]
pub struct Ready {
    pub picture: Arc<Picture>,
    /// Its name, as the user knows it.
    pub name: SharedString,
    /// The small picture of it on its chip.
    pub thumb: Arc<Image>,
    /// Where it is on the web, when it is there for all.
    pub address: Option<String>,
}

/// Where an image read from a page goes.
type Waiter = oneshot::Sender<Option<Bitmap>>;

thread_local! {
    /// The images being read from pages, each with where it goes, and the
    /// last number given to one.
    static WAITING: RefCell<(u64, HashMap<FetchId, Waiter>)> =
        RefCell::new((0, HashMap::new()));
}

/// Takes in an image read from a page.
pub fn answered(read: FetchId, image: Option<Bitmap>) {
    if let Some(waiter) = WAITING.with_borrow_mut(|(_, waiting)| waiting.remove(&read)) {
        // Nobody waits any more when the search was given up.
        let _ = waiter.send(image);
    }
}

/// The image at `url` as `page` has it.
async fn of_page(engine: &Engine, page: PageId, url: &str, cx: &AsyncApp) -> Option<Bitmap> {
    let (sender, receiver) = oneshot::channel();
    let id = WAITING.with_borrow_mut(|(last, waiting)| {
        *last += 1;
        let id = FetchId(FIRST_READ + *last);
        waiting.insert(id, sender);
        id
    });
    engine.image_of_page(id, page, url);
    let mut late = cx.background_executor().timer(PATIENCE).fuse();
    let read = select_biased! {
        image = receiver.fuse() => image.ok().flatten(),
        _ = late => None,
    };
    WAITING.with_borrow_mut(|(_, waiting)| waiting.remove(&id));
    read
}

/// An image found at its address.
enum Found {
    /// As a page has it.
    Points(Bitmap),
    /// The file of it.
    File(Vec<u8>),
}

impl Found {
    fn image(self) -> Option<DynamicImage> {
        match self {
            Self::Points(bitmap) => points(bitmap),
            Self::File(bytes) => decoded(&bytes),
        }
    }
}

/// The image at `url`: as `page` has it, the page it comes from, or as the
/// address holds it, or fetched without anything of the user's.
async fn found_at(
    url: &str,
    page: Option<PageId>,
    engine: &Engine,
    cx: &AsyncApp,
) -> Option<Found> {
    if let Some(page) = page
        && let Some(bitmap) = of_page(engine, page, url, cx).await
    {
        return Some(Found::Points(bitmap));
    }
    if let Some(bytes) = written_in(url) {
        return Some(Found::File(bytes));
    }
    let asking = crate::feed_fetch::Asking {
        icon: true,
        largest: Some(LARGEST_FETCH),
        ..Default::default()
    };
    let fetched = crate::feed_fetch::get(engine, cx.background_executor(), url, &asking)
        .await
        .inspect_err(|problem| log::debug!("an image was not fetched: {problem}"))
        .ok()?;
    Some(Found::File(fetched.body))
}

/// The image at `url` of `page`, to be put on the clipboard: all of it, at
/// its own size. `None` for one that cannot be read.
pub async fn to_copy(url: &str, page: PageId, engine: &Engine, cx: &AsyncApp) -> Option<Image> {
    let found = found_at(url, Some(page), engine, cx).await?;
    cx.background_executor()
        .spawn(async move { whole(&found.image()?) })
        .await
}

/// An image as every program takes it from the clipboard, nothing lost.
fn whole(image: &DynamicImage) -> Option<Image> {
    let mut bytes = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
        .ok()?;
    Some(Image::from_bytes(ImageFormat::Png, bytes))
}

/// Reads the image the user gave and makes it ready. One known by its
/// address only is read as `page` has it, the page it comes from, or
/// fetched without anything of the user's. `None` for what is no image, or
/// one that cannot be read.
pub async fn read(
    given: Given,
    page: Option<PageId>,
    engine: &Engine,
    cx: &AsyncApp,
) -> Option<Ready> {
    let executor = cx.background_executor().clone();
    if let Given::Address(url) = given {
        let found = found_at(&url, page, engine, cx).await?;
        return executor
            .spawn(async move { ready(found.image()?, name_in(&url), Some(url)) })
            .await;
    }
    executor
        .spawn(async move {
            let (bytes, name, address) = match given {
                Given::File(path) => {
                    let name = path.file_name()?.to_string_lossy().into_owned();
                    let length = fs::metadata(&path).ok()?.len();
                    if length > LARGEST_FILE {
                        log::debug!("an image of {length} bytes is not read");
                        return None;
                    }
                    (fs::read(&path).ok()?, Some(name), None)
                }
                Given::Content {
                    bytes,
                    name,
                    address,
                } => {
                    let name = name.or_else(|| name_in(address.as_deref()?));
                    (bytes, name, address)
                }
                Given::Address(_) => return None,
            };
            ready(decoded(&bytes)?, name, address)
        })
        .await
}

/// The image in what is on the clipboard: a file that is one, or a picture
/// copied with no text beside it, which is what the user would rather paste.
pub fn pasted(item: &ClipboardItem) -> Option<Given> {
    let file = item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::ExternalPaths(paths) => paths.paths().iter().find(|path| is_image(path)),
        _ => None,
    });
    if let Some(file) = file {
        return Some(Given::File(file.clone()));
    }
    if item.text().is_some_and(|text| !text.trim().is_empty()) {
        return None;
    }
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => Some(Given::Content {
            bytes: image.bytes.clone(),
            name: None,
            address: None,
        }),
        _ => None,
    })
}

/// Whether pasting would give an image.
pub fn is_pasted(item: &ClipboardItem) -> bool {
    pasted(item).is_some()
}

/// Whether a file is an image, by its name.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            EXTENSIONS
                .iter()
                .any(|image| extension.eq_ignore_ascii_case(image))
        })
}

/// The address of the first image in a piece of a page, as programs give
/// one with what is dragged out of them.
pub fn in_html(html: &str) -> Option<String> {
    // Lower case letters are as long as their capitals: places in one are
    // places in the other.
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find("<img") {
        let start = from + found + "<img".len();
        let end = lower[start..]
            .find('>')
            .map_or(html.len(), |end| start + end);
        if let Some(address) = source_of(&html[start..end], &lower[start..end]) {
            return Some(address);
        }
        from = end;
    }
    None
}

/// The `src` among the attributes of an image, written also in `lower`
/// case.
fn source_of(attributes: &str, lower: &str) -> Option<String> {
    let at = lower
        .match_indices("src=")
        // Not the end of another name, as `data-src`.
        .find(|(at, _)| lower[..*at].ends_with(|c: char| c.is_whitespace()))?
        .0
        + "src=".len();
    let value = &attributes[at..];
    let value = match value.chars().next()? {
        quote @ ('"' | '\'') => value[1..].split(quote).next()?,
        _ => value.split_whitespace().next()?,
    };
    let address = value.trim().replace("&amp;", "&");
    let known = ["http://", "https://", "data:", "blob:"];
    known
        .iter()
        .any(|scheme| address.starts_with(scheme))
        .then_some(address)
}

/// The image an address holds by itself, a `data:` one.
fn written_in(address: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    let (kind, content) = address.strip_prefix("data:")?.split_once(',')?;
    if !kind.ends_with(";base64") {
        return None;
    }
    let content = percent_decoded(content);
    base64::engine::general_purpose::STANDARD
        .decode(content.trim())
        .ok()
}

/// The name of the file at an address, when it says one.
fn name_in(address: &str) -> Option<String> {
    let url = url::Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let last = url.path_segments()?.next_back()?;
    let name = percent_decoded(last);
    is_image(Path::new(&name)).then_some(name)
}

fn percent_decoded(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let code = (first == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|two| std::str::from_utf8(two).ok())
            .and_then(|two| u8::from_str_radix(two, 16).ok());
        match code {
            Some(byte) => {
                bytes.push(byte);
                rest = &after[2..];
            }
            None => {
                bytes.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn points(bitmap: Bitmap) -> Option<DynamicImage> {
    RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.rgba).map(DynamicImage::ImageRgba8)
}

/// The image `bytes` are the file of, the way up it is meant to be seen.
fn decoded(bytes: &[u8]) -> Option<DynamicImage> {
    let read = || -> image::ImageResult<DynamicImage> {
        let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
        let mut limits = Limits::default();
        limits.max_image_width = Some(LARGEST_SIDE);
        limits.max_image_height = Some(LARGEST_SIDE);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok(image)
    };
    match read() {
        Ok(image) => Some(image),
        Err(problem) => {
            log::debug!("an image is left to the system to read: {problem}");
            system::decoded(bytes)
        }
    }
}

/// Makes an image ready to be sent.
fn ready(image: DynamicImage, name: Option<String>, address: Option<String>) -> Option<Ready> {
    let original = (image.width(), image.height());
    if original.0 == 0 || original.1 == 0 {
        return None;
    }
    let area = u64::from(original.0) * u64::from(original.1);
    let image = if area > MOST_POINTS && original.0.max(original.1) > LONGEST_SIDE {
        image.resize(LONGEST_SIDE, LONGEST_SIDE, imageops::FilterType::CatmullRom)
    } else {
        image
    };
    let size = (image.width(), image.height());
    let seen_through = image.color().has_alpha() && {
        let rgba = image.to_rgba8();
        rgba.pixels().any(|point| point.0[3] < u8::MAX)
    };
    // A photo as a photo, and what can be seen through as it is: a JPEG
    // would have it on black.
    let mut bytes = Vec::new();
    let (mime, extension) = if seen_through {
        image
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .ok()?;
        ("image/png", "png")
    } else {
        let encoder = codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, JPEG_QUALITY);
        image.to_rgb8().write_with_encoder(encoder).ok()?;
        ("image/jpeg", "jpg")
    };
    let mut thumb = Vec::new();
    image
        .resize_to_fill(
            THUMB.0 as u32 * 2,
            THUMB.1 as u32 * 2,
            imageops::FilterType::Triangle,
        )
        .to_rgba8()
        .write_to(&mut Cursor::new(&mut thumb), image::ImageFormat::Png)
        .ok()?;
    let name = name.unwrap_or_else(|| UNNAMED.to_string());
    let stem = Path::new(&name)
        .file_stem()
        .map_or(UNNAMED.into(), |stem| stem.to_string_lossy());
    Some(Ready {
        picture: Arc::new(Picture {
            bytes,
            mime,
            name: format!("{stem}.{extension}"),
            size,
            original,
        }),
        name: name.into(),
        thumb: Arc::new(Image::from_bytes(ImageFormat::Png, thumb)),
        address: address.filter(|address| image_search::is_public(address)),
    })
}

/// A text that shows in no image, to part the fields of a form with.
pub fn form_mark() -> Option<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    let random: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(format!("----FormBoundary{random}"))
}

/// The images only the system reads, as a phone's photos (HEIC).
#[cfg(target_os = "macos")]
mod system {
    use image::DynamicImage;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

    /// The kind of file AppKit is asked for: `NSBitmapImageFileTypePNG`.
    const PNG: usize = 4;

    pub fn decoded(bytes: &[u8]) -> Option<DynamicImage> {
        // SAFETY: the data copies `bytes`, and a bitmap may be read and
        // written on any thread.
        let png = unsafe {
            let data: Option<Retained<AnyObject>> = msg_send![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<std::ffi::c_void>(), length: bytes.len()];
            let read: Option<Retained<AnyObject>> =
                msg_send![class!(NSBitmapImageRep), imageRepWithData: &*data?];
            let read = read?;
            let wide: isize = msg_send![&*read, pixelsWide];
            let high: isize = msg_send![&*read, pixelsHigh];
            let most = super::LARGEST_SIDE as isize;
            if wide > most || high > most {
                return None;
            }
            let options: Retained<AnyObject> = msg_send![class!(NSDictionary), dictionary];
            let png: Option<Retained<AnyObject>> =
                msg_send![&*read, representationUsingType: PNG, properties: &*options];
            let png = png?;
            let length: usize = msg_send![&*png, length];
            let start: *const std::ffi::c_void = msg_send![&*png, bytes];
            if start.is_null() {
                return None;
            }
            std::slice::from_raw_parts(start.cast::<u8>(), length).to_vec()
        };
        image::load_from_memory(&png).ok()
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    pub fn decoded(_: &[u8]) -> Option<image::DynamicImage> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ClipboardString, ExternalPaths};
    use image::Rgba;

    fn drawn(width: u32, height: u32, opacity: u8) -> DynamicImage {
        DynamicImage::ImageRgba8(RgbaImage::from_fn(width, height, |x, y| {
            Rgba([x as u8, y as u8, 80, opacity])
        }))
    }

    fn file(image: &DynamicImage, format: image::ImageFormat) -> Vec<u8> {
        let mut bytes = Vec::new();
        image
            .write_to(&mut Cursor::new(&mut bytes), format)
            .expect("an image written");
        bytes
    }

    #[test]
    fn an_image_is_copied_at_its_own_size_with_nothing_lost() {
        for image in [drawn(1600, 900, 255), drawn(30, 20, 120)] {
            let copied = whole(&image).expect("an image to copy");
            assert_eq!(copied.format, ImageFormat::Png);
            let read = decoded(&copied.bytes).expect("an image");
            assert_eq!(read.to_rgba8(), image.to_rgba8());
        }
    }

    #[test]
    fn a_large_image_is_made_smaller_and_a_small_one_is_not() {
        let sent = ready(drawn(4000, 1000, 255), None, None).expect("ready");
        assert_eq!(sent.picture.size, (1000, 250));
        assert_eq!(sent.picture.original, (4000, 1000));
        // Few points, though it is long; and many, none of its sides long.
        for (width, height) in [(1600, 200), (1000, 1000)] {
            let sent = ready(drawn(width, height, 255), None, None).expect("ready");
            assert_eq!(sent.picture.size, (width, height));
        }
    }

    #[test]
    fn an_image_keeps_its_name_and_takes_the_type_it_is_sent_as() {
        let sent = ready(drawn(20, 10, 255), Some("red lamp.webp".into()), None).expect("ready");
        assert_eq!(sent.name, "red lamp.webp");
        assert_eq!(sent.picture.name, "red lamp.jpg");
        assert_eq!(sent.picture.mime, "image/jpeg");
        assert!(sent.picture.bytes.starts_with(&[0xff, 0xd8]));
        // What can be seen through stays so.
        let sent = ready(drawn(20, 10, 90), None, None).expect("ready");
        assert_eq!(sent.picture.name, "Image.png");
        assert_eq!(sent.picture.mime, "image/png");
        let read = image::load_from_memory(&sent.picture.bytes).expect("a PNG");
        assert_eq!(read.to_rgba8().get_pixel(3, 3).0[3], 90);
    }

    #[test]
    fn a_photo_is_sent_the_right_way_up_without_what_it_says_beside() {
        // A JPEG whose EXIF says it is to be turned a quarter, and by whom
        // it was taken.
        let jpeg = file(
            &DynamicImage::ImageRgb8(drawn(40, 20, 255).to_rgb8()),
            image::ImageFormat::Jpeg,
        );
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x02".to_vec();
        exif.extend_from_slice(b"\x01\x12\0\x03\0\0\0\x01\0\x06\0\0");
        exif.extend_from_slice(b"\x01\x3b\0\x02\0\0\0\x07\0\0\0\x26\0\0\0\0Someone\0");
        let mut photo = jpeg[..2].to_vec();
        photo.extend_from_slice(&[0xff, 0xe1]);
        photo.extend_from_slice(&(exif.len() as u16 + 2).to_be_bytes());
        photo.extend_from_slice(&exif);
        photo.extend_from_slice(&jpeg[2..]);
        let sent = ready(decoded(&photo).expect("a photo"), None, None).expect("ready");
        assert_eq!(sent.picture.size, (20, 40));
        let says = |what: &[u8]| {
            let bytes = &sent.picture.bytes;
            bytes.windows(what.len()).any(|here| here == what)
        };
        assert!(!says(b"Exif") && !says(b"Someone"));
    }

    #[test]
    fn what_is_no_image_is_not_read() {
        assert!(decoded(b"not an image").is_none());
        assert!(decoded(&[]).is_none());
        let png = file(&drawn(30, 30, 255), image::ImageFormat::Png);
        assert!(decoded(&png[..60]).is_none());
        assert!(decoded(&png).is_some());
    }

    #[test]
    fn an_address_goes_with_the_image_only_when_it_is_public() {
        let address = |url: &str| {
            ready(drawn(4, 4, 255), None, Some(url.into()))
                .expect("ready")
                .address
        };
        assert!(address("https://a.com/b.png").is_some());
        assert!(address("http://localhost:3000/b.png").is_none());
        assert!(address("data:image/png;base64,AA").is_none());
    }

    // The clipboard itself is never touched by a test: what would be on it
    // is made here.
    #[test]
    fn a_picture_or_the_file_of_one_is_taken_from_what_is_pasted() {
        let png = file(&drawn(8, 8, 255), image::ImageFormat::Png);
        let picture = || ClipboardEntry::Image(Image::from_bytes(ImageFormat::Png, png.clone()));
        let text = || ClipboardEntry::String(ClipboardString::new("words".into()));
        let paths = |paths: &[&str]| {
            ClipboardEntry::ExternalPaths(ExternalPaths(paths.iter().map(PathBuf::from).collect()))
        };
        let on = |entries: Vec<ClipboardEntry>| ClipboardItem { entries };
        let Some(Given::Content { bytes, .. }) = pasted(&on(vec![picture()])) else {
            panic!("a picture");
        };
        assert!(decoded(&bytes).is_some());
        // Words copied with a picture of them are words.
        assert!(pasted(&on(vec![text(), picture()])).is_none());
        assert!(pasted(&on(vec![text()])).is_none());
        // A file comes with its name as text, and may come with its icon.
        assert!(
            pasted(&on(vec![
                text(),
                paths(&["/a/notes.txt", "/a/b.JPG"]),
                picture()
            ])) == Some(Given::File("/a/b.JPG".into()))
        );
        assert!(pasted(&on(vec![paths(&["/a/notes.txt"])])).is_none());
    }

    #[test]
    fn the_image_of_a_piece_of_a_page_is_found() {
        for (html, address) in [
            (
                "<meta charset='utf-8'><img src=\"https://a.com/b.png?c=1&amp;d=2\" alt=\"x\">",
                Some("https://a.com/b.png?c=1&d=2"),
            ),
            (
                "<a href=\"https://a.com\"><IMG data-src=\"https://no.com/\" SRC='https://a.com/é.png'></a>",
                Some("https://a.com/é.png"),
            ),
            (
                "<img src=data:image/png;base64,AA>",
                Some("data:image/png;base64,AA"),
            ),
            ("<img src=\"b.png\"><p>", None),
            ("<img alt=\"unfinished", None),
            ("<p>words</p>", None),
        ] {
            assert_eq!(in_html(html).as_deref(), address, "{html}");
        }
    }

    #[test]
    fn an_address_may_say_the_name_of_its_image() {
        assert_eq!(
            name_in("https://a.com/red%20lamp.png?size=2").as_deref(),
            Some("red lamp.png")
        );
        assert_eq!(name_in("https://a.com/images/1234"), None);
        assert_eq!(name_in("data:image/png;base64,AAAA"), None);
    }

    #[test]
    fn an_address_may_hold_its_image() {
        assert_eq!(
            written_in("data:image/png;base64,AQID").as_deref(),
            Some(&[1, 2, 3][..])
        );
        assert_eq!(
            written_in("data:image/png;base64,AQI%3D").as_deref(),
            Some(&[1, 2][..])
        );
        assert_eq!(written_in("data:text/plain,words"), None);
        assert_eq!(written_in("https://a.com/b.png"), None);
    }
}
