//! Everything the user can ask the browser to do, however they ask: a key, a
//! button, a row of the command bar, and later a mod.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Command {
    /// Opens the command bar to choose what a new tab shows.
    NewTab,
    /// As `NewTab`, for a private tab: one that leaves nothing behind.
    NewPrivateTab,
    /// Opens a normal window beside the others, on the space shown where it
    /// is run, with the command bar open to say what its first tab shows.
    NewWindow,
    /// Opens a private window: another window of the browser, whose every
    /// tab is private and which closes with its last tab.
    NewPrivateWindow,
    /// Opens a mini window: a small window of its own, on one page, with
    /// the command bar open to say which.
    NewMiniWindow,
    /// Moves the page of the mini window it is run in to the window in front,
    /// as a tab of the space shown there, and closes the mini window.
    OpenInSpace,
    CloseTab,
    ReopenClosedTab,
    NextTab,
    PreviousTab,
    /// Goes to the tab the user was on before, as the settings have
    /// Ctrl+Tab do: held, it goes further back through the tabs in the
    /// order they were used, with the list of them shown. Set to the order
    /// of the list, it is `NextTab`.
    RecentTab,
    /// As `RecentTab`, the other way: to the tab used longest ago, or to
    /// the previous tab of the list.
    RecentTabBack,
    /// Moves the active tab one place towards the start of the tabs. At the
    /// first place it stays there.
    MoveTabEarlier,
    /// Moves the active tab one place towards the end of the tabs.
    MoveTabLater,
    /// Moves the active tab to a new window beside the one it is in, on the
    /// space it was in. A pinned tab or a favorite stays where it is.
    MoveTabToNewWindow,
    /// Opens a tab on the address of the active tab, next to it, and goes
    /// to it. A built-in page is open once and is not duplicated.
    DuplicateTab,
    /// Has the user give the active tab a name of their own, shown in
    /// place of what its page is called.
    RenameTab,
    /// Pins the active tab, or unpins it when it is pinned.
    TogglePinned,
    /// Puts the active tab in a new group of the tabs that are not pinned,
    /// or a pinned tab in a new folder, and has the user name it in its
    /// row. With tabs picked together, it puts them all in it.
    GroupTab,
    /// Makes the active tab a favorite, shown in every space, or takes it
    /// out of the favorites when it is one.
    ToggleFavorite,
    /// Puts the active tab to sleep: its page closes and gives back what it
    /// held, and loads again when the tab is gone to. The tab after it is
    /// gone to first, or the one before when it is the last. A page that
    /// would lose what was done in it stays awake.
    PutTabToSleep,
    /// Mutes the sound of the active tab, or lets it be heard again. Its
    /// page plays on.
    ToggleMuted,
    /// Shows the video that plays in the page in view in picture in
    /// picture, in a window of its own over the others, or brings it back.
    PictureInPicture,
    /// Shows the active tab side by side with a new tab, whose command bar
    /// opens: the two make a split. A split with room takes the new tab at
    /// the end of its line.
    SplitView,
    /// Ends the split the active tab is in: it is shown alone again, and
    /// the other tabs stay where they are.
    UnsplitView,
    /// Activates the tab at this position, counted from 1.
    SelectTab(u8),
    SelectLastTab,
    /// Opens the command bar on the active tab's address.
    EditAddress,
    ToggleSidebar,
    /// Gives the keys to the next part of the window: from the page to the
    /// sidebar, from the sidebar to the address, from the address back to
    /// the page. A part the window does not show is passed over.
    FocusNextArea,
    /// As `FocusNextArea`, the other way round.
    FocusPreviousArea,
    /// Gives the keys to the rows of the sidebar, on the active tab, to go
    /// over them with the arrows. A sidebar that hides comes out meanwhile.
    FocusSidebar,
    /// Gives the page the whole screen, with nothing of the browser around
    /// it, or gives the screen back.
    ToggleFullScreen,
    Back,
    Forward,
    Reload,
    /// Reloads without the cache.
    ReloadFresh,
    /// Stops the page that is loading where it is.
    Stop,
    ZoomIn,
    ZoomOut,
    ResetZoom,
    OpenDevTools,
    /// Opens a tab on the source of the active tab's page, next to it. A
    /// page that has none to show, as a built-in page, is left alone.
    ViewSource,
    /// Opens the command palette.
    ShowCommands,
    OpenSettings,
    /// Shows the pages the user visited.
    ShowHistory,
    /// Shows the tabs that were closed, by the user or because they went
    /// unseen, to bring one back.
    ShowArchive,
    /// Asks what browsing data to clear, and over how long a time: the
    /// history, cookies and site data, the cache, the downloads list, the
    /// permissions.
    ClearBrowsingData,
    /// Asks whether to forget the site of the page in view, and forgets
    /// it: its history, its cookies and site data in every storage, its
    /// permissions.
    ForgetSite,
    /// Shows every download, on a page of its own. Keys and mods that
    /// named "All downloads", the command of that page when "Downloads"
    /// showed them beside the page, name this one.
    #[serde(alias = "show-all-downloads")]
    ShowDownloads,
    /// Has the blocker leave the site of the active tab alone, or stop
    /// leaving it alone.
    ToggleBlocking,
    /// Puts the address of the active tab's page on the clipboard.
    CopyAddress,
    /// Prints the active tab's page, or keeps it as a file, as the system's
    /// own dialog offers.
    Print,
    /// Opens the bar that looks for a text in the active tab's page.
    FindInPage,
    /// Goes to the next place the text looked for is, or opens the find bar.
    FindNext,
    FindPrevious,
    /// Shows what the blocker does on the page of the active tab, or hides
    /// it again.
    ShowBlocking,
    /// Shows what the user chose for the site of the active tab's page,
    /// or hides it again.
    ShowSiteSettings,
    /// Brings the keys to the permission prompt of the active tab's page,
    /// or gives them back to the page.
    GoToPrompt,
    /// Closes the peek over the active tab, which is left as it was. With
    /// no peek there, nothing happens.
    ClosePeek,
    /// Makes a tab of the peek over the active tab, next to it, and goes
    /// to it.
    KeepPeek,
    /// Has Claude sum up the page of the peek over the active tab in three
    /// points, shown at the top of its card, when the user turned that on.
    SummarizePeek,
    /// Shows the space after the one shown, going around at the end.
    NextSpace,
    /// Shows the space before the one shown, going around at the start.
    PreviousSpace,
    /// Asks for the name and the mark of a new space, and shows it.
    NewSpace,
    /// Asks for another name and mark for the space shown.
    RenameSpace,
    /// Deletes the space shown and closes its tabs, asking first when it
    /// has some. The last space stays.
    DeleteSpace,
    /// Makes a folder at the end of the pinned tabs of the space shown,
    /// and asks for its name.
    NewFolder,
    /// Asks for the address of a feed, or of a site that has one, and
    /// makes a live folder of it after the others of the space shown.
    NewLiveFolder,
    /// Brings the pinned tabs, the bookmarks or the history of another
    /// browser installed, chosen in a dialog.
    ImportFromBrowser,
    /// Fills the login form the user was last in, in the page in view,
    /// with a login saved for its origin: the list of them opens under the
    /// field, to choose from.
    FillPassword,
    /// Shows the saved logins, on a page of their own.
    ShowPasswords,
    /// Shows the saved addresses and cards, on a page of their own.
    ShowAutofill,
    /// Shows the mods, on a page of their own.
    ShowMods,
    /// Shows the extensions, on Chrome's page of them, where they are
    /// added, turned off and removed.
    ShowExtensions,
    /// Shows the mods, with the field that adds one from a link.
    AddMod,
    /// Shows what the blocker kept out, on a page of its own.
    ShowPrivacyReport,
    /// Opens the chat with Claude beside the page, or puts it away.
    ToggleChat,
    /// Keeps the site of the page in view as a web panel, and opens it.
    AddWebPanel,
    /// Quits: every window closes, and the next start opens them all
    /// again, as they were.
    Quit,
    /// Quits, and starts again with none of the user's mods and none of
    /// their changes to the keys, until the next normal start.
    RestartInSafeMode,
    /// Opens the panel that restyles the site of the page in view, or
    /// closes it: parts hidden, colours, font, CSS, kept as a mod.
    RestyleSite,
    /// Shows the article of the page in view alone, set for reading, or
    /// leaves it.
    ReaderView,
    /// Translates the page in view into the user's language, on their
    /// machine, or shows its original.
    TranslatePage,
    /// Offers to install the site of the page in view as an app: one that
    /// opens in a window of its own, from the system's menu of programs.
    InstallSiteAsApp,
    /// Keeps the tabs of the site in view from sleeping by themselves, or
    /// lets them sleep again when they were kept awake.
    KeepSiteAwake,
    /// Shows the installed apps, on a page of their own.
    ShowApps,
    /// Keeps the page in view as a picture: an area of it drawn over it,
    /// what of it is in view, or all of it.
    CapturePage,
    /// Shows the address of the page in view as a QR code, to open it on a
    /// phone.
    ShareQrCode,
    /// Shows the welcome a new profile opens on again: bringing tabs from
    /// another browser, the default browser, the layout.
    ShowWelcome,
    /// Shows what changed in each version, on a page of its own.
    ShowWhatsNew,
    /// Asks for a name and keeps the tabs of the space shown, or of every
    /// space of the window, as a saved session, to open again later.
    SaveSession,
    /// Lists the saved sessions, to open one in a new space or in the
    /// space shown, or to delete one.
    OpenSession,
    /// Shows the saved sessions, on a page of their own.
    ShowSessions,
    /// Opens the notes beside the page, or puts them away.
    ToggleNotes,
    /// Opens the notes beside the page on a new note, ready to be typed in.
    NewNote,
    /// Adds a link to the page in view to the note open, or to a new note.
    AddPageToNotes,
    /// Writes every note in one Markdown file in the downloads folder.
    ExportNotes,
}

