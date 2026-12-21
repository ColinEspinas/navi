//! The downloads button beside the address, ringed by how far the files
//! being received have come, and the card that drops from it with the list
//! of [`crate::downloads_list`].
//!
//! The card is a glance, as fndn's browser has it: the popover of
//! [`crate::list_popover`], as the extensions' is, with how many files
//! are under way in its header, the list, and in its footer the button
//! that shows the downloads beside the page, with room to look through
//! them (see [`Command::ShowDownloads`]), and the one that clears what has
//! ended.

use crate::{
    downloads_list, list_popover,
    shell::{Intent, IntentHandler},
    tab_face::tool,
};
use browser_core::{Command, Downloads, Keymap};
use fndn::IconName;
use gpui::{
    App, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    RenderOnce, SharedString, Styled as _, Window, div, prelude::FluentBuilder as _,
};

#[derive(IntoElement)]
pub struct DownloadsButton {
    open: bool,
    /// The card hangs from the button's right end, for a button near the
    /// window's right edge.
    end: bool,
    opacity: f32,
    rows: Vec<downloads_list::Row>,
    /// How far what is being received has come, while something is.
    progress: Option<f32>,
    any_ended: bool,
    /// The keys of the panel beside the page, which "See all downloads"
    /// opens.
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
            rows: downloads_list::rows(downloads),
            progress: downloads.progress(),
            any_ended: downloads.any_ended(),
            shortcut: crate::navigation::shortcut(keymap, Command::ShowDownloads),
            on_intent,
        }
    }

    /// Hangs the card from the button's right end.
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

        // Pressing outside the open card closes it, and the button is
        // outside it: what the card was when the button was pressed says
        // whether releasing it opens the card.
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
                    on_intent(Intent::ShowDownloadsCard, window, cx)
                }
            }
        };
        // Its key opens the panel, not the card: the tooltip names none.
        let button = tool("downloads", IconName::DownloadSimple)
            .progress(progress)
            .open(open)
            .on_click(toggle)
            .when(!open, |button| {
                button.tooltip("Downloads", None::<SharedString>)
            });

        // The list scrolls past a few files; the header and the footer
        // stay put.
        let body = if rows.is_empty() {
            downloads_list::empty(false)
        } else {
            let mut list = list_popover::rows("downloads-list", downloads_list::CARD_ROW);
            for row in &rows {
                list = list.row(
                    ("download-slot", row.id() as usize),
                    downloads_list::card_row(row, &on_intent, window, cx),
                );
                if let Some(offer) = downloads_list::card_offer(row, &on_intent, cx) {
                    list = list.row_unpointed(("download-offer", row.id() as usize), offer);
                }
            }
            list_popover::list(list).into_any_element()
        };
        // The panel beside the page lists them all, with room to look
        // through them; the page when there is no room beside it.
        let see_all = {
            let on_intent = on_intent.clone();
            list_popover::action("see-all-downloads", "See all downloads", false)
                .tooltip("See all downloads", shortcut)
                .on_click(move |_, window, cx| on_intent(Intent::OpenDownloadsPanel, window, cx))
        };
        let clear = any_ended.then(|| {
            let on_intent = on_intent.clone();
            list_popover::action("clear-downloads", "Clear list", true)
                .tooltip("Your files stay on your computer", None::<SharedString>)
                .on_click(move |_, window, cx| on_intent(Intent::ClearDownloads, window, cx))
        });
        let card = list_popover::popover(
            "downloads-card",
            open,
            "Downloads",
            downloads_list::under_way(&rows),
            body,
            [see_all.into_any_element()]
                .into_iter()
                .chain(clear.map(IntoElement::into_any_element)),
        )
        .on_dismiss(move |window, cx| on_intent(Intent::DismissDownloads, window, cx));
        div()
            .relative()
            .flex_none()
            .opacity(opacity)
            .on_mouse_down(MouseButton::Left, note_press)
            .child(button)
            .child(if end { card.end() } else { card })
    }
}
