//! The card that names a folder or a group of the sidebar and gives it its
//! mark: an icon of those a space can have, which stands for the folder's
//! own glyph, and a colour, which tints it.
//!
//! It is fndn's popover, 2px under the folder's glyph, its left edge on the
//! glyph's button, which opens it and closes it. The name
//! is changed in the row itself, where it stands, as Rename does: the card
//! holds the rest, in view at once: the fourteen icons in two rows of
//! fndn's small ghost buttons, the chosen one open and in the colour, and
//! the colours as dots, none first, the chosen one ringed. Each choice
//! shows on the folder's row as it is made: there is nothing to save.
//! Enter, or a press outside the card and the row, keeps what is shown;
//! Escape puts back what was.
//!
//! The name in the row has the keys as the card opens, all of it selected.
//! Tab goes from it to the icons and the colours, and back to it; the
//! arrows move among the icons and along the colours, and Enter or Space
//! takes the icon the keys are on.

use crate::{
    space_bar::{self, Trigger, color_of, icon_label, icon_of},
    space_popover::{colors, step_in_colors, step_in_grid, swatch},
};
use browser_core::{FolderId, SpaceColor, SpaceIcon};
use fndn::{ActiveTheme as _, Button, ButtonSize, ButtonVariant, Popover, Shape, tokens};
use gpui::{
    Bounds, ClickEvent, Context, EventEmitter, FocusHandle, FontWeight, InteractiveElement as _,
    IntoElement, KeyDownEvent, ParentElement as _, Pixels, Render, SharedString, Styled as _,
    Window, div, px,
};

/// The width of what the card holds: the row of the nine colours, each in
/// the 24px room of an xs control, which the grid of icons spans as well.
const INNER: f32 = 216.;
/// The width of the card: what it holds and the popover's inset round it.
const WIDTH: f32 = INNER + 2. * tokens::SPACE_3;
/// Between two rows of the grid of icons, small ghost buttons: as far as
/// between two in a row, which spread over the card's width.
const ROW_GAP: f32 = 2.;
/// How far under the glyph's button the card stands: 2px, where a popover
/// stands 6px from its trigger.
const DROP: f32 = 2. - 6.;

/// The mark a folder has when the user gave it none: fndn's folder, which
/// opens and closes with it.
const OWN: SpaceIcon = SpaceIcon::Folder;

/// What the card asks of the folder it is open for.
pub enum FolderCardEvent {
    /// Give it this mark, as the card shows it now.
    Marked(FolderId, Option<SpaceIcon>, Option<SpaceColor>),
    /// The card closed: keep the name typed in the row, or put back the
    /// name and the mark it had, `had`.
    Closed {
        folder: FolderId,
        keep: bool,
        had: (Option<SpaceIcon>, Option<SpaceColor>),
    },
    /// Give the keys back to the name, in the row: Tab went past the card,
    /// or a press in the card came while they were in the name.
    ToName,
}

/// Where the keys are in the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Icons,
    Colors,
}

impl Stop {
    /// Where Tab goes from here, or Shift-Tab when `back`: none, back to
    /// the name in the row.
    fn next(self, back: bool) -> Option<Stop> {
        match (self, back) {
            (Stop::Icons, false) => Some(Stop::Colors),
            (Stop::Colors, true) => Some(Stop::Icons),
            (Stop::Icons, true) | (Stop::Colors, false) => None,
        }
    }

    /// Where Tab from the name comes into the card, or Shift-Tab when
    /// `back`.
    pub fn from_name(back: bool) -> Stop {
        match back {
            false => Stop::Icons,
            true => Stop::Colors,
        }
    }
}

pub struct FolderCard {
    /// The folder it is open for.
    folder: Option<FolderId>,
    /// The mark the folder had as the card opened, put back by Escape.
    had: (Option<SpaceIcon>, Option<SpaceColor>),
    /// Where its row was last drawn: the card stays there while it fades.
    stood: Option<Bounds<Pixels>>,
    /// The card's own, for the keys when they are in it.
    focus: FocusHandle,
    icon: SpaceIcon,
    color: Option<SpaceColor>,
    /// The icon the keys are on in the grid, by its place.
    highlighted: usize,
    stop: Stop,
}

impl EventEmitter<FolderCardEvent> for FolderCard {}

