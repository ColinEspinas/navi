//! The downloads: a button beside the address, ringed by how far the files
//! being received have come, and the panel that drops from it with the list.
//!
//! It follows the downloads of fndn's browser: a popover with each file's
//! glyph, name, a thin bar while it is received and one line on where it is;
//! at the end of a row what can be done with it, to stop it or to show it in
//! its folder; and under the list the button that clears what has ended.
//!
//! The list is kept between runs, which fndn's is not, so a row that has
//! ended has one button more: the one that has it forgotten alone.

use crate::{
    helpers::{DownloadNames, HelperAsk},
    navigation::GAP,
    shell::{Intent, IntentHandler},
    tab_face::{TOOL, tool},
};
use browser_core::{
    Command, Downloads, Keymap,
    downloads::{Download, DownloadId, DownloadState},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, EmptyState, Icon, IconName, Popover,
    Progress, ProgressSize, tokens,
};
use gpui::{
    App, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};

/// The width of the list, as fndn's has it, and the popover's padding round it.
const LIST: f32 = 300.;
/// What separates the panel from its button, as every popover.
const PANEL_GAP: f32 = 6.;
const GLYPH: f32 = 20.;
/// How tall the list grows before it scrolls: about five files.
const LIST_HEIGHT: f32 = 320.;
/// The side of the sparkle before a name Claude offers.
const OFFER_GLYPH: f32 = 12.;

/// One download, as the list shows it.
struct Row {
    id: DownloadId,
    name: SharedString,
    status: SharedString,
    state: DownloadState,
    /// How far it has come, when that can be said.
    progress: Option<f32>,
    /// Its file is where it was saved, to be shown there.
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
            status: download.status().into(),
            state: download.state(),
            progress: download.progress(),
            has_file: download.has_file(),
            again: download.again().is_some(),
            pausable: download.can_pause(),
            resumable: download.can_resume(),
        }
    }

    fn glyph(&self) -> IconName {
        glyph(&self.name)
    }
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

/// The better name Claude offers for a saved file whose name says nothing,
/// as the user asked in the settings: the name on a line of its own, where
/// it has the row's width, and under it a button that renames the file and
/// one that keeps the name it has. Nothing is renamed until they press it.
fn offered_name(row: &Row, on_intent: &IntentHandler, cx: &App) -> Option<gpui::Div> {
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
                        Button::new(("rename-download", row.id as usize))
                            .label("Rename")
                            .variant(ButtonVariant::Outline)
                            .size(ButtonSize::Xs)
                            .tooltip(format!("Rename to {quoted}"), None::<SharedString>)
                            .on_click(ask(HelperAsk::RenameDownload(row.id))),
                    )
                    .child(
                        Button::new(("keep-download-name", row.id as usize))
                            .label("Keep name")
                            .variant(ButtonVariant::Ghost)
                            .size(ButtonSize::Xs)
                            .on_click(ask(HelperAsk::KeepDownloadName(row.id))),
                    ),
            ),
    )
}

#[derive(IntoElement)]
pub struct DownloadsButton {
    open: bool,
    /// The panel hangs from the button's right end, for a button near the
    /// window's right edge.
    end: bool,
    opacity: f32,
    rows: Vec<Row>,
    /// How far what is being received has come, while something is.
    progress: Option<f32>,
    any_ended: bool,
    shortcut: Option<SharedString>,
    on_intent: IntentHandler,
}

impl DownloadsButton {
    pub fn new(
        downloads: &Downloads,
        open: bool,
        keymap: &Keymap,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            open,
            end: false,
            opacity: 1.,
            rows: downloads.iter().map(Row::of).collect(),
            progress: downloads.progress(),
            any_ended: downloads.any_ended(),
            shortcut: crate::navigation::shortcut(keymap, Command::ShowDownloads),
            on_intent,
        }
    }

    /// Hangs the panel from the button's right end.
    pub fn end(mut self) -> Self {
        self.end = true;
        self
    }

    /// How opaque the button is: the sidebar that holds it folds.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }
}

