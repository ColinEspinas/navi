//! The command bar: one field to go anywhere, to an address, a search, an
//! open tab or a page visited before. Opened as the command palette, it
//! lists the browser's commands instead.
//!
//! The bar holds what is typed and which row is highlighted. It does not know
//! where its rows come from: the shell offers them for the text, and learns
//! what the user chose.
//!
//! Two things may stand before the text, each as a chip: an image to search
//! with, pasted or dropped, and the engine a bang names, once the bang is
//! typed. The bar still says its text with the bang in it: who reads it
//! need not know of the chip.

use crate::{
    link_drop::{self, ImageZone},
    pictures::{self, Given, Ready},
};
use browser_core::{
    Command, Invocation,
    address::{self, Destination, SearchEngine},
    suggest::{Closed, Suggestion},
};
use engine::PageId;
use fndn::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, Kbd, OptionRow, Spinner, TextField,
    TextFieldEvent, Tooltip, elevation, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    FontWeight, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ObjectFit,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _,
    StyledImage as _, Window, div, img, prelude::FluentBuilder as _, px,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

const WIDTH: f32 = 640.;
/// The row of the field, as fndn's search has it: 40px high, its 14px
/// magnifier 12px from the start, and the text from 34px. The new tab page
/// draws its field, which the bar opens over, to the same measures.
pub const FIELD_HEIGHT: f32 = 40.;
pub const FIELD_INSET: f32 = 12.;
pub const FIELD_ICON: f32 = 14.;
pub const FIELD_GAP: f32 = 8.;
/// The corners of the bar, those of fndn's command palette: the window's.
pub const RADIUS: f32 = tokens::RADIUS_WINDOW;
/// A row: one line, the middle of fndn's option scale, as in its search.
const ROW_HEIGHT: f32 = OptionRow::HEIGHT_MD;
/// The most the list takes, its padding with it, as fndn's search list.
/// With more rows, it scrolls, and the row cut at its foot says so.
const LIST_HEIGHT: f32 = 268.;

/// A chip before the text: the image searched with, or the engine a bang
/// names.
const CHIP_HEIGHT: f32 = 26.;
const CHIP_NAME: f32 = 160.;
/// Said where the text would be, while an image is over a field.
pub const DROP_PROMPT: &str = "Drop to search with this image";
/// The same, in the address field, which a sidebar leaves little room.
pub const DROP_PROMPT_SHORT: &str = "Drop to search";
const SEARCH_IMAGE: &str = "Search with this image";
const IMAGE_PROMPT: &str = "Add words, or press Enter";
const UNREADABLE: &str = "This image can't be read. PNG, JPEG, WebP and GIF work.";

/// What the bar is listing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listing {
    /// Places to go.
    Places,
    /// Commands to run: the command palette.
    Commands,
}

impl Listing {
    fn prompt(self) -> &'static str {
        match self {
            Listing::Places => "Search or enter an address",
            Listing::Commands => "Run a command",
        }
    }
}

pub enum CommandBarEvent {
    /// The text changed: the rows offered for it are out of date.
    Edited,
    Chosen(Suggestion),
    /// The user left the bar without choosing.
    Dismissed,
}

pub struct CommandBar {
    /// Where the icons of sites are kept, for the rows of pages.
    browser: gpui::WeakEntity<crate::browser::Browser>,
    field: Entity<TextField>,
    listing: Listing,
    rows: Vec<Suggestion>,
    /// How many of the rows were offered for the text itself: what comes
    /// after them was put there since, see [`CommandBar::offer_after`].
    offered: usize,
    highlighted: usize,
    /// The chord of each command that has one, shown on its row.
    shortcuts: HashMap<Invocation, SharedString>,
    /// The mods whose commands cannot run in this window now: no view of
    /// theirs runs here and listens for them. Their rows are disabled.
    idle: HashSet<String>,
    /// The image to search with.
    image: Option<Ready>,
    /// An image is being read, and Enter was pressed meanwhile: it is then
    /// searched with as soon as it is ready.
    reading: Option<bool>,
    /// Which image was read last: one given up is not taken in.
    turn: u64,
    /// An image is carried over the field.
    image_over: bool,
    /// The engine a bang named.
    engine: Option<Arc<SearchEngine>>,
    /// What is said over the rows: why an engine is to be picked.
    note: Option<SharedString>,
    /// Why there is no image, for one that could not be read.
    problem: Option<SharedString>,
    /// The text the bar opened with, which the user may not have touched.
    opened_with: String,
}