/// What a command acts on, as the commands are sorted where they are all
/// listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CommandGroup {
    Tabs,
    Spaces,
    Page,
    Window,
    /// The browser's own pages and panels: history, downloads, settings.
    Tools,
}

impl CommandGroup {
    /// In the order they are listed.
    pub const ALL: [CommandGroup; 5] = [
        CommandGroup::Tabs,
        CommandGroup::Spaces,
        CommandGroup::Page,
        CommandGroup::Window,
        CommandGroup::Tools,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CommandGroup::Tabs => "Tabs",
            CommandGroup::Spaces => "Spaces",
            CommandGroup::Page => "Page",
            CommandGroup::Window => "Window",
            CommandGroup::Tools => "Tools",
        }
    }
}

impl Command {
    /// The commands a person picks by name: all but those that take a
    /// position in the tab list, which are only useful from a key.
    pub const LISTED: &[Command] = &[
        Command::NewTab,
        Command::NewPrivateTab,
        Command::NewWindow,
        Command::NewPrivateWindow,
        Command::NewMiniWindow,
        Command::CloseTab,
        Command::ReopenClosedTab,
        Command::NextTab,
        Command::PreviousTab,
        Command::RecentTab,
        Command::RecentTabBack,
        Command::MoveTabEarlier,
        Command::MoveTabLater,
        Command::MoveTabToNewWindow,
        Command::DuplicateTab,
        Command::RenameTab,
        Command::TogglePinned,
        Command::GroupTab,
        Command::ToggleFavorite,
        Command::PutTabToSleep,
        Command::ToggleMuted,
        Command::PictureInPicture,
        Command::SplitView,
        Command::UnsplitView,
        Command::NextSpace,
        Command::PreviousSpace,
        Command::NewSpace,
        Command::RenameSpace,
        Command::DeleteSpace,
        Command::NewFolder,
        Command::NewLiveFolder,
        Command::ImportFromBrowser,
        Command::EditAddress,
        Command::CopyAddress,
        Command::Print,
        Command::CapturePage,
        Command::ShareQrCode,
        Command::FindInPage,
        Command::FindNext,
        Command::FindPrevious,
        Command::ReaderView,
        Command::TranslatePage,
        Command::RestyleSite,
        Command::ToggleSidebar,
        Command::FocusNextArea,
        Command::FocusPreviousArea,
        Command::FocusSidebar,
        Command::ToggleFullScreen,
        Command::Back,
        Command::Forward,
        Command::Reload,
        Command::ReloadFresh,
        Command::Stop,
        Command::ZoomIn,
        Command::ZoomOut,
        Command::ResetZoom,
        Command::OpenDevTools,
        Command::ViewSource,
        Command::ToggleBlocking,
        Command::ShowBlocking,
        Command::GoToPrompt,
        Command::KeepPeek,
        Command::SummarizePeek,
        Command::ClosePeek,
        Command::ShowHistory,
        Command::ShowArchive,
        Command::SaveSession,
        Command::OpenSession,
        Command::ShowSessions,
        Command::ClearBrowsingData,
        Command::ForgetSite,
        Command::ShowDownloads,
        Command::FillPassword,
        Command::ShowPasswords,
        Command::ShowAutofill,
        Command::ShowMods,
        Command::ShowExtensions,
        Command::AddMod,
        Command::ShowPrivacyReport,
        Command::ToggleChat,
        Command::AddWebPanel,
        Command::ToggleNotes,
        Command::NewNote,
        Command::AddPageToNotes,
        Command::ExportNotes,
        Command::InstallSiteAsApp,
        Command::KeepSiteAwake,
        Command::ShowApps,
        Command::OpenSettings,
        Command::ShowSiteSettings,
        Command::ShowCommands,
        Command::ShowWelcome,
        Command::ShowWhatsNew,
        Command::Quit,
        Command::RestartInSafeMode,
    ];

