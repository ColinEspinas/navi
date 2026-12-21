//! The list of downloads, the one every view of them draws: the card that
//! drops from the downloads button, the panel beside the page and the page
//! at `about:downloads`. Each row is drawn here with what can be done with
//! its file, and so is what the list says with nothing in it. A view holds
//! the rest: where the list is, how much room it has, the field that
//! narrows it.
//!
//! A row follows the downloads of fndn's browser: the file's glyph, its
//! name, a thin bar while it is received and one line on where it is; at
//! the end of the row what can be done with it. The name opens the file
//! while it is there. The list is kept between runs, which fndn's is not,
//! so a row that has ended has one button more: the one that has it
//! forgotten alone.
//!
//! The card has rows of its own ([`card_row`]), in the glide list of its
//! popover: the row is the press that opens the file, and the rows share
//! one highlight, as the extensions' do; a better name offered is a row
//! of its own under the file's ([`card_offer`]).
//!
//! Nothing here changes anything: each button asks the shell for it.

use crate::{
    helpers::{DownloadNames, HelperAsk},
    navigation::GAP,
    shell::{Intent, IntentHandler},
    tab_face::{TOOL, tool},
};
use browser_core::{
    Downloads, address,
    downloads::{Download, DownloadId, DownloadState},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Elevated as _, EmptyState, EmptyStateSize,
    Icon, IconName, OptionRow, Progress, ProgressSize, Shape, css_shadow, tokens,
};
use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

const GLYPH: f32 = 20.;
/// The height of a row of the card: the file's tile, and its name over
/// its line and the bar between them.
pub const CARD_ROW: f32 = 52.;
/// The tile of a row of the card, as fndn's empty state has one, and the
/// glyph on it.
const TILE: f32 = 32.;
const TILE_GLYPH: f32 = 16.;
/// The side of a button at the end of a row of the card: fndn's xs.
const ACT: f32 = 24.;
/// The leading of a row of the card's two lines.
const LEADING: f32 = 1.3;
/// The side of the sparkle before a name Claude offers.
const OFFER_GLYPH: f32 = 12.;
/// How many downloads the list holds before a field to narrow it is worth
/// its room.
const SEARCH_FROM: usize = 6;

/// Where the list is drawn, which says how much room it has and keeps the
/// controls of one view apart from those of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// The card that drops from the downloads button.
    Card,
    /// The panel beside the page.
    Panel,
    /// The page at `about:downloads`.
    Page,
}

impl Fit {
    fn name(self) -> &'static str {
        match self {
            Fit::Card => "card",
            Fit::Panel => "panel",
            Fit::Page => "page",
        }
    }

    /// The id of the control `what` of the download `id`, in this view.
    fn id(self, what: &str, id: DownloadId) -> ElementId {
        ElementId::named_usize(format!("downloads-{}-{what}", self.name()), id as usize)
    }
}

/// One download, as the list shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    id: DownloadId,
    name: SharedString,
    /// The site it came from, when that is known.
    site: Option<SharedString>,
    status: SharedString,
    state: DownloadState,
    /// How far it has come, when that can be said.
    progress: Option<f32>,
    /// Its file is where it was saved, to be opened or shown there.
    has_file: bool,
    /// It ended without its file, and can be fetched again.
    again: bool,
    /// It is being received, and can be paused.
    pausable: bool,
    /// It waits, and can go on from what arrived.
    resumable: bool,
}

impl Row {
    fn of(download: &Download) -> Self {
        Self {
            id: download.id(),
            name: download.name().into(),
            site: download
                .url()
                .map(|url| address::site_of(url).to_string().into()),
            status: download.status().into(),
            state: download.state(),
            progress: download.progress(),
            has_file: download.has_file(),
            again: download.again().is_some(),
            pausable: download.can_pause(),
            resumable: download.can_resume(),
        }
    }

    /// The download the row is of.
    pub fn id(&self) -> DownloadId {
        self.id
    }

    /// Whether the user looks for this one with `query`: every word of it
    /// is in its name or its site.
    pub fn matches(&self, query: &str) -> bool {
        matches(&self.name, self.site.as_deref(), query)
    }