impl EventEmitter<CommandBarEvent> for CommandBar {}

impl Focusable for CommandBar {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl CommandBar {
    /// Says anew which keys run which commands: they changed.
    pub fn set_shortcuts(&mut self, shortcuts: HashMap<Invocation, SharedString>) {
        self.shortcuts = shortcuts;
    }

    /// Says which mods' commands cannot run here now: see
    /// [`CommandBar::idle`].
    pub fn set_idle(&mut self, idle: HashSet<String>) {
        self.idle = idle;
    }

    /// Whether the row cannot be chosen: it runs the command of a mod none
    /// of whose views here takes it.
    fn is_idle(&self, row: &Suggestion) -> bool {
        match row {
            Suggestion::Entry(entry) => entry
                .runs
                .of_a_mod()
                .is_some_and(|(id, _)| self.idle.contains(id)),
            _ => false,
        }
    }

    pub fn new(
        browser: gpui::WeakEntity<crate::browser::Browser>,
        shortcuts: HashMap<Invocation, SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let bar = cx.weak_entity();
        let field = cx.new(|cx| {
            TextField::new(window, cx)
                .placeholder(Listing::Places.prompt())
                .on_pasted(pictures::is_pasted, {
                    let bar = bar.clone();
                    move |item, _, cx| {
                        let _ = bar.update(cx, |bar, cx| {
                            if let Some(given) = pictures::pasted(&item) {
                                bar.take_image(given, None, cx);
                            }
                        });
                    }
                })
                .on_backspace_at_start(move |_, cx| {
                    let _ = bar.update(cx, |bar, cx| bar.take_chip_away(cx));
                })
        });
        cx.subscribe(&field, |bar, _, event, cx| match event {
            TextFieldEvent::Changed => bar.typed(cx),
        })
        .detach();
        Self {
            browser,
            field,
            listing: Listing::Places,
            rows: Vec::new(),
            offered: 0,
            highlighted: 0,
            shortcuts,
            idle: HashSet::new(),
            image: None,
            reading: None,
            turn: 0,
            image_over: false,
            engine: None,
            note: None,
            opened_with: String::new(),
            problem: None,
        }
    }

    /// Starts the bar over for `listing`, with `text` selected so that
    /// typing replaces it.
    pub fn reset(&mut self, listing: Listing, text: &str, cx: &mut Context<Self>) {
        self.listing = listing;
        self.forget_image();
        self.engine = None;
        self.opened_with = text.to_string();
        self.field.update(cx, |field, cx| {
            field.set_text(text.to_string(), cx);
            field.select_all(cx);
        });
        self.follow_prompt(cx);
    }

    /// What is typed, with the bang the engine's chip stands for, and
    /// without what the field completes it with.
    pub fn text(&self, cx: &App) -> String {
        let text = self.field.read(cx).typed();
        match &self.engine {
            Some(engine) => format!("!{} {text}", engine.bang),
            None => text.to_string(),
        }
    }

    /// Whether what is typed may be completed: see
    /// [`TextField::takes_completion`].
    pub fn takes_completion(&self, cx: &App) -> bool {
        self.field.read(cx).takes_completion()
    }

    /// Shows `rest` after what is typed, for the user to take or type over,
    /// or nothing any more.
    pub fn complete(&mut self, rest: &str, cx: &mut Context<Self>) {
        self.field.update(cx, |field, cx| field.complete(rest, cx));
    }

