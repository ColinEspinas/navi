//! The card that names a space and gives it its mark: for a new space,
//! before it is made, and for a space there is, to change it: the space
//! shown, or the one whose mark's menu asked for it. A folder or a group
//! of the sidebar has the same card, by its row, but for what a space
//! keeps apart.
//!
//! It is fndn's popover, standing by the button that opened it: the button
//! that makes a space, or the space's own mark. The command bar opens it
//! by the mark of the space shown. One row has the mark and the name: the
//! icon, in the space's colour, is a button at the start of the name field
//! that opens the grid of icons, on the side away from the trigger. Under
//! it, a row of the tag colours as dots, the one chosen ringed. Under a
//! line, what the space keeps apart: a switch that makes it a separate
//! space, with sign-ins of its own, and the sites it claims, typed in a
//! field with commas between them. Last, the one action that saves.
//!
//! The name has the keys as the card opens, all of it selected, so that
//! typing replaces it. Enter saves, and Escape or a press outside backs
//! out. Tab goes from the icon to the name, the colours, the switch and
//! the sites, and round again. On the icon, Enter, Space or Down opens the
//! grid, where the arrows go from icon to icon and Enter takes one, the
//! keys going back to the name; on the colours, the arrows choose the
//! colour; on the switch, Space flips it.
//!
//! The card comes as fndn's popovers do, from its trigger, and fades alone
//! under reduced motion. The grid opens as a region does, the card making
//! room for it.

use crate::space_bar::{self, Trigger, color_of, icon_label, icon_of};
use browser_core::{FolderId, SpaceColor, SpaceIcon, SpaceId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Field, InputGroup, Popover, Shape, Switch,
    SwitchSize, TextField, Tooltip, focus,
    motion::{self, Timing},
    tokens,
};
use gpui::{
    App, AppContext as _, Bounds, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    Render, Rgba, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    prelude::FluentBuilder as _, px, size,
};

/// The width of the card: the dots and the action on one line, a gap
/// between them.
const WIDTH: f32 = 306.;
/// The side of an icon of the grid, a small toggle, and between two.
const CELL: f32 = 28.;
const CELL_GAP: f32 = 2.;
/// The icons of a row of the grid: two rows for the thirteen.
const COLUMNS: usize = 7;
/// The room of a colour, as an xs control; the ring of the one chosen, and
/// its dot inside it.
const SWATCH: f32 = 24.;
const RING: f32 = 20.;
const RING_LINE: f32 = 2.;
const DOT: f32 = 12.;
/// What the name field keeps round the button at its start: an xs button
/// in a 32px field.
const LEAD_INSET: f32 = 4.;

/// What the card is open for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Editing {
    /// A space to make.
    New,
    /// This space, to rename and mark anew.
    Space(SpaceId),
    /// This folder or group of the sidebar, to rename and mark anew: a
    /// space's card without what a space keeps apart.
    Folder(FolderId),
}

/// What a space keeps apart from the others, as the card shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Apart {
    /// It is a separate space: what sites store for its tabs is its own.
    pub separate: bool,
    /// The sites it claims, as the user typed them: by commas or spaces.
    pub sites: String,
}

impl Apart {
    /// The sites typed, one by one.
    pub fn typed_sites(&self) -> impl Iterator<Item = &str> {
        self.sites
            .split([',', ' ', ';', '\n'])
            .filter(|site| !site.trim().is_empty())
    }
}

/// What the user chose, once they saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    pub editing: Editing,
    /// The name typed, as typed: the session has a blank name stand for
    /// one of its own.
    pub name: String,
    pub icon: SpaceIcon,
    pub color: Option<SpaceColor>,
    pub apart: Apart,
}

pub enum SpacePopoverEvent {
    /// The user saved, or backed out with nothing.
    Closed(Option<Chosen>),
}