    /// It ended, as it went: it can be taken out of the list.
    pub fn has_ended(&self) -> bool {
        !self.state.is_under_way()
    }
}

/// Every download, the newest first, as the list shows them.
pub fn rows(downloads: &Downloads) -> Vec<Row> {
    downloads.iter().map(Row::of).collect()
}

/// What the card's header says of the downloads under way: how many, while
/// any is.
pub fn under_way(rows: &[Row]) -> Option<SharedString> {
    match rows.iter().filter(|row| !row.has_ended()).count() {
        0 => None,
        count => Some(format!("{count} in progress").into()),
    }
}

/// Whether a download named `name`, from `site`, is one of those the user
/// looks for with `query`: every word of it is in the one or the other.
fn matches(name: &str, site: Option<&str>, query: &str) -> bool {
    let within = format!("{name} {}", site.unwrap_or_default()).to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| within.contains(word))
}

/// Whether a view of `count` downloads shows the field that narrows them:
/// once there are enough to look through, and while something is typed in
/// it, so that it does not go from under the user's keys.
pub fn searchable(count: usize, query: &str) -> bool {
    count >= SEARCH_FROM || !query.is_empty()
}

/// The glyph for the kind of file `name` says it is.
pub fn glyph(name: &str) -> IconName {
    const ARCHIVES: [&str; 9] = ["zip", "7z", "rar", "gz", "tgz", "tar", "xz", "bz2", "zst"];
    let extension = name
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "pdf" => IconName::FilePdf,
        extension if ARCHIVES.contains(&extension) => IconName::Package,
        _ => IconName::File,
    }
}

/// What the list says with no row in it: that there is no download yet,
/// or, `searched`, that none is what the user typed: the same in every
/// view.
pub fn empty(searched: bool) -> AnyElement {
    let empty = if searched {
        EmptyState::new("No downloads match").hint("Try another word.")
    } else {
        EmptyState::new("No downloads").hint("Files you download appear here.")
    };
    // The same block in every view: the card's is its popover's, as the
    // extensions' is.
    empty
        .icon(IconName::DownloadSimple)
        .size(EmptyStateSize::Block)
        .into_any_element()
}

/// The row of one download, in the view `fit`.
pub fn row(
    row: &Row,
    fit: Fit,
    on_intent: &IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let under_way = row.state.is_under_way();
    let send = |intent: fn(DownloadId) -> Intent| {
        let (on_intent, id) = (on_intent.clone(), row.id);
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            on_intent(intent(id), window, cx)
        }
    };
    // A file that is no longer there cannot be shown: its button is faint,
    // and the line under its name says why.
    let reveal = (row.state == DownloadState::Saved).then(|| {
        tool(fit.id("reveal", row.id), IconName::FolderOpen)
            .disabled(!row.has_file)
            .tooltip("Show in folder", None::<SharedString>)
            .on_click(send(Intent::RevealDownload))
    });
    // A download being received pauses; one that waits goes on.
    let pause = row.pausable.then(|| {
        tool(fit.id("pause", row.id), IconName::Pause)
            .tooltip("Pause", None::<SharedString>)
            .on_click(send(Intent::PauseDownload))
    });
    let resume = row.resumable.then(|| {
        tool(fit.id("resume", row.id), IconName::Play)
            .tooltip("Resume", None::<SharedString>)
            .on_click(send(Intent::ResumeDownload))
    });
    let again = row.again.then(|| {
        tool(fit.id("again", row.id), IconName::ArrowClockwise)
            .tooltip("Download again", None::<SharedString>)
            .on_click(send(Intent::DownloadAgain))
    });
    // One button, in one place: it stops the download, then has it
    // forgotten.
    let dismiss = tool(fit.id("dismiss", row.id), IconName::X);
    let dismiss = if under_way {
        dismiss
            .tooltip("Cancel download", None::<SharedString>)
            .on_click(send(Intent::CancelDownload))
    } else {
        dismiss
            .tooltip("Remove from list", None::<SharedString>)
            .on_click(send(Intent::ForgetDownload))
    };
    // The name opens the file, as a link would, while it is there. A file
    // that did not arrive, or is no longer there, is named more quietly.
    let name_id = fit.id("name", row.id);
    let name = div()
        .id(name_id.clone())
        .min_w_0()
        .truncate()
        .when(fit == Fit::Page, |name| {
            name.font_weight(FontWeight::MEDIUM)
        })
        .when(!under_way && !row.has_file, |name| {
            name.text_color(colors.ink_2)
        })
        .when(row.has_file, |name| {
            fndn::focus::pressable(name, &name_id, tokens::RADIUS_CHIP, window, cx)
                .cursor_pointer()
                .hover(|name| name.underline())
                .on_click(send(Intent::OpenDownload))
        })
        .child(row.name.clone());
    let about: SharedString = match &row.site {
        Some(site) => format!("{site} · {}", row.status).into(),
        None => row.status.clone(),
    };
    div()
        .flex()
        .items_start()
        .gap(px(tokens::SPACE_3))
        .child(
            div()
                .flex_none()
                .mt(px(2.))
                .text_color(colors.ink_3)
                .child(Icon::new(glyph(&row.name)).size(px(GLYPH))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(px(tokens::SPACE_1))
                .child(name)
                .when(under_way, |column| {
                    column.child(
                        Progress::new(fit.id("progress", row.id), row.progress)
                            .size(ProgressSize::Sm),
                    )
                })
                .child(
                    div()
                        .truncate()
                        .text_size(px(tokens::TEXT_XS))
                        .text_color(colors.ink_2)
                        .child(about),
                )
                .children(offered_name(row, fit, on_intent, cx)),
        )
        // The room of two buttons is kept where there is one: the names of
        // a list end at one edge.
        .child(
            div()
                .flex()
                .flex_none()
                .justify_end()
                .gap(px(GAP))
                .w(px(2. * TOOL + GAP))
                .children(reveal)
                .children(pause)
                .children(resume)
                .children(again)
                .child(dismiss),
        )
        .into_any_element()
}