    /// Whether an engine was named and nothing to search on it yet: there
    /// is nowhere to go.
    pub fn awaits_words(&self, cx: &App) -> bool {
        self.engine.is_some() && self.field.read(cx).text().trim().is_empty()
    }

    /// The image to search with, once it is read.
    pub fn image(&self) -> Option<&Ready> {
        self.image.as_ref()
    }

    /// Whether the bar has an image, read or being read.
    pub fn has_image(&self) -> bool {
        self.image.is_some() || self.reading.is_some()
    }

    fn forget_image(&mut self) {
        self.image = None;
        self.reading = None;
        self.turn += 1;
        self.note = None;
        self.problem = None;
        self.image_over = false;
    }

    /// Says whether an image is carried over the field.
    pub fn set_image_over(&mut self, over: bool, cx: &mut Context<Self>) {
        if self.image_over != over {
            self.image_over = over;
            cx.notify();
        }
    }

    /// Takes an image to search with, in place of the one there. It is read
    /// away from the window's thread, as `page` has it for one of a page.
    pub fn take_image(&mut self, given: Given, page: Option<PageId>, cx: &mut Context<Self>) {
        // A command is not searched for.
        let Some(browser) = self
            .browser
            .upgrade()
            .filter(|_| self.listing == Listing::Places)
        else {
            return;
        };
        self.forget_image();
        self.reading = Some(false);
        // The words that go with the image are the ones typed.
        self.complete("", cx);
        // The address of the page in view, there since the bar opened, is no
        // word of the user's: it would be sent to the engine with the image.
        if !self.opened_with.is_empty() && self.field.read(cx).text() == self.opened_with {
            self.field.update(cx, |field, cx| field.set_text("", cx));
        }
        let turn = self.turn;
        let engine = browser.read(cx).engine().clone();
        cx.spawn(async move |bar, cx| {
            let ready = pictures::read(given, page, &engine, cx).await;
            let _ = bar.update(cx, |bar, cx| bar.image_read(turn, ready, cx));
        })
        .detach();
        self.follow_prompt(cx);
        cx.emit(CommandBarEvent::Edited);
    }

