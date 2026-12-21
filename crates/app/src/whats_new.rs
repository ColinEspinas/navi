//! The "What's new" page, `about:whats-new`: what changed in each version,
//! the newest first and whole, the older ones folded under it. A release's
//! features each have a card, their picture over what they do or beside it,
//! in rows of one, two or three (see [`Layout`]); its smaller changes are
//! lines in one card after them.
//!
//! A picture is a part of the window and nothing else. The page draws what
//! is around it, a [`Ground`], round corners and a shadow, from fndn's
//! tokens: they follow the mode, and weigh nothing in the program. A
//! picture may move: see [`clip`](crate::clip).
//!
//! What it says is not code: it is `assets/whats-new/releases.json`, read
//! by [`browser_core::whats_new`], with the pictures beside it, which the
//! build puts in the program (see `build.rs`). Writing a release's notes
//! is editing that file; the tests below refuse one that names a picture
//! that is not there, or has no notes for the version being built. The
//! notes being written for the next release, a draft, show in debug builds.

use crate::{built_in_page, clip};
use browser_core::whats_new::{Feature, Ground, Layout, Release, ReleaseNotes};
use fndn::{
    ActiveTheme as _, Card, CardBody, Collapsible, Elevated as _, EmptyState, EmptyStateSize,
    IconName, PageHeader, Tag, TagTone, elevation, motion::mix, tokens,
};
use gpui::{
    AnyElement, App, Background, Corners, FontWeight, Image, ImageFormat, IntoElement, ObjectFit,
    ParentElement as _, Pixels, RenderOnce, Rgba, SharedString, Styled as _, StyledImage as _,
    Window, div, img, linear_color_stop, linear_gradient, prelude::FluentBuilder as _, px,
    relative, solid_background,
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

/// How round the corners of a picture set on a ground are: it is a part of
/// a window, as round as a card.
const SET_RADIUS: f32 = tokens::RADIUS_CARD;

/// How much of a hue a ground lays on the page's colour, in light and in
/// dark. scripts/whats-new/media.py draws the same grounds, for pictures
/// shown elsewhere: change both.
const GROUND_TINT: (f32, f32) = (0.42, 0.38);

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
    shows: Shows,
    /// Its width over its height.
    ratio: f32,
}

enum Shows {
    Still(Arc<Image>),
    /// An animated WebP, read as it plays.
    Clip(&'static [u8]),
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
fn read_picture(name: &str, bytes: &'static [u8]) -> Option<Picture> {
    let format = match Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("png") => ImageFormat::Png,
        Some("jpg" | "jpeg") => ImageFormat::Jpeg,
        Some("webp") => ImageFormat::Webp,
        _ => return None,
    };
    let (width, height) = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?
        .into_dimensions()
        .inspect_err(|error| log::warn!("the picture {name} of the notes is not read: {error}"))
        .ok()?;
    Some(Picture {
        shows: match format {
            ImageFormat::Webp if clip::is_clip(bytes) => Shows::Clip(bytes),
            _ => Shows::Still(Arc::new(Image::from_bytes(format, bytes.to_vec()))),
        },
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
        let releases = notes().map(shown_releases).unwrap_or_default();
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
                children.extend(newest_cards(newest, window, cx));
                if !older.is_empty() {
                    children.push(older_card(older, window, cx));
                }
            }
        }
        built_in_page::wide_column(window, cx, "whats-new-page", children)
    }
}

/// The releases the page tells of: those that are out, and in a debug
/// build the one being written.
fn shown_releases(notes: &ReleaseNotes) -> &[Release] {
    if cfg!(debug_assertions) {
        notes.with_draft()
    } else {
        notes.releases()
    }
}