/// A row of the card, in its glide list: the file's tile, its name and one
/// line on it, the bar between them while it comes, and at the end what
/// can be done with it. The whole row opens the file while it is there:
/// the highlight the rows share shows which one the pointer is on.
pub fn card_row(
    row: &Row,
    on_intent: &IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let fit = Fit::Card;
    let under_way = row.state.is_under_way();
    let failed = row.state == DownloadState::Failed;
    let send = |intent: fn(DownloadId) -> Intent| {
        let (on_intent, id) = (on_intent.clone(), row.id);
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            // The row under the button would take the press as its own.
            cx.stop_propagation();
            on_intent(intent(id), window, cx)
        }
    };
    // What can be done with it, as the bars round the page have them, a
    // size smaller: they stand in a row of a list.
    let act =
        |what: &str, icon: IconName, tooltip: &'static str, intent: fn(DownloadId) -> Intent| {
            Button::new(fit.id(what, row.id))
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip(tooltip, None::<SharedString>)
                .on_click(send(intent))
        };
    let reveal = (row.state == DownloadState::Saved).then(|| {
        act(
            "reveal",
            IconName::FolderOpen,
            "Show in folder",
            Intent::RevealDownload,
        )
        .disabled(!row.has_file)
    });
    let pause = row
        .pausable
        .then(|| act("pause", IconName::Pause, "Pause", Intent::PauseDownload));
    let resume = row
        .resumable
        .then(|| act("resume", IconName::Play, "Resume", Intent::ResumeDownload));
    let again = row.again.then(|| {
        act(
            "again",
            IconName::ArrowClockwise,
            "Download again",
            Intent::DownloadAgain,
        )
    });
    let dismiss = if under_way {
        act(
            "dismiss",
            IconName::X,
            "Cancel download",
            Intent::CancelDownload,
        )
    } else {
        act(
            "dismiss",
            IconName::X,
            "Remove from list",
            Intent::ForgetDownload,
        )
    };
    // The kind of file, on a tile of the surface on a hairline: it stays
    // apart from the highlight, which is the hover grey of fndn's tile.
    // One that failed says so in red.
    let tile = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(px(TILE))
        .rounded(px(tokens::RADIUS_CONTROL))
        .bg(if failed {
            colors.red_tint
        } else {
            colors.surface
        })
        .elevated(
            px(tokens::RADIUS_CONTROL),
            vec![css_shadow(colors.line, 0., 0., 0., 1.)],
        )
        .child(if failed {
            Icon::new(IconName::WarningCircle)
                .size(px(TILE_GLYPH))
                .color(colors.red)
        } else {
            Icon::new(glyph(&row.name))
                .size(px(TILE_GLYPH))
                .color(colors.ink_3)
        });
    let about: SharedString = match &row.site {
        Some(site) => format!("{site} · {}", row.status).into(),
        None => row.status.clone(),
    };
    // fndn's leading for small type, as its empty state has it: GPUI's own
    // leaves no room round the bar in the row's height.
    let text = div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .line_height(relative(LEADING))
        .child(
            div()
                .truncate()
                .text_size(px(tokens::TEXT_DENSE))
                .text_color(if !under_way && !row.has_file {
                    colors.ink_2
                } else {
                    colors.ink
                })
                .child(row.name.clone()),
        )
        .when(under_way, |text| {
            text.child(div().py(px(tokens::SPACE_1)).child(
                Progress::new(fit.id("progress", row.id), row.progress).size(ProgressSize::Sm),
            ))
        })
        .child(
            div()
                .truncate()
                .text_size(px(tokens::TEXT_XS))
                .text_color(if failed { colors.red } else { colors.ink_2 })
                .child(about),
        );
    // The room of two buttons is kept where there is one: the lines of a
    // list end at one edge.
    let actions = div()
        .flex()
        .flex_none()
        .justify_end()
        .gap(px(GAP))
        .w(px(2. * ACT + GAP))
        .children(reveal)
        .children(pause)
        .children(resume)
        .children(again)
        .child(dismiss);
    let id = fit.id("row", row.id);
    div()
        .id(id.clone())
        .flex()
        .items_center()
        .gap(px(tokens::SPACE_3))
        .h(px(CARD_ROW))
        .pl(px(tokens::SPACE_2))
        .pr(px(tokens::SPACE_1))
        .rounded(px(OptionRow::RADIUS))
        // The file opens from the row, under the pointer and the keys,
        // while it is there.
        .when(row.has_file, |line| {
            let open = send(Intent::OpenDownload);
            fndn::focus::pressable(line, &id, OptionRow::RADIUS, window, cx)
                .cursor_pointer()
                .active(|style| style.bg(colors.hover_2))
                .on_click(open)
        })
        .child(tile)
        .child(text)
        .child(actions)
        .into_any_element()
}