/// Where the keys are in the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// The button of the icon.
    Icon,
    Name,
    /// The grid of icons, open.
    Icons,
    Colors,
    /// The switch of a separate space.
    Separate,
    /// The field of the sites it claims.
    Sites,
    /// The button that creates the space, or saves it.
    Save,
}

impl Stop {
    /// Where Tab goes from here, or Shift-Tab when `back`, in the card of
    /// a folder, which has no switch nor sites: past them.
    fn next_in(self, back: bool, folder: bool) -> Stop {
        let mut next = self.next(back);
        while folder && matches!(next, Stop::Separate | Stop::Sites) {
            next = next.next(back);
        }
        next
    }

    /// Where Tab goes from here, or Shift-Tab when `back`: through the card
    /// as it reads, from the icon and the name to the button, and round.
    fn next(self, back: bool) -> Stop {
        match (self, back) {
            (Stop::Icon, false) | (Stop::Colors, true) | (Stop::Icons, false) => Stop::Name,
            (Stop::Name, false) | (Stop::Separate, true) => Stop::Colors,
            (Stop::Colors, false) | (Stop::Sites, true) => Stop::Separate,
            (Stop::Separate, false) | (Stop::Save, true) => Stop::Sites,
            (Stop::Sites, false) | (Stop::Icon, true) => Stop::Save,
            (Stop::Save, false) | (Stop::Name, true) | (Stop::Icons, true) => Stop::Icon,
        }
    }
}

/// The place of the next icon of the grid from `at`, a key having gone
/// that way: across a row and on to the next, or up and down a column.
fn step_in_grid(at: usize, key: &str, count: usize) -> usize {
    let last = count.saturating_sub(1);
    match key {
        "left" => at.saturating_sub(1),
        "right" => (at + 1).min(last),
        "up" => at.checked_sub(COLUMNS).unwrap_or(at),
        "down" => Some(at + COLUMNS)
            .filter(|below| *below <= last)
            .unwrap_or(at),
        "home" => 0,
        "end" => last,
        _ => at,
    }
}

/// The colours in their row: none first, then the palette.
fn colors() -> impl Iterator<Item = Option<SpaceColor>> {
    std::iter::once(None).chain(SpaceColor::ALL.into_iter().map(Some))
}

/// The colour a key chooses from `color` in the row, round from one end to
/// the other, as a group of radio buttons does.
fn step_in_colors(color: Option<SpaceColor>, key: &str) -> Option<SpaceColor> {
    let all: Vec<_> = colors().collect();
    let at = all.iter().position(|each| *each == color).unwrap_or(0);
    let count = all.len();
    let to = match key {
        "left" | "up" => (at + count - 1) % count,
        "right" | "down" => (at + 1) % count,
        "home" => 0,
        "end" => count - 1,
        _ => at,
    };
    all[to]
}

pub struct SpacePopover {
    editing: Option<Editing>,
    /// What the card was last open for: it keeps its words while it fades.
    last: Editing,
    /// What it may stand by, the first that is drawn taken.
    triggers: Vec<Trigger>,
    /// What it stood by in the last frame, and where that was: it stays
    /// there while it fades, and when that is no longer drawn.
    stood: Option<(Trigger, Bounds<Pixels>)>,
    name: Entity<TextField>,
    /// The card's own, for the keys when they are not in the name.
    focus: FocusHandle,
    icon: SpaceIcon,
    color: Option<SpaceColor>,
    /// The space is to be a separate one.
    separate: bool,
    /// The sites it claims, with commas between them.
    sites: Entity<TextField>,
    icons_open: bool,
    /// The icon the keys are on in the grid, by its place.
    highlighted: usize,
    /// Where the keys were last sent in the card.
    stop: Stop,
}

impl EventEmitter<SpacePopoverEvent> for SpacePopover {}