/// The newest release, whole: its version and day, what it is about, a
/// card for each feature in rows (see [`feature_rows`]), then one with the
/// smaller changes.
fn newest_cards(release: &Release, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
    let mut cards = vec![heading(release, cx)];
    cards.extend(feature_views(release, Set::Cards, window, cx));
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

/// The version and the day of a release over what it is about, or alone
/// for one that says no more.
fn heading(release: &Release, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let told = !release.headline.is_empty();
    let version = div()
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_2))
        .map(|version| match told {
            true => version
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.ink_2),
            false => version
                .text_color(colors.ink)
                .font_weight(FontWeight::MEDIUM),
        })
        .child(format!("Version {}", release.version))
        .when(release.draft, |version| {
            version.child(Tag::new("Draft").tone(TagTone::Orange))
        });
    let day = match release.date.is_empty() {
        true => "Not released yet".to_string(),
        false => release.date_said(),
    };
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_baseline()
                .justify_between()
                .child(version)
                .child(
                    div()
                        .text_size(px(tokens::TEXT_SM))
                        .text_color(colors.ink_2)
                        .child(day),
                ),
        )
        .when(told, |heading| {
            heading.child(
                div()
                    .mt(px(tokens::SPACE_2))
                    .text_size(px(tokens::TEXT_XL))
                    .line_height(px(28.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.ink)
                    .child(release.headline.clone()),
            )
        })
        .when(!release.text.is_empty(), |heading| {
            heading.child(
                div()
                    .mt(px(tokens::SPACE_1))
                    .max_w(px(640.))
                    .line_height(px(22.))
                    .text_color(colors.ink_2)
                    .child(release.text.clone()),
            )
        })
        .into_any_element()
}

/// How narrow a feature's card gets before its row breaks in two.
const MIN_CELL_WIDTH: f32 = 300.;

/// The features in rows: the hero first, then the others in their order, a
/// wide one or one beside its picture alone, across the page, those of half
/// a row two by two, and the small ones three by three after them all. One
/// left without a partner is alone in its row.
fn feature_rows(features: &[Feature]) -> Vec<Vec<&Feature>> {
    let of = |layout: Layout| {
        features
            .iter()
            .filter(move |feature| feature.laid_out() == layout)
    };
    let mut rows: Vec<Vec<&Feature>> = of(Layout::Hero).map(|hero| vec![hero]).collect();
    let mut waiting: Option<&Feature> = None;
    for feature in features {
        match feature.laid_out() {
            Layout::Hero | Layout::Small => {}
            Layout::Wide | Layout::Beside => {
                rows.extend(waiting.take().map(|alone| vec![alone]));
                rows.push(vec![feature]);
            }
            Layout::Half => match waiting.take() {
                Some(first) => rows.push(vec![first, feature]),
                None => waiting = Some(feature),
            },
        }
    }
    rows.extend(waiting.map(|alone| vec![alone]));
    let small: Vec<&Feature> = of(Layout::Small).collect();
    // Four is two and two, not three and one.
    let small_row = if small.len() == 4 { 2 } else { 3 };
    rows.extend(small.chunks(small_row).map(<[&Feature]>::to_vec));
    rows
}

/// What the features of a release are set in.
#[derive(Clone, Copy, PartialEq)]
enum Set {
    /// A card each, on the page.
    Cards,
    /// Nothing: they are in a card already.
    Bare,
}

/// The features of a release, a view for each row.
fn feature_views(
    release: &Release,
    set: Set,
    window: &mut Window,
    cx: &mut App,
) -> Vec<AnyElement> {
    let mut beside = 0;
    let mut rows = Vec::new();
    for (place, row) in feature_rows(&release.features).into_iter().enumerate() {
        let mut cells = Vec::new();
        for (cell, feature) in row.into_iter().enumerate() {
            let id = SharedString::from(format!("whats-new-{}-{place}-{cell}", release.version));
            // The picture changes sides from one to the next.
            let flipped = feature.laid_out() == Layout::Beside && {
                beside += 1;
                beside % 2 == 0
            };
            let view = feature_view(feature, id, flipped, window, cx);
            // Side by side while each has room for its words; one under the
            // other in a narrow window.
            let cell = div().flex().flex_col().flex_1().min_w(px(MIN_CELL_WIDTH));
            cells.push(match set {
                Set::Cards => cell.child(Card::new().fill().child(CardBody::new().child(view))),
                Set::Bare => cell.child(view),
            });
        }
        rows.push(
            div()
                .flex()
                .flex_wrap()
                .gap(px(match set {
                    Set::Cards => tokens::SPACE_4,
                    Set::Bare => tokens::SPACE_6,
                }))
                .children(cells)
                .into_any_element(),
        );
    }
    rows
}