    /// The command a file or a script names: as the commands are written
    /// wherever one is named, in small letters with `-` between the words,
    /// as `new-tab`.
    /// What files call the command, as `show-history`: what [`named`]
    /// reads back.
    ///
    /// [`named`]: Command::named
    pub fn name(self) -> String {
        match serde_json::to_value(self) {
            Ok(serde_json::Value::String(name)) => name,
            // A unit variant is written as its name.
            _ => unreachable!("a command is written as its name"),
        }
    }

    pub fn named(name: &str) -> Option<Command> {
        serde_json::from_value(serde_json::Value::String(name.to_string())).ok()
    }

    /// Whether the command can be run here: extensions run on Windows only,
    /// where pages are made in Chrome's style.
    pub fn is_offered(self) -> bool {
        self != Command::ShowExtensions || cfg!(windows)
    }

    /// Where the command is listed among the others, as the shortcuts of
    /// the settings sort them.
    pub fn group(self) -> CommandGroup {
        use Command::*;
        match self {
            NewTab | NewPrivateTab | CloseTab | ReopenClosedTab | NextTab | PreviousTab
            | RecentTab | RecentTabBack | MoveTabEarlier | MoveTabLater | MoveTabToNewWindow
            | DuplicateTab | RenameTab | TogglePinned | GroupTab | ToggleFavorite
            | PutTabToSleep | ToggleMuted | SelectTab(_) | SelectLastTab | KeepPeek | ClosePeek
            | SummarizePeek | ShowArchive | SaveSession | OpenSession => CommandGroup::Tabs,
            NextSpace | PreviousSpace | NewSpace | RenameSpace | DeleteSpace | NewFolder
            | NewLiveFolder => CommandGroup::Spaces,
            EditAddress | CopyAddress | Back | Forward | Reload | ReloadFresh | Stop | ZoomIn
            | ZoomOut | ResetZoom | Print | CapturePage | ShareQrCode | FindInPage | FindNext
            | FindPrevious | ReaderView | TranslatePage | RestyleSite | PictureInPicture
            | FillPassword | GoToPrompt | ViewSource | ToggleBlocking | ShowBlocking
            | ShowSiteSettings | ForgetSite | InstallSiteAsApp | KeepSiteAwake | AddWebPanel
            | AddPageToNotes => CommandGroup::Page,
            NewWindow | NewPrivateWindow | NewMiniWindow | OpenInSpace | SplitView
            | UnsplitView | ToggleSidebar | FocusNextArea | FocusPreviousArea | FocusSidebar
            | ToggleFullScreen | ToggleChat | ShowCommands | Quit => CommandGroup::Window,
            ToggleNotes | NewNote | ExportNotes | ShowWelcome | ShowWhatsNew => CommandGroup::Tools,
            // What is left opens a page or a panel of the browser's own.
            _ => CommandGroup::Tools,
        }
    }

