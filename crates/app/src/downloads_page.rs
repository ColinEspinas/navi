//! The downloads page: every file the user downloaded, the newest first,
//! to find one again, open it, show it in its folder, stop it, download it
//! again or remove it from the list. The panel under the downloads button
//! shows the same list, shorter.
//!
//! The page holds what the user typed to narrow the list and a copy of the
//! downloads as the shell last gave it. It changes nothing itself: each
//! button asks the shell, as the panel's do.

use crate::{
    built_in_page, downloads_panel,
    shell::{Intent, IntentHandler},
};
use browser_core::{
    Downloads, address,
    downloads::{Download, DownloadId, DownloadState},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Card, CardBody, EmptyState,
    EmptyStateSize, Icon, IconName, InputGroup, PageHeader, Progress, ProgressSize, Shape,
    TextField, TextFieldEvent, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};

const GLYPH: f32 = 20.;

/// One download, as the page shows it.
#[derive(Clone, Debug, PartialEq)]
struct Row {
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
}

pub struct DownloadsPage {
    search: Entity<TextField>,
    /// Every download, as the shell last gave them.
    rows: Vec<Row>,
    on_intent: Option<IntentHandler>,
}

impl DownloadsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| TextField::new(window, cx).placeholder("Search downloads"));
        cx.subscribe(&search, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.notify(),
        })
        .detach();
        Self {
            search,
            rows: Vec::new(),
            on_intent: None,
        }
    }

    /// Shows the downloads as they are now. The page is drawn again only
    /// when something of them changed.
    pub fn show(
        &mut self,
        downloads: &Downloads,
        on_intent: IntentHandler,
        cx: &mut Context<Self>,
    ) {
        self.on_intent = Some(on_intent);
        let rows: Vec<Row> = downloads.iter().map(Row::of).collect();
        if rows != self.rows {
            self.rows = rows;
            cx.notify();
        }
    }

    /// Starts over, with nothing typed. For a page opened anew.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.set_text("", cx));
    }

    /// What a button of a row asks the shell for.
    fn send(&self, intent: Intent) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let on_intent = self.on_intent.clone();
        move |_, window, cx| {
            if let Some(on_intent) = &on_intent {
                on_intent(intent.clone(), window, cx);
            }
        }
    }

    fn row(&self, row: &Row, divided: bool, window: &mut Window, cx: &mut App) -> AnyElement {
        let colors = cx.theme().colors();
        let id = row.id as usize;
        let under_way = row.state.is_under_way();
        let small = |name: (&'static str, usize), icon: IconName, tip: &'static str| {
            Button::new(name)
                .icon(icon)
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .muted()
                .tooltip(tip, None::<SharedString>)
        };
        let reveal = (row.state == DownloadState::Saved).then(|| {
            small(
                ("reveal-download", id),
                IconName::FolderOpen,
                "Show in folder",
            )
            .disabled(!row.has_file)
            .on_click(self.send(Intent::RevealDownload(row.id)))
        });
        // A download being received pauses; one that waits goes on.
        let pause = row.pausable.then(|| {
            small(("pause-download", id), IconName::Pause, "Pause")
                .on_click(self.send(Intent::PauseDownload(row.id)))
        });
        let resume = row.resumable.then(|| {
            small(("resume-download", id), IconName::Play, "Resume")
                .on_click(self.send(Intent::ResumeDownload(row.id)))
        });
        let again = row.again.then(|| {
            small(
                ("download-again", id),
                IconName::ArrowClockwise,
                "Download again",
            )
            .on_click(self.send(Intent::DownloadAgain(row.id)))
        });
        let dismiss = if under_way {
            small(("cancel-download", id), IconName::X, "Cancel download")
                .on_click(self.send(Intent::CancelDownload(row.id)))
        } else {
            small(("forget-download", id), IconName::X, "Remove from list")
                .on_click(self.send(Intent::ForgetDownload(row.id)))
        };
        // The name opens the file, as a link would, while it is there.
        let name = div()
            .id(("download-name", id))
            .min_w_0()
            .truncate()
            .font_weight(FontWeight::MEDIUM)
            .when(!under_way && !row.has_file, |name| {
                name.text_color(colors.ink_2)
            })
            .when(row.has_file, |name| {
                fndn::focus::pressable(
                    name,
                    &("download-name", id).into(),
                    tokens::RADIUS_CHIP,
                    window,
                    cx,
                )
                .cursor_pointer()
                .hover(|name| name.underline())
                .on_click(self.send(Intent::OpenDownload(row.id)))
            })
            .child(row.name.clone());
        let about: SharedString = match &row.site {
            Some(site) => format!("{site} · {}", row.status).into(),
            None => row.status.clone(),
        };
        CardBody::new()
            .divided(divided)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(tokens::SPACE_3))
                    .child(
                        Icon::new(downloads_panel::glyph(&row.name))
                            .size(px(GLYPH))
                            .color(colors.ink_3),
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
                                    Progress::new(("download-progress", id), row.progress)
                                        .size(ProgressSize::Sm),
                                )
                            })
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(tokens::TEXT_XS))
                                    .text_color(colors.ink_2)
                                    .child(about),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(2.))
                            .children(reveal)
                            .children(pause)
                            .children(resume)
                            .children(again)
                            .child(dismiss),
                    ),
            )
            .into_any_element()
    }
}

impl Render for DownloadsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let any_ended = self.rows.iter().any(|row| !row.state.is_under_way());
        // With no downloads at all, there is nothing to clear or search.
        let empty = self.rows.is_empty();
        let mut header = PageHeader::new("Downloads");
        if !empty {
            header = header.action(
                Button::new("clear-downloads-page")
                    .icon(IconName::Trash)
                    .label("Clear list")
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .variant(ButtonVariant::Secondary)
                    .tooltip("Your files stay on your computer", None::<SharedString>)
                    .disabled(!any_ended)
                    .on_click(self.send(Intent::ClearDownloads)),
            );
        }
        let search = InputGroup::new("downloads-search", self.search.clone())
            .start(IconName::MagnifyingGlass);
        let query = self.search.read(cx).text().to_string();
        let shown: Vec<&Row> = self
            .rows
            .iter()
            .filter(|row| matches(&row.name, row.site.as_deref(), &query))
            .collect();
        let list = if shown.is_empty() {
            let (title, hint) = if empty {
                ("No downloads", "Files you download appear here.")
            } else {
                ("No downloads match", "Try another word.")
            };
            Card::new()
                .child(
                    CardBody::new().child(
                        EmptyState::new(title)
                            .hint(hint)
                            .icon(IconName::DownloadSimple)
                            .size(EmptyStateSize::Block),
                    ),
                )
                .into_any_element()
        } else {
            let last = shown.len() - 1;
            Card::new()
                .children(
                    shown
                        .into_iter()
                        .enumerate()
                        .map(|(place, row)| self.row(row, place < last, window, cx)),
                )
                .into_any_element()
        };
        built_in_page::column(
            "downloads-page",
            if empty {
                vec![header.into_any_element(), list]
            } else {
                vec![header.into_any_element(), search.into_any_element(), list]
            },
        )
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

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn a_download_is_found_by_its_name_or_its_site() {
        assert!(matches("Report.pdf", Some("example.com"), ""));
        assert!(matches("Report.pdf", Some("example.com"), "report"));
        assert!(matches("Report.pdf", Some("example.com"), "EXAMPLE pdf"));
        assert!(!matches("Report.pdf", Some("example.com"), "invoice"));
        assert!(!matches("Report.pdf", None, "example"));
    }
}
