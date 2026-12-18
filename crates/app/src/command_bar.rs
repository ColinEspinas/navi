//! The command bar: one field to go anywhere, to an address, a search, an
//! open tab or a page visited before. Opened as the command palette, it
//! lists the browser's commands instead.
//!
//! The bar holds what is typed and which row is highlighted. It does not know
//! where its rows come from: the shell offers them for the text, and learns
//! what the user chose.

use browser_core::{
    Command, Invocation,
    address::{self, Destination},
    suggest::{Closed, Suggestion},
};
use fndn::{
    ActiveTheme as _, Elevated as _, GlideList, Icon, IconName, Kbd, OptionRow, TextField,
    TextFieldEvent, elevation, tokens,
};
use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, ParentElement as _, Render,
    SharedString, Styled as _, Window, div, prelude::FluentBuilder as _, px,
};
use std::collections::{HashMap, HashSet};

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
        let field = cx.new(|cx| TextField::new(window, cx).placeholder(Listing::Places.prompt()));
        cx.subscribe(&field, |_, _, event, cx| match event {
            TextFieldEvent::Changed => cx.emit(CommandBarEvent::Edited),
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
        }
    }

    /// Starts the bar over for `listing`, with `text` selected so that
    /// typing replaces it.
    pub fn reset(&mut self, listing: Listing, text: &str, cx: &mut Context<Self>) {
        self.listing = listing;
        self.field.update(cx, |field, cx| {
            field.set_placeholder(listing.prompt(), cx);
            field.set_text(text.to_string(), cx);
            field.select_all(cx);
        });
    }

    pub fn text(&self, cx: &App) -> String {
        self.field.read(cx).text().to_string()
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
                    .flex()
                    .flex_none()
                    .items_center()
                    .h(px(FIELD_HEIGHT))
                    .px(px(FIELD_INSET))
                    .gap(px(FIELD_GAP))
                    .text_size(px(tokens::TEXT_SM))
                    .child(
                        // A search, for places and commands alike, as in fndn's
                        // palette: what is listed says which.
                        Icon::new(IconName::MagnifyingGlass)
                            .size(px(FIELD_ICON))
                            .color(colors.ink_3),
                    )
                    .child(div().flex_1().min_w_0().child(self.field.clone())),
            )
            .when(has_rows, |bar| {
                bar.child(
                    div()
                        .p(px(tokens::SPACE_1))
                        .border_t_1()
                        .border_color(colors.line)
                        .child(rows),
                )
            })
    }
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
        Command::ShowDownloads | Command::ShowAllDownloads => IconName::DownloadSimple,
        Command::OpenSettings => IconName::Gear,
        Command::ShowCommands => IconName::List,
        Command::NextSpace => IconName::CaretDoubleRight,
        Command::PreviousSpace => IconName::CaretDoubleLeft,
        Command::NewSpace => IconName::SquaresFour,
        Command::RenameSpace => IconName::PencilLine,
        Command::DeleteSpace => IconName::Trash,
        Command::NewFolder => IconName::Folder,
        Command::NewLiveFolder => IconName::ArrowsClockwise,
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