/// The releases before it, each folded under its version.
fn older_card(releases: &[Release], window: &mut Window, cx: &mut App) -> AnyElement {
    let line = cx.theme().colors().line_soft;
    let last = releases.len() - 1;
    let mut rows = Vec::new();
    for (place, release) in releases.iter().enumerate() {
        let features = feature_views(release, Set::Bare, window, cx);
        rows.push(
            div()
                .when(place < last, |row| row.border_b_1().border_color(line))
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
                            .children(features)
                            .when(!release.changes.is_empty(), |list| {
                                list.child(changes_view(&release.changes, cx))
                            }),
                    ),
                ),
        );
    }
    Card::new()
        .title("Earlier versions")
        .children(rows)
        .into_any_element()
}

/// A feature: its picture, then its title and what it does, under it or
/// beside it.
fn feature_view(
    feature: &Feature,
    id: SharedString,
    flipped: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    // A picture named that the build does not have is left out: the tests
    // keep it from happening.
    let shown = feature.image().and_then(picture);
    let shown = shown.map(|shown| picture_view(feature, shown, id, window, cx));
    let words = words_view(feature, cx);
    match shown {
        Some(shown) if feature.laid_out() == Layout::Beside => div()
            .flex()
            // One under the other in a narrow window, the picture first on
            // either side.
            .flex_wrap()
            .when(flipped, |row| row.flex_row_reverse())
            .items_center()
            .gap(px(tokens::SPACE_6))
            .child(
                div()
                    .flex_grow_1()
                    .flex_basis(relative(0.55))
                    .min_w(px(MIN_CELL_WIDTH))
                    .child(shown),
            )
            .child(
                div()
                    .flex_grow_1()
                    .flex_basis(relative(0.35))
                    .min_w(px(240.))
                    .px(px(tokens::SPACE_2))
                    .child(words),
            )
            .into_any_element(),
        shown => div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .children(shown)
            .child(words)
            .into_any_element(),
    }
}

/// The title of a feature and what it does.
fn words_view(feature: &Feature, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let (title, text, line) = match feature.laid_out() {
        Layout::Hero => (tokens::TEXT_XL, tokens::TEXT_MD, 22.),
        Layout::Small => (tokens::TEXT_MD, tokens::TEXT_SM, 20.),
        _ => (tokens::TEXT_LG, tokens::TEXT_MD, 22.),
    };
    div()
        .flex()
        .flex_col()
        .items_start()
        .child(
            div()
                .text_size(px(title))
                .font_weight(FontWeight::MEDIUM)
                .text_color(colors.ink)
                .child(feature.title.clone()),
        )
        .child(
            div()
                .mt(px(tokens::SPACE_1))
                .text_size(px(text))
                .text_color(colors.ink_2)
                .line_height(px(line))
                .child(feature.text.clone()),
        )
        .children(feature.waits_for().map(|what| {
            div()
                .mt(px(tokens::SPACE_2))
                .child(Tag::new(format!("Waits for {what}")).tone(TagTone::Orange))
        }))
        .into_any_element()
}

