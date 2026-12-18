//! Renders the app's icon files from their sources in
//! `crates/app/assets/icon`: `navi.ico` for Windows, `navi.icns` for macOS,
//! and `navi.png`, the large picture, for the rest. The files written are
//! kept in the repository: the browser's build only reads them.
//!
//! Run from the repository's root, when a source changes:
//! `cargo run --manifest-path tools/icons/Cargo.toml`.

use resvg::{tiny_skia, usvg};
use std::{fs, path::Path};

const FOLDER: &str = "crates/app/assets/icon";

/// Up to this size, the source without the grain is drawn.
const SMALL_UP_TO: u32 = 40;

fn main() {
    let folder = Path::new(FOLDER);
    let large = tree(&folder.join("navi.svg"));
    let small = tree(&folder.join("navi-small.svg"));
    let macos = tree(&folder.join("navi-macos.svg"));
    let windows = |size: u32| {
        let tree = if size <= SMALL_UP_TO { &small } else { &large };
        png(tree, size)
    };

    // What Windows asks for, at 100 to 300 % of the display's scale.
    let sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let images: Vec<(u32, Vec<u8>)> = sizes.iter().map(|&size| (size, windows(size))).collect();
    write(&folder.join("navi.ico"), &ico(&images));

    // Each kind macOS reads, and the size of its picture.
    let kinds = [
        (*b"icp4", 16),
        (*b"icp5", 32),
        (*b"icp6", 64),
        (*b"ic07", 128),
        (*b"ic08", 256),
        (*b"ic09", 512),
        (*b"ic10", 1024),
        (*b"ic11", 32),
        (*b"ic12", 64),
        (*b"ic13", 256),
        (*b"ic14", 512),
    ];
    let entries: Vec<([u8; 4], Vec<u8>)> = kinds
        .iter()
        .map(|&(kind, size)| (kind, png(&macos, size)))
        .collect();
    write(&folder.join("navi.icns"), &icns(&entries));

    write(&folder.join("navi.png"), &png(&large, 512));
}

fn tree(path: &Path) -> usvg::Tree {
    let data = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    usvg::Tree::from_data(&data, &usvg::Options::default())
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// The source drawn at `size` pixels a side, as a PNG.
fn png(tree: &usvg::Tree, size: u32) -> Vec<u8> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).expect("a size above zero");
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().expect("a picture encoded")
}

/// An ICO file of PNG pictures, as Windows reads since Vista.
fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = u16::try_from(images.len()).expect("few pictures");
    let mut file = Vec::new();
    file.extend_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes()); // An icon, not a cursor.
    file.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, data) in images {
        // 256 is written as 0.
        let side = if *size >= 256 { 0 } else { *size as u8 };
        file.extend_from_slice(&[side, side, 0, 0]);
        file.extend_from_slice(&1u16.to_le_bytes()); // Planes.
        file.extend_from_slice(&32u16.to_le_bytes()); // Bits a pixel.
        file.extend_from_slice(&(data.len() as u32).to_le_bytes());
        file.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += data.len();
    }
    for (_, data) in images {
        file.extend_from_slice(data);
    }
    file
}

/// An ICNS file: its kind and length, then each picture with its kind and
/// length, big-endian.
fn icns(entries: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let length = 8 + entries
        .iter()
        .map(|(_, data)| 8 + data.len())
        .sum::<usize>();
    let mut file = Vec::with_capacity(length);
    file.extend_from_slice(b"icns");
    file.extend_from_slice(&(length as u32).to_be_bytes());
    for (kind, data) in entries {
        file.extend_from_slice(kind);
        file.extend_from_slice(&((8 + data.len()) as u32).to_be_bytes());
        file.extend_from_slice(data);
    }
    file
}

fn write(path: &Path, data: &[u8]) {
    fs::write(path, data).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    println!("{}: {} bytes", path.display(), data.len());
}
