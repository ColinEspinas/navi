//! What a page is asked as its site is installed as an app: its web app
//! manifest and its icons, then the icon drawn at the sizes the system
//! shows a program at.
//!
//! Both are asked of the page itself, by scripts run in its document (see
//! [`crate::page_calls`]): the manifest is fetched as the page fetches
//! anything, with its cookies and under its rules, and the icon is drawn on
//! a canvas of the page, which reads any picture the engine reads (PNG,
//! SVG, ICO, WebP) and draws it at any size. What is drawn comes back as
//! PNG. A page that may fetch or show nothing of the sort gives nothing, and
//! the app gets the icon the browser has of the site, or its initial.
//!
//! The icon is kept in the profile as PNG, and as the system's own kind of
//! file: ICO for Windows, ICNS for macOS, made of the same PNGs.

use browser_core::web_apps::{self, ICON_SIZE, Icon, Manifest};
use serde::Deserialize;
use serde_json::Value;

/// The sizes the icon is drawn at, the largest first: what the system shows
/// of a program at its largest, and in its lists and title bars.
pub const SIZES: [u32; 4] = [ICON_SIZE, 48, 32, 16];

/// The script that has the page tell its manifest, fetched, and its icons.
pub const GATHER: &str = r#"(async () => {
  const links = [...document.querySelectorAll("link[rel][href]")];
  const has = (link, rel) => link.rel.toLowerCase().split(/\s+/).includes(rel);
  const named = links.find((link) => has(link, "manifest"));
  let manifest = null;
  if (named) {
    try {
      const credentials = named.crossOrigin === "use-credentials" ? "include" : "same-origin";
      const answer = await fetch(named.href, { credentials });
      if (answer.ok) manifest = (await answer.text()).slice(0, 262144);
    } catch (_) {}
  }
  const touch = (link) => has(link, "apple-touch-icon") || has(link, "apple-touch-icon-precomposed");
  const icons = links
    .filter((link) => has(link, "icon") || touch(link))
    .map((link) => ({
      url: link.href,
      sizes: link.getAttribute("sizes") || (touch(link) ? "180x180" : ""),
      type: link.type || "",
    }));
  if (!icons.length) icons.push({ url: new URL("/favicon.ico", location.href).href, sizes: "", type: "" });
  return { manifestUrl: named ? named.href : null, manifest, icons, title: document.title, url: location.href };
})()"#;