/// The picture of a feature on its ground, with its caption under it.
fn picture_view(
    feature: &Feature,
    shown: &'static Picture,
    id: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let radius = px(PICTURE_RADIUS);
    let set = px(SET_RADIUS);
    let corners = match (feature.ground, feature.bleed) {
        (None, _) => Corners::all(radius),
        (Some(_), false) => Corners::all(set),
        // It ends at the ground's edges, and in its corner.
        (Some(_), true) => Corners {
            top_left: set,
            top_right: px(0.),
            bottom_right: radius,
            bottom_left: px(0.),
        },
    };
    let (inside, button) = match &shown.shows {
        Shows::Still(image) => (still(image, corners), None),
        Shows::Clip(bytes) => {
            let (inside, button) = clip::clip(id, bytes, corners, window, cx);
            (inside, Some(button))
        }
    };
    let colors = cx.theme().colors();
    // The room the picture's shape takes, known before it is read.
    let framed = div()
        .relative()
        .w_full()
        .aspect_ratio(shown.ratio)
        .child(inside);
    let whole = match feature.ground {
        // GPUI clips to rectangles: the picture rounds its own corners,
        // over a fill of the same shape while it loads.
        None => framed.rounded(radius).bg(colors.inset),
        Some(ground) => {
            // Its edge and its shadow are drawn around it. For one that
            // runs off the ground they go on past the ground, which cuts
            // them.
            let past = px(if feature.bleed { -24. } else { 0. });
            let framed = framed.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right(past)
                    .bottom(past)
                    .elevated_around(set, elevation(cx.theme().shadows().raised)),
            );
            let (across, down) = ground_room(feature.laid_out());
            div()
                .relative()
                .overflow_hidden()
                .rounded(radius)
                .bg(ground_fill(ground, cx))
                .pt(px(down))
                .pl(px(across))
                .when(!feature.bleed, |ground| ground.pr(px(across)).pb(px(down)))
                .child(framed)
        }
    };
    div()
        .flex()
        .flex_col()
        .child(whole.children(button.map(|button| {
            // In the ground's margin, on the side no picture runs off.
            div()
                .absolute()
                .left(px(BUTTON_INSET))
                .bottom(px(BUTTON_INSET))
                .child(button)
        })))
        .children(feature.caption().map(|caption| {
            div()
                .mt(px(tokens::SPACE_2))
                .text_size(px(tokens::TEXT_XS))
                .text_color(colors.ink_2)
                .child(caption.to_string())
        }))
        .into_any_element()
}

/// How far from the ground's corner the button of a clip is.
const BUTTON_INSET: f32 = 6.;

/// The ground left at the sides of a picture, and over and under it. The
/// button of a clip fits at its side, 28 pixels and its inset twice.
fn ground_room(layout: Layout) -> (f32, f32) {
    match layout {
        Layout::Hero | Layout::Wide => (56., 40.),
        Layout::Half | Layout::Beside => (40., 32.),
        Layout::Small => (40., 20.),
    }
}

fn still(image: &Arc<Image>, corners: Corners<Pixels>) -> AnyElement {
    img(image.clone())
        .size_full()
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .rounded_bl(corners.bottom_left)
        .object_fit(ObjectFit::Contain)
        .into_any_element()
}

/// The two hues a ground goes between, from its top left corner to its
/// bottom right one, none for a plain one. The same table is in
/// scripts/whats-new/media.py.
fn ground_hues(ground: Ground, cx: &App) -> Option<(Rgba, Rgba)> {
    let colors = cx.theme().colors();
    match ground {
        Ground::Dusk => Some((colors.tag_blue, colors.tag_purple)),
        Ground::Dawn => Some((colors.tag_orange, colors.tag_pink)),
        Ground::Sea => Some((colors.tag_cyan, colors.tag_blue)),
        Ground::Meadow => Some((colors.tag_green, colors.tag_cyan)),
        Ground::Plain => None,
    }
}

fn ground_fill(ground: Ground, cx: &App) -> Background {
    let colors = cx.theme().colors();
    let Some((from, to)) = ground_hues(ground, cx) else {
        return solid_background(colors.canvas);
    };
    let tint = match cx.theme().mode() {
        fndn::Mode::Light => GROUND_TINT.0,
        fndn::Mode::Dark => GROUND_TINT.1,
    };
    linear_gradient(
        135.,
        linear_color_stop(mix(colors.page, from, tint), 0.),
        linear_color_stop(mix(colors.page, to, tint), 1.),
    )
}