/// The better name Claude offers for a file of the card, as a row of its
/// own under the file's, as tall as it is, which the highlight passes
/// over: the name where the file's line starts, the button that renames
/// the file, and the one that keeps the name it has.
pub fn card_offer(row: &Row, on_intent: &IntentHandler, cx: &App) -> Option<AnyElement> {
    if row.state != DownloadState::Saved || !row.has_file {
        return None;
    }
    let offered = DownloadNames::offered(row.id, cx)?;
    let colors = cx.theme().colors();
    let fit = Fit::Card;
    let ask = |asked: HelperAsk| {
        let on_intent = on_intent.clone();
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            on_intent(Intent::Helper(asked), window, cx)
        }
    };
    let quoted = format!("\u{201c}{offered}\u{201d}");
    Some(
        div()
            .flex()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .h(px(CARD_ROW))
            // Under the file's name: past the row's inset, the tile and
            // the room after it, less the sparkle and its gap.
            .pl(px(tokens::SPACE_2 + TILE + tokens::SPACE_3
                - OFFER_GLYPH
                - tokens::SPACE_2))
            .pr(px(tokens::SPACE_1))
            .text_size(px(tokens::TEXT_XS))
            .child(
                div()
                    .flex_none()
                    .text_color(colors.ink_3)
                    .child(Icon::new(IconName::Sparkle).size(px(OFFER_GLYPH))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(colors.ink)
                    .child(quoted.clone()),
            )
            .child(
                Button::new(fit.id("rename", row.id))
                    .label("Rename")
                    .size(ButtonSize::Xs)
                    .shape(Shape::Rounded)
                    .tooltip(format!("Rename to {quoted}"), None::<SharedString>)
                    .on_click(ask(HelperAsk::RenameDownload(row.id))),
            )
            .child(
                Button::new(fit.id("keep-name", row.id))
                    .icon(IconName::X)
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Xs)
                    .shape(Shape::Rounded)
                    .muted()
                    .tooltip("Keep name", None::<SharedString>)
                    .on_click(ask(HelperAsk::KeepDownloadName(row.id))),
            )
            .into_any_element(),
    )
}