    /// The name shown to the user, in a tooltip or a list of commands.
    pub fn label(self) -> &'static str {
        match self {
            Command::NewTab => "New tab",
            Command::NewPrivateTab => "New private tab",
            Command::NewWindow => "New window",
            Command::NewPrivateWindow => "New private window",
            Command::NewMiniWindow => "New mini window",
            Command::OpenInSpace => "Open in space",
            Command::CloseTab => "Close tab",
            Command::ReopenClosedTab => "Reopen closed tab",
            Command::NextTab => "Next tab",
            Command::PreviousTab => "Previous tab",
            Command::RecentTab => "Last used tab",
            Command::RecentTabBack => "Last used tab, backwards",
            Command::MoveTabEarlier => "Move tab earlier",
            Command::MoveTabLater => "Move tab later",
            Command::MoveTabToNewWindow => "Move tab to new window",
            Command::DuplicateTab => "Duplicate tab",
            Command::RenameTab => "Rename tab",
            Command::TogglePinned => "Pin or unpin tab",
            Command::GroupTab => "New group with tab",
            Command::ToggleFavorite => "Toggle favorite",
            Command::PutTabToSleep => "Put tab to sleep",
            Command::ToggleMuted => "Mute or unmute tab",
            Command::PictureInPicture => "Picture in picture",
            Command::SplitView => "Split view",
            Command::UnsplitView => "Unsplit view",
            Command::SelectTab(_) => "Go to tab",
            Command::SelectLastTab => "Go to last tab",
            Command::EditAddress => "Edit address",
            Command::CopyAddress => "Copy page address",
            Command::Print => "Print",
            Command::FindInPage => "Find in page",
            Command::FindNext => "Find next",
            Command::FindPrevious => "Find previous",
            Command::ToggleSidebar => "Toggle sidebar",
            Command::FocusNextArea => "Focus next area",
            Command::FocusPreviousArea => "Focus previous area",
            Command::FocusSidebar => "Focus sidebar",
            Command::ToggleFullScreen => "Toggle full screen",
            Command::Back => "Back",
            Command::Forward => "Forward",
            Command::Reload => "Reload",
            Command::ReloadFresh => "Reload without cache",
            Command::Stop => "Stop loading",
            Command::ZoomIn => "Zoom in",
            Command::ZoomOut => "Zoom out",
            Command::ResetZoom => "Reset zoom",
            Command::OpenDevTools => "Developer tools",
            Command::ViewSource => "View page source",
            Command::ShowCommands => "Command palette",
            Command::OpenSettings => "Settings",
            Command::ShowHistory => "History",
            Command::ShowArchive => "Archived tabs",
            Command::ClearBrowsingData => "Clear browsing data",
            Command::ForgetSite => "Forget this site",
            Command::ShowDownloads => "Downloads",
            Command::ToggleBlocking => "Toggle blocking on this site",
            Command::ShowBlocking => "Show what's blocked",
            Command::ShowSiteSettings => "Site settings",
            Command::GoToPrompt => "Go to page prompt",
            Command::ClosePeek => "Close peek",
            Command::KeepPeek => "Keep peek as tab",
            Command::SummarizePeek => "Summarize peek",
            Command::NextSpace => "Next space",
            Command::PreviousSpace => "Previous space",
            Command::NewSpace => "New space",
            Command::RenameSpace => "Rename space",
            Command::DeleteSpace => "Delete space",
            Command::NewFolder => "New folder",
            Command::NewLiveFolder => "New live folder",
            Command::ImportFromBrowser => "Import from a browser",
            Command::FillPassword => "Fill password",
            Command::ShowPasswords => "Passwords",
            Command::ShowAutofill => "Addresses and cards",
            Command::ShowMods => "Mods",
            Command::ShowExtensions => "Extensions",
            Command::AddMod => "Add mod",
            Command::ShowPrivacyReport => "Privacy report",
            Command::ToggleChat => "Chat with Claude",
            Command::AddWebPanel => "Add this site as a panel",
            Command::Quit => "Quit",
            Command::RestartInSafeMode => "Restart in safe mode",
            Command::RestyleSite => "Restyle this site",
            Command::ReaderView => "Reader view",
            Command::TranslatePage => "Translate page",
            Command::InstallSiteAsApp => "Install this site as an app",
            Command::KeepSiteAwake => "Keep this site awake",
            Command::ShowApps => "Apps",
            Command::CapturePage => "Capture page",
            Command::ShareQrCode => "Share as QR code",
            Command::ShowWelcome => "Show welcome",
            Command::ShowWhatsNew => "What's new",
            Command::SaveSession => "Save tabs as session…",
            Command::OpenSession => "Open session…",
            Command::ShowSessions => "Saved sessions",
            Command::ToggleNotes => "Notes",
            Command::NewNote => "New note",
            Command::AddPageToNotes => "Add page to notes",
            Command::ExportNotes => "Export notes",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_of_the_downloads_answers_to_the_name_it_had() {
        assert_eq!(
            Command::named("show-all-downloads"),
            Some(Command::ShowDownloads)
        );
        assert_eq!(Command::ShowDownloads.name(), "show-downloads");
    }

    #[test]
    fn every_group_lists_some_commands_and_tools_are_the_browser_s_pages() {
        for group in CommandGroup::ALL {
            assert!(
                Command::LISTED
                    .iter()
                    .any(|command| command.group() == group),
                "{group:?} is empty"
            );
        }
        assert_eq!(Command::NewTab.group(), CommandGroup::Tabs);
        assert_eq!(Command::NextSpace.group(), CommandGroup::Spaces);
        assert_eq!(Command::ReaderView.group(), CommandGroup::Page);
        assert_eq!(Command::ToggleSidebar.group(), CommandGroup::Window);
        assert_eq!(Command::ShowHistory.group(), CommandGroup::Tools);
        assert_eq!(Command::OpenSettings.group(), CommandGroup::Tools);
        assert_eq!(Command::ShowWhatsNew.group(), CommandGroup::Tools);
    }
}