    fn image_read(&mut self, turn: u64, ready: Option<Ready>, cx: &mut Context<Self>) {
        if turn != self.turn {
            return;
        }
        let entered = self.reading.take() == Some(true);
        match ready {
            Some(ready) => self.image = Some(ready),
            None => self.problem = Some(UNREADABLE.into()),
        }
        self.follow_prompt(cx);
        cx.emit(CommandBarEvent::Edited);
        if entered && self.image.is_some() {
            // Once the rows for the image are there. Where an engine is to
            // be picked first, Enter was not for any of them.
            let bar = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = bar.update(cx, |bar, cx| {
                    if bar.note.is_none() {
                        bar.choose(0, cx);
                    }
                });
            });
        }
    }

    fn take_image_away(&mut self, cx: &mut Context<Self>) {
        self.forget_image();
        self.follow_prompt(cx);
        cx.emit(CommandBarEvent::Edited);
    }

    /// Takes away the chip next to the text.
    fn take_chip_away(&mut self, cx: &mut Context<Self>) {
        if self.engine.take().is_some() {
            self.follow_prompt(cx);
            cx.emit(CommandBarEvent::Edited);
        } else if self.has_image() {
            self.take_image_away(cx);
        }
    }

    /// The text changed: a bang typed at its start, a space after it,
    /// becomes the chip of its engine.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        if self.engine.is_none()
            && self.listing == Listing::Places
            && let Some(browser) = self.browser.upgrade()
        {
            let text = self.field.read(cx).text().to_string();
            let named = address::leading_bang(&text, browser.read(cx).search())
                .map(|(engine, rest)| (engine, text.len() - rest.len()));
            if let Some((engine, length)) = named {
                self.engine = Some(engine);
                self.field
                    .update(cx, |field, cx| field.take_start(length, cx));
                self.follow_prompt(cx);
            }
        }
        cx.emit(CommandBarEvent::Edited);
    }

    /// The empty field says what goes in it, with what stands before it.
    fn follow_prompt(&self, cx: &mut Context<Self>) {
        let prompt: SharedString = match &self.engine {
            _ if self.has_image() => IMAGE_PROMPT.into(),
            Some(engine) => format!("Search {}", engine.name).into(),
            None => self.listing.prompt().into(),
        };
        self.field
            .update(cx, |field, cx| field.set_placeholder(prompt, cx));
        cx.notify();
    }

    /// Says `note` over the rows, or nothing.
    pub fn set_note(&mut self, note: Option<String>, cx: &mut Context<Self>) {
        self.note = note.map(Into::into);
        cx.notify();
    }

    /// Replaces the rows offered. The first one is highlighted: it is what
    /// Enter does.
    pub fn offer(&mut self, rows: Vec<Suggestion>, cx: &mut Context<Self>) {
        self.offered = rows.len();
        self.rows = rows;
        self.highlighted = 0;
        cx.notify();
    }

    /// Puts `rows` after those offered, for the same text, in place of the
    /// rows put there before. The highlight stays where it is, as the user
    /// may have moved it since, or goes to the last row when its own is no
    /// more.
    pub fn offer_after(
        &mut self,
        rows: impl IntoIterator<Item = Suggestion>,
        cx: &mut Context<Self>,
    ) {
        self.rows.truncate(self.offered);
        self.rows.extend(rows);
        self.highlighted = self.highlighted.min(self.rows.len().saturating_sub(1));
        cx.notify();
    }

    fn highlight(&mut self, row: usize, cx: &mut Context<Self>) {
        if row < self.rows.len() && row != self.highlighted {
            self.highlighted = row;
            cx.notify();
        }
    }

    fn choose(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(suggestion) = self.rows.get(row).filter(|row| !self.is_idle(row)) {
            cx.emit(CommandBarEvent::Chosen(suggestion.clone()));
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let count = self.rows.len();
        match (keystroke.key.as_str(), modifiers.shift) {
            ("escape", _) => cx.emit(CommandBarEvent::Dismissed),
            ("enter", _) if self.reading.is_some() => self.reading = Some(true),
            ("enter", _) => self.choose(self.highlighted, cx),
            ("down", _) | ("tab", false) if count > 0 => {
                self.highlight((self.highlighted + 1) % count, cx)
            }
            ("up", _) | ("tab", true) if count > 0 => {
                self.highlight((self.highlighted + count - 1) % count, cx)
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> OptionRow {
        let shortcut = match &self.rows[index] {
            Suggestion::Run(command) => self.shortcuts.get(&Invocation::Command(*command)).cloned(),
            Suggestion::Entry(entry) => self.shortcuts.get(&entry.runs).cloned(),
            _ => None,
        };
        let idle = self.is_idle(&self.rows[index]);
        let (icon, text, description) = match &self.rows[index] {
            Suggestion::Run(command) => (
                command_icon(*command),
                command.label().to_string(),
                String::new(),
            ),
            // A mod's row says which mod adds it, and when it cannot run.
            Suggestion::Entry(entry) => (
                invocation_icon(&entry.runs),
                entry.title.clone(),
                if idle {
                    format!("{} · Not running", entry.source)
                } else {
                    entry.source.clone()
                },
            ),
            Suggestion::Go(Destination::Address(url)) => (
                IconName::Globe,
                address::display(url).to_string(),
                "Open address".to_string(),
            ),
            Suggestion::Go(Destination::Search { query, engine }) => (
                IconName::MagnifyingGlass,
                query.clone(),
                format!("Search {}", engine.name),
            ),
            // The words are the search when they go with the image, and the
            // row says so when they do not.
            Suggestion::SearchImage { engine, words } => {
                let with_words = engine.takes_words_with_image() && !words.is_empty();
                let (text, description) = if with_words {
                    (words.clone(), format!("{SEARCH_IMAGE} · {}", engine.name))
                } else if words.is_empty() {
                    (SEARCH_IMAGE.to_string(), engine.name.clone())
                } else {
                    let said = format!("{} · without the words", engine.name);
                    (SEARCH_IMAGE.to_string(), said)
                };
                (IconName::Image, text, description)
            }
            Suggestion::SwitchToTab {
                title,
                url,
                elsewhere,
                ..
            } => (
                IconName::Browsers,
                title.clone(),
                match elsewhere {
                    true => format!("Other window · {}", address::display(url)),
                    false => format!("Switch to tab · {}", address::display(url)),
                },
            ),
            Suggestion::PutInSplit { title, url, .. } => (
                IconName::Browsers,
                title.clone(),
                format!("Put in split view · {}", address::display(url)),
            ),
            Suggestion::Visited { title, url } => {
                let shown = address::display(url).to_string();
                if title.is_empty() {
                    (IconName::ClockCounterClockwise, shown, String::new())
                } else {
                    (IconName::ClockCounterClockwise, title.clone(), shown)
                }
            }
            // What was closed says so, as the history page lists it.
            Suggestion::Reopen(Closed::Tab { title, url, .. }) => (
                IconName::ArrowCounterClockwise,
                title.clone(),
                format!("Recently closed · {}", address::display(url)),
            ),
            Suggestion::Reopen(Closed::Window { label, spaces, .. }) => (
                IconName::AppWindow,
                label.clone(),
                format!("Recently closed · {spaces}"),
            ),
            // A setting says where it is: a section is in the settings.
            Suggestion::Setting(place) => (
                crate::settings_page::section_icon(place.section),
                place.name.to_string(),
                match place.card {
                    None => "Settings".to_string(),
                    Some(_) => format!("Settings · {}", place.section.label()),
                },
            ),
        };
        // A page's row shows its site's icon once one is known.
        let page = match &self.rows[index] {
            Suggestion::Go(Destination::Address(url))
            | Suggestion::SwitchToTab { url, .. }
            | Suggestion::PutInSplit { url, .. }
            | Suggestion::Visited { url, .. }
            | Suggestion::Reopen(Closed::Tab { url, .. }) => Some(url.as_str()),
            Suggestion::SearchImage { engine, .. } => Some(engine.template()),
            _ => None,
        };
        let favicon = page.and_then(|url| {
            let browser = self.browser.upgrade()?;
            browser.read(cx).icons().get(address::site_of(url)).cloned()
        });
        let leading = match favicon {
            Some(favicon) => crate::site_icons::mark(Some(favicon), 14., cx),
            None => Icon::new(icon).size(px(14.)).into_any_element(),
        };
        OptionRow::new(("suggestion", index), text)
            .height(ROW_HEIGHT)
            .leading(leading)
            .description(description)
            // A command shows its chord.
            .when_some(shortcut, |row, keys| row.meta(Kbd::new(keys)))
            .disabled(idle)
            .on_click(cx.listener(move |bar, _, _, cx| bar.choose(index, cx)))
    }

    /// The chip of the image to search with, and the button that takes it
    /// away.
    fn image_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_image() {
            return None;
        }
        let colors = cx.theme().colors();
        let (name, thumb) = match &self.image {
            Some(image) => (
                image.name.clone(),
                img(image.thumb.clone())
                    .size_full()
                    .rounded(px(3.))
                    .object_fit(ObjectFit::Cover)
                    .into_any_element(),
            ),
            None => (
                "Reading image".into(),
                Spinner::new("bar-image-reading")
                    .size(px(12.))
                    .into_any_element(),
            ),
        };
        let remove = div()
            .id("bar-image-remove")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(18.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(|style| style.bg(colors.line_strong))
            .tooltip(|_, cx| Tooltip::build("Remove image", None, cx))
            // The keys stay in the field.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .on_click(cx.listener(|bar, _, _, cx| bar.take_image_away(cx)))
            .child(Icon::new(IconName::X).size(px(10.)).color(colors.ink_2));
        Some(
            chip(cx)
                .px(px(4.))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .w(px(pictures::THUMB.0))
                        .h(px(pictures::THUMB.1))
                        .child(thumb),
                )
                .child(div().max_w(px(CHIP_NAME)).truncate().child(name))
                .child(remove)
                .into_any_element(),
        )
    }

    /// The chip of the engine a bang named.
    fn engine_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let engine = self.engine.as_ref()?;
        let icon = self.browser.upgrade().and_then(|browser| {
            let site = address::site_of(engine.template());
            browser.read(cx).icons().get(site).cloned()
        });
        Some(
            chip(cx)
                .pl(px(5.))
                .pr(px(8.))
                .child(crate::site_icons::mark(icon, 16., cx))
                .child(
                    div()
                        .max_w(px(CHIP_NAME))
                        .truncate()
                        .child(engine.name.clone()),
                )
                .into_any_element(),
        )
    }

    /// What is said over the rows: a problem in red, or why an engine is to
    /// be picked.
    fn said(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let colors = cx.theme().colors();
        let (said, ink, glyph) = match (&self.problem, &self.note) {
            (Some(problem), _) => (problem, colors.red, colors.red),
            (None, Some(note)) => (note, colors.ink_2, colors.ink_3),
            (None, None) => return None,
        };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(8.))
                .py(px(6.))
                .text_size(px(tokens::TEXT_XS))
                .text_color(ink)
                .child(Icon::new(IconName::Info).size(px(14.)).color(glyph))
                .child(div().flex_1().min_w_0().child(said.clone())),
        )
    }
}