impl SpacePopover {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            editing: None,
            last: Editing::New,
            triggers: Vec::new(),
            stood: None,
            name: cx.new(|cx| TextField::new(window, cx)),
            focus: cx.focus_handle(),
            icon: SpaceIcon::default(),
            color: None,
            separate: false,
            sites: cx.new(|cx| TextField::new(window, cx).placeholder("github.com, figma.com")),
            icons_open: false,
            highlighted: 0,
            stop: Stop::Name,
        }
    }

    /// What the card is open for, while it is.
    pub fn editing(&self) -> Option<Editing> {
        self.editing
    }

    /// Opens the card for `editing`, by the first of `triggers` that is
    /// drawn, with the name, the icon, the colour and what the space keeps
    /// apart that it starts on. An empty name stands for `suggested`.
    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        editing: Editing,
        name: &str,
        suggested: &str,
        icon: SpaceIcon,
        color: Option<SpaceColor>,
        apart: Apart,
        triggers: Vec<Trigger>,
        cx: &mut Context<Self>,
    ) {
        self.separate = apart.separate;
        self.sites
            .update(cx, |field, cx| field.set_text(apart.sites, cx));
        let reopened = self.editing.is_some();
        self.editing = Some(editing);
        self.last = editing;
        self.triggers = triggers;
        // Closed, it starts again by its new trigger; open, it moves there.
        if !reopened {
            self.stood = None;
        }
        self.icon = icon;
        self.color = color;
        self.icons_open = false;
        self.stop = Stop::Name;
        let (name, suggested) = (name.to_string(), suggested.to_string());
        self.name.update(cx, |field, cx| {
            field.set_placeholder(suggested, cx);
            field.set_text(name, cx);
            field.select_all(cx);
        });
        cx.notify();
    }

    /// Closes the card, saying what the user chose if they saved.
    pub fn close(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.take() else {
            return;
        };
        self.icons_open = false;
        let chosen = save.then(|| Chosen {
            editing,
            name: self.name.read(cx).text().to_string(),
            icon: self.icon,
            color: self.color,
            apart: Apart {
                separate: self.separate,
                sites: self.sites.read(cx).text().to_string(),
            },
        });
        cx.emit(SpacePopoverEvent::Closed(chosen));
        cx.notify();
    }

    /// Gives the keys to where they were in the card, unless they are there.
    pub fn take_keys(&self, window: &mut Window, cx: &mut App) {
        let focus = match self.stop {
            Stop::Name => self.name.read(cx).focus_handle(cx),
            Stop::Sites => self.sites.read(cx).focus_handle(cx),
            _ => self.focus.clone(),
        };
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
    }

    /// Where the keys are now: in a field when the pointer put them there,
    /// wherever they were sent last otherwise.
    fn stop_now(&self, window: &Window, cx: &App) -> Stop {
        if self.name.read(cx).focus_handle(cx).is_focused(window) {
            Stop::Name
        } else if self.sites.read(cx).focus_handle(cx).is_focused(window) {
            Stop::Sites
        } else {
            self.stop
        }
    }

    fn go(&mut self, stop: Stop, window: &mut Window, cx: &mut Context<Self>) {
        self.stop = stop;
        if stop != Stop::Icons {
            self.icons_open = false;
        }
        self.take_keys(window, cx);
        cx.notify();
    }

    fn icon_at(&self) -> usize {
        SpaceIcon::ALL
            .iter()
            .position(|each| *each == self.icon)
            .unwrap_or(0)
    }

    /// Opens or closes the grid of icons; the keys go into it when they
    /// opened it.
    fn toggle_icons(&mut self, with_keys: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.icons_open = !self.icons_open;
        self.highlighted = self.icon_at();
        if with_keys && self.icons_open {
            self.go(Stop::Icons, window, cx);
        } else if !self.icons_open && self.stop == Stop::Icons {
            self.go(Stop::Icon, window, cx);
        }
        cx.notify();
    }

    fn choose_icon(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(icon) = SpaceIcon::ALL.get(at) {
            self.icon = *icon;
        }
        self.icons_open = false;
        // Back to the name, where Enter saves.
        if self.stop == Stop::Icons {
            self.go(Stop::Name, window, cx);
        }
        cx.notify();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_none() {
            return;
        }
        let held = self.card_key(event, window, cx);
        // No key reaches what is under the card, but one that types in its
        // fields: the system makes the text of a key only when the window
        // lets it through.
        if held || !fndn::types_text(event, window) {
            cx.stop_propagation();
        }
    }

    /// Does what a key does in the card, saying whether it did anything.
    fn card_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = event.keystroke.key.as_str();
        let modifiers = &event.keystroke.modifiers;
        let plain = !(modifiers.control || modifiers.alt || modifiers.platform);
        let stop = self.stop_now(window, cx);
        match (stop, key) {
            // Escape closes the grid first, then the card.
            (_, "escape") if self.icons_open => {
                self.icons_open = false;
                if stop == Stop::Icons {
                    self.go(Stop::Icon, window, cx);
                }
                cx.notify();
            }
            (_, "escape") => self.close(false, cx),
            (_, "tab") if !modifiers.control => {
                let folder = matches!(self.last, Editing::Folder(_));
                self.go(stop.next_in(modifiers.shift, folder), window, cx)
            }
            (Stop::Icon, "enter" | "space" | "down") if plain => {
                self.toggle_icons(true, window, cx)
            }
            (Stop::Icons, "enter" | "space") if plain => {
                self.choose_icon(self.highlighted, window, cx)
            }
            (Stop::Icons, "left" | "right" | "up" | "down" | "home" | "end") if plain => {
                self.highlighted = step_in_grid(self.highlighted, key, SpaceIcon::ALL.len());
                cx.notify();
            }
            (Stop::Colors, "left" | "right" | "up" | "down" | "home" | "end") if plain => {
                self.color = step_in_colors(self.color, key);
                cx.notify();
            }
            (Stop::Separate, "space") if plain => {
                self.separate = !self.separate;
                cx.notify();
            }
            (Stop::Save, "space") if plain => self.close(true, cx),
            (_, "enter") if plain => self.close(true, cx),
            _ => return false,
        }
        true
    }

    /// The trigger the card stands by this frame: the first of its own that
    /// was drawn, or else where it stood.
    fn place(&mut self, window: &Window, cx: &App) -> Option<(Trigger, Bounds<Pixels>)> {
        let drawn = self.triggers.iter().find_map(|trigger| {
            space_bar::drawn(*trigger, window, cx).map(|bounds| (*trigger, bounds))
        });
        if self.editing.is_some() {
            self.stood = drawn.or(self.stood);
        }
        self.stood
    }

    /// The icon of the space as it is being marked, as a button that opens
    /// the grid: in its colour, pressed while the grid is open.
    fn mark_button(&self, stop: Stop, cx: &mut Context<Self>) -> Button {
        let tint = self.color.map(|color| color_of(color, cx.theme()));
        let button =
            Button::new("space-popover-icon")
                .icon(icon_of(self.icon))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Xs)
                .shape(Shape::Rounded)
                .open(self.icons_open)
                .tab_stop(false)
                .focused(stop == Stop::Icon)
                .tooltip("Icon", None::<SharedString>)
                .on_click(cx.listener(|card, _: &ClickEvent, window, cx| {
                    card.toggle_icons(false, window, cx)
                }));
        match tint {
            Some(tint) => button.icon_color(tint),
            None => button.muted(),
        }
    }

    /// The grid of icons, the one chosen pressed and in the colour.
    fn grid(&self, stop: Stop, cx: &mut Context<Self>) -> impl IntoElement {
        let tint = self.color.map(|color| color_of(color, cx.theme()));
        let cells = SpaceIcon::ALL.into_iter().enumerate().map(|(at, icon)| {
            let chosen = icon == self.icon;
            let cell = Button::new(("space-popover-icons", at))
                .icon(icon_of(icon))
                .variant(ButtonVariant::Ghost)
                .size(ButtonSize::Sm)
                .shape(Shape::Rounded)
                .muted()
                .open(chosen)
                .tab_stop(false)
                .focused(stop == Stop::Icons && self.highlighted == at)
                .tooltip(icon_label(icon), None::<SharedString>)
                .on_click(cx.listener(move |card, _: &ClickEvent, window, cx| {
                    card.choose_icon(at, window, cx)
                }));
            match tint.filter(|_| chosen) {
                Some(tint) => cell.icon_color(tint),
                None => cell,
            }
        });
        div()
            .flex()
            .flex_wrap()
            .gap(px(CELL_GAP))
            .w(px(COLUMNS as f32 * CELL + (COLUMNS - 1) as f32 * CELL_GAP))
            .children(cells)
    }

    /// The row of colours, as dots: the one chosen ringed in its colour, and
    /// in the accent's focus ring while the keys are on the row.
    fn swatches(
        &self,
        stop: Stop,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.theme().colors();
        let dots = colors().enumerate().map(|(at, color)| {
            // The hover fades, as a ghost button's does.
            let (hovered, on_hover) = motion::hover(("space-popover-color-hover", at), window, cx);
            let chosen = color == self.color;
            let hue: Option<Rgba> = color.map(|color| color_of(color, cx.theme()));
            let label: SharedString = color.map_or("No colour", SpaceColor::label).into();
            let ring = if chosen {
                hue.unwrap_or(palette.ink_2)
            } else {
                Rgba {
                    a: 0.,
                    ..palette.ink
                }
            };
            // No colour is a dot left empty.
            let dot = match hue {
                Some(hue) => div().size(px(DOT)).rounded_full().bg(hue),
                None => div()
                    .size(px(DOT))
                    .rounded_full()
                    .border(px(1.5))
                    .border_color(palette.line_strong),
            };
            div()
                .id(("space-popover-color", at))
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(SWATCH))
                .rounded_full()
                .cursor_pointer()
                .bg(motion::faded(palette.hover, hovered))
                .on_hover(on_hover)
                .active(|swatch| swatch.bg(palette.hover_2))
                .tooltip(move |_, cx| Tooltip::build(label.clone(), None, cx))
                .on_click(cx.listener(move |card, _: &ClickEvent, _, cx| {
                    card.color = color;
                    cx.notify();
                }))
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(px(RING))
                        .rounded_full()
                        .border(px(RING_LINE))
                        .border_color(ring)
                        .child(dot)
                        // fndn's focus ring, round the ring of the colour.
                        .when(chosen && stop == Stop::Colors, |ring| {
                            ring.child(focus::bordered_ring(RING / 2., RING_LINE, palette.accent))
                        }),
                )
        });
        // The dots start under the icon of the name: their middles line up.
        div()
            .flex()
            .items_center()
            .ml(px(LEAD_INSET))
            .children(dots)
    }

    /// What the space keeps apart, under a line: the switch of a separate
    /// space, as a row of settings has it, and the field of the sites it
    /// claims.
    fn apart(&self, stop: Stop, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.theme().colors();
        let card = cx.entity().downgrade();
        let switch = Switch::new("space-popover-separate", self.separate)
            .size(SwitchSize::Sm)
            .tab_stop(false)
            .focused(stop == Stop::Separate)
            .on_change(move |on, _, cx| {
                card.update(cx, |card, cx| {
                    card.separate = on;
                    card.stop = Stop::Separate;
                    cx.notify();
                })
                .ok();
            });
        let switch = div().flex().flex_none().child(switch);
        let separate = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(tokens::SPACE_3))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .gap(px(2.))
                    .child(div().text_color(palette.ink).child("Separate sign-ins"))
                    .child(
                        div()
                            .text_size(px(tokens::TEXT_XS))
                            .text_color(palette.ink_2)
                            .child("Cookies and site data of its own"),
                    ),
            )
            .child(switch);
        let sites_focus = self.sites.read(cx).focus_handle(cx);
        let sites = Field::new(
            "space-popover-sites-label",
            "Sites to open here",
            InputGroup::new("space-popover-sites", self.sites.clone()),
        )
        .focus(&sites_focus)
        .helper("Their links from other apps and from new tabs open in this space.");
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .mt(px(tokens::SPACE_3))
            .pt(px(tokens::SPACE_3))
            .border_t_1()
            .border_color(palette.line_soft)
            .child(separate)
            .child(sites)
    }
}