impl FolderCard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            folder: None,
            had: (None, None),
            stood: None,
            focus: cx.focus_handle(),
            icon: OWN,
            color: None,
            highlighted: 0,
            stop: Stop::Icons,
        }
    }

    /// Opens the card for `folder`, with its mark.
    pub fn open(
        &mut self,
        folder: FolderId,
        mark: (Option<SpaceIcon>, Option<SpaceColor>),
        cx: &mut Context<Self>,
    ) {
        self.folder = Some(folder);
        self.had = mark;
        self.stood = None;
        self.icon = mark.0.unwrap_or(OWN);
        self.color = mark.1;
        self.highlighted = self.icon_at();
        self.stop = Stop::Icons;
        cx.notify();
    }

    /// Closes the card, keeping what it shows or putting back what was.
    pub fn close(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some(folder) = self.folder.take() else {
            return;
        };
        cx.emit(FolderCardEvent::Closed {
            folder,
            keep,
            had: self.had,
        });
        cx.notify();
    }

    /// What has the keys when they are in the card.
    pub fn keys(&self) -> FocusHandle {
        self.focus.clone()
    }

    /// Takes the keys from the name, at `stop`.
    pub fn enter(&mut self, stop: Stop, cx: &mut Context<Self>) {
        self.stop = stop;
        cx.notify();
    }

    fn icon_at(&self) -> usize {
        icons().position(|each| each == self.icon).unwrap_or(0)
    }

    fn mark(&self) -> (Option<SpaceIcon>, Option<SpaceColor>) {
        mark_of(self.icon, self.color)
    }

    /// Shows the mark chosen on the folder, as it is chosen.
    fn marked(&mut self, cx: &mut Context<Self>) {
        if let Some(folder) = self.folder {
            let (icon, color) = self.mark();
            cx.emit(FolderCardEvent::Marked(folder, icon, color));
        }
        cx.notify();
    }

    fn choose_icon(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(icon) = icon_in_grid(at) {
            self.icon = icon;
            self.highlighted = at;
        }
        self.marked(cx);
    }

    fn choose_color(&mut self, color: Option<SpaceColor>, cx: &mut Context<Self>) {
        self.color = color;
        self.marked(cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.folder.is_none() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let modifiers = &event.keystroke.modifiers;
        let plain = !(modifiers.control || modifiers.alt || modifiers.platform);
        let stop = self.stop;
        let held = match (stop, key) {
            (_, "escape") => {
                self.close(false, cx);
                true
            }
            (_, "tab") if !modifiers.control => {
                match stop.next(modifiers.shift) {
                    Some(stop) => {
                        self.stop = stop;
                        cx.notify();
                    }
                    None => cx.emit(FolderCardEvent::ToName),
                }
                true
            }
            (Stop::Icons, "enter" | "space") if plain => {
                self.choose_icon(self.highlighted, cx);
                true
            }
            (Stop::Icons, "left" | "right" | "up" | "down" | "home" | "end") if plain => {
                self.highlighted = step_in_grid(self.highlighted, key, SpaceIcon::ALL.len());
                cx.notify();
                true
            }
            (Stop::Colors, "left" | "right" | "up" | "down" | "home" | "end") if plain => {
                self.choose_color(step_in_colors(self.color, key), cx);
                true
            }
            (_, "enter") if plain => {
                self.close(true, cx);
                true
            }
            _ => false,
        };
        // No key the card holds reaches what is under it, nor one that
        // commands.
        if held || !fndn::types_text(event, window) {
            cx.stop_propagation();
        }
    }

    /// The grid of icons, the one chosen open and in the colour.
    fn grid(&self, stop: Option<Stop>, cx: &mut Context<Self>) -> impl IntoElement {
        let tint = self.color.map(|color| color_of(color, cx.theme()));
        let cells = icons().enumerate().map(|(at, icon)| {
            let chosen = icon == self.icon;
            // The folder's own is the folder, as its row shows it.
            let label: SharedString = match icon {
                OWN => "Folder".into(),
                icon => icon_label(icon).into(),
            };
            let cell = Button::new(("folder-card-icons", at))
                .icon(icon_of(icon))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .muted()
                .open(chosen)
                .tab_stop(false)
                .focused(stop == Some(Stop::Icons) && self.highlighted == at)
                .tooltip(label, None::<SharedString>)
                .on_click(cx.listener(move |card, _: &ClickEvent, _, cx| card.choose_icon(at, cx)));
            match tint.filter(|_| chosen) {
                Some(tint) => cell.icon_color(tint),
                None => cell,
            }
        });
        // Seven a row, spread over the card's width.
        div()
            .flex()
            .flex_wrap()
            .justify_between()
            .gap_y(px(ROW_GAP))
            .w(px(INNER))
            .children(cells)
    }

    /// The row of colours, none first.
    fn swatches(
        &self,
        stop: Option<Stop>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let dots: Vec<_> = colors()
            .enumerate()
            .map(|(at, color)| {
                let chosen = color == self.color;
                let pick =
                    cx.listener(move |card, _: &ClickEvent, _, cx| card.choose_color(color, cx));
                swatch(
                    ("folder-card-color", at),
                    color,
                    chosen,
                    chosen && stop == Some(Stop::Colors),
                    pick,
                    window,
                    cx,
                )
            })
            .collect();
        div().flex().items_center().w(px(INNER)).children(dots)
    }
}