/// A chip of the field, empty.
fn chip(cx: &App) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(CHIP_HEIGHT))
        .gap(px(6.))
        .rounded(px(tokens::RADIUS_CHIP))
        .bg(cx.theme().colors().hover_2)
        .text_size(px(tokens::TEXT_XS))
        .font_weight(FontWeight::MEDIUM)
}

impl Render for CommandBar {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = cx.theme().colors();
        let shadows = cx.theme().shadows();
        // The rows share one highlight, which goes where the keys and the
        // pointer send it.
        let bar = cx.weak_entity();
        let rows = (0..self.rows.len()).fold(
            GlideList::new("suggestions", px(ROW_HEIGHT))
                .radius(px(OptionRow::RADIUS))
                .max_height(px(LIST_HEIGHT - 2. * tokens::SPACE_1))
                .highlighted(Some(self.highlighted))
                .on_point(move |row, _, cx| {
                    // The bar outlives the rows it drew.
                    let _ = bar.update(cx, |bar, cx| bar.highlight(row, cx));
                }),
            |list, index| list.row(("suggestion-slot", index), self.row(index, cx)),
        );
        let has_rows = !self.rows.is_empty();
        let said = self.said(cx);
        let chips: Vec<AnyElement> = self
            .image_chip(cx)
            .into_iter()
            .chain(self.engine_chip(cx))
            .collect();
        let over = self.image_over;
        div()
            .id("command-bar")
            .flex()
            .flex_col()
            .w(px(WIDTH))
            .max_w_full()
            .rounded(px(RADIUS))
            .bg(colors.surface)
            .elevated_around(px(RADIUS), elevation(shadows.overlay))
            .on_key_down(cx.listener(Self::key_down))
            // A click in the bar is not a click outside it.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(CommandBarEvent::Dismissed)))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(FIELD_HEIGHT))
                    .px(px(FIELD_INSET))
                    .gap(px(FIELD_GAP))
                    .text_size(px(tokens::TEXT_SM))
                    .when(self.listing == Listing::Places, |field| {
                        field.child(link_drop::image_zone(ImageZone::Bar))
                    })
                    // An image over the field: what it had gives way, where
                    // it is, and comes back when the image leaves.
                    .when(over, |field| field.child(drop_prompt(DROP_PROMPT, cx)))
                    .when(!over && chips.is_empty(), |field| {
                        field.child(
                            // A search, for places and commands alike, as in fndn's
                            // palette: what is listed says which.
                            Icon::new(IconName::MagnifyingGlass)
                                .size(px(FIELD_ICON))
                                .color(colors.ink_3),
                        )
                    })
                    .when(!over, |field| {
                        field
                            .children(chips)
                            .child(div().flex_1().min_w_0().child(self.field.clone()))
                    }),
            )
            .when(has_rows || said.is_some(), |bar| {
                bar.child(
                    div()
                        .p(px(tokens::SPACE_1))
                        .border_t_1()
                        .border_color(colors.line)
                        .children(said)
                        .when(has_rows, |list| list.child(rows)),
                )
            })
            // Over the edge of the whole bar, which nothing of moves.
            .when(over, |bar| bar.child(drop_ring(RADIUS, cx)))
    }
}

