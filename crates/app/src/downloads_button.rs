//! The downloads button beside the address, ringed by how far the files
//! being received have come, and the card that drops from it with the list
//! of [`crate::downloads_list`].
//!
//! The card is a glance, as fndn's browser has it: the list, and under it
//! the button that clears what has ended and the one that shows the
//! downloads beside the page, with room to look through them (see
//! [`Command::ShowDownloads`]).

use crate::{
    downloads_list::{self, Fit},
    shell::{Intent, IntentHandler},
    tab_face::{TOOL, tool},
};
use browser_core::{Command, Downloads, Keymap};
use fndn::{Button, ButtonSize, ButtonVariant, IconName, Popover, tokens};
use gpui::{
    App, InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _,
    RenderOnce, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px,
};

/// The width of the list, as fndn's has it, and the popover's padding round it.
const LIST: f32 = 300.;
/// What separates the card from its button, as every popover.
const CARD_GAP: f32 = 6.;
/// How tall the list grows before it scrolls: about five files.
const LIST_HEIGHT: f32 = 320.;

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

        // The list scrolls past a few files; the buttons under it stay put.
        // The buttons of a file stand at the top and the end of its row: the
        // list leaves their rings the room to show whole at its edges.
        let list = fndn::focus::ring_room(div())
            .id("downloads-list")
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .max_h(px(LIST_HEIGHT + 2. * fndn::focus::RING_REACH))
            .overflow_y_scroll()
            .when(rows.is_empty(), |list| {
                list.child(downloads_list::empty(false, Fit::Card))
            })
            .children(
                rows.iter()
                    .map(|row| downloads_list::row(row, Fit::Card, &on_intent, window, cx)),
            );
        let clear = any_ended.then(|| {
            let on_intent = on_intent.clone();
            Button::new("clear-downloads")
                .label("Clear list")
                .variant(ButtonVariant::Outline)
                .size(ButtonSize::Sm)
                .tooltip("Your files stay on your computer", None::<SharedString>)
                .on_click(move |_, window, cx| on_intent(Intent::ClearDownloads, window, cx))
        });
        // The panel beside the page lists them all, with room to look
        // through them; the page when there is no room beside it.
        let see_all = {
            let on_intent = on_intent.clone();
            Button::new("see-all-downloads")
                .label("See all downloads")
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .tooltip("See all downloads", shortcut)
                .on_click(move |_, window, cx| on_intent(Intent::OpenDownloadsPanel, window, cx))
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

        let card = Popover::new("downloads-card", open)
            .takes_keys(true)
            .title("Downloads")
            .width(px(LIST + 2. * tokens::SPACE_3))
            .offset(point(px(0.), px(TOOL + CARD_GAP)))
            .on_dismiss(move |window, cx| on_intent(Intent::DismissDownloads, window, cx))
            .child(content);
        div()
            .relative()
            .flex_none()
            .opacity(opacity)
            .on_mouse_down(MouseButton::Left, note_press)
            .child(button)
            .child(if end { card.end() } else { card })
    }
}