impl Render for SpacePopover {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The card is drawn once a frame, before the buttons it may stand
        // by say where they are.
        space_bar::start_frame(window, cx);
        let open = self.editing.is_some();
        // Nothing to stand by was ever drawn: it stands under the top corner
        // of the window, where the tabs start.
        let (trigger, bounds) = match self.place(window, cx) {
            Some((trigger, bounds)) => (Some(trigger), bounds),
            None => (
                None,
                Bounds::new(point(px(12.), px(40.)), size(px(0.), px(0.))),
            ),
        };
        // Its trigger stays pressed while it is open.
        space_bar::set_open(if open { trigger } else { None }, window, cx);
        let stop = if open {
            self.stop_now(window, cx)
        } else {
            self.stop
        };
        // Near the bottom of the window, as the row of marks is, it rises
        // over its trigger, and the grid opens above the name: what is under
        // the pointer stays where it is.
        let above = bounds.center().y > window.viewport_size().height / 2.;

        let room = motion::follow(
            "space-popover-icons-room",
            if self.icons_open { 1. } else { 0. },
            Timing::REVEAL,
            window,
            cx,
        );
        let fade = motion::follow(
            "space-popover-icons-fade",
            if self.icons_open { 1. } else { 0. },
            Timing::BASE,
            window,
            cx,
        );
        let rows = SpaceIcon::ALL.len().div_ceil(COLUMNS) as f32;
        let grid_height = rows * CELL + (rows - 1.) * CELL_GAP + tokens::SPACE_2;
        let grid = (room > 0. || self.icons_open).then(|| {
            let inner = div()
                .absolute()
                .left(px(LEAD_INSET))
                .map(|inner| {
                    if above {
                        inner.bottom_0().pb(px(tokens::SPACE_2))
                    } else {
                        inner.top_0().pt(px(tokens::SPACE_2))
                    }
                })
                .child(self.grid(stop, cx));
            // Clipped while it opens or closes only: open, the focus ring of an
            // icon reaches past it.
            div()
                .relative()
                .when(room < 1., |region| region.overflow_hidden())
                .h(px(grid_height * room))
                .opacity(fade)
                .child(inner)
        });