/// What the page told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathered {
    /// What the manifest says, or what the app of a page without one is.
    pub manifest: Option<Manifest>,
    /// Whether the page named a manifest that was read.
    pub has_manifest: bool,
    /// The icons of the manifest and of the page, the one to draw from
    /// first, then the others to try, the best first.
    pub icons: Vec<Icon>,
    pub title: String,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Told {
    manifest_url: Option<String>,
    manifest: Option<String>,
    icons: Vec<ToldIcon>,
    title: String,
    url: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ToldIcon {
    url: String,
    sizes: String,
    #[serde(rename = "type")]
    kind: String,
}

/// Reads what [`GATHER`] gave, for the page at `page_url`.
pub fn gathered(told: Value, page_url: &str) -> Gathered {
    let told: Told = serde_json::from_value(told).unwrap_or_default();
    let page = if told.url.is_empty() {
        page_url
    } else {
        &told.url
    };
    let read = match (&told.manifest_url, &told.manifest) {
        (Some(at), Some(text)) => Manifest::read(text, at, page),
        _ => None,
    };
    let has_manifest = read.is_some();
    let manifest = read.or_else(|| Manifest::of_page(page));
    let mut icons: Vec<Icon> = manifest
        .as_ref()
        .map(|manifest| manifest.icons.clone())
        .unwrap_or_default();
    icons.extend(told.icons.into_iter().filter_map(|icon| {
        let url = url::Url::parse(&icon.url).ok()?;
        matches!(url.scheme(), "http" | "https" | "data").then(|| Icon {
            url: icon.url,
            size: web_apps::largest_size(&icon.sizes),
            maskable_only: false,
            unusual: !icon.kind.is_empty() && !icon.kind.starts_with("image/"),
        })
    }));
    Gathered {
        manifest,
        has_manifest,
        icons: by_rank(icons),
        title: told.title,
    }
}

/// `icons`, the one [`web_apps::best_icon`] picks first, and so on.
fn by_rank(mut icons: Vec<Icon>) -> Vec<Icon> {
    let mut ranked = Vec::with_capacity(icons.len());
    while let Some(best) = web_apps::best_icon(&icons).cloned() {
        icons.retain(|icon| *icon != best);
        if !ranked.contains(&best) {
            ranked.push(best);
        }
    }
    ranked
}

/// The script that has the page draw the first of `sources` it can read at
/// each of [`SIZES`], or, reading none, the initial of `name` on a tile.
///
/// A picture as large as the size or larger is drawn smooth, halved step
/// by step to keep its detail; one much smaller is made larger by whole
/// times its size, pixel by pixel, so that it stays sharp and does not
/// blur, in the middle of what is left around it.
pub fn draw(sources: &[String], name: &str) -> String {
    let sources = serde_json::to_string(sources).unwrap_or_else(|_| "[]".into());
    let sizes = serde_json::to_string(&SIZES).unwrap_or_else(|_| "[]".into());
    let initial = name
        .chars()
        .find(|character| character.is_alphanumeric())
        .map(|character| character.to_uppercase().collect::<String>())
        .unwrap_or_default();
    let initial = serde_json::to_string(&initial).unwrap_or_else(|_| "\"\"".into());
    format!(
        r##"(async (sources, sizes, initial) => {{
  const load = (src) => new Promise((resolve, reject) => {{
    const picture = new Image();
    picture.crossOrigin = "anonymous";
    picture.onload = () => resolve(picture);
    picture.onerror = () => reject(new Error("unreadable"));
    picture.src = src;
  }});
  const read = async (src) => {{
    try {{ return await load(src); }} catch (_) {{}}
    const answer = await fetch(src, {{ credentials: "same-origin" }});
    if (!answer.ok) throw new Error("not fetched");
    return await load(URL.createObjectURL(await answer.blob()));
  }};
  const png = (canvas) => canvas.toDataURL("image/png").split(",")[1];
  const canvasOf = (size) => {{
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = size;
    return canvas;
  }};
  const drawn = (picture, size) => {{
    const width = picture.naturalWidth, height = picture.naturalHeight;
    const scalable = !width || !height;
    const side = scalable ? size : Math.max(width, height);
    let source = picture, sourceSide = side;
    // Halved step by step down to twice the size, at most.
    while (!scalable && sourceSide >= size * 4) {{
      const half = canvasOf(Math.round(sourceSide / 2));
      const context = half.getContext("2d");
      context.imageSmoothingQuality = "high";
      const scale = half.width / sourceSide;
      const w = (source === picture ? width : sourceSide) * scale;
      const h = (source === picture ? height : sourceSide) * scale;
      context.drawImage(source, (half.width - w) / 2, (half.height - h) / 2, w, h);
      source = half; sourceSide = half.width;
    }}
    const canvas = canvasOf(size);
    const context = canvas.getContext("2d");
    const sharp = !scalable && sourceSide * 2 <= size;
    const times = sharp ? Math.floor(size / sourceSide) : 0;
    const scale = sharp ? times : size / sourceSide;
    context.imageSmoothingEnabled = !sharp;
    context.imageSmoothingQuality = "high";
    const w = (source === picture && !scalable ? width : sourceSide) * scale;
    const h = (source === picture && !scalable ? height : sourceSide) * scale;
    context.drawImage(source, Math.round((size - w) / 2), Math.round((size - h) / 2), w, h);
    return png(canvas);
  }};
  for (const src of sources) {{
    try {{
      const picture = await read(src);
      const pngs = {{}};
      for (const size of sizes) pngs[size] = drawn(picture, size);
      return {{ source: src, pngs }};
    }} catch (_) {{}}
  }}
  if (!initial) return null;
  const pngs = {{}};
  for (const size of sizes) {{
    const canvas = canvasOf(size);
    const context = canvas.getContext("2d");
    context.fillStyle = "#5b5bd6";
    context.beginPath();
    context.roundRect(0, 0, size, size, size * 0.22);
    context.fill();
    context.fillStyle = "#ffffff";
    context.font = `600 ${{Math.round(size * 0.56)}}px system-ui, sans-serif`;
    context.textAlign = "center";
    context.textBaseline = "middle";
    context.fillText(initial, size / 2, size * 0.54);
    pngs[size] = png(canvas);
  }}
  return {{ source: null, pngs }};
}})({sources}, {sizes}, {initial})"##
    )
}

/// The icon drawn: a PNG at each of [`SIZES`], the largest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drawn {
    pub pngs: Vec<(u32, Vec<u8>)>,
}

impl Drawn {
    /// The PNG at the largest size.
    pub fn largest(&self) -> Option<&[u8]> {
        self.pngs.first().map(|(_, png)| png.as_slice())
    }

