//! The "What's new" page, `about:whats-new`: what changed in each version,
//! the newest first and whole, the older ones folded under it. A release's
//! features each have a card, their picture over what they do; its smaller
//! changes are lines in one card after them.
//!
//! What it says is not code: it is `assets/whats-new/releases.json`, read
//! by [`browser_core::whats_new`], with the pictures beside it, which the
//! build puts in the program (see `build.rs`). Writing a release's notes
//! is editing that file; the tests below refuse one that names a picture
//! that is not there, or has no notes for the version being built.

use crate::built_in_page;
use browser_core::whats_new::{Feature, Release, ReleaseNotes};
use fndn::{
    ActiveTheme as _, Card, CardBody, Collapsible, EmptyState, EmptyStateSize, IconName,
    PageHeader, tokens,
};
use gpui::{
    AnyElement, App, FontWeight, Image, ImageFormat, IntoElement, ObjectFit, ParentElement as _,
    RenderOnce, SharedString, Styled as _, StyledImage as _, Window, div, img,
    prelude::FluentBuilder as _, px,
};
use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, OnceLock},
};

include!(concat!(env!("OUT_DIR"), "/whats_new_images.rs"));

/// The notes, as they are written.
const NOTES: &str = include_str!("../assets/whats-new/releases.json");

/// How round a picture's corners are: it sits inside a card's row, inset
/// from the card's edge, as a control does.
const PICTURE_RADIUS: f32 = tokens::RADIUS_CONTROL;

/// The notes, read once. `None` when the file cannot be read, which the
/// tests keep from being released.
fn notes() -> Option<&'static ReleaseNotes> {
    static READ: OnceLock<Option<ReleaseNotes>> = OnceLock::new();
    READ.get_or_init(|| {
        ReleaseNotes::read(NOTES)
            .inspect_err(|error| log::error!("the notes of the releases are not read: {error}"))
            .ok()
    })
    .as_ref()
}

/// A picture of the notes, ready to draw.
struct Picture {
    image: Arc<Image>,
    /// Its width over its height.
    ratio: f32,
}

/// The picture named `name` in the notes, if the build has one by that name.
fn picture(name: &str) -> Option<&'static Picture> {
    static PICTURES: OnceLock<HashMap<&'static str, Picture>> = OnceLock::new();
    PICTURES
        .get_or_init(|| {
            IMAGES
                .iter()
                .filter_map(|(name, bytes)| Some((*name, read_picture(name, bytes)?)))
                .collect()
        })
        .get(name)
}

/// The picture of `bytes`, in the format its name says, with its shape.
fn read_picture(name: &str, bytes: &[u8]) -> Option<Picture> {
    let format = match Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => ImageFormat::Png,
        Some("jpg" | "jpeg") => ImageFormat::Jpeg,
        _ => return None,
    };
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .inspect_err(|error| log::warn!("the picture {name} of the notes is not read: {error}"))
        .ok()?;
    Some(Picture {
        image: Arc::new(Image::from_bytes(format, bytes.to_vec())),
        ratio: width as f32 / height.max(1) as f32,
    })
}

#[derive(IntoElement, Default)]
pub struct WhatsNewPage;

impl WhatsNewPage {
    pub fn new() -> Self {
        Self
    }
}

impl RenderOnce for WhatsNewPage {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let header = PageHeader::new("What's new").description(format!(
            "You're on version {}.",
            updater::Version::current()
        ));
        let mut children = vec![header.into_any_element()];
        let releases = notes().map(ReleaseNotes::releases).unwrap_or_default();
        match releases.split_first() {
            None => children.push(
                Card::new()
                    .child(
                        CardBody::new().child(
                            EmptyState::new("No notes yet")
                                .icon(IconName::Star)
                                .size(EmptyStateSize::Block),
                        ),
                    )
                    .into_any_element(),
            ),
            Some((newest, older)) => {
                children.extend(newest_cards(newest, cx));
                if !older.is_empty() {
                    children.push(older_card(older, cx));
                }
            }
        }
        built_in_page::column(window, cx, "whats-new-page", children)
    }
}

/// The newest release, whole: its version and day, a card for each
/// feature, then one with the smaller changes.
fn newest_cards(release: &Release, cx: &App) -> Vec<AnyElement> {
    let colors = cx.theme().colors();
    let heading = div()
        .flex()
        .items_baseline()
        .justify_between()
        .px(px(tokens::SPACE_1))
        .child(
            div()
                .text_color(colors.ink)
                .font_weight(FontWeight::MEDIUM)
                .child(format!("Version {}", release.version)),
        )
        .child(
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2)
                .child(release.date_said()),
        );
    let mut cards = vec![heading.into_any_element()];
    cards.extend(release.features.iter().map(|feature| {
        Card::new()
            .child(CardBody::new().child(feature_view(feature, cx)))
            .into_any_element()
    }));
    if !release.changes.is_empty() {
        let title = if release.features.is_empty() {
            "Changes"
        } else {
            "Also new"
        };
        cards.push(
            Card::new()
                .title(title)
                .child(CardBody::new().child(changes_view(&release.changes, cx)))
                .into_any_element(),
        );
    }
    cards
}