/// The mark a folder takes of the icon and the colour chosen: its own icon,
/// the folder, is none of the user's.
fn mark_of(icon: SpaceIcon, color: Option<SpaceColor>) -> (Option<SpaceIcon>, Option<SpaceColor>) {
    ((icon != OWN).then_some(icon), color)
}

/// The icons of the grid: the folder's own first, then those of a space.
fn icons() -> impl Iterator<Item = SpaceIcon> {
    std::iter::once(OWN).chain(SpaceIcon::ALL.into_iter().filter(|icon| *icon != OWN))
}

/// The icon at `at` in the grid.
fn icon_in_grid(at: usize) -> Option<SpaceIcon> {
    icons().nth(at)
}

/// A label over a part of the card: fndn's group label.
fn label(text: &'static str, cx: &gpui::App) -> impl IntoElement {
    div()
        .text_size(px(tokens::TEXT_2XS))
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().colors().ink_2)
        .child(text)
}

impl Render for FolderCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.folder.is_some();
        // By the folder's glyph, where it was last drawn; its row is where
        // a press is not outside it.
        if let Some(bounds) = self
            .folder
            .and_then(|folder| space_bar::drawn(Trigger::Folder(folder), window, cx))
        {
            self.stood = Some(bounds);
        }
        let row = self
            .folder
            .and_then(|folder| space_bar::drawn(Trigger::FolderRow(folder), window, cx))
            .unwrap_or_default();
        let bounds = self.stood.unwrap_or_default();
        // The keys are on a part only while they are in the card, and not
        // in the name in the row.
        let stop = self.stop;
        let keyed = open && self.focus.is_focused(window);
        // The icons and the colours, each under its label: 12px between
        // the two, as the card's inset, 4px under a label, which the
        // controls' own room under it opens out.
        let part = |name: &'static str, cx: &mut Context<Self>| {
            div()
                .flex()
                .flex_col()
                .gap(px(tokens::SPACE_1))
                .child(label(name, cx))
        };
        let icons = part("Icon", cx).child(self.grid(keyed.then_some(stop), cx));
        let colours = part("Colour", cx).child(self.swatches(keyed.then_some(stop), window, cx));
        let card = div()
            .id("folder-card")
            .track_focus(&self.focus)
            // A press in the card, on an icon or a colour, leaves the keys
            // in the name when they were there: typing goes on. It takes
            // them from the card, which the press gave them to, once it is
            // over.
            .capture_any_mouse_down(cx.listener(|card, _, window, cx| {
                if card.folder.is_some() && !card.focus.contains_focused(window, cx) {
                    cx.emit(FolderCardEvent::ToName);
                }
            }))
            .on_key_down(cx.listener(Self::key_down))
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .child(icons)
            .child(colours);
        let dismiss = cx.entity().downgrade();
        div().child(
            Popover::new("folder-card-surface", open)
                .attach(bounds)
                .offset(gpui::point(px(0.), px(DROP)))
                .width(px(WIDTH))
                // A press on the row is not outside: its name is changed
                // there, and its glyph closes the card itself.
                .on_dismiss(move |window, cx| {
                    if row.contains(&window.mouse_position()) {
                        return;
                    }
                    dismiss.update(cx, |card, cx| card.close(true, cx)).ok();
                })
                .child(card),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_from_the_name_through_the_card_and_back_both_ways() {
        // Forward: the name, the icons, the colours, the name.
        let first = Stop::from_name(false);
        assert_eq!(first, Stop::Icons);
        assert_eq!(first.next(false), Some(Stop::Colors));
        assert_eq!(Stop::Colors.next(false), None);
        // Back: the name, the colours, the icons, the name.
        let last = Stop::from_name(true);
        assert_eq!(last, Stop::Colors);
        assert_eq!(last.next(true), Some(Stop::Icons));
        assert_eq!(Stop::Icons.next(true), None);
    }

    #[test]
    fn the_grid_has_every_icon_once_the_folder_s_own_first() {
        let grid: Vec<_> = icons().collect();
        assert_eq!(grid.len(), SpaceIcon::ALL.len());
        assert_eq!(grid[0], OWN);
        for icon in SpaceIcon::ALL {
            assert_eq!(grid.iter().filter(|each| **each == icon).count(), 1);
        }
        assert_eq!(icon_in_grid(0), Some(OWN));
        assert_eq!(icon_in_grid(grid.len()), None);
    }

    #[test]
    fn the_folder_s_own_icon_is_no_mark_of_the_user_s() {
        assert_eq!(mark_of(SpaceIcon::Folder, None), (None, None));
        assert_eq!(
            mark_of(SpaceIcon::Star, Some(SpaceColor::Pink)),
            (Some(SpaceIcon::Star), Some(SpaceColor::Pink))
        );
        assert_eq!(
            mark_of(SpaceIcon::Folder, Some(SpaceColor::Blue)),
            (None, Some(SpaceColor::Blue))
        );
    }
}