    /// An icon of one PNG, as the browser has a site's: shown at its own
    /// size wherever it is.
    pub fn of_png(png: Vec<u8>) -> Option<Self> {
        let size = png_size(&png)?;
        Some(Self {
            pngs: vec![(size.0.max(size.1), png)],
        })
    }
}

/// Reads what the script of [`draw`] gave.
pub fn drawn(told: &Value) -> Option<Drawn> {
    let pngs = told.get("pngs")?;
    let pngs: Vec<(u32, Vec<u8>)> = SIZES
        .iter()
        .filter_map(|size| {
            let png = base64_decode(pngs.get(size.to_string())?.as_str()?)?;
            png_size(&png).map(|_| (*size, png))
        })
        .collect();
    (!pngs.is_empty()).then_some(Drawn { pngs })
}

/// The width and height a PNG says it has.
pub fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if png.len() < 24 || &png[..8] != SIGNATURE || &png[12..16] != b"IHDR" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([png[at], png[at + 1], png[at + 2], png[at + 3]]);
    Some((number(16), number(20)))
}

/// The icon as an ICO file, of PNGs: what Windows has shown since Vista.
pub fn ico(drawn: &Drawn) -> Vec<u8> {
    // The smallest first, as Windows lists them.
    let mut pngs: Vec<&(u32, Vec<u8>)> = drawn.pngs.iter().collect();
    pngs.sort_by_key(|(size, _)| *size);
    let count = pngs.len() as u16;
    let mut file = Vec::new();
    file.extend_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * u32::from(count);
    for (size, png) in &pngs {
        // 256 is written 0: a byte holds no more.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        file.extend_from_slice(&[side, side, 0, 0]);
        file.extend_from_slice(&1u16.to_le_bytes());
        file.extend_from_slice(&32u16.to_le_bytes());
        file.extend_from_slice(&(png.len() as u32).to_le_bytes());
        file.extend_from_slice(&offset.to_le_bytes());
        offset += png.len() as u32;
    }
    for (_, png) in &pngs {
        file.extend_from_slice(png);
    }
    file
}