/// The releases before it, each folded under its version.
fn older_card(releases: &[Release], cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let last = releases.len() - 1;
    Card::new()
        .title("Earlier versions")
        .children(releases.iter().enumerate().map(|(place, release)| {
            div()
                .when(place < last, |row| {
                    row.border_b_1().border_color(colors.line_soft)
                })
                .child(
                    Collapsible::new(
                        SharedString::from(format!("whats-new-{}", release.version)),
                        format!("Version {}", release.version),
                    )
                    .meta(release.date_said())
                    .inset(tokens::SPACE_3)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(tokens::SPACE_6))
                            .children(
                                release
                                    .features
                                    .iter()
                                    .map(|feature| feature_view(feature, cx)),
                            )
                            .when(!release.changes.is_empty(), |list| {
                                list.child(changes_view(&release.changes, cx))
                            }),
                    ),
                )
        }))
        .into_any_element()
}

/// A feature: its picture, then its title and what it does.
fn feature_view(feature: &Feature, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    // A picture named that the build does not have is left out: the tests
    // keep it from happening.
    let shown = feature.image().and_then(picture);
    div()
        .flex()
        .flex_col()
        .when_some(shown, |column, shown| {
            column.child(
                // GPUI clips to rectangles: the picture rounds its own
                // corners, over a fill of the same shape while it loads.
                div()
                    .mb(px(tokens::SPACE_4))
                    .w_full()
                    .aspect_ratio(shown.ratio)
                    .rounded(px(PICTURE_RADIUS))
                    .bg(colors.inset)
                    .child(
                        img(shown.image.clone())
                            .size_full()
                            .rounded(px(PICTURE_RADIUS))
                            .object_fit(ObjectFit::Contain),
                    ),
            )
        })
        .child(
            div()
                .text_size(px(tokens::TEXT_LG))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(feature.title.clone()),
        )
        .child(
            div()
                .mt(px(tokens::SPACE_1))
                .text_color(colors.ink_2)
                .line_height(px(22.))
                .child(feature.text.clone()),
        )
        .into_any_element()
}

/// The smaller changes, a line each, a dot before it.
fn changes_view(changes: &[String], cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    div()
        .flex()
        .flex_col()
        .gap(px(tokens::SPACE_2))
        .children(changes.iter().map(|change| {
            div()
                .flex()
                .gap(px(tokens::SPACE_2))
                .text_color(colors.ink_2)
                .child(div().flex_none().text_color(colors.ink_3).child("•"))
                .child(div().flex_1().child(change.clone()))
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture's most: the pictures are in every download of the
    /// browser.
    const PICTURE_MOST: usize = 1024 * 1024;

    #[test]
    fn the_notes_are_well_written() {
        if let Err(error) = ReleaseNotes::read(NOTES) {
            panic!("assets/whats-new/releases.json: {error}");
        }
    }

    #[test]
    fn the_notes_tell_of_the_version_being_built() {
        let notes = ReleaseNotes::read(NOTES).expect("the notes are read");
        let newest = &notes.releases()[0].version;
        assert_eq!(
            newest.to_string(),
            env!("CARGO_PKG_VERSION"),
            "write the notes of {} in assets/whats-new/releases.json",
            env!("CARGO_PKG_VERSION"),
        );
    }

    #[test]
    fn every_picture_named_is_there_and_every_one_there_is_named() {
        let notes = ReleaseNotes::read(NOTES).expect("the notes are read");
        let named: Vec<&str> = notes.images().collect();
        for name in &named {
            assert!(
                IMAGES.iter().any(|(there, _)| there == name),
                "{name} is named in the notes and not in assets/whats-new (a PNG or a JPEG)"
            );
            assert!(picture(name).is_some(), "{name} is not a picture");
        }
        for (there, bytes) in IMAGES {
            assert!(
                named.contains(there),
                "assets/whats-new/{there} is named by no note: it would only weigh"
            );
            assert!(
                bytes.len() <= PICTURE_MOST,
                "assets/whats-new/{there} is over 1 MB"
            );
        }
    }

    #[test]
    fn a_picture_is_read_with_its_shape_from_its_name() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("a PNG is written");
        let png = png.into_inner();
        let read = read_picture("Split.PNG", &png).expect("a PNG is read");
        assert_eq!(read.ratio, 2.);
        assert_eq!(read.image.format, ImageFormat::Png);
        assert!(read_picture("split.gif", &png).is_none());
        assert!(read_picture("split.png", b"not a picture").is_none());
    }
}