        let (before, after) = if above { (grid, None) } else { (None, grid) };
        let field = InputGroup::new("space-popover-name", self.name.clone())
            .lead(self.mark_button(stop, cx));
        let action = match self.last {
            Editing::New => "Create",
            Editing::Space(_) | Editing::Folder(_) => "Save",
        };
        let save = Button::new("space-popover-save")
            .label(action)
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .tab_stop(false)
            .focused(stop == Stop::Save)
            .on_click(cx.listener(|card, _: &ClickEvent, _, cx| card.close(true, cx)));
        let colors = div()
            .flex()
            .items_center()
            .pt(px(tokens::SPACE_2))
            .child(self.swatches(stop, window, cx));
        let footer = div()
            .flex()
            .items_center()
            .justify_end()
            .pt(px(tokens::SPACE_4))
            .child(save);

        // A press on the button that opened the card is the button's: it
        // closes the card itself, as a trigger does.
        let toggles = self.last == Editing::New && trigger == Some(Trigger::NewSpace);
        let dismiss = cx.entity().downgrade();
        // The card's own keys are held by a part of it that takes no room:
        // a press on the card would give them to the whole of it, out of
        // the name.
        let card = div()
            .id("space-popover")
            .on_key_down(cx.listener(Self::key_down))
            .flex()
            .flex_col()
            .child(div().track_focus(&self.focus))
            .children(before)
            .child(field)
            .children(after)
            .child(colors)
            .when(!matches!(self.last, Editing::Folder(_)), |card| {
                card.child(self.apart(stop, cx))
            })
            .child(footer);
        div().child(
            Popover::new("space-popover-surface", open)
                .attach(bounds)
                .when(above, Popover::above)
                .width(px(WIDTH))
                .on_dismiss(move |window, cx| {
                    if toggles && bounds.contains(&window.mouse_position()) {
                        return;
                    }
                    dismiss.update(cx, |card, cx| card.close(false, cx)).ok();
                })
                .child(card),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_round_the_card_both_ways() {
        let mut stop = Stop::Icon;
        let mut seen = Vec::new();
        for _ in 0..6 {
            seen.push(stop);
            stop = stop.next(false);
        }
        let round = [
            Stop::Icon,
            Stop::Name,
            Stop::Colors,
            Stop::Separate,
            Stop::Sites,
            Stop::Save,
        ];
        assert_eq!(seen, round);
        assert_eq!(stop, Stop::Icon);
        for stop in round {
            assert_eq!(stop.next(false).next(true), stop);
        }
        // Out of the grid, forward to the name, back to its button.
        assert_eq!(Stop::Icons.next(false), Stop::Name);
        assert_eq!(Stop::Icons.next(true), Stop::Icon);
    }

    #[test]
    fn a_folder_s_card_has_no_switch_nor_sites_to_tab_to() {
        let mut stop = Stop::Icon;
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen.push(stop);
            stop = stop.next_in(false, true);
        }
        assert_eq!(seen, [Stop::Icon, Stop::Name, Stop::Colors, Stop::Save]);
        assert_eq!(stop, Stop::Icon);
        assert_eq!(Stop::Save.next_in(true, true), Stop::Colors);
    }