/// The icon as an ICNS file, of PNGs, as macOS reads it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn icns(drawn: &Drawn) -> Vec<u8> {
    let mut entries = Vec::new();
    for (size, png) in &drawn.pngs {
        let kind: &[u8; 4] = match size {
            256 => b"ic08",
            32 => b"icp5",
            16 => b"icp4",
            _ => continue,
        };
        entries.extend_from_slice(kind);
        entries.extend_from_slice(&(png.len() as u32 + 8).to_be_bytes());
        entries.extend_from_slice(png);
    }
    let mut file = Vec::with_capacity(entries.len() + 8);
    file.extend_from_slice(b"icns");
    file.extend_from_slice(&(entries.len() as u32 + 8).to_be_bytes());
    file.extend_from_slice(&entries);
    file
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `bytes` in base 64, as a `data:` address holds them.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            if at <= chunk.len() {
                text.push(ALPHABET[((group >> (18 - 6 * at)) & 63) as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

/// What `text`, in base 64, holds: `None` when it is not base 64.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let digits: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .take_while(|byte| *byte != b'=')
        .map(|byte| {
            ALPHABET
                .iter()
                .position(|digit| *digit == byte)
                .map(|at| at as u8)
        })
        .collect::<Option<_>>()?;
    if digits.len() % 4 == 1 {
        return None;
    }
    let mut bytes = Vec::with_capacity(digits.len() * 3 / 4);
    for chunk in digits.chunks(4) {
        let group = chunk.iter().enumerate().fold(0u32, |group, (at, digit)| {
            group | (u32::from(*digit) << (18 - 6 * at))
        });
        for at in 0..chunk.len() - 1 {
            bytes.push((group >> (16 - 8 * at)) as u8);
        }
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A PNG's first bytes, saying it is `side` pixels square.
    fn png(side: u32) -> Vec<u8> {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&side.to_be_bytes());
        png.extend_from_slice(&side.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        png
    }

    #[test]
    fn the_manifest_and_the_page_s_icons_are_read_and_ranked() {
        let told = json!({
            "manifestUrl": "https://notes.example/manifest.json",
            "manifest": r#"{ "name": "Notes", "start_url": "/", "icons": [
                { "src": "/icon-192.png", "sizes": "192x192" },
                { "src": "/icon-512.png", "sizes": "512x512" }
            ] }"#,
            "icons": [
                { "url": "https://notes.example/favicon.ico", "sizes": "", "type": "image/x-icon" },
                { "url": "https://notes.example/touch.png", "sizes": "180x180", "type": "" },
                { "url": "javascript:alert(1)", "sizes": "", "type": "" }
            ],
            "title": "My notes",
            "url": "https://notes.example/today"
        });
        let gathered = gathered(told, "https://notes.example/today");
        assert!(gathered.has_manifest);
        let manifest = gathered.manifest.expect("a manifest");
        assert_eq!(manifest.name.as_deref(), Some("Notes"));
        assert_eq!(manifest.start_url, "https://notes.example/");
        let urls: Vec<&str> = gathered
            .icons
            .iter()
            .map(|icon| icon.url.as_str())
            .collect();
        assert_eq!(
            urls,
            [
                "https://notes.example/icon-512.png",
                "https://notes.example/icon-192.png",
                "https://notes.example/touch.png",
                "https://notes.example/favicon.ico",
            ]
        );
        assert_eq!(gathered.title, "My notes");
    }

    #[test]
    fn a_page_without_a_manifest_is_its_own_app() {
        let told = json!({ "manifestUrl": null, "manifest": null, "icons": [], "title": "A" });
        let gathered = gathered(told, "https://a.example/b/c");
        assert!(!gathered.has_manifest);
        let manifest = gathered.manifest.expect("the page's own");
        assert_eq!(manifest.start_url, "https://a.example/b/c");
        assert_eq!(manifest.scope, "https://a.example/");
        // What the page told is not even an object: the page alone.
        assert!(
            super::gathered(Value::Null, "https://a.example/")
                .manifest
                .is_some()
        );
    }

    #[test]
    fn what_is_drawn_comes_back_at_each_size() {
        let pngs: serde_json::Map<String, Value> = SIZES
            .iter()
            .map(|size| (size.to_string(), json!(base64_encode(&png(*size)))))
            .collect();
        let drawn = drawn(&json!({ "source": "x", "pngs": pngs })).expect("drawn");
        assert_eq!(
            drawn.pngs.iter().map(|(size, _)| *size).collect::<Vec<_>>(),
            SIZES
        );
        assert_eq!(png_size(drawn.largest().expect("a png")), Some((256, 256)));
        assert_eq!(super::drawn(&json!(null)), None);
        assert_eq!(
            super::drawn(&json!({ "pngs": { "256": "not base64!" } })),
            None
        );
    }

    #[test]
    fn an_ico_holds_its_pngs_the_smallest_first() {
        let drawn = Drawn {
            pngs: vec![(256, png(256)), (16, png(16))],
        };
        let ico = ico(&drawn);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        // The first entry: 16 pixels, its PNG right after the directory.
        assert_eq!(ico[6], 16);
        let offset = u32::from_le_bytes([ico[18], ico[19], ico[20], ico[21]]) as usize;
        assert_eq!(offset, 6 + 2 * 16);
        assert_eq!(png_size(&ico[offset..]), Some((16, 16)));
        // The second: 256, written 0.
        assert_eq!(ico[22], 0);
        let offset = u32::from_le_bytes([ico[34], ico[35], ico[36], ico[37]]) as usize;
        assert_eq!(png_size(&ico[offset..]), Some((256, 256)));
        assert_eq!(ico.len(), offset + png(256).len());
    }

    #[test]
    fn an_icns_names_its_length_and_its_pngs() {
        let drawn = Drawn {
            pngs: vec![(256, png(256)), (48, png(48)), (16, png(16))],
        };
        let icns = icns(&drawn);
        assert_eq!(&icns[..4], b"icns");
        let length = u32::from_be_bytes([icns[4], icns[5], icns[6], icns[7]]) as usize;
        assert_eq!(length, icns.len());
        assert_eq!(&icns[8..12], b"ic08");
        // 48 has no kind of its own: left out.
        assert_eq!(icns.len(), 8 + 2 * 8 + png(256).len() + png(16).len());
    }

    #[test]
    fn base_64_goes_there_and_back() {
        for bytes in [
            &b""[..],
            b"f",
            b"fo",
            b"foo",
            b"foob",
            b"fooba",
            b"foobar",
            &[0, 255, 128],
        ] {
            let text = base64_encode(bytes);
            assert_eq!(base64_decode(&text).as_deref(), Some(bytes), "{text}");
        }
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_decode("Zm9v\nYmFy"), Some(b"foobar".to_vec()));
        assert_eq!(base64_decode("Zm9v*"), None);
    }

    #[test]
    fn the_drawing_script_names_its_sources_and_the_initial() {
        let script = draw(&["https://a.example/i.png".into()], "  élan app");
        assert!(script.contains(r#"["https://a.example/i.png"]"#));
        assert!(script.contains("[256,48,32,16]"));
        assert!(script.contains(r#", "É")"#));
    }
}
