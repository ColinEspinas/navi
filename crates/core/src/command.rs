//! Everything the user can ask the browser to do, however they ask: a key, a
//! button, a row of the command bar, and later a mod.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    /// Opens the command bar to choose what a new tab shows.
    NewTab,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    /// Activates the tab at this position, counted from 1.
    SelectTab(u8),
    SelectLastTab,
    /// Opens the command bar on the active tab's address.
    EditAddress,
    ToggleSidebar,
    Back,
    Forward,
    Reload,
    /// Reloads without the cache.
    ReloadFresh,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    OpenDevTools,
    /// Opens the command palette.
    ShowCommands,
    OpenSettings,
    /// Shows the pages the user visited.
    ShowHistory,
    /// Has the blocker leave the site of the active tab alone, or stop
    /// leaving it alone.
    ToggleBlocking,
}

impl Command {
    /// The commands a person picks by name: all but those that take a
    /// position in the tab list, which are only useful from a key.
    pub const LISTED: &[Command] = &[
        Command::NewTab,
        Command::CloseTab,
        Command::ReopenClosedTab,
        Command::NextTab,
        Command::PreviousTab,
        Command::EditAddress,
        Command::ToggleSidebar,
        Command::Back,
        Command::Forward,
        Command::Reload,
        Command::ReloadFresh,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::ResetZoom,
        Command::OpenDevTools,
        Command::ToggleBlocking,
        Command::ShowHistory,
        Command::OpenSettings,
        Command::ShowCommands,
    ];

    /// The name shown to the user, in a tooltip or a list of commands.
    pub fn label(self) -> &'static str {
        match self {
            Command::NewTab => "New tab",
            Command::CloseTab => "Close tab",
            Command::ReopenClosedTab => "Reopen closed tab",
            Command::NextTab => "Next tab",
            Command::PreviousTab => "Previous tab",
            Command::SelectTab(_) => "Go to tab",
            Command::SelectLastTab => "Go to last tab",
            Command::EditAddress => "Edit address",
            Command::ToggleSidebar => "Toggle sidebar",
            Command::Back => "Back",
            Command::Forward => "Forward",
            Command::Reload => "Reload",
            Command::ReloadFresh => "Reload without cache",
            Command::ZoomIn => "Zoom in",
            Command::ZoomOut => "Zoom out",
            Command::ResetZoom => "Reset zoom",
            Command::OpenDevTools => "Developer tools",
            Command::ShowCommands => "Command palette",
            Command::OpenSettings => "Settings",
            Command::ShowHistory => "History",
            Command::ToggleBlocking => "Block or allow ads on this site",
        }
    }
}