/// The better name Claude offers for a saved file whose name says nothing,
/// as the user asked in the settings: the name on a line of its own, where
/// it has the row's width, and under it a button that renames the file and
/// one that keeps the name it has. Nothing is renamed until they press it.
fn offered_name(row: &Row, fit: Fit, on_intent: &IntentHandler, cx: &App) -> Option<gpui::Div> {
    if row.state != DownloadState::Saved || !row.has_file {
        return None;
    }
    let offered = DownloadNames::offered(row.id, cx)?;
    let colors = cx.theme().colors();
    let ask = |asked: HelperAsk| {
        let on_intent = on_intent.clone();
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            on_intent(Intent::Helper(asked), window, cx)
        }
    };
    let quoted = format!("\u{201c}{offered}\u{201d}");
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_1))
            .pt(px(tokens::SPACE_1))
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .min_w_0()
                    .text_size(px(tokens::TEXT_XS))
                    .text_color(colors.ink)
                    .child(
                        div()
                            .flex_none()
                            .text_color(colors.ink_3)
                            .child(Icon::new(IconName::Sparkle).size(px(OFFER_GLYPH))),
                    )
                    .child(div().min_w_0().truncate().child(quoted.clone())),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_1))
                    .child(
                        Button::new(fit.id("rename", row.id))
                            .label("Rename")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Xs)
                            .tooltip(format!("Rename to {quoted}"), None::<SharedString>)
                            .on_click(ask(HelperAsk::RenameDownload(row.id))),
                    )
                    .child(
                        Button::new(fit.id("keep-name", row.id))
                            .label("Keep name")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .on_click(ask(HelperAsk::KeepDownloadName(row.id))),
                    ),
            ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_found_by_its_name_or_its_site() {
        assert!(matches("Report.pdf", Some("example.com"), ""));
        assert!(matches("Report.pdf", Some("example.com"), "report"));
        assert!(matches("Report.pdf", Some("example.com"), "EXAMPLE pdf"));
        assert!(!matches("Report.pdf", Some("example.com"), "invoice"));
        assert!(!matches("Report.pdf", None, "example"));
    }

    #[test]
    fn the_field_that_narrows_the_list_comes_with_enough_to_look_through() {
        assert!(!searchable(0, ""));
        assert!(!searchable(SEARCH_FROM - 1, ""));
        assert!(searchable(SEARCH_FROM, ""));
        // What is typed stays in view, whatever it leaves.
        assert!(searchable(1, "rep"));
    }

    fn row(state: DownloadState) -> Row {
        Row {
            id: 1,
            name: "Report.pdf".into(),
            site: None,
            status: SharedString::default(),
            state,
            progress: None,
            has_file: false,
            again: false,
            pausable: false,
            resumable: false,
        }
    }

    #[test]
    fn the_card_counts_what_is_under_way_and_says_nothing_when_none_is() {
        assert_eq!(under_way(&[]), None);
        assert_eq!(under_way(&[row(DownloadState::Saved)]), None);
        let rows = [
            row(DownloadState::Receiving),
            row(DownloadState::Paused),
            row(DownloadState::Failed),
        ];
        assert_eq!(under_way(&rows), Some("2 in progress".into()));
    }

    #[test]
    fn a_file_is_given_the_glyph_of_its_kind() {
        assert_eq!(glyph("Report.PDF"), IconName::FilePdf);
        assert_eq!(glyph("site.tar.gz"), IconName::Package);
        assert_eq!(glyph("notes"), IconName::File);
    }
}