/// The smaller changes, a line each, a dot before it, in two columns: the
/// first half down the left, the rest down the right.
fn changes_view(changes: &[String], cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    let half = changes.len().div_ceil(2);
    let column = |lines: &[String]| {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(MIN_CELL_WIDTH - 2. * tokens::SPACE_4))
            .gap(px(tokens::SPACE_2))
            .children(lines.iter().map(|change| {
                div()
                    .flex()
                    .gap(px(tokens::SPACE_2))
                    .text_color(colors.ink_2)
                    .line_height(px(22.))
                    .child(div().flex_none().text_color(colors.ink_3).child("•"))
                    // Without a least width of nothing, the line would keep
                    // its whole length and run out of the card.
                    .child(div().flex_1().min_w_0().child(change.clone()))
            }))
    };
    div()
        .flex()
        .flex_wrap()
        .gap_x(px(tokens::SPACE_6))
        .gap_y(px(tokens::SPACE_2))
        .child(column(&changes[..half]))
        .when(half < changes.len(), |row| {
            row.child(column(&changes[half..]))
        })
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
        // A release's build has no picture that only its draft names.
        let named: Vec<&str> = shown_releases(&notes)
            .iter()
            .flat_map(|release| &release.features)
            .filter_map(Feature::image)
            .collect();
        for name in &named {
            assert!(
                IMAGES.iter().any(|(there, _)| there == name),
                "{name} is named in the notes and not in assets/whats-new (a PNG, a JPEG or a WebP)"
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

    /// The features of notes written as `features`, each a title and what
    /// else it has.
    fn features(features: &[(&str, &str)]) -> Vec<Feature> {
        let written: Vec<String> = features
            .iter()
            .map(|(title, rest)| {
                format!(r#"{{ "title": "{title}", "text": "What it does."{rest} }}"#)
            })
            .collect();
        let notes = format!(
            r#"{{ "releases": [{{ "version": "0.1.0", "date": "2026-12-18",
                  "features": [{}] }}] }}"#,
            written.join(", ")
        );
        let read = ReleaseNotes::read(&notes).expect("the notes are well written");
        read.releases()[0].features.clone()
    }

    fn titles(rows: Vec<Vec<&Feature>>) -> Vec<Vec<&str>> {
        rows.into_iter()
            .map(|row| row.into_iter().map(|f| f.title.as_str()).collect())
            .collect()
    }

    const PICTURE: &str = r#", "image": "a.png""#;
    const WIDE: &str = r#", "image": "a.png", "wide": true"#;

    #[test]
    fn features_are_set_in_rows_by_their_pictures() {
        let features = features(&[
            ("a", WIDE),
            ("b", PICTURE),
            ("plain 1", ""),
            ("c", PICTURE),
            ("d", PICTURE),
            ("e", WIDE),
            ("plain 2", ""),
            ("f", PICTURE),
        ]);
        assert_eq!(
            titles(feature_rows(&features)),
            [
                vec!["a"],
                vec!["b", "c"],
                vec!["d"],
                vec!["e"],
                vec!["f"],
                vec!["plain 1", "plain 2"],
            ]
        );
    }

    #[test]
    fn the_hero_is_first_and_the_small_ones_last() {
        let features = features(&[
            ("small", r#", "image": "a.png", "layout": "small""#),
            ("half", PICTURE),
            ("beside", r#", "image": "a.png", "layout": "beside""#),
            ("hero", r#", "image": "a.png", "layout": "hero""#),
            ("plain", ""),
        ]);
        assert_eq!(
            titles(feature_rows(&features)),
            [
                vec!["hero"],
                vec!["half"],
                vec!["beside"],
                vec!["small", "plain"],
            ]
        );
    }

    #[test]
    fn four_features_without_a_picture_are_two_rows_of_two() {
        let features = features(&[("1", ""), ("2", ""), ("3", ""), ("4", "")]);
        assert_eq!(
            titles(feature_rows(&features)),
            [vec!["1", "2"], vec!["3", "4"]]
        );
    }

    #[test]
    fn a_picture_is_read_with_its_shape_from_its_name() {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(4, 2)
            .write_to(&mut png, image::ImageFormat::Png)
            .expect("a PNG is written");
        let png: &'static [u8] = png.into_inner().leak();
        let read = read_picture("Split.PNG", png).expect("a PNG is read");
        assert_eq!(read.ratio, 2.);
        assert!(matches!(read.shows, Shows::Still(image) if image.format == ImageFormat::Png));
        assert!(read_picture("split.gif", png).is_none());
        assert!(read_picture("split.png", b"not a picture").is_none());
        let moving = include_bytes!("../tests/fixtures/two-frames.webp");
        let read = read_picture("moving.webp", moving).expect("a WebP is read");
        assert!(matches!(read.shows, Shows::Clip(_)));
    }
}