impl RenderOnce for DownloadsButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.theme().colors();
        let Self {
            open,
            end,
            opacity,
            rows,
            progress,
            any_ended,
            shortcut,
            on_intent,
        } = self;
        let send = |intent: fn(DownloadId) -> Intent, id: DownloadId| {
            let on_intent = on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                on_intent(intent(id), window, cx)
            }
        };

        // Pressing outside the open panel closes it, and the button is
        // outside it: what the panel was when the button was pressed says
        // whether releasing it opens the panel.
        let pressed_open = window.use_keyed_state("downloads-press", cx, |_, _| false);
        let note_press = {
            let pressed_open = pressed_open.clone();
            move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
                pressed_open.update(cx, |was_open, _| *was_open = open);
            }
        };
        let toggle = {
            let on_intent = on_intent.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
                if !*pressed_open.read(cx) {
                    on_intent(Intent::Run(Command::ShowDownloads), window, cx)
                }
            }
        };
        let button = tool("downloads", IconName::DownloadSimple)
            .progress(progress)
            .open(open)
            .on_click(toggle)
            .when(!open, |button| button.tooltip("Downloads", shortcut));

        // fndn's empty state for a popup: one quiet line, with no icon, which
        // would push the hint under it in this width. Its own inline room is
        // given back, so that it starts where the title does.
        let empty = rows.is_empty().then(|| {
            div()
                .mx(px(-tokens::SPACE_2))
                .child(EmptyState::new("No downloads").hint("Files you download appear here."))
        });
        // The list scrolls past a few files; the button under it stays put.
        let list = div()
            .id("downloads-list")
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .max_h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .children(empty)
            .children(rows.into_iter().map(|row| {
                let under_way = row.state.is_under_way();
                let offered = offered_name(&row, &on_intent, cx);
                // A file that is no longer there cannot be shown: its
                // button is faint, and the line under its name says why.
                let reveal = (row.state == DownloadState::Saved).then(|| {
                    tool(("reveal-download", row.id as usize), IconName::FolderOpen)
                        .disabled(!row.has_file)
                        .tooltip("Show in folder", None::<SharedString>)
                        .on_click(send(Intent::RevealDownload, row.id))
                });
                // A download being received pauses; one that waits goes on.
                let pause = row.pausable.then(|| {
                    tool(("pause-download", row.id as usize), IconName::Pause)
                        .tooltip("Pause", None::<SharedString>)
                        .on_click(send(Intent::PauseDownload, row.id))
                });
                let resume = row.resumable.then(|| {
                    tool(("resume-download", row.id as usize), IconName::Play)
                        .tooltip("Resume", None::<SharedString>)
                        .on_click(send(Intent::ResumeDownload, row.id))
                });
                let again = row.again.then(|| {
                    tool(
                        ("download-again", row.id as usize),
                        IconName::ArrowClockwise,
                    )
                    .tooltip("Download again", None::<SharedString>)
                    .on_click(send(Intent::DownloadAgain, row.id))
                });
                // One button, in one place: it stops the download, then has
                // it forgotten.
                let dismiss = tool(("dismiss-download", row.id as usize), IconName::X);
                let dismiss = if under_way {
                    dismiss
                        .tooltip("Cancel download", None::<SharedString>)
                        .on_click(send(Intent::CancelDownload, row.id))
                } else {
                    dismiss
                        .tooltip("Remove from list", None::<SharedString>)
                        .on_click(send(Intent::ForgetDownload, row.id))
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
                            .child(Icon::new(row.glyph()).size(px(GLYPH))),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(tokens::SPACE_1))
                            // A file that did not arrive, or is no longer
                            // there, is named more quietly.
                            .child(
                                div()
                                    .when(!under_way && !row.has_file, |name| {
                                        name.text_color(colors.ink_2)
                                    })
                                    .child(row.name),
                            )
                            .when(under_way, |about| {
                                about.child(
                                    Progress::new(("download", row.id as usize), row.progress)
                                        .size(ProgressSize::Sm),
                                )
                            })
                            .child(
                                div()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(row.status),
                            )
                            .children(offered),
                    )
                    // The room of both buttons is kept where there is one:
                    // the names of a list end at one edge.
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
            }));
        let clear = any_ended.then(|| {
            let on_intent = on_intent.clone();
            Button::new("clear-downloads")
                .label("Clear list")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .on_click(move |_, window, cx| on_intent(Intent::ClearDownloads, window, cx))
        });
        // The page lists them all, with room to search them.
        let see_all = {
            let on_intent = on_intent.clone();
            Button::new("see-all-downloads")
                .label("See all downloads")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .on_click(move |_, window, cx| {
                    on_intent(Intent::Run(Command::ShowAllDownloads), window, cx)
                })
        };
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(tokens::SPACE_2))
            .children(clear)
            .child(see_all);
        let content = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .pt(px(tokens::SPACE_2))
            .child(list)
            .child(actions);

        let panel = Popover::new("downloads-panel", open)
            .takes_keys(true)
            .title("Downloads")
            .width(px(LIST + 2. * tokens::SPACE_3))
            .offset(point(px(0.), px(TOOL + PANEL_GAP)))
            .on_dismiss(move |window, cx| on_intent(Intent::DismissDownloads, window, cx))
            .child(content);
        div()
            .relative()
            .flex_none()
            .opacity(opacity)
            .on_mouse_down(MouseButton::Left, note_press)
            .child(button)
            .child(if end { panel.end() } else { panel })
    }
}