/// What a field says while an image is over it, in place of what it had.
pub fn drop_prompt(prompt: &'static str, cx: &App) -> impl IntoElement + use<> {
    let colors = cx.theme().colors();
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .items_center()
        .gap(px(FIELD_GAP))
        .text_color(colors.ink)
        .child(
            Icon::new(IconName::Image)
                .size(px(FIELD_ICON))
                .color(colors.accent),
        )
        .child(div().min_w_0().truncate().child(prompt))
}

/// The ring round a field of these corners that an image let go would be
/// taken by.
pub fn drop_ring(radius: f32, cx: &App) -> impl IntoElement + use<> {
    div()
        .absolute()
        .inset_0()
        .rounded(px(radius))
        .border_2()
        .border_color(cx.theme().colors().accent)
}

/// The icon a row a mod adds is listed with: its command's own, an
/// address's or a space's, or the mods' for a mod's command.
fn invocation_icon(runs: &Invocation) -> IconName {
    match runs {
        Invocation::Command(command) => command_icon(*command),
        Invocation::Open(_) => IconName::Globe,
        Invocation::ShowSpace(_) => IconName::SquaresFour,
        Invocation::Mod { .. } => IconName::Package,
    }
}

/// The icon a command is listed with: what it does, at a glance, as each
/// row of fndn's palette has one of its own.
fn command_icon(command: Command) -> IconName {
    match command {
        Command::NewTab => IconName::Plus,
        Command::NewPrivateTab => IconName::Detective,
        Command::NewWindow | Command::NewPrivateWindow => IconName::AppWindow,
        Command::NewMiniWindow => IconName::Browsers,
        Command::OpenInSpace => IconName::ArrowsOutSimple,
        Command::AddWebPanel => IconName::SidebarSimple,
        Command::CloseTab => IconName::X,
        Command::ReopenClosedTab => IconName::ArrowCounterClockwise,
        Command::NextTab => IconName::CaretRight,
        Command::PreviousTab => IconName::CaretLeft,
        Command::RecentTab | Command::RecentTabBack => IconName::ClockCounterClockwise,
        Command::MoveTabEarlier => IconName::ArrowUp,
        Command::MoveTabLater => IconName::ArrowDown,
        Command::MoveTabToNewWindow => IconName::ArrowSquareOut,
        Command::DuplicateTab => IconName::Copy,
        Command::RenameTab => IconName::PencilLine,
        Command::TogglePinned => IconName::PushPin,
        Command::GroupTab => IconName::Stack,
        Command::ToggleFavorite => IconName::Star,
        Command::PutTabToSleep => IconName::Moon,
        Command::ToggleMuted => IconName::SpeakerSlash,
        Command::PictureInPicture => IconName::PictureInPicture,
        Command::SplitView => IconName::Columns,
        Command::UnsplitView => IconName::Square,
        Command::SelectTab(_) | Command::SelectLastTab => IconName::Browsers,
        Command::EditAddress => IconName::PencilSimple,
        Command::CopyAddress => IconName::LinkSimple,
        Command::Print => IconName::FileText,
        Command::FindInPage => IconName::MagnifyingGlass,
        Command::FindNext => IconName::CaretDown,
        Command::FindPrevious => IconName::CaretUp,
        Command::ToggleSidebar => IconName::SidebarSimple,
        Command::FocusNextArea | Command::FocusPreviousArea => IconName::ArrowsDownUp,
        Command::FocusSidebar => IconName::Rows,
        Command::ToggleFullScreen => IconName::CornersOut,
        Command::Back => IconName::ArrowLeft,
        Command::Forward => IconName::ArrowRight,
        Command::Reload => IconName::ArrowClockwise,
        Command::ReloadFresh => IconName::ArrowsClockwise,
        Command::Stop => IconName::StopCircle,
        Command::ZoomIn => IconName::PlusCircle,
        Command::ZoomOut => IconName::MinusCircle,
        Command::ResetZoom => IconName::FrameCorners,
        Command::OpenDevTools => IconName::Terminal,
        Command::ViewSource => IconName::Code,
        Command::ToggleBlocking => IconName::Eye,
        Command::ShowBlocking => IconName::EyeSlash,
        Command::ShowSiteSettings => IconName::SlidersHorizontal,
        Command::GoToPrompt => IconName::ChatCircle,
        Command::KeepPeek => IconName::ArrowSquareOut,
        Command::SummarizePeek => IconName::Sparkle,
        Command::ClosePeek => IconName::XSquare,
        Command::ShowHistory => IconName::ClockCounterClockwise,
        Command::ShowArchive => IconName::Stack,
        Command::ClearBrowsingData => IconName::Trash,
        Command::ForgetSite => IconName::MinusCircle,
        Command::ShowDownloads => IconName::DownloadSimple,
        Command::OpenSettings => IconName::Gear,
        Command::ShowCommands => IconName::List,
        Command::NextSpace => IconName::CaretDoubleRight,
        Command::PreviousSpace => IconName::CaretDoubleLeft,
        Command::NewSpace => IconName::SquaresFour,
        Command::RenameSpace => IconName::PencilLine,
        Command::DeleteSpace => IconName::Trash,
        Command::NewFolder => IconName::Folder,
        Command::NewLiveFolder => IconName::Rss,
        Command::ImportFromBrowser => IconName::DownloadSimple,
        Command::FillPassword | Command::ShowPasswords => IconName::Lock,
        Command::ShowAutofill => IconName::CreditCard,
        Command::ShowMods => IconName::Package,
        Command::ShowExtensions => IconName::PuzzlePiece,
        Command::AddMod => IconName::PlusCircle,
        Command::ToggleChat => IconName::Sparkle,
        Command::ShowPrivacyReport => IconName::ChartBar,
        Command::RestartInSafeMode => IconName::Warning,
        Command::Quit => IconName::SignOut,
        Command::RestyleSite => IconName::PaintBrush,
        Command::ReaderView => IconName::Article,
        Command::TranslatePage => IconName::Translate,
        Command::InstallSiteAsApp => IconName::Monitor,
        Command::KeepSiteAwake => IconName::Sun,
        Command::ShowApps => IconName::Cube,
        Command::CapturePage => IconName::Camera,
        Command::ShareQrCode => IconName::ShareNetwork,
        Command::ShowWelcome => IconName::RocketLaunch,
        Command::ShowWhatsNew => IconName::Star,
        Command::SaveSession | Command::OpenSession | Command::ShowSessions => {
            IconName::BookmarkSimple
        }
        Command::ToggleNotes => IconName::Notepad,
        Command::NewNote => IconName::NotePencil,
        Command::AddPageToNotes => IconName::NotePencil,
        Command::ExportNotes => IconName::UploadSimple,
    }
}