    #[test]
    fn the_sites_typed_are_read_one_by_one_whatever_parts_them() {
        let apart = Apart {
            separate: false,
            sites: " github.com,figma.com  linear.app;; ,".into(),
        };
        assert_eq!(
            apart.typed_sites().collect::<Vec<_>>(),
            ["github.com", "figma.com", "linear.app"]
        );
        assert_eq!(Apart::default().typed_sites().count(), 0);
    }

    #[test]
    fn the_arrows_go_through_the_grid_and_stop_at_its_edges() {
        let count = SpaceIcon::ALL.len();
        assert_eq!(step_in_grid(0, "left", count), 0);
        assert_eq!(step_in_grid(0, "right", count), 1);
        assert_eq!(step_in_grid(6, "right", count), 7, "on to the next row");
        assert_eq!(step_in_grid(2, "down", count), 2 + COLUMNS);
        assert_eq!(step_in_grid(2 + COLUMNS, "up", count), 2);
        assert_eq!(step_in_grid(2, "up", count), 2);
        // A last row that is shorter has nothing under the first's end.
        assert_eq!(step_in_grid(6, "down", 2 * COLUMNS - 1), 6);
        assert_eq!(step_in_grid(count - 1, "right", count), count - 1);
        assert_eq!(step_in_grid(5, "end", count), count - 1);
        assert_eq!(step_in_grid(5, "home", count), 0);
    }

    #[test]
    fn the_arrows_choose_the_colours_round_the_row() {
        assert_eq!(step_in_colors(None, "right"), Some(SpaceColor::ALL[0]));
        assert_eq!(
            step_in_colors(None, "left"),
            SpaceColor::ALL.last().copied()
        );
        assert_eq!(
            step_in_colors(SpaceColor::ALL.last().copied(), "right"),
            None
        );
        assert_eq!(step_in_colors(Some(SpaceColor::ALL[3]), "home"), None);
        assert_eq!(step_in_colors(None, "end"), SpaceColor::ALL.last().copied());
    }
}
