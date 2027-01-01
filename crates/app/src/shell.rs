//! The shell: a window of the browser and everything in it but the pages.
//!
//! The shell holds what is true of its window (the session) and makes the
//! rest follow. What all the windows share, the history and the settings
//! among it, is the [`Browser`]'s: the shell holds it, and is drawn again
//! when it changes. Everything the user can do arrives here in one of three
//! forms: a [`Command`], run by a key or a button; an [`Intent`] from a view;
//! an event from a page of the window. Each changes the session, and
//! [`Shell::settle`] then brings the pages, the keyboard and the saved
//! profile in line with it.
//!
//! A private window is a shell whose every tab is private: nothing of it is
//! kept, and it closes with its last tab.
//!
//! A tab is on a site, whose page the engine draws, or on a built-in page
//! (the new tab page, the settings), which the shell draws in the same place.
//!
//! A tab on a site may have a peek over it: another page, in a card over
//! the tab's own. The page in view is then the peek: it has the keyboard,
//! the address shown is its own, and a command about the page is run on
//! it. A command about the tab is still about the tab.
//!
//! The tabs of a normal window are in spaces, of which one is shown: see
//! [`Session`]. What the shell asks the user about them is in [`spaces`].
//!
//! The shell also knows whether the user last used the keyboard or the
//! pointer. What a key does is drawn at once; what the pointer does may take
//! the time of a transition (see [`fndn::motion`]).
//!
//! The tabs of the window go to sleep once unseen for a while: see
//! [`sleeping`]. What plays in them is in [`media`]. Unseen for longer,
//! they go to the archive: see [`archiving`].

mod archiving;
mod autofill;
mod keyboard_areas;
mod layout_views;
mod media;
mod sleeping;
mod split;
mod split_drop;

use crate::{
    address_field::{AddressField, BlockerHere, Shown},
    app_links::AppLinks,
    app_menu, appearance,
    archive_page::{ArchiveAsk, ArchivePage},
    autofill_page::AutofillPage,
    autofill_prompt::{self, AutofillPrompt},
    blocking_panel::{self, BlockingPanel},
    browser::{self, Begun, Browser, BrowserEvent, Closing, MoveTo, WindowKind},
    command_bar::{CommandBar, CommandBarEvent, Listing},
    context_menu::{self, Action, ContextMenu},
    dialog_prompt::{self, DialogPrompt, DialogPromptEvent, Heard, Question},
    downloads_button::DownloadsButton,
    downloads_page::DownloadsPage,
    extensions_panel::{self, Extensions, ExtensionsButton},
    failed_page::FailedPage,
    favorites_grid::FavoriteAsk,
    find_bar::{self, FindBar, FindBarEvent, Found},
    history_page::{self, HistoryPage, HistoryPageEvent},
    keys,
    link_drop::{ImageZone, LinkDrag, LinksOver},
    mod_view::{self, ModViews, ModViewsEvent},
    mods_page::ModsPage,
    navigation::NavButtons,
    new_tab_page::{self, NewTabPage},
    page_area::{AreaHandler, Content, Floating, Notice, NoticeAction, PageArea},
    page_menu::{self, Here},
    pages::{self, Over, Pages},
    password_prompt::{self, PasswordPrompt},
    passwords_page::PasswordsPage,
    peek_card::{self, PeekCard, Peeked},
    permission_prompt::{self, Asked, Choice, PermissionPrompt},
    privacy_report_page::PrivacyReportPage,
    quitting::{Closed, Quitting},
    search_suggestions::{self, SearchSuggestions},
    settings_page::{BlockingReport, Section, SettingsPage, SettingsScroll},
    sidebar::{self, Sidebar, SidebarEdge},
    sidebar_keys::Spot,
    sign_in_prompt::{self, SignInPrompt, SignInPromptEvent},
    site_panel::SitePanel,
    space_bar::{self, Spaces},
    stopped_page::StoppedPage,
    system, system_menu, tab_drag,
    tab_face::TabFace,
    tab_menu,
    tab_strip::TabStrip,
    top_bar::TopBar,
    update_button::UpdateButton,
    updating::{Readied, Status as UpdateStatus},
    window_controls::{self, window_controls},
};
use browser_core::{
    BuiltIn, Chord, Command, Invocation, Keymap, Placement, Session, Settings, SpaceId, Tab, TabId,
    address,
    calendar::Clock,
    downloads::DownloadState,
    layouts::{Hidden, Native, Placed},
    mods::ViewPlace,
    permissions::{self as site_permissions, Decision},
    session::{self, PageUpdate},
    settings::{Side, Top},
    site_settings::SiteChoices,
    suggest::{self, Sources, Suggestion},
};
use engine::{
    Dialog, DialogAnswer, DialogRequestId, DownloadEvent, DownloadId, Edit, Editable, Engine,
    FetchError, FetchId, HostWindow, Leaving, LoadFailure, MediaControl, PageEvent, PageId,
    Permission, PermissionAnswer, PermissionRequestId, Pointed, SignInRequestId, Stoppage, Zoom,
};
use fndn::layer::layer;
use fndn::{
    ActiveTheme as _, AlertDialog, TextEdit, TextField, TextFieldMenu,
    motion::{self, Timing},
    tokens,
};
use gpui::SharedString;
use gpui::{
    AnyElement, App, AppContext as _, ClipboardItem, Context, DragMoveEvent, Entity, FocusHandle,
    Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Pixels,
    Point, Render, Styled as _, Window, WindowHandle, anchored, div, prelude::FluentBuilder as _,
    px,
};
use sleeping::Sleeping;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};

mod agent;
mod capturing;
mod chat;
mod clearing;
mod compact;
mod favorites;
mod folders;
mod helping;
mod hovering;
mod image_search;
mod importing;
mod installed_app;
mod invoking;
mod live_folders;
mod logins;
mod mini;
mod notes;
mod picking;
mod put_aside;
mod reader;
#[cfg(feature = "rehearsal")]
mod rehearsal;
mod restyle;
mod search_engines;
mod settings_places;
mod side_band;
mod spaces;
mod switching;
mod tab_carry;
mod tab_names;
mod translation;
mod web_panels;
mod welcoming;
mod windows;

pub use windows::{GivenUp, Moving};

/// How many places to go the command bar offers.
const SUGGESTIONS: usize = 7;
/// How long changes wait before they are written to the profile, so that a
/// burst of them is written once.
const SAVE_DELAY: Duration = Duration::from_secs(2);
/// One time a page asked for permission, until the user answers.
struct Asking {
    tab: TabId,
    /// Who asked, as the engine named them: decisions are kept under it.
    origin: String,
    asked: Asked,
}

/// What a page waits on the user for: who they are, for a server that
/// wants them to sign in, or the answer to a dialog of the page's own.
/// Unlike what a page asks permission for, nothing of the page moves before
/// the answer, so the prompt of each takes the keys when it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waited {
    SignIn(SignInRequestId),
    Dialog(DialogRequestId),
    /// An app link a page followed: no page waits on it, the user does.
    /// Numbered by the shell.
    AppLink(u64),
}

/// The prompt that asks the user for what a page waits on.
#[derive(Clone)]
enum WaitedPrompt {
    SignIn(Entity<SignInPrompt>),
    Dialog(Entity<DialogPrompt>),
}

impl WaitedPrompt {
    fn take_keys(&self, window: &mut Window, cx: &mut App) {
        match self {
            Self::SignIn(prompt) => prompt.update(cx, |prompt, cx| prompt.take_keys(window, cx)),
            Self::Dialog(prompt) => prompt.update(cx, |prompt, cx| prompt.take_keys(window, cx)),
        }
    }

    fn element(&self) -> AnyElement {
        match self {
            Self::SignIn(prompt) => prompt.clone().into_any_element(),
            Self::Dialog(prompt) => prompt.clone().into_any_element(),
        }
    }
}

/// What a page waits on, as it was asked: what makes its prompt again in
/// the window the page goes to, should it move.
#[derive(Clone)]
enum WaitedAsk {
    SignIn(sign_in_prompt::Asked),
    Dialog(dialog_prompt::Asked),
    AppLink(dialog_prompt::Asked),
}

/// One thing a page waits on the user for, until they answer.
struct Waiting {
    tab: TabId,
    request: Waited,
    asked: WaitedAsk,
    /// What asks the user, with what they have typed in it so far.
    prompt: WaitedPrompt,
}

/// What the prompt of something waited on tells the shell.
enum Told {
    /// The user answered: this gives the answer to the page.
    Answered(Box<dyn FnOnce(&Pages)>),
    /// The pointer was pressed in the prompt: the keys are for it again.
    Pressed,
    /// The keys left the prompt for something else of the shell's.
    Left,
}

/// How long a notice stays told over a page.
const NOTICE_TIME: Duration = Duration::from_millis(1500);
/// How long a mod's view's notice stays: a few words to read, not a
/// number. One with something to do about it stays longer, as fndn's
/// toasts do.
const MOD_NOTICE_TIME: Duration = Duration::from_millis(3000);
const MOD_TOAST_TIME: Duration = Duration::from_millis(5000);
/// How long a notice of the browser's about the window stays: it comes as
/// the window opens, while the user's eyes are still on their pages.
const WINDOW_NOTICE_TIME: Duration = Duration::from_millis(10_000);
/// How long after the window in front opens it tells of an update: once its
/// pages are drawn, so that the notice is not lost among them.
/// The entries of a menu of `groups`, as the system shows them.
fn system_entries(groups: &[Vec<context_menu::Item>]) -> Vec<Vec<system_menu::Entry>> {
    groups
        .iter()
        .map(|group| {
            group
                .iter()
                .map(|item| system_menu::Entry {
                    label: item.label.to_string(),
                    enabled: item.enabled,
                    chosen: item.radio == Some(true),
                    keys: item.keys.clone(),
                    sub_menu: item
                        .sub_menu
                        .iter()
                        .flatten()
                        .map(|group| system_menu::Group {
                            heading: group.heading.as_ref().map(ToString::to_string),
                            entries: system_entries(std::slice::from_ref(&group.items))
                                .into_iter()
                                .flatten()
                                .collect(),
                        })
                        .collect(),
                })
                .collect()
        })
        .collect()
}

/// How long the highlight of a menu waits, the pointer gone from an item
/// whose sub-menu is open to another, before it follows: the pointer may be
/// on its way across to the sub-menu.
const SUB_MENU_GRACE: Duration = Duration::from_millis(250);

/// How often a window that waits on its pages to close looks whether they
/// had long enough.
const CLOSING_LOOKED_AT: Duration = Duration::from_millis(250);

const UPDATE_TOLD_AFTER: Duration = Duration::from_millis(1500);
/// The version that runs, as the profile notes it.
const RUNNING_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What was just done about a tab's page, told over it for a moment: its
/// new zoom, or that its address was copied.
struct PageNotice {
    /// The tab it is told over, or none in a window with no tab. Once that
    /// tab is gone, closed by what the notice tells of as when tabs are
    /// saved and closed, it is told over whatever is in view in its place,
    /// a built-in page or the window with no tab: see
    /// [`PageNotice::is_over`].
    tab: Option<TabId>,
    text: SharedString,
    /// The keys that do what the notice tells of.
    keys: Option<SharedString>,
    /// Which notice this is: each one starts the wait over.
    turn: u64,
    showing: bool,
    /// What it offers to do about it: the label of its button, and what
    /// the button does.
    action: Option<(SharedString, NoticeDoes)>,
    /// It is about the window and not a page: it is told over whatever is
    /// in view, and stays as the user goes from tab to tab.
    of_window: bool,
}

/// What the button of a notice does.
enum NoticeDoes {
    /// Tells the views of a mod, of which the mod's, that it was pressed.
    Mod(gpui::WeakEntity<ModViews>, String),
    /// Runs a command of the browser's.
    Run(Command),
    /// Puts back a search engine of the user's just taken away, and what it
    /// was chosen for.
    PutEngineBack {
        entry: Box<browser_core::address::EngineEntry>,
        searched: bool,
        for_images: bool,
    },
}

impl PageNotice {
    /// Whether it is told over `in_view`, the tab in view, if any: over its
    /// own tab, or over what took the place of its tab, gone since it was
    /// told. A page that asks before it closes goes only once it agreed,
    /// after the notice was told. One about the window is over any.
    fn is_over(&self, in_view: Option<TabId>, session: &Session) -> bool {
        self.of_window
            || self.tab == in_view
            || self.tab.is_some_and(|tab| session.tab(tab).is_none())
    }
}

/// The key that gives the screen back, as key hints name it. The engine
/// keeps it for that while a page has the screen.
const LEAVE_FULL_SCREEN: &str = "Esc";
/// The space kept around the page.
const GUTTER: f32 = 8.;
/// The window's title while no page is in view: what the taskbar and the
/// window switcher name it by.
const WINDOW_TITLE: &str = "Navi";

/// Where the question about the downloads that have not ended stands, as
/// the window is asked to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DownloadsAtQuit {
    NotAsked,
    Asking,
    Agreed,
}

/// What the settings forget all of at once. None of it can be had back:
/// the user is asked first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Forgetting {
    /// What was decided about the permissions of every site.
    Decisions,
    /// The downloads that have ended.
    Downloads,
    /// What the blocker counted of what it refused.
    BlockingCounts,
}

impl Forgetting {
    const ALL: [Forgetting; 3] = [
        Forgetting::Decisions,
        Forgetting::Downloads,
        Forgetting::BlockingCounts,
    ];

    /// What forgets it, once the user agreed.
    fn intent(self) -> Intent {
        match self {
            Forgetting::Decisions => Intent::ForgetAllPermissions,
            Forgetting::Downloads => Intent::ClearDownloads,
            Forgetting::BlockingCounts => Intent::ForgetBlockingCounts,
        }
    }
}

/// What a view asks of the shell.
#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Run(Command),
    Activate(TabId),
    /// This tab of the list was clicked, with the keys held that say how
    /// it is picked: see [`browser_core::TabSelection`].
    PickTab(TabId, browser_core::Pick),
    Close(TabId),
    /// Move this tab to this position among the tabs, counted from 0.
    MoveTab(TabId, usize),
    /// Something about the name the user gives a tab.
    TabName(crate::tab_name::TabNameAsk),
    /// Share the page area between the tabs of the split this tab is in
    /// this way, from the left.
    ResizeSplit(TabId, Vec<f32>),
    /// Something about a split: see [`split::SplitAsk`].
    Split(split::SplitAsk),
    /// Put the first tab in the split of the second, just before it, or
    /// after it when true: a tab let go among the rows of a split. See
    /// [`browser_core::Session::join_split_beside`].
    SplitBeside(TabId, TabId, bool),
    /// Take this tab out of its split, then do what follows, if anything:
    /// a tab of a split let go out of its rows.
    OutOfSplit(TabId, Option<Box<Intent>>),
    /// Give the sidebar its own width again, and open it.
    ResetSidebarWidth,
    /// Go to this address, in the active tab.
    Go(String),
    /// Open this address in a new tab.
    OpenInNewTab(String),
    /// Install this coding agent, from the registry of ACP agents.
    InstallAgent(crate::chat::AgentKind),
    /// Remove this coding agent, which the browser installed.
    RemoveAgent(crate::chat::AgentKind),
    /// Sign in to this coding agent.
    SignInAgent(crate::chat::AgentKind),
    /// Stop signing in to this coding agent.
    StopSigningIn(crate::chat::AgentKind),
    /// Find out again the models this coding agent offers.
    FindModels(crate::chat::AgentKind),
    /// Make these the settings.
    ChangeSettings(Settings),
    /// Change the search engine of the user's with this bang, or add one.
    EditEngine(Option<String>),
    /// Take away the search engine of the user's with this bang.
    RemoveEngine(String),
    /// Something that held the keys for a moment lets go of them: they go
    /// back to whoever has them now, the shell or the page.
    ReturnKeys,
    /// Make these the settings, which differ in what the blocker does on
    /// the site in view: its page is loaded again under them.
    ChangeBlockingHere(Settings),
    /// The pointer was pressed outside the blocker's panel.
    DismissBlockingPanel,
    /// Make these the choices for the site of this address: the page in
    /// view is loaded again under them.
    ChangeSite(String, SiteChoices),
    /// Decide this permission for the site of this address, or have the
    /// site ask again with none.
    SetPermission(String, site_permissions::Permission, Option<Decision>),
    /// Clear all the site of the page in view stored.
    ClearSiteData,
    /// Give the page in view its own size back, from the site's settings,
    /// which stay open.
    ResetSiteZoom,
    /// The pointer was pressed outside the site's settings.
    DismissSitePanel,
    /// Translate the page in view, or show its original, or keep what
    /// the user says about translating; the button in the address field
    /// and its panel ask for these.
    Translation(crate::translate_button::Act),
    /// Start counting what the blocker refuses over.
    ForgetBlockingCounts,
    /// Show another section of the settings.
    ShowSettingsSection(Section),
    /// Look for a new version of the browser now.
    CheckForUpdates,
    /// Quit, and start again on the version of the browser that is ready.
    RestartToUpdate,
    /// Quit, and start again in safe mode, or out of it.
    RestartInSafeMode(bool),
    /// Load the page in view, whose site's certificate is not trusted, all
    /// the same.
    TrustAnyway,
    /// Load the page in view, whose site cannot be reached over a secure
    /// connection, all the same.
    GoWithoutHttps,
    /// Offer Navi to the system as its browser.
    MakeDefaultBrowser,
    /// Show the folder the user's mods are in, in the system's file manager.
    OpenModsFolder,
    /// Put a copy of the shipped mod with this id among the user's, to be
    /// changed, and show it.
    CopyShippedMod(String),
    /// The downloads button was pressed: the card drops from it.
    ShowDownloadsCard,
    /// The pointer was pressed outside the card of the downloads.
    DismissDownloads,
    /// Open the panel of the extensions, or close it.
    ToggleExtensions,
    /// The pointer was pressed outside the panel of the extensions.
    DismissExtensions,
    /// Show the popup of the extension of this id, or its settings when it
    /// has none.
    OpenExtension(String),
    /// Show what the pinned extension of this id shows, from its button.
    OpenPinnedExtension(String),
    /// Pin the extension of this id beside the button of the extensions,
    /// or unpin it.
    PinExtension(String, bool),
    /// Stop receiving this file.
    CancelDownload(browser_core::downloads::DownloadId),
    /// Pause this download.
    PauseDownload(browser_core::downloads::DownloadId),
    /// Have this download go on from what arrived.
    ResumeDownload(browser_core::downloads::DownloadId),
    /// Show this file where it is, in the system's file manager.
    RevealDownload(browser_core::downloads::DownloadId),
    /// Open this file with the program the system has for it.
    OpenDownload(browser_core::downloads::DownloadId),
    /// Fetches again a download that ended without its file.
    DownloadAgain(browser_core::downloads::DownloadId),
    /// Forget this download, which has ended. Its file stays.
    ForgetDownload(browser_core::downloads::DownloadId),
    /// Forget the downloads that have ended.
    ClearDownloads,
    /// Take or leave what a Claude helper offers.
    Helper(crate::helpers::HelperAsk),
    /// Forget this visited page.
    ForgetVisited(String),
    /// The user answered a page that asked for permission.
    AnswerPermission(PermissionRequestId, PermissionAnswer),
    /// Put the keys on this answer of the permission prompt.
    ChooseAnswer(Choice),
    /// Open the menu of this tab, at this place of the window.
    OpenTabMenu(TabId, Point<Pixels>),
    /// Something about the folders of the pinned tabs.
    Folder(crate::sidebar_folders::FolderAsk),
    /// Something about the live folders.
    Live(crate::sidebar_live::LiveAsk),
    /// Mute this tab, or let it be heard again.
    ToggleMuted(TabId),
    /// Have the media of this tab's page play or pause.
    ControlMedia(TabId, MediaControl),
    /// Open the menu of the window's spaces, at this place of the window.
    OpenSpacesMenu(Point<Pixels>),
    /// Open the menu of this space, asked for on its mark, at this place of
    /// the window.
    OpenSpaceMenu(SpaceId, Point<Pixels>),
    /// Open the menu of the sidebar, asked for beside its rows, at this
    /// place of the window.
    OpenSidebarMenu(Point<Pixels>),
    /// Move this tab to this space, after the tabs of its kind there.
    MoveToSpace(TabId, SpaceId),
    /// The highlight of the open menu goes to this action, or leaves.
    PointInMenu(Option<usize>),
    /// Take this action of the open menu: open its sub-menu, when it has
    /// one.
    ChooseInMenu(usize),
    DismissMenu,
    /// The highlight of the sub-menu open goes to this action, or leaves.
    PointInSubMenu(Option<usize>),
    /// Take the action at `line` of the sub-menu of the item `of`.
    ChooseInSubMenu {
        of: usize,
        line: usize,
    },
    /// Close the sub-menu open: the highlight goes back to its item.
    CloseSubMenu,
    /// Forget what was decided about the permissions of this site.
    ForgetPermissions(String),
    /// Forget what was decided about the permissions of every site.
    ForgetAllPermissions,
    /// Ask the user whether to forget this, and forget it if they agree.
    AskToForget(Forgetting),
    /// Show this space of the window.
    ShowSpace(SpaceId),
    /// The user answered the offer to save a password with this number.
    AnswerPasswordOffer(u64, password_prompt::Answer),
    /// The keys go to the password prompt, or back to the page.
    TypeInPasswordOffer(bool),
    /// The user answered the offer to save an address or a card with this
    /// number.
    AnswerAutofillOffer(u64, autofill_prompt::Answer),
    /// Something about the favorites.
    Favorite(FavoriteAsk),
    /// Something about the tabs the archive keeps.
    Archive(ArchiveAsk),
    /// Open the window of this installed app.
    OpenApp(browser_core::web_apps::AppId),
    /// Ask the user whether to uninstall this app, and uninstall it if they
    /// agree.
    AskToUninstallApp(browser_core::web_apps::AppId),
    /// Something about the welcome.
    Welcome(crate::welcome_page::WelcomeAsk),
    /// Something about the saved sessions.
    PutAside(crate::sessions_page::SessionsAsk),
}

pub type IntentHandler = Rc<dyn Fn(Intent, &mut Window, &mut App)>;

/// Who the keys go to.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Keyboard {
    Bar,
    /// A menu of the shell's: of this tab or its page, or of what has no
    /// tab, as a folder.
    Menu(Option<TabId>),
    /// The permission prompt over this tab's page.
    Prompt(TabId),
    /// The prompt of this, which a page waits on.
    Waited(Waited),
    /// The password prompt over this tab's page.
    PasswordOffer(TabId),
    /// The find bar, open for this tab's page.
    Find(TabId),
    Page(TabId),
    /// No page of a site to give them to: the shell keeps them, for its
    /// commands.
    Shell,
    /// A question of the shell's own, which the user answers before
    /// anything else: about the spaces.
    Dialog,
    /// The chat beside the page.
    Chat,
    /// The notes beside the page.
    Notes,
    /// A panel that comes from a button by the address, as the site's or
    /// the card of the downloads: it keeps the keys while it is open, and
    /// gives them back to what had them as it closes.
    Panel,
    /// The rows of the sidebar: see [`crate::sidebar_keys`].
    Sidebar,
    /// The controls of the bar at the top of the window or of the strip of
    /// the web panels, as `F6` brings them: Tab goes through them, Escape
    /// gives the keys back to the page.
    Controls(keyboard_areas::Controls),
}

/// A context menu, open where the user asked for it.
#[derive(Clone)]
struct Menu {
    about: About,
    /// Where in the window.
    at: Point<Pixels>,
    groups: Vec<Vec<context_menu::Item>>,
    /// The action the highlight is on, counted through the groups.
    highlighted: Option<usize>,
    /// The sub-menu open in it.
    sub: Option<context_menu::OpenSubMenu>,
}

/// What a menu is about.
#[derive(Clone)]
enum About {
    /// A tab, pointed at among the tabs.
    Tab(TabId),
    /// Tabs picked together, in the order of the list: the menu of a tab
    /// pointed at among them.
    Tabs(Vec<TabId>),
    /// A place in this tab's page. The menu goes when that page is no
    /// longer the one in view.
    Page(TabId),
    /// A text field of the browser's own. The field keeps the keys, so that
    /// nothing changes for what holds it: the shell hears them first, and
    /// has the menu's go to the menu.
    Field(Entity<TextField>),
    /// The spaces of the window.
    Spaces,
    /// A space, asked about on its mark.
    Space(SpaceId),
    /// A folder of the pinned tabs, or a group of the others.
    Folder(browser_core::FolderId),
    /// The sidebar, beside its rows.
    Sidebar,
    /// A live folder.
    LiveFolder(browser_core::session::live_folders::LiveFolderId),
    /// A web panel, by its id in the list.
    WebPanel(u64),
    /// The installed app of the window.
    App,
}

/// The keys shown next to the commands of the command bar: for each
/// command that has one, the browser's and the mods' alike, the first
/// chord that runs it.
fn shortcuts_of(keymap: &Keymap) -> HashMap<Invocation, SharedString> {
    let mut shortcuts = HashMap::new();
    for (_, chord, command) in keymap.bindings() {
        shortcuts
            .entry(command.clone())
            .or_insert_with(|| chord.to_string().into());
    }
    shortcuts
}

/// How near the window's edges a menu may come.
const MENU_MARGIN: f32 = 8.;

impl Menu {
    /// The tab the menu is about, or whose page it is about.
    fn tab(&self) -> Option<TabId> {
        match self.about {
            About::Tab(tab) | About::Page(tab) => Some(tab),
            About::Tabs(_)
            | About::Field(_)
            | About::Spaces
            | About::Space(_)
            | About::Folder(_)
            | About::Sidebar
            | About::LiveFolder(_)
            | About::WebPanel(_)
            | About::App => None,
        }
    }

    fn is_of_field(&self) -> bool {
        matches!(self.about, About::Field(_))
    }

    fn item(&self, action: usize) -> Option<&context_menu::Item> {
        self.groups.iter().flatten().nth(action)
    }

    /// Puts the highlight on `action`, or nowhere, and opens its sub-menu
    /// when it has one: another sub-menu closes.
    fn point(&mut self, action: Option<usize>) {
        let action = action.filter(|at| self.item(*at).is_some_and(|item| item.enabled));
        self.highlighted = action;
        self.sub = action
            .filter(|at| self.item(*at).is_some_and(|item| item.sub_menu.is_some()))
            .map(|of| context_menu::OpenSubMenu {
                of,
                highlighted: None,
            });
    }
}

pub struct Shell {
    /// What all the windows share.
    browser: Entity<Browser>,
    engine: Rc<Engine>,
    /// This window, as the browser knows it.
    handle: WindowHandle<Shell>,
    session: Session,
    pages: Pages,
    command_bar: Entity<CommandBar>,
    find_bar: Entity<FindBar>,
    /// The tab whose page the find bar is open for.
    find: Option<TabId>,
    /// The tab the find bar was last over: it is still drawn there while it
    /// leaves.
    find_last: Option<TabId>,
    /// The find bar is in its place, neither coming nor going.
    find_settled: bool,
    /// The find bar goes at once: the page it was over is no longer in view.
    find_at_once: bool,
    history_page: Entity<HistoryPage>,
    /// The page of the saved logins, which keeps what the user is doing
    /// there from one drawing to the next.
    passwords_page: Entity<PasswordsPage>,
    /// The page of the saved addresses and cards, as the passwords page.
    autofill_page: Entity<AutofillPage>,
    mods_page: Entity<ModsPage>,
    downloads_page: Entity<DownloadsPage>,
    archive_page: Entity<ArchivePage>,
    /// Links dragged over the window, while they are.
    links_over: Option<LinksOver>,
    /// The field an image dragged over the window is over.
    image_over: Option<ImageZone>,
    /// How many drags of links there were: tells one from the next.
    link_drags: u64,
    /// A tab of the window carried past its edge, while it is.
    carried_out: Option<tab_carry::CarriedOut>,
    /// What the user is asked before the window closes on downloads that
    /// have not ended, which would stop: `Asking` while the question is up,
    /// `Agreed` once they said to close all the same.
    downloads_at_quit: DownloadsAtQuit,
    /// What the user is asked whether to forget, while the question is up.
    asking_to_forget: Option<Forgetting>,
    /// What is shown of the AI tools that act on the window.
    agent_ui: agent::AgentUi,
    /// The chat with Claude beside the page.
    chat_ui: chat::ChatUi,
    notes_ui: notes::NotesUi,
    /// What the user is asked about the spaces, while it is up.
    spaces: spaces::SpaceQuestions,
    folders: folders::FolderQuestions,
    importing: importing::Importing,
    /// The dialogs that clear browsing data and forget a site.
    clearing: clearing::Clearing,
    /// The dialog that adds a search engine of the user's or changes one.
    engine_card: search_engines::EngineCard,
    /// The welcome a new profile opens on.
    welcoming: welcoming::Welcoming,
    /// The card that installs a site as an app, and the question before
    /// one is uninstalled.
    installing: installed_app::Installing,
    /// What the command bar lists, while it is open.
    bar: Option<Listing>,
    /// The new tab "Split view" opened beside the tab in view, for the
    /// command bar opened in it to fill: see [`Shell::filling`].
    split_blank: Option<TabId>,
    /// What the search engine suggests for the text in the command bar, for
    /// a user who has it asked.
    search_suggestions: SearchSuggestions,
    focus_handle: FocusHandle,
    keyboard: Option<Keyboard>,
    /// What has the keys in a page the shell draws, as a built-in page:
    /// Tab goes through the controls inside it.
    page_focus: FocusHandle,
    /// What has the keys while they are among the sidebar's buttons.
    sidebar_focus: FocusHandle,
    /// What holds the tabs and the buttons of the bar at the top.
    top_bar_focus: FocusHandle,
    /// What holds the buttons of the strip of the web panels.
    strip_focus: FocusHandle,
    /// The strip of the web panels was drawn last frame: `F6` goes to it.
    strip_drawn: bool,
    /// `F6` brought the keys to the controls of the bar at the top or of
    /// the strip, and they are there.
    controls_keys: Option<keyboard_areas::Controls>,
    /// Round the notes and the chat beside the page: Tab goes through the
    /// controls inside the one that has the keys.
    notes_focus: FocusHandle,
    chat_focus: FocusHandle,
    /// The control of a page the shell draws that had the keys before a
    /// dialog, a menu or the bar took them.
    keys_before: Option<FocusHandle>,
    /// The row of the sidebar the keys are on, while the sidebar has them,
    /// and where it was among the rows: see [`crate::sidebar_keys`].
    sidebar_keys: Option<(crate::sidebar_keys::Spot, usize)>,
    /// Where the pointer was when the sidebar's keys last moved over its
    /// rows: once it moved, it leads, and the row of the keys wears no ring
    /// and is not what a key's command about one tab acts on (see
    /// [`crate::aimed_tab`]).
    keys_led_at: Option<Point<Pixels>>,
    /// The tabs picked together in the list, to act on at once: see
    /// [`picking`].
    selection: browser_core::TabSelection,
    /// The selection was last changed by a key (Escape left it): the tabs
    /// look picked or not at once.
    selection_by_keys: bool,
    /// A tab picked with others is carried over the page area, and whether
    /// they would make a split of their own there: see [`split_drop`].
    picked_over_page: Option<bool>,
    sidebar_folded: bool,
    /// The sidebar, or the bar at the top, kept out of the way until the
    /// pointer reaches its edge, as the layout may have it.
    compact: compact::Compact,
    /// The order the tabs were used in, and going through them with
    /// Ctrl+Tab.
    switching: switching::Switching,
    /// The width the sidebar's edge was last dragged to, while it is
    /// dragged: it is kept in the settings once the edge is let go.
    sidebar_dragged: Option<f32>,
    /// The sidebar's edge is being dragged.
    sidebar_resizing: bool,
    /// A tab is carried among the others: the keys are kept from the page
    /// until it is let go.
    carrying: bool,
    notice: Option<PageNotice>,
    /// The tab whose page the blocker's panel is open for.
    blocking_panel: Option<TabId>,
    /// The tab whose site's settings are open.
    site_panel: Option<TabId>,
    /// The tab each download under way was asked for in, of the downloads
    /// begun in this window.
    downloading: HashMap<DownloadId, TabId>,
    /// The card of the downloads, under their button, is open.
    downloads_open: bool,
    /// The extensions, and their panel.
    extensions: Extensions,
    /// The tab whose page has the whole screen, for a video for instance.
    full_screen: Option<TabId>,
    /// The user gave the whole screen to what is in view, whichever tab
    /// that is: see [`Command::ToggleFullScreen`].
    screen_given: bool,
    /// The window was made to fill the screen for either, and goes back to
    /// what it was when the screen is given back.
    window_filled: bool,
    /// What pages ask and the user has not answered, the oldest first.
    asking: Vec<Asking>,
    /// The prompt last shown and the tab it was over, kept while it leaves.
    asked_last: Option<(TabId, Asked)>,
    /// The prompt is in its place: the page leaves the pointer to it.
    asking_settled: bool,
    /// The context menu, while one is open.
    menu: Option<Menu>,
    /// The action of the menu the pointer went to while a sub-menu was open,
    /// which the highlight goes to after a moment, unless the pointer went
    /// on into the sub-menu: see [`SUB_MENU_GRACE`].
    menu_switch: Option<usize>,
    /// The menu last shown, kept while it leaves.
    menu_last: Option<Menu>,
    /// Where the page a mod shows is scrolled to.
    mod_page_scroll: gpui::ScrollHandle,
    /// Pinned tabs to close for good once their pages agree to close.
    closing_for_good: HashSet<TabId>,
    /// The system shows the menu that is open, where it has menus of its
    /// own: the shell draws none and waits for what is chosen in it.
    menu_with_system: bool,
    /// What has the keys while the menu is open.
    menu_focus: FocusHandle,
    /// What has the keys while they are in the prompt.
    prompt_focus: FocusHandle,
    /// The question the keys were brought to, and the answer they are on.
    answering: Option<(PermissionRequestId, Choice)>,
    /// What pages wait on the user for and has no answer yet, the oldest
    /// first.
    waiting: Vec<Waiting>,
    /// The prompt last shown for it and the tab it was over, kept while it
    /// leaves and no longer: what was typed in it goes with it.
    waiting_last: Option<(TabId, WaitedPrompt)>,
    /// That prompt is in its place: the page leaves the pointer to it.
    waiting_settled: bool,
    /// What the prompt last in view was for. A prompt that comes into view
    /// takes the keys: the page waits on it.
    waiting_seen: Option<Waited>,
    /// Which pages have asked since they were loaded, and which the user
    /// stopped from asking.
    patience: dialog_prompt::Patience,
    /// Which app links are put to the user.
    app_links: AppLinks,
    /// The pages asked to close because the window was asked to.
    quitting: Quitting,
    /// Looks that a page asked to close does not keep the window open.
    watching_closing: Option<gpui::Task<()>>,
    /// The number of the last app link put to the user.
    last_app_link: u64,
    /// What the prompt the keys are in is for.
    typing: Option<Waited>,
    /// The card of the peek in view is in its place, neither coming nor
    /// going: its page is shown in it.
    peek_settled: bool,
    /// The peek last in view: once it is closed, its card is drawn from
    /// it while it leaves.
    peek_leaving: Option<Tab>,
    /// The tab that was active when the window was last drawn. A peek is
    /// there or not at once with the tab it is over.
    peek_under: Option<TabId>,
    /// The tabs in the page area as they were last drawn, and how they move.
    split_view: split::SplitView,
    /// The link under the pointer in a page.
    hovering: hovering::Hovering,
    /// Where the settings are scrolled: they are found as they were left.
    /// Their section is the one the address of their tab names.
    settings_scroll: SettingsScroll,
    window_title: String,
    save_scheduled: bool,
    /// The frames the window drew, told to the log.
    frames: crate::timing::Frames,
    /// Where the window is on the screen, for a normal window, saved with
    /// its session.
    placement: Option<browser_core::session::WindowPlacement>,
    /// What the window keeps to put its tabs to sleep.
    sleeping: Sleeping,
    /// What plays in the window's tabs.
    media: media::WindowMedia,
    /// What the window keeps to archive its tabs.
    archiving: archiving::Archiving,
    /// What the window offers of saved logins over its pages.
    logins: logins::Logins,
    /// What the window offers of saved addresses and cards over its pages.
    forms: autofill::Forms,
    /// The restyle panel, while it is open.
    restyling: restyle::Restyling,
    /// What captures the page in view and shares its address.
    capturing: capturing::Capturing,
    /// Which pages have an article, and which show it in reader view.
    reading: reader::Reading,
    /// The languages of the pages, and those translated.
    translating: translation::Translating,
    /// What the helpers wait on and offer in this window.
    helping: helping::Helping,
    /// The views mods add to the sidebar.
    mod_views: Entity<ModViews>,
    /// The views mods add to the new tab page.
    new_tab_views: Entity<ModViews>,
    /// The other views of mods the window runs: those its layout places,
    /// the pages of mods, the one open over it.
    layout_views: layout_views::LayoutViews,
    /// What the window keeps of being a mini window, when it is one.
    mini: mini::Mini,
    /// The cards that save and open sessions.
    put_aside: put_aside::PutAsideUi,
    /// The web panels beside the page.
    web_panels: web_panels::WebPanelsUi,
}

impl Shell {
    /// The shell of a window just opened: a normal window, whose tabs are
    /// kept between runs, as it was left when `restored` says how, a
    /// private one, or a mini window.
    pub fn new(
        browser: Entity<Browser>,
        kind: WindowKind,
        host: HostWindow,
        restored: Option<browser::Restored>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let handle = window
            .window_handle()
            .downcast::<Shell>()
            .expect("the window is the shell's");
        browser.update(cx, |browser, _| browser.window_opened(handle, kind));
        let private = kind == WindowKind::Private;
        let shared = browser.read(cx);
        let engine = shared.engine().clone();
        let mut app = None;
        let mut welcomed = false;
        let mut updated = false;
        let session = match kind {
            // An app's window starts where the app does.
            WindowKind::App(id) => {
                let (session, window) = installed_app::app_session(
                    shared.apps().get(id),
                    shared.app_icon(id),
                    shared.tab_ids(),
                    &engine,
                );
                app = window;
                session
            }
            // A private window opened for tabs moved to it starts as it is
            // given, to take them in.
            WindowKind::Private if restored.is_some() => {
                restored
                    .expect("a private window given its session")
                    .session
            }
            // A private window starts on a private tab of its own, ready to
            // go somewhere, and a mini window on a tab of its own.
            WindowKind::Private | WindowKind::Mini => {
                let mut session = match private {
                    true => Session::private(shared.tab_ids()),
                    false => Session::drawing_from(shared.tab_ids()),
                };
                session.open(BuiltIn::NewTab.url(), Placement::End, true);
                session
            }
            WindowKind::Normal => match restored {
                Some(restored) => {
                    let mut session = restored.session;
                    // A new profile opens on the welcome; one the browser
                    // was updated on is told so, once.
                    if restored.greets {
                        welcomed = welcoming::greet(&mut session, shared.profile());
                        updated = shared.profile().take_update(RUNNING_VERSION) && !welcomed;
                    }
                    session
                }
                // One more window beside those open.
                None => match shared.shared() {
                    Some(part) => Session::sharing(part, shared.tab_ids()),
                    None => shared
                        .profile()
                        .load_session(shared.settings().restore_tabs, shared.tab_ids()),
                },
            },
        };
        let welcoming = welcoming::Welcoming::new(&session, welcomed, shared.is_default_browser());
        let shortcuts = shortcuts_of(shared.keymap());
        // What all windows share is drawn again in each when it changes.
        // The settings may say tabs sleep sooner, or later.
        cx.observe(&browser, |shell, _, cx| {
            shell.look_for_sleep(std::time::Instant::now(), cx);
            cx.notify();
        })
        .detach();
        // The notes the panel and the strip show are written in every
        // window.
        let notes = browser.read(cx).notes().clone();
        cx.observe(&notes, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&browser, |shell, browser, event, cx| match event {
            BrowserEvent::KeymapChanged => {
                let shortcuts = shortcuts_of(browser.read(cx).keymap());
                shell
                    .command_bar
                    .update(cx, |bar, _| bar.set_shortcuts(shortcuts));
            }
            // The views read the options of the layout; the window takes
            // up its new layout as it is drawn.
            BrowserEvent::LayoutChanged => {
                shell.views_follow_window(cx);
                cx.notify();
            }
            // The views of mods follow the browser themselves.
            BrowserEvent::ModsChanged | BrowserEvent::ModStoreWritten { .. } => {}
            BrowserEvent::Cleared(id) => shell.clearing_done(*id, cx),
        })
        .detach();

        let engine_card = search_engines::EngineCard::new(window, cx);
        let command_bar = cx.new(|cx| CommandBar::new(browser.downgrade(), shortcuts, window, cx));
        cx.subscribe_in(&command_bar, window, Self::bar_event)
            .detach();
        let shell = cx.weak_entity();
        let find_bar = cx.new(|cx| {
            FindBar::new(
                Rc::new(move |bounds, window, cx| {
                    let scale = window.scale_factor();
                    // The bar cannot outlive the shell that shows it.
                    let _ = shell.update(cx, |shell: &mut Shell, _| {
                        // Not while it comes: the page shows through it.
                        if shell.find.is_some() && shell.find_settled {
                            let overlay = Some((bounds, px(find_bar::RADIUS)));
                            shell.pages.set_overlay(Over::FindBar, overlay, scale);
                        }
                    });
                }),
                window,
                cx,
            )
        });
        cx.subscribe_in(&find_bar, window, Self::find_event)
            .detach();
        let updating = browser.read(cx).updating().clone();
        cx.subscribe(&updating, |shell, _, Readied(version), cx| {
            if let Some(tab) = shell.session.in_view().map(Tab::id) {
                shell.tell(tab, format!("Restart to update to Navi {version}"), cx);
            }
        })
        .detach();
        let history_page = cx.new(|cx| HistoryPage::new(clock(), window, cx));
        cx.subscribe_in(
            &history_page,
            window,
            |shell, _, event, window, cx| match event {
                HistoryPageEvent::Open(url) => shell.handle(Intent::Go(url.clone()), window, cx),
                HistoryPageEvent::Forget(url) => {
                    shell.handle(Intent::ForgetVisited(url.clone()), window, cx)
                }
                HistoryPageEvent::Clear => shell.run(Command::ClearBrowsingData, window, cx),
                HistoryPageEvent::ForgetSite(site) => {
                    shell.ask_to_forget_site(site.clone());
                    cx.notify();
                }
                HistoryPageEvent::ShowArchive => shell.run(Command::ShowArchive, window, cx),
                HistoryPageEvent::Reopen(which) => shell.reopen_listed(*which, window, cx),
            },
        )
        .detach();
        let passwords = browser.read(cx).passwords().clone();
        let passwords_page =
            cx.new(|cx| PasswordsPage::new(passwords, browser.downgrade(), window, cx));
        let autofill = browser.read(cx).autofill().clone();
        let autofill_page = cx.new(|cx| AutofillPage::new(autofill, cx));
        let mods_page = cx.new(|cx| ModsPage::new(browser.clone(), window, cx));
        let downloads_page = cx.new(|cx| DownloadsPage::new(window, cx));
        let archive_page = cx.new(|cx| ArchivePage::new(clock(), window, cx));
        // A press in a page the shell draws gives it the keys, from the
        // sidebar too.
        let page_focus = cx.focus_handle();
        cx.on_focus_in(&page_focus, window, |shell, window, cx| {
            let controls = shell.controls_keys.take().is_some();
            if shell.sidebar_keys.take().is_some() || controls {
                shell.settle(window, cx);
            }
        })
        .detach();
        // The control that had the keys is no longer drawn, as a page
        // another tab replaced: they are given anew, or they would go
        // nowhere. GPUI draws no frame for what moves the keys then.
        cx.on_focus_lost(window, |shell, window, cx| {
            shell.give_keyboard(window, cx);
            window.on_next_frame(|window, _| window.refresh());
        })
        .detach();
        // The keys leave the permission prompt when something else of the
        // shell's takes them, a press beside it for instance.
        let prompt_focus = cx.focus_handle();
        cx.on_blur(&prompt_focus, window, |shell, window, cx| {
            if shell.answering.take().is_some() {
                shell.settle(window, cx);
            }
        })
        .detach();
        // Windows gives the keyboard to the window itself when it comes back
        // to the front: hand it on to who had it.
        cx.observe_window_activation(window, |shell, window, cx| {
            if window.is_window_active() {
                let handle = shell.handle;
                shell
                    .browser
                    .update(cx, |browser, _| browser.window_came_forward(handle));
                shell.give_keyboard(window, cx);
                // A mod edited in another program is followed once the
                // user is back, and so is the browser they chose in the
                // system's settings.
                shell
                    .browser
                    .update(cx, |browser, cx| browser.user_is_back(cx));
                // The window's backdrop is the one the system has.
                shell.sync_backdrop(cx);
            } else if shell.menu.take().is_some() {
                // A menu does not wait for a user who went to another
                // window: none of the system's does.
                cx.notify();
            }
        })
        .detach();
        // Nor does it stay where it was asked for while the window is made
        // another size under it. Where a normal window is now is saved.
        cx.observe_window_bounds(window, |shell, window, cx| {
            if shell.menu.take().is_some() {
                cx.notify();
            }
            // Nor the extensions' panel: the popup in it is a window of its
            // own, which would stay where it was.
            if shell.extensions.moved(window.bounds()) {
                shell.close_extensions();
                cx.notify();
            }
            if shell.placement.is_some() {
                shell.placement = Some(crate::window_placement::of(window, cx));
                shell.schedule_save(cx);
            }
        })
        .detach();
        // The system went light or dark: the settings say whether to follow.
        cx.observe_window_appearance(window, |shell, _, cx| {
            shell.apply_appearance(cx);
        })
        .detach();
        // While the menu of a text field is open, no key is the field's:
        // none moves its caret or changes its text behind the menu. The keys
        // of another window are that window's.
        let shell = cx.weak_entity();
        let this_window = handle.window_id();
        cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle().window_id() != this_window {
                return;
            }
            let held = shell.read_with(cx, |shell, _| shell.field_menu_takes_keys());
            if held.unwrap_or(false) {
                cx.stop_propagation();
            }
        })
        .detach();
        let shell = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            // Nothing is lost if the shell is already gone.
            shell
                .update(cx, |shell, cx| shell.asked_to_close(window, cx))
                .unwrap_or(true)
        });

        let options = browser.read(cx).layout().options.clone();
        let views_in = |place, window: &mut Window, cx: &mut Context<Self>| {
            let seen = mod_view::seen(&session).laid_out(&options);
            let views = cx.new(|cx| ModViews::new(browser.clone(), place, private, seen, cx));
            cx.subscribe_in(&views, window, Self::mod_views_event)
                .detach();
            views
        };
        let mod_views = views_in(ViewPlace::Sidebar, window, cx);
        let new_tab_views = views_in(ViewPlace::NewTab, window, cx);
        let layout_views = layout_views::LayoutViews {
            top: views_in(ViewPlace::SidebarTop, window, cx),
            toolbar: views_in(ViewPlace::Toolbar, window, cx),
            blocks: Vec::new(),
            pages: Vec::new(),
            overlay: None,
            closed: None,
        };
        let spaces = spaces::SpaceQuestions::new(window, cx);
        let folders = folders::FolderQuestions::new(window, cx);
        let importing = importing::Importing::new(window, cx);
        let put_aside = put_aside::PutAsideUi::new(window, cx);
        let mut shell = Self {
            session,
            mod_views,
            new_tab_views,
            layout_views,
            spaces,
            folders,
            importing,
            put_aside,
            clearing: clearing::Clearing::new(),
            welcoming,
            installing: installed_app::Installing::default(),
            pages: Pages::new(engine.clone(), host),
            engine,
            browser,
            handle,
            command_bar,
            find_bar,
            find: None,
            find_last: None,
            find_settled: false,
            find_at_once: false,
            history_page,
            passwords_page,
            autofill_page,
            mods_page,
            downloads_page,
            archive_page,
            links_over: None,
            image_over: None,
            engine_card,
            link_drags: 0,
            carried_out: None,
            downloads_at_quit: DownloadsAtQuit::NotAsked,
            asking_to_forget: None,
            agent_ui: agent::AgentUi::default(),
            chat_ui: chat::ChatUi::default(),
            notes_ui: notes::NotesUi::default(),
            bar: None,
            split_blank: None,
            search_suggestions: SearchSuggestions::default(),
            focus_handle: cx.focus_handle(),
            keyboard: None,
            page_focus,
            sidebar_focus: cx.focus_handle(),
            top_bar_focus: cx.focus_handle(),
            strip_focus: cx.focus_handle(),
            strip_drawn: false,
            controls_keys: None,
            notes_focus: cx.focus_handle(),
            chat_focus: cx.focus_handle(),
            keys_before: None,
            sidebar_keys: None,
            keys_led_at: None,
            selection: browser_core::TabSelection::default(),
            selection_by_keys: false,
            picked_over_page: None,
            sidebar_folded: false,
            compact: compact::Compact::default(),
            switching: switching::Switching::default(),
            sidebar_dragged: None,
            sidebar_resizing: false,
            carrying: false,
            notice: None,
            blocking_panel: None,
            site_panel: None,
            downloading: HashMap::new(),
            downloads_open: false,
            extensions: Extensions::default(),
            full_screen: None,
            screen_given: false,
            window_filled: false,
            asking: Vec::new(),
            asked_last: None,
            asking_settled: false,
            menu: None,
            menu_switch: None,
            menu_last: None,
            mod_page_scroll: gpui::ScrollHandle::new(),
            closing_for_good: HashSet::new(),
            menu_with_system: false,
            menu_focus: cx.focus_handle(),
            prompt_focus,
            answering: None,
            waiting: Vec::new(),
            waiting_last: None,
            waiting_settled: false,
            waiting_seen: None,
            patience: dialog_prompt::Patience::default(),
            app_links: AppLinks::default(),
            quitting: Quitting::default(),
            watching_closing: None,
            last_app_link: 0,
            typing: None,
            peek_settled: false,
            peek_leaving: None,
            peek_under: None,
            split_view: split::SplitView::default(),
            hovering: hovering::Hovering::default(),
            settings_scroll: SettingsScroll::default(),
            window_title: String::new(),
            save_scheduled: false,
            frames: crate::timing::Frames::default(),
            placement: matches!(kind, WindowKind::Normal)
                .then(|| crate::window_placement::of(window, cx)),
            sleeping: Sleeping::default(),
            media: media::WindowMedia::default(),
            archiving: archiving::Archiving::default(),
            logins: logins::Logins::default(),
            forms: autofill::Forms::default(),
            restyling: restyle::Restyling::default(),
            capturing: capturing::Capturing::default(),
            reading: reader::Reading::default(),
            mini: mini::Mini::new(kind, app),
            web_panels: web_panels::WebPanelsUi::default(),
            translating: translation::Translating::default(),
            helping: helping::Helping::default(),
        };
        // The pinned extensions have their buttons from the start: the
        // window takes the extensions as the engine last told them, and
        // asks for them again, for those added since.
        if engine::EXTENSIONS {
            let listed = shell.browser.read(cx).extensions().to_vec();
            shell.extensions.set_listed(listed);
            shell.engine.list_extensions();
        }
        if shell.session.active().is_none()
            || matches!(kind, WindowKind::Private | WindowKind::Mini)
        {
            // Nothing to come back to, or nothing but the pinned tabs of a
            // user who starts without the others: ready to go somewhere.
            // So is a private window, which comes back to nothing, and a
            // mini window until it is given its link.
            shell.open_bar(Listing::Places, window, cx);
        } else {
            shell.settle(window, cx);
        }
        if updated {
            cx.spawn(async move |shell, cx| {
                cx.background_executor().timer(UPDATE_TOLD_AFTER).await;
                // The window may have closed meanwhile.
                let _ = shell.update(cx, |shell, cx| {
                    shell.tell_window_notice(
                        format!("Updated to {RUNNING_VERSION}"),
                        "What's new",
                        Command::ShowWhatsNew,
                        cx,
                    );
                });
            })
            .detach();
        }
        shell
    }

    /// Runs a command, whatever asked for it.
    pub fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        self.run_on(command, None, window, cx);
    }

    /// Runs a command, one about one tab on `aimed` in place of the active
    /// tab when it is given: the tab its key pointed at (see
    /// [`crate::aimed_tab`]).
    fn run_on(
        &mut self,
        command: Command,
        aimed: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::debug!("running {command:?}");
        // A mini window runs what is about its page, and leaves the rest to
        // the window in front.
        if self.mini_runs(command, window, cx) {
            return;
        }
        let active = self.session.active_id();
        // The tab a command about one tab acts on.
        let target = aimed.or(active);
        // A command about the page is about the one the user is on: the
        // peek, when the active tab has one over it.
        let in_view = self.session.in_view_id();
        // A command leaves the blocker's panel, unless it is the panel's own.
        let panel = self.blocking_panel.take();
        let site_panel = self.site_panel.take();
        // So it does the card of the downloads.
        let downloads_were_open = std::mem::take(&mut self.downloads_open);
        // And that of the extensions.
        self.close_extensions();
        // A command closes the menu of the page.
        let menu_was_open = self.menu.take().is_some();
        // And the permission prompt, if the keys were in it: they go where
        // the command leaves them.
        let answering = self.answering.take();
        // So do they leave the prompt of what a page waits on.
        let typing = self.typing.take();
        let saving = self.leave_password_offer();
        match command {
            Command::GoToPrompt => {
                // The same keys give the keyboard back to the page. The
                // prompt of what the page waits on is the one that shows
                // when both ask.
                match self.waiting_in_view().map(|waiting| waiting.request) {
                    Some(request) if typing.is_none() => self.typing = Some(request),
                    Some(_) => {}
                    None if answering.is_none() => {
                        self.answering = self
                            .prompt_in_view()
                            .map(|asking| (asking.asked.request, Choice::FIRST));
                    }
                    None => {}
                }
                // With no question over the page, they go to the offer to
                // save a password.
                let asked = self.typing.is_some() || self.answering.is_some();
                if !asked && self.waiting_in_view().is_none() && self.prompt_in_view().is_none() {
                    let typing = !saving && self.password_offer_in_view();
                    self.type_in_password_offer(typing, window, cx);
                }
            }
            Command::NewTab => {
                // A tab that went nowhere yet is used again, rather than
                // leaving one more of them behind.
                match self.tab_on(BuiltIn::NewTab) {
                    Some(tab) => self.session.activate(tab),
                    None => {
                        self.session
                            .open(BuiltIn::NewTab.url(), Placement::End, true);
                    }
                }
                return self.open_bar(Listing::Places, window, cx);
            }
            Command::NewPrivateTab => {
                // As a new tab: one that went nowhere yet is used again.
                let waiting = self
                    .session
                    .tabs()
                    .iter()
                    .find(|tab| tab.is_private() && tab.built_in() == Some(BuiltIn::NewTab))
                    .map(|tab| tab.id());
                match waiting {
                    Some(tab) => self.session.activate(tab),
                    None => {
                        self.session
                            .open_private(BuiltIn::NewTab.url(), Placement::End, true);
                    }
                }
                return self.open_bar(Listing::Places, window, cx);
            }
            Command::NewWindow => {
                // Beside this one, on its space; from a window that shares
                // nothing, beside the window in front, on its space.
                let beside = self.shares().then(|| {
                    let placement = crate::window_placement::new_beside(window, cx);
                    (self.session.shown_space_id(), placement)
                });
                let browser = self.browser.clone();
                cx.defer(move |cx| browser::open_new_window(&browser, beside, cx));
            }
            Command::NewPrivateWindow => {
                // Opened from outside this window: the new one is made
                // while nothing else is.
                let browser = self.browser.clone();
                cx.defer(move |cx| {
                    browser::open_window(&browser, WindowKind::Private, Vec::new(), cx)
                });
            }
            Command::NewMiniWindow => {
                // On nothing yet: its command bar is open to say where.
                let browser = self.browser.clone();
                cx.defer(move |cx| {
                    browser::open_window(&browser, WindowKind::Mini, Vec::new(), cx)
                });
                self.bar = None;
            }
            // Only a mini window has a page to open elsewhere: see
            // `mini_runs`.
            Command::OpenInSpace => {}
            Command::EditAddress => return self.open_bar(Listing::Places, window, cx),
            Command::FindInPage => {
                // A page that stopped working has nothing to look in.
                let page = self.session.in_view().filter(|tab| tab.has_working_page());
                if let Some(tab) = page.map(|tab| tab.id()) {
                    // Asked for again, the bar has the keys again and what
                    // it found stays as it is.
                    let again = self.find == Some(tab);
                    self.find = Some(tab);
                    self.find_last = Some(tab);
                    self.find_at_once = false;
                    self.find_bar.update(cx, |bar, cx| bar.open(cx));
                    // The bar takes the keys, wherever they were.
                    self.keyboard = None;
                    if !again {
                        self.search(true, cx);
                    }
                }
                self.bar = None;
            }
            Command::CopyAddress => {
                // A built-in page has no address to give to anyone. A tab
                // pointed at gives its own, asleep too, as from its menu.
                let page = match aimed.and_then(|tab| self.session.tab(tab)) {
                    Some(tab) => Some(tab).filter(|tab| tab.built_in().is_none()),
                    None => self.session.in_view().filter(|tab| tab.has_page()),
                }
                .map(|tab| tab.url().to_string());
                if let Some(url) = page {
                    cx.write_to_clipboard(ClipboardItem::new_string(url));
                    // Told over the page in view: a tab out of view, pointed at,
                    // would have it told over nothing.
                    self.tell_in_view("Link copied", cx);
                }
                self.bar = None;
            }
            Command::ShowCommands => return self.open_bar(Listing::Commands, window, cx),
            Command::OpenSettings => self.show(BuiltIn::Settings),
            Command::ShowPasswords => {
                // A page opened anew starts on the list, every password
                // hidden.
                if self.tab_on(BuiltIn::Passwords).is_none() {
                    self.passwords_page.update(cx, PasswordsPage::reset);
                }
                self.show(BuiltIn::Passwords);
            }
            Command::ShowAutofill => {
                // A page opened anew starts on the lists, every card number
                // hidden.
                if self.tab_on(BuiltIn::Autofill).is_none() {
                    self.autofill_page.update(cx, AutofillPage::reset);
                }
                self.show(BuiltIn::Autofill);
            }
            Command::ShowMods => {
                // Whoever looks at the mods sees them as their files are.
                self.browser
                    .update(cx, |browser, cx| browser.reload_mods(cx));
                self.show(BuiltIn::Mods);
            }
            Command::AddMod => {
                self.browser
                    .update(cx, |browser, cx| browser.reload_mods(cx));
                self.show(BuiltIn::Mods);
                self.mods_page
                    .update(cx, |page, cx| page.open_adding(window, cx));
            }
            Command::ShowPrivacyReport => self.show(BuiltIn::PrivacyReport),
            Command::ShowExtensions => self.show_address(engine::EXTENSIONS_PAGE),
            Command::ShowApps => self.show(BuiltIn::Apps),
            Command::ShowWelcome => self.show_welcome(cx),
            Command::ShowWhatsNew => self.show(BuiltIn::WhatsNew),
            Command::SaveSession | Command::OpenSession | Command::ShowSessions => {
                self.run_put_aside(command, cx)
            }
            Command::InstallSiteAsApp => {
                if let Some(tab) = self.session.in_view_id() {
                    return self.offer_install(tab, window, cx);
                }
            }
            Command::KeepSiteAwake => {
                if let Some(tab) = in_view {
                    self.toggle_kept_awake(tab, cx);
                }
            }
            Command::AddWebPanel => {
                self.bar = None;
                return self.add_web_panel_in_view(window, cx);
            }
            Command::ToggleChat => {
                self.bar = None;
                self.toggle_chat(window, cx);
            }
            Command::ToggleNotes => {
                self.bar = None;
                self.toggle_notes(window, cx);
            }
            Command::NewNote => {
                self.bar = None;
                self.new_note(window, cx);
            }
            Command::AddPageToNotes => {
                self.bar = None;
                if let Some(tab) = self.session.in_view_id() {
                    return self.add_to_notes(tab, None, window, cx);
                }
            }
            Command::ExportNotes => {
                self.bar = None;
                self.export_notes(cx);
            }
            Command::RestartInSafeMode => {
                self.bar = None;
                return self.handle(Intent::RestartInSafeMode(true), window, cx);
            }
            Command::Quit => {
                self.bar = None;
                let browser = self.browser.clone();
                cx.defer(move |cx| browser::quit(&browser, cx));
            }
            Command::FillPassword => {
                self.bar = None;
                self.fill_password(window, cx);
            }
            Command::ShowHistory => {
                if self.tab_on(BuiltIn::History).is_none() {
                    self.history_page.update(cx, HistoryPage::reset);
                }
                self.show(BuiltIn::History);
            }
            Command::ShowArchive => {
                if self.tab_on(BuiltIn::Archive).is_none() {
                    self.archive_page.update(cx, ArchivePage::reset);
                }
                self.show(BuiltIn::Archive);
            }
            // What is closed is what is in view: a peek before the tab it
            // is over. A tab pointed at is closed itself.
            Command::CloseTab => match aimed.or(in_view) {
                Some(tab) => self.close_tab(tab),
                None => self.bar = None,
            },
            Command::ClosePeek => {
                // Its key closes one thing at a time: what this command
                // put away already was over the peek, and goes first.
                let over =
                    panel.is_some() || downloads_were_open || menu_was_open || self.bar.is_some();
                match (over, self.peek_in_view()) {
                    // What captures the page in view, or shows its QR
                    // code, is over the peek too.
                    (false, _) if self.capture_escaped() => {}
                    (false, Some(peek)) => self.close_tab(peek),
                    // Then the restyle panel over the page.
                    (false, None) if self.is_restyling() => self.close_restyle(),
                    // Then reader view, as its own Escape does in the page.
                    (false, None) if self.reading_in_view() => self.toggle_reader(cx),
                    // Then, in a mini window, the window itself.
                    (false, None) if self.mini_escaped(window, cx) => return,
                    _ => {}
                }
            }
            Command::RestyleSite => self.toggle_restyle(cx),
            Command::CapturePage => self.start_capture(cx),
            Command::ShareQrCode => self.toggle_qr_code(cx),
            Command::ReaderView => self.toggle_reader(cx),
            Command::TranslatePage => self.toggle_translation(cx),
            Command::KeepPeek => {
                if let Some(peek) = self.peek_in_view() {
                    self.session.keep(peek);
                }
                self.bar = None;
            }
            Command::SummarizePeek => {
                self.bar = None;
                self.summarize_peek(cx);
            }
            Command::ReopenClosedTab => self.reopen_closed(cx),
            Command::NextTab => self.session.activate_next(),
            Command::PreviousTab => self.session.activate_previous(),
            Command::RecentTab => self.recent_tab(false, window, cx),
            Command::RecentTabBack => self.recent_tab(true, window, cx),
            Command::MoveTabEarlier | Command::MoveTabLater => {
                // At either end of the tabs there is no further to go.
                let position = active.and_then(|tab| self.session.position(tab));
                let next = position.and_then(|position| match command {
                    Command::MoveTabEarlier => position.checked_sub(1),
                    _ => Some(position + 1),
                });
                if let (Some(tab), Some(next)) = (active, next) {
                    self.session.move_to(tab, next);
                }
            }
            Command::DuplicateTab => {
                if let Some(tab) = target {
                    self.duplicate(tab);
                }
                self.bar = None;
            }
            Command::MoveTabToNewWindow => {
                self.bar = None;
                if let Some(tab) = target {
                    self.move_tabs(&[tab], MoveTo::NewWindow, window, cx);
                }
            }
            Command::RenameTab => {
                self.bar = None;
                // A tab pointed at with no row to be named in (a favorite,
                // a tab of the strip) has its card stand by the pointer, or
                // by the row the keys are on.
                let at = aimed.map(|_| match self.keyed_row(window) {
                    Some(_) => self.menu_place(),
                    None => window.mouse_position(),
                });
                if let Some(tab) = target {
                    self.rename_tab(tab, at, cx);
                }
            }
            Command::GroupTab => {
                if let Some(tab) = target {
                    self.group_tabs(&[tab], cx);
                }
                self.bar = None;
            }
            Command::TogglePinned => {
                let pinned = target
                    .and_then(|tab| self.session.tab(tab))
                    .map(|tab| tab.is_pinned());
                match (target, pinned) {
                    (Some(tab), Some(true)) => self.session.unpin(tab),
                    (Some(tab), Some(false)) => self.session.pin(tab),
                    _ => {}
                }
                self.bar = None;
            }
            Command::ToggleMuted => {
                if let Some(tab) = target {
                    self.toggle_muted(tab);
                }
                self.bar = None;
            }
            Command::PictureInPicture => {
                self.with_page(|pages, tab| pages.picture_in_picture(tab, true));
                self.bar = None;
            }
            Command::ToggleFavorite => {
                if let Some(tab) = target {
                    self.toggle_favorite(tab);
                }
                self.bar = None;
            }
            Command::PutTabToSleep => {
                if let Some(tab) = target {
                    self.put_tab_to_sleep(tab, cx);
                }
                self.bar = None;
            }
            Command::SplitView => {
                self.bar = None;
                return self.split_with_new_tab(window, cx);
            }
            Command::UnsplitView => {
                if let Some(tab) = target {
                    self.session.unsplit(tab);
                }
                self.bar = None;
            }
            Command::SelectTab(position) => self.session.activate_position(usize::from(position)),
            Command::SelectLastTab => self.session.activate_last(),
            Command::ToggleSidebar => {
                // What hides until the pointer reaches it is shown or hidden
                // at once; a sidebar beside the page folds.
                let hides = self.browser.read(cx).layout().frame.hidden().is_some();
                if !self.toggle_hidden(hides) {
                    self.sidebar_folded = !self.sidebar_folded;
                }
            }
            Command::FocusNextArea => return self.focus_area(true, window, cx),
            Command::FocusPreviousArea => return self.focus_area(false, window, cx),
            Command::FocusSidebar => self.focus_sidebar(window, cx),
            Command::ToggleFullScreen => self.toggle_full_screen(window, cx),
            Command::Back => self.with_page(Pages::go_back),
            Command::Forward => self.with_page(Pages::go_forward),
            Command::Stop => self.with_page(|pages, tab| pages.stop(tab)),
            Command::FindNext | Command::FindPrevious => {
                if self.find.is_some() && self.find == in_view {
                    self.search(command == Command::FindNext, cx);
                } else {
                    // Nothing is being looked for yet: the bar comes, with
                    // what was last looked for.
                    return self.run(Command::FindInPage, window, cx);
                }
            }
            Command::Reload | Command::ReloadFresh => {
                let fresh = command == Command::ReloadFresh;
                match aimed {
                    // A tab asleep has nothing loaded to load again.
                    Some(tab) if self.pages.has_page(tab) => self.pages.reload(tab, fresh),
                    Some(_) => {}
                    None => self.with_page(|pages, tab| pages.reload(tab, fresh)),
                }
            }
            Command::ZoomIn => self.with_page(|pages, tab| pages.zoom(tab, Zoom::In)),
            Command::ZoomOut => self.with_page(|pages, tab| pages.zoom(tab, Zoom::Out)),
            Command::ResetZoom => self.with_page(|pages, tab| pages.zoom(tab, Zoom::Reset)),
            Command::Print => self.with_page(Pages::print),
            Command::OpenDevTools => self.with_page(Pages::open_dev_tools),
            Command::ViewSource => {
                // A built-in page has no source to show, nor has a source.
                let source = self
                    .session
                    .in_view()
                    .and_then(|tab| address::source_of(tab.url()));
                if let (Some(tab), Some(source)) = (in_view, source) {
                    self.session.open(source, Placement::OpenedBy(tab), true);
                }
                self.bar = None;
            }
            Command::ToggleBlocking => {
                let page = self.session.in_view().filter(|tab| tab.has_page());
                if let Some(url) = page.map(|tab| tab.url().to_string()) {
                    let mut settings = self.browser.read(cx).settings().clone();
                    settings.set_exempt(&url, !settings.exempts(&url));
                    self.change_settings(settings, cx);
                    // What the page already loaded stays as it is: it is
                    // loaded again, under the new rule.
                    self.with_page(|pages, tab| pages.reload(tab, false));
                }
                self.bar = None;
            }
            // Every download, on their page, as Chrome's key opens it; the
            // card under the button is the pointer's glance, and goes.
            Command::ShowDownloads => {
                if self.tab_on(BuiltIn::Downloads).is_none() {
                    self.downloads_page.update(cx, DownloadsPage::reset);
                }
                // The page says which files are gone since.
                self.browser
                    .update(cx, |browser, cx| browser.look_for_downloads(cx));
                self.downloads_open = false;
                self.show(BuiltIn::Downloads);
                self.bar = None;
            }
            Command::NextSpace
            | Command::PreviousSpace
            | Command::NewSpace
            | Command::RenameSpace
            | Command::DeleteSpace => self.run_on_spaces(command, window, cx),
            Command::NewFolder => self.new_folder(cx),
            Command::NewLiveFolder => self.new_live_folder(cx),
            Command::ImportFromBrowser => self.open_import(window, cx),
            Command::ClearBrowsingData => self.open_clearing(),
            Command::ForgetSite => self.ask_to_forget_site_in_view(),
            Command::ShowBlocking => {
                let page = self.session.in_view().filter(|tab| tab.has_page());
                self.blocking_panel = match (panel, page) {
                    (None, Some(tab)) => Some(tab.id()),
                    _ => None,
                };
                self.bar = None;
            }
            Command::ShowSiteSettings => {
                let page = self.session.in_view().filter(|tab| tab.has_page());
                self.site_panel = match (site_panel, page) {
                    (None, Some(tab)) => Some(tab.id()),
                    _ => None,
                };
                self.bar = None;
            }
        }
        self.settle(window, cx);
    }

    /// Does what a view asked for.
    pub fn handle(&mut self, intent: Intent, window: &mut Window, cx: &mut Context<Self>) {
        match intent {
            Intent::Run(command) => return self.run(command, window, cx),
            Intent::Activate(tab) => {
                self.session.activate(tab);
                self.sidebar_keys_follow(tab, cx);
            }
            Intent::PickTab(tab, pick) => return self.pick_tab(tab, pick, window, cx),
            Intent::Close(tab) => self.close_tab(tab),
            // A tab let go among the tabs: those picked with it come along.
            Intent::MoveTab(tab, position) => {
                self.land_carried(tab, |session| session.move_to(tab, position));
            }
            Intent::ResizeSplit(tab, shares) => self.session.resize_split(tab, &shares),
            Intent::Split(asked) => self.on_split(asked, cx),
            Intent::SplitBeside(tab, beside, after) => self.split_beside(tab, beside, after, cx),
            Intent::OutOfSplit(tab, then) => {
                self.session.take_out_of_split(tab);
                if let Some(then) = then {
                    return self.handle(*then, window, cx);
                }
            }
            Intent::ResetSidebarWidth => {
                self.sidebar_folded = false;
                self.sidebar_dragged = None;
                let mut settings = self.browser.read(cx).settings().clone();
                settings.sidebar_width = None;
                self.change_settings(settings, cx);
            }
            Intent::Go(url) => self.go(&url),
            Intent::OpenInNewTab(url) => {
                self.session.open(&url, Placement::End, true);
            }
            Intent::InstallAgent(kind) => {
                let installs = self.browser.read(cx).installs().clone();
                installs.update(cx, |installs, cx| installs.install(kind, cx));
            }
            Intent::RemoveAgent(kind) => {
                let installs = self.browser.read(cx).installs().clone();
                installs.update(cx, |installs, cx| installs.remove(kind, cx));
            }
            Intent::SignInAgent(kind) => {
                let installs = self.browser.read(cx).installs().clone();
                installs.update(cx, |installs, cx| installs.sign_in(kind, &[], cx));
            }
            Intent::FindModels(kind) => {
                let installs = self.browser.read(cx).installs().clone();
                installs.update(cx, |installs, cx| installs.retry_models(kind, cx));
            }
            Intent::StopSigningIn(kind) => {
                let installs = self.browser.read(cx).installs().clone();
                installs.update(cx, |installs, cx| installs.stop_signing_in(kind, cx));
            }
            Intent::ChangeSettings(settings) => self.change_settings(settings, cx),
            Intent::EditEngine(bang) => self.open_engine_card(bang, cx),
            Intent::RemoveEngine(bang) => self.remove_engine(&bang, cx),
            Intent::ReturnKeys => self.give_keyboard(window, cx),
            Intent::ChangeBlockingHere(settings) => {
                self.change_settings(settings, cx);
                // What the page already loaded stays as it is: it is loaded
                // again, under the new rule.
                self.with_page(|pages, tab| pages.reload(tab, false));
            }
            Intent::DismissBlockingPanel => self.blocking_panel = None,
            Intent::DismissSitePanel => self.site_panel = None,
            Intent::ResetSiteZoom => self.with_page(|pages, tab| pages.zoom(tab, Zoom::Reset)),
            Intent::ChangeSite(url, choices) => {
                let before = self.browser.read(cx).site_settings().choices(&url);
                self.browser.update(cx, |browser, cx| {
                    browser.set_site_choices(&url, choices, cx)
                });
                // What the page already loaded stays as it is: it is loaded
                // again, under the new choices, when they count only from
                // a load.
                if before.reload_for(&choices) {
                    self.with_page(|pages, tab| pages.reload(tab, false));
                }
            }
            Intent::SetPermission(url, permission, decision) => {
                self.browser.update(cx, |browser, cx| {
                    browser.set_permission(&url, permission, decision, cx)
                });
            }
            Intent::ClearSiteData => self.clear_site_data_in_view(cx),
            Intent::Translation(act) => self.translation_act(act, cx),
            Intent::CheckForUpdates => self
                .browser
                .update(cx, |browser, cx| browser.check_for_updates(cx)),
            Intent::RestartToUpdate => {
                self.browser
                    .update(cx, |browser, _| browser.restart_to_update());
                // Every window closes, this one among them: not from
                // inside it.
                let browser = self.browser.clone();
                cx.defer(move |cx| browser::quit(&browser, cx));
                return;
            }
            Intent::RestartInSafeMode(safe) => {
                self.browser
                    .update(cx, |browser, _| browser.restart_in_safe_mode(safe));
                let browser = self.browser.clone();
                cx.defer(move |cx| browser::quit(&browser, cx));
                return;
            }
            Intent::MakeDefaultBrowser => self.browser.read(cx).make_default_browser(),
            Intent::TrustAnyway => {
                if let Some(tab) = self.session.in_view()
                    && self.pages.has_page(tab.id())
                {
                    let url = tab.url().to_string();
                    self.browser
                        .update(cx, |browser, _| browser.trust_anyway(&url));
                    self.pages.trust_anyway(tab.id(), &url);
                }
            }
            Intent::GoWithoutHttps => {
                if let Some(tab) = self.session.in_view()
                    && self.pages.has_page(tab.id())
                {
                    self.pages.go_without_https(tab.id(), tab.url());
                }
            }
            Intent::ShowSettingsSection(section) => {
                self.show_settings(section, None);
                // Whoever looks at the mods sees them as their files are.
                self.browser
                    .update(cx, |browser, cx| browser.reload_mods(cx));
            }
            Intent::OpenModsFolder => self.browser.read(cx).open_mods_folder(cx),
            Intent::CopyShippedMod(id) => self
                .browser
                .update(cx, |browser, cx| browser.copy_shipped_mod(&id, cx)),
            Intent::ShowDownloadsCard => {
                self.downloads_open = true;
                // The card says which files are gone since.
                self.browser
                    .update(cx, |browser, cx| browser.look_for_downloads(cx));
            }
            Intent::DismissDownloads => self.downloads_open = false,
            Intent::ToggleExtensions => {
                if self.extensions.is_open() {
                    self.close_extensions();
                } else {
                    // The list is read again, for what was added since.
                    self.extensions.open(window.bounds());
                    self.browser.read(cx).engine().list_extensions();
                }
            }
            Intent::DismissExtensions => self.close_extensions(),
            Intent::OpenExtension(id) => self.open_extension(&id, cx),
            Intent::OpenPinnedExtension(id) => {
                if self.extensions.opened_from(&id) {
                    self.close_extensions();
                } else {
                    self.close_extensions();
                    self.extensions.open_pinned(&id, window.bounds());
                    self.open_extension(&id, cx);
                }
            }
            Intent::PinExtension(id, pinned) => {
                let mut settings = self.browser.read(cx).settings().clone();
                settings.set_extension_pinned(&id, pinned);
                self.change_settings(settings, cx);
            }
            // The list says it stopped when the engine does.
            Intent::CancelDownload(download) => self
                .browser
                .update(cx, |browser, cx| browser.cancel_download(download, cx)),
            Intent::PauseDownload(download) => self
                .browser
                .update(cx, |browser, _| browser.pause_download(download)),
            Intent::ResumeDownload(download) => self
                .browser
                .update(cx, |browser, cx| browser.resume_download(download, cx)),
            Intent::RevealDownload(download) => {
                let revealed = self
                    .browser
                    .update(cx, |browser, cx| browser.reveal_download(download, cx));
                if revealed {
                    self.downloads_open = false;
                }
            }
            Intent::OpenDownload(download) => {
                let file = self
                    .browser
                    .read(cx)
                    .downloads()
                    .iter()
                    .find(|one| one.id() == download && one.has_file())
                    .map(|one| one.path().to_path_buf());
                match file {
                    Some(file) if file.exists() => {
                        cx.open_with_system(&file);
                        // The card was for finding it.
                        self.downloads_open = false;
                    }
                    // Gone since it was last looked for: the list is to
                    // say so, rather than nothing opening.
                    Some(_) => self
                        .browser
                        .update(cx, |browser, cx| browser.look_for_downloads(cx)),
                    None => {}
                }
            }
            Intent::DownloadAgain(download) => self.download_again(download, window, cx),
            Intent::ForgetDownload(download) => {
                self.browser.update(cx, |browser, cx| {
                    browser.forget_downloads(Some(download), cx)
                });
                self.downloads_forgotten(cx);
            }
            Intent::ClearDownloads => {
                self.browser
                    .update(cx, |browser, cx| browser.forget_downloads(None, cx));
                self.downloads_forgotten(cx);
            }
            Intent::Helper(asked) => self.on_helper(asked, cx),
            Intent::ForgetBlockingCounts => self
                .browser
                .update(cx, |browser, cx| browser.forget_blocking_counts(cx)),
            Intent::AnswerPermission(request, answer) => {
                self.answer_permission(request, answer, cx)
            }
            Intent::OpenTabMenu(tab, at) => self.open_tab_menu(tab, at, window, cx),
            Intent::Folder(asked) => return self.on_folder(asked, window, cx),
            Intent::Live(asked) => return self.on_live(asked, window, cx),
            Intent::TabName(asked) => return self.on_tab_name(asked, window, cx),
            Intent::ToggleMuted(tab) => self.toggle_muted(tab),
            Intent::ControlMedia(tab, control) => self.control_media(tab, control),
            Intent::OpenSidebarMenu(at) => self.open_sidebar_menu(at, cx),
            Intent::OpenSpaceMenu(space, at) => self.open_space_menu(space, at, cx),
            Intent::OpenSpacesMenu(at) => {
                self.menu = Some(Menu {
                    about: About::Spaces,
                    at,
                    groups: space_bar::menu(&Spaces::of(&self.session), self.keymap(cx)),
                    highlighted: None,
                    sub: None,
                });
            }
            Intent::PointInMenu(action) => {
                let Some(menu) = &mut self.menu else {
                    return;
                };
                match (menu.sub, action) {
                    // The pointer left the menu, perhaps for its sub-menu.
                    (Some(_), None) => {}
                    (Some(sub), Some(at)) if sub.of == at => self.menu_switch = None,
                    // Gone to another action, perhaps on its way to the
                    // sub-menu: the highlight goes after a moment.
                    (Some(_), Some(at)) => {
                        self.menu_switch = Some(at);
                        cx.spawn_in(window, async move |shell, cx| {
                            cx.background_executor().timer(SUB_MENU_GRACE).await;
                            // Fails only when the browser is closing.
                            let _ = shell.update(cx, |shell, cx| {
                                if shell.menu_switch == Some(at) {
                                    shell.menu_switch = None;
                                    if let Some(menu) = &mut shell.menu {
                                        menu.point(Some(at));
                                    }
                                    cx.notify();
                                }
                            });
                        })
                        .detach();
                    }
                    (None, action) => menu.point(action),
                }
            }
            Intent::PointInSubMenu(line) => {
                self.menu_switch = None;
                if let Some(menu) = &mut self.menu
                    && let Some(sub) = &mut menu.sub
                {
                    let of = menu.groups.iter().flatten().nth(sub.of);
                    sub.highlighted = line.filter(|line| {
                        of.and_then(|of| of.in_sub_menu(*line))
                            .is_some_and(|item| item.enabled)
                    });
                    menu.highlighted = Some(sub.of);
                }
            }
            Intent::CloseSubMenu => {
                self.menu_switch = None;
                if let Some(menu) = &mut self.menu
                    && let Some(sub) = menu.sub.take()
                {
                    menu.highlighted = Some(sub.of);
                }
            }
            Intent::ChooseInSubMenu { of, line } => {
                self.menu_switch = None;
                let chosen = self.menu.take().and_then(|menu| {
                    let item = menu
                        .item(of)?
                        .in_sub_menu(line)
                        .filter(|item| item.enabled)?;
                    let action = item.action.clone();
                    Some((menu.about, action))
                });
                return self.take_menu_choice(chosen, window, cx);
            }
            Intent::ChooseInMenu(action) => {
                self.menu_switch = None;
                // An item that opens a sub-menu opens it, the highlight on
                // its first action, as the keys would have it.
                if let Some(menu) = &mut self.menu
                    && let Some(groups) = menu
                        .item(action)
                        .filter(|item| item.enabled && item.sub_menu.is_some())
                {
                    let highlighted = context_menu::first_in_sub_menu(groups);
                    menu.highlighted = Some(action);
                    menu.sub = Some(context_menu::OpenSubMenu {
                        of: action,
                        highlighted,
                    });
                    cx.notify();
                    return;
                }
                let chosen = self.menu.take().and_then(|menu| {
                    let item = menu.item(action).filter(|item| item.enabled)?;
                    let action = item.action.clone();
                    Some((menu.about, action))
                });
                return self.take_menu_choice(chosen, window, cx);
            }
            Intent::DismissMenu => {
                self.menu_switch = None;
                self.menu = None;
            }
            Intent::ChooseAnswer(choice) => {
                if let Some((_, chosen)) = &mut self.answering {
                    *chosen = choice;
                }
            }
            Intent::ForgetPermissions(site) => self
                .browser
                .update(cx, |browser, cx| browser.reset_sites(Some(&site), cx)),
            Intent::ForgetAllPermissions => self
                .browser
                .update(cx, |browser, cx| browser.reset_sites(None, cx)),
            Intent::ForgetVisited(url) => self
                .browser
                .update(cx, |browser, cx| browser.forget_visited(&url, cx)),
            Intent::AskToForget(forgetting) => self.asking_to_forget = Some(forgetting),
            Intent::OpenApp(id) => self.open_app(id, cx),
            Intent::AskToUninstallApp(id) => self.installing.ask_to_uninstall(id),
            Intent::ShowSpace(space) => {
                self.session.show_space(space);
                self.bar = None;
            }
            // A tab let go on a space's mark takes those picked with it.
            // A tab of a split, alone, asks whether the split goes with it,
            // unless Alt carried the whole split.
            Intent::MoveToSpace(tab, space) => match self.picked_with(tab) {
                None if self.session.split_of(tab).is_some() => {
                    if window.modifiers().alt {
                        self.move_split_to_space(tab, space, cx);
                    } else {
                        self.ask_how_split_moves(tab, space, window.mouse_position());
                    }
                }
                _ => {
                    for tab in self.carried_with(tab) {
                        self.move_tab_to_space(tab, space, cx);
                    }
                }
            },
            Intent::AnswerPasswordOffer(number, answer) => {
                self.answer_password_offer(number, answer, cx)
            }
            Intent::TypeInPasswordOffer(typing) => self.type_in_password_offer(typing, window, cx),
            Intent::AnswerAutofillOffer(number, answer) => {
                self.answer_autofill_offer(number, answer, cx)
            }
            // A tab let go among the favorites takes those picked with it,
            // in their order.
            Intent::Favorite(FavoriteAsk::Place(tab, at)) => {
                for (offset, tab) in self.carried_with(tab).into_iter().enumerate() {
                    self.on_favorite(FavoriteAsk::Place(tab, at.map(|at| at + offset)));
                }
            }
            Intent::Favorite(asked) => self.on_favorite(asked),
            Intent::Archive(asked) => self.on_archive(asked, cx),
            Intent::Welcome(asked) => self.welcome_asked(asked, window, cx),
            Intent::PutAside(asked) => self.on_put_aside(asked, cx),
        }
        self.settle(window, cx);
    }

    /// Makes `settings` the settings: kept, saved and followed at once, in
    /// every window.
    fn change_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        self.browser
            .update(cx, |browser, cx| browser.change_settings(settings, cx));
        self.sync_backdrop(cx);
    }

    /// Takes in what the search engine suggests for the text in the command
    /// bar, when this window asked for it in `fetch`: it comes after the
    /// rows that are there.
    pub fn search_suggested(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
        cx: &mut Context<Self>,
    ) {
        // They take the place of what an earlier answer left there, even
        // when the engine suggests nothing.
        self.search_suggestions.fetched(fetch, result);
        if self.bar == Some(Listing::Places) {
            let rows = self.search_suggestions.rows().to_vec();
            self.command_bar
                .update(cx, |bar, cx| bar.offer_after(rows, cx));
        }
    }

    /// Whether a download of this window's pages is under way as `download`.
    pub fn is_downloading(&self, download: DownloadId) -> bool {
        self.downloading.contains_key(&download)
    }

    /// Takes in what the engine tells of a file a page of this window gives
    /// to keep.
    pub fn download_event(
        &mut self,
        download: DownloadId,
        event: DownloadEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let in_view = self.session.in_view_id();
        let tell = |shell: &mut Self, text: String, cx: &mut Context<Self>| {
            if let Some(tab) = in_view {
                shell.tell(tab, text, cx);
            }
        };
        match event {
            DownloadEvent::Asked {
                page,
                url,
                name,
                page_shows,
            } => {
                // Where a private tab's download came from is not kept.
                let tab = pages::tab_of(page);
                let from = self
                    .session
                    .tab(tab)
                    .is_some_and(|tab| !tab.is_private())
                    .then_some(url);
                let begun = self.browser.update(cx, |browser, cx| {
                    browser.download_asked(download, &name, from, cx)
                });
                let Begun::New(begun) = begun else {
                    return;
                };
                self.note_download_source(download.0, tab, cx);
                if let Some(name) = begun {
                    tell(self, format!("Downloading {name}"), cx);
                }
                // The download is its page's: the page stays until it ends.
                self.pages.download_began(tab);
                self.downloading.insert(download, tab);
                if self.session.tab(tab).is_some() {
                    match page_shows {
                        // The tab was sent to the file's address and its
                        // page stayed where it was.
                        Some(url) => self.session.update(tab, PageUpdate::Url(url)),
                        // A tab opened for the file alone has nothing to show.
                        None => {
                            self.session.close(tab);
                            if self.session.tabs().is_empty() {
                                self.session
                                    .open(BuiltIn::NewTab.url(), Placement::End, true);
                            }
                        }
                    }
                    self.settle(window, cx);
                }
            }
            DownloadEvent::Received {
                bytes,
                of,
                per_second,
            } => self.browser.update(cx, |browser, cx| {
                browser.download_received(download.0, bytes, of, per_second, cx)
            }),
            halt @ (DownloadEvent::Paused | DownloadEvent::Interrupted) => {
                let paused = halt == DownloadEvent::Paused;
                self.browser.update(cx, |browser, cx| {
                    browser.download_halted(download.0, paused, cx)
                });
            }
            DownloadEvent::Ended(end) => {
                if let Some(tab) = self.downloading.remove(&download) {
                    self.pages.download_ended(tab);
                }
                let state = browser::download_state(end);
                let said = self.browser.update(cx, |browser, cx| {
                    browser.download_ended(download.0, state, cx)
                });
                if let Some(said) = said {
                    tell(self, said, cx);
                }
                self.offer_download_name(download.0, cx);
            }
        }
        cx.notify();
    }

    /// Downloads were forgotten: an empty list has no panel to show.
    /// Fetches again a download that ended without its file: it takes the
    /// place of the one that did not finish. A page of the window that is
    /// not private fetches it, the one shown first; without one, it is
    /// opened in a tab, which closes when the download begins.
    fn download_again(
        &mut self,
        download: browser_core::downloads::DownloadId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let browser = self.browser.read(cx);
        let Some(url) = browser
            .downloads()
            .iter()
            .find(|one| one.id() == download)
            .and_then(|one| one.again())
            .map(str::to_string)
        else {
            return;
        };
        self.browser.update(cx, |browser, cx| {
            browser.forget_downloads(Some(download), cx)
        });
        let fetcher = self
            .session
            .in_view_id()
            .into_iter()
            .chain(self.session.tabs().iter().map(|tab| tab.id()))
            .find(|&tab| {
                self.pages.has_page(tab)
                    && self.session.tab(tab).is_some_and(|tab| !tab.is_private())
            });
        match fetcher {
            Some(tab) => self.pages.download(tab, &url),
            None => {
                self.session.open(url, Placement::End, false);
                self.settle(window, cx);
            }
        }
    }

    fn downloads_forgotten(&mut self, cx: &App) {
        self.downloads_open &= !self.browser.read(cx).downloads().is_empty();
    }

    /// The browser was started, or started again while it runs, with these
    /// arguments: the addresses among them open in tabs of their own, and
    /// the window comes forward.
    pub fn launched(&mut self, arguments: &[String], window: &mut Window, cx: &mut Context<Self>) {
        for url in arguments
            .iter()
            .filter_map(|argument| address::of_launch(argument))
        {
            if self.mini.is_on() {
                self.mini_open(url);
            } else {
                // In the space that claims its site, if one does.
                self.session.open_claimed(url);
            }
            // The command bar was open to go somewhere, and this is
            // somewhere: it is not left over the page that comes.
            self.bar = None;
        }
        window.activate_window();
        self.settle(window, cx);
    }

    /// Brings `tab` into view, and the window forward, when the tab is in
    /// this window. `false` when it is not.
    pub fn reveal_tab(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.session.tab(tab).is_none() {
            return false;
        }
        self.session.activate(tab);
        window.activate_window();
        self.settle(window, cx);
        true
    }

    /// Follows links dragged over the window, and opens those let go on
    /// the tabs where they were let go, the first of them in view.
    pub fn link_drag(&mut self, drag: LinkDrag, window: &mut Window, cx: &mut Context<Self>) {
        match drag {
            LinkDrag::Over {
                pointer,
                links,
                image,
            } => {
                self.set_image_over(image, cx);
                if !links {
                    return;
                }
                if self.links_over.is_none() {
                    self.link_drags += 1;
                }
                self.links_over = Some(LinksOver {
                    pointer,
                    drag: self.link_drags,
                });
                cx.notify();
            }
            LinkDrag::Left => self.links_gone(cx),
            LinkDrag::ImageDropped { image, ours } => {
                self.links_gone(cx);
                self.image_dropped(image, ours, window, cx);
            }
            LinkDrag::Dropped { links, position } => {
                self.links_gone(cx);
                let urls = links.iter().filter_map(|link| address::of_launch(link));
                for (index, url) in urls.enumerate() {
                    let tab = self.session.open(url, Placement::End, index == 0);
                    self.session.move_to(tab, position + index);
                    self.bar = None;
                }
                window.activate_window();
                self.settle(window, cx);
            }
        }
    }

    fn links_gone(&mut self, cx: &mut Context<Self>) {
        self.links_over = None;
        self.set_image_over(None, cx);
        cx.notify();
    }

    /// Whether the engine's pages of this window are in `host`.
    pub fn is_in(&self, host: HostWindow) -> bool {
        self.pages.host() == host
    }

    /// The engine told what extensions the user added.
    pub fn extensions_listed(
        &mut self,
        listed: Vec<engine::Extension>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.extensions.set_listed(listed);
        self.read_extension_actions(window);
        cx.notify();
    }

    /// What an extension's button shows may have changed.
    pub fn extension_actions_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.extensions.actions_changed();
        self.read_extension_actions(window);
        cx.notify();
    }

    /// What the buttons of extensions show on the page in view, as read.
    pub fn extension_actions(
        &mut self,
        actions: Vec<(String, engine::ExtensionAction)>,
        cx: &mut Context<Self>,
    ) {
        self.extensions.take_actions(actions);
        cx.notify();
    }

    /// Has what the extensions' buttons show read for the page in view,
    /// when it is another page than they were read for, or they changed.
    fn read_extension_actions(&mut self, window: &Window) {
        if !engine::EXTENSIONS {
            return;
        }
        let page = self.session.in_view_id().map(pages::page_of);
        let scale = window.scale_factor();
        if let Some(ids) = self.extensions.actions_to_read(page, scale) {
            self.engine
                .read_extension_actions(self.pages.host(), page, ids, scale);
        }
    }

    /// Takes in what the engine tells of the popup of an extension over
    /// this window's pages.
    /// Opens `url` in a new tab in view, as an extension asked.
    pub fn show_in_tab(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_extensions();
        self.session.open(url, Placement::End, true);
        self.bar = None;
        window.activate_window();
        self.settle(window, cx);
    }

    pub fn popup_event(&mut self, event: engine::PopupEvent, cx: &mut Context<Self>) {
        match event {
            engine::PopupEvent::Sized { width, height } => {
                self.extensions.popup_sized(width, height)
            }
            // A link the popup opens goes in a tab of its own, as one
            // opened from a page does.
            engine::PopupEvent::Opened(url) => {
                self.close_extensions();
                self.session.open(&url, Placement::End, true);
            }
            engine::PopupEvent::Closed => {
                self.extensions.popup_closed();
                self.pages.place_popup(None, 1.);
            }
        }
        cx.notify();
    }

    /// Closes the panel of the extensions, and the popup it shows.
    fn close_extensions(&mut self) {
        if self.extensions.close() {
            self.pages.close_popup();
        }
    }

    /// Shows the popup of the extension of `id` in the panel, or opens its
    /// settings in a tab when it has no popup.
    /// Whether the tab in view is private, in a private window or not: an
    /// extension acts there only if it is allowed in private.
    fn in_private_tab(&self) -> bool {
        self.session.is_private() || self.session.active().is_some_and(|tab| tab.is_private())
    }

    fn open_extension(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(extension) = self.extensions.get(id).cloned() else {
            return;
        };
        match (extension.popup, extension.options) {
            (Some(popup), _) if extension.enabled => {
                self.extensions.show_popup(id);
                // Chrome keeps the popup of an extension that does not run
                // apart in private windows in the profile's storage, as all
                // its pages.
                let private = self.in_private_tab() && extension.split_in_private;
                self.pages.open_popup(&popup, private);
            }
            (_, Some(options)) => {
                self.close_extensions();
                if self.in_private_tab() && !extension.split_in_private {
                    // Its pages are in the profile's storage: they open
                    // where the profile's are.
                    let browser = self.browser.clone();
                    cx.defer(move |cx| browser::shown(&browser, options, false, cx));
                } else {
                    self.session.open(&options, Placement::End, true);
                }
            }
            // Nothing to show of it but Chrome's page.
            _ => {
                self.close_extensions();
                self.show_address(engine::EXTENSIONS_PAGE);
            }
        }
    }

    /// Where the popup of an extension goes: told by the panel that holds it.
    fn extension_popup_bounds(&self, cx: &Context<Self>) -> extensions_panel::PopupBoundsHandler {
        let shell = cx.weak_entity();
        Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            let _ = shell.update(cx, |shell: &mut Shell, _| {
                let radius = px(extensions_panel::POPUP_RADIUS);
                shell.pages.place_popup(Some((bounds, radius)), scale);
            });
        })
    }

    /// Goes to a tab on `url`, a page of Chromium's own: the one that is
    /// on it, or the active tab when it went nowhere yet, or a new one.
    fn show_address(&mut self, url: &str) {
        let private = self.session.is_private();
        let on_it = self
            .session
            .all_tabs()
            .find(|tab| tab.url().starts_with(url) && tab.is_private() == private)
            .map(|tab| tab.id());
        let blank = self
            .session
            .active()
            .filter(|tab| tab.built_in() == Some(BuiltIn::NewTab) && tab.is_private() == private)
            .map(|tab| tab.id());
        match (on_it, blank) {
            (Some(tab), _) => self.session.activate(tab),
            (None, Some(tab)) => self.session.navigate(tab, url),
            (None, None) => {
                self.session.open(url, Placement::End, true);
            }
        }
        self.bar = None;
    }

    /// Whether the page of `tab` is this window's: the tab is one of its
    /// tabs or peeks, or the page outlives it in this window, for what it
    /// downloads.
    ///
    /// A pinned tab or a favorite is in every normal window: its page is
    /// the one window's that holds it.
    pub fn has_page_of(&self, tab: TabId) -> bool {
        let own = self
            .session
            .tab(tab)
            .is_some_and(|tab| tab.pinned_address().is_none() || !self.shares());
        own || self.pages.holds(tab) || self.is_translator(pages::page_of(tab))
    }

    /// Takes in what a page of this window reports.
    pub fn page_event(
        &mut self,
        page: PageId,
        event: PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_translator(page) {
            return self.translator_event(event);
        }
        let tab = pages::tab_of(page);
        // A web panel's page is no tab's.
        if self.web_panel_event(tab, &event, window, cx) {
            return;
        }
        // The last words of a page whose tab was closed, or went to a
        // built-in page, are not heard.
        let private = self.session.tab(tab).is_some_and(|tab| tab.is_private());
        let Some(url) = self
            .session
            .tab(tab)
            .filter(|tab| tab.built_in().is_none())
            .map(|tab| tab.url().to_string())
        else {
            // Such a page has no one to ask: it is told so, not left waiting.
            match event {
                PageEvent::PermissionRequested { request, .. } => self
                    .pages
                    .answer_permission(request, PermissionAnswer::NotNow),
                PageEvent::SignInAsked { request, .. } => self.pages.answer_sign_in(request, None),
                PageEvent::DialogAsked { request, .. } => {
                    self.pages.answer_dialog(request, DialogAnswer::Dismiss)
                }
                _ => {}
            }
            return;
        };
        // The page is covered until it has a document to show, or is done
        // trying: before that the engine draws white, whatever the theme.
        // One that stopped working is done with nothing: it may say that it
        // loads no more after it said that it stopped.
        let working = self
            .session
            .tab(tab)
            .is_some_and(|tab| tab.has_working_page());
        if working
            && matches!(
                event,
                PageEvent::Url(_) | PageEvent::Load { loading: false, .. }
            )
        {
            self.pages.mark_started(tab);
        }
        self.restyle_page_event(tab, &event);
        self.reader_page_event(tab, &event, cx);
        self.translation_page_event(tab, &event, cx);
        self.helping_page_event(tab, &event);
        if self.login_event(tab, private, &event, window, cx)
            || self.form_event(tab, private, &event, window, cx)
        {
            return;
        }
        match event {
            // Heard above, by `login_event`.
            PageEvent::LoginFieldEntered { .. }
            | PageEvent::NewPasswordFieldEntered { .. }
            | PageEvent::StrongPasswordHeld { .. }
            | PageEvent::UsernameGiven { .. }
            | PageEvent::LoginFieldLeft
            | PageEvent::Passkeys { .. }
            | PageEvent::SignedIn { .. }
            | PageEvent::FormFieldEntered { .. }
            | PageEvent::FormFieldLeft
            | PageEvent::FormSent { .. } => {}
            PageEvent::Title(title) => {
                // Where a private tab goes is not written down.
                if !private {
                    self.browser
                        .update(cx, |browser, cx| browser.record_title(&url, &title, cx));
                }
                self.session.update(tab, PageUpdate::Title(title));
                self.tidy_tab_title(tab, cx);
                self.views_follow_window(cx);
            }
            PageEvent::Url(new_url) => {
                if !private {
                    self.browser
                        .update(cx, |browser, cx| browser.record_visit(&new_url, now(), cx));
                }
                self.session.update(tab, PageUpdate::Url(new_url));
                self.tidy_tab_title(tab, cx);
                self.views_follow_window(cx);
            }
            PageEvent::Load {
                loading,
                can_go_back,
                can_go_forward,
            } => {
                if !loading && self.session.in_view_id() == Some(tab) {
                    crate::timing::reached(crate::timing::Step::FirstPageLoaded);
                }
                self.session.update(
                    tab,
                    PageUpdate::Load {
                        loading,
                        can_go_back,
                        can_go_forward,
                    },
                )
            }
            PageEvent::Progress(progress) => {
                self.session.update(tab, PageUpdate::Progress(progress))
            }
            PageEvent::LinkHovered(link) => self.link_hovered(tab, link, window, cx),
            PageEvent::Icon(png) => {
                // When too many are kept, those of the sites of this
                // window's tabs stay.
                let open: HashSet<&str> = self
                    .session
                    .all_tabs()
                    .map(|tab| address::site_of(tab.url()))
                    .collect();
                self.browser.update(cx, |browser, cx| {
                    browser.remember_icon(&url, png, private, open, cx);
                    cx.notify();
                });
            }
            PageEvent::Background(background) => self.pages.remember_background(tab, background),
            PageEvent::Zoomed(zoom) => self.tell_zoom(tab, zoom, cx),
            PageEvent::Found { current, total } => {
                if self.find == Some(tab) {
                    let found = Some(Found { current, total });
                    self.find_bar.update(cx, |bar, cx| bar.tell(found, cx));
                }
                return;
            }
            PageEvent::PermissionRequested {
                request,
                origin,
                permissions,
            } => self.permission_requested(tab, &url, request, origin, permissions, cx),
            // The user pressed in the page: the keys are no longer in the
            // prompt.
            PageEvent::TookKeyboard => {
                self.answering = None;
                self.typing = None;
                // Nor in the sidebar, nor in the bar at the top.
                self.sidebar_keys = None;
                self.controls_keys = None;
                // Nor in the chat or the notes.
                if self.chat_ui.has_keys() || self.notes_ui.has_keys() {
                    self.chat_ui.let_go_of_keys();
                    self.notes_ui.let_go_of_keys();
                    self.keyboard = None;
                }
                // The page under a peek is looked at, not used: the keys
                // go back to where they belong.
                if self.session.peek_over(tab).is_some() {
                    self.keyboard = None;
                }
                self.focus_side(tab);
            }
            PageEvent::MenuAsked { pointed, with_keys } => {
                self.open_menu(tab, pointed, with_keys, cx);
            }
            PageEvent::FullScreen(taken) => {
                if !taken {
                    if self.full_screen == Some(tab) {
                        self.end_full_screen(window);
                    }
                } else if self.session.in_view_id() == Some(tab) && self.bar.is_none() {
                    self.full_screen = Some(tab);
                    self.fill_screen(window);
                    self.tell_with_keys(
                        tab,
                        "Leave full screen",
                        Some(LEAVE_FULL_SCREEN.into()),
                        cx,
                    );
                } else {
                    // Only the page in view may have the screen.
                    self.pages.leave_full_screen(tab);
                }
            }
            PageEvent::PermissionWithdrawn(request) => {
                self.asking.retain(|asking| asking.asked.request != request);
            }
            PageEvent::SignInAsked {
                request,
                host,
                port,
                // What the server calls what it protects is not shown: any
                // server may say anything there.
                realm: _,
                proxy,
                unencrypted,
            } => {
                let asked = sign_in_prompt::Asked {
                    host,
                    port,
                    proxy,
                    unencrypted,
                };
                self.sign_in_asked(tab, request, asked, window, cx);
            }
            PageEvent::SignInWithdrawn(request) => {
                self.waiting
                    .retain(|waiting| waiting.request != Waited::SignIn(request));
            }
            PageEvent::DialogAsked {
                request,
                origin,
                dialog,
                message,
            } => {
                // A frame of the page may be who speaks: the user is told
                // its site, and the page's own when the engine knows no
                // better.
                let site = match address::site_of(&origin) {
                    "" => address::site_of(&url),
                    site => site,
                };
                // Whether to leave is always asked: only what the page
                // itself says can be stopped.
                let heard = match dialog {
                    Dialog::Leaving(_) => Heard::First,
                    _ => self.patience.hear(tab),
                };
                if heard == Heard::Silenced {
                    return self.pages.answer_dialog(request, DialogAnswer::Dismiss);
                }
                // A page closed with the browser says what is closing.
                let closing = dialog == Dialog::Leaving(Leaving::Closing);
                let question = if closing && self.quitting.waits_on(tab) {
                    Question::Quitting
                } else {
                    Question::Page(dialog.clone())
                };
                let asked = dialog_prompt::Asked {
                    site: site.to_string(),
                    question,
                    message,
                    again: heard == Heard::Again,
                };
                // A tab closed from where it was not in view comes into
                // view to ask whether the user would rather stay.
                if closing {
                    self.session.activate(tab);
                    // So does its window: quitting asks them all, and from
                    // the Dock with another program in front.
                    if self.quitting.waits_on(tab) {
                        window.activate_window();
                    }
                }
                self.dialog_asked(tab, request, asked, window, cx);
            }
            PageEvent::NewDocument => {
                // What the page that comes asks is heard afresh.
                self.patience.forget(tab);
                self.app_links.forget(tab);
                // The link the page that goes followed goes with it.
                self.waiting.retain(|waiting| {
                    waiting.tab != tab || !matches!(waiting.request, Waited::AppLink(_))
                });
            }
            PageEvent::AppLinkFollowed { url: link, by_user } => {
                // Nothing is handed to the system that the user did not
                // agree to, and some links never are.
                let Some(scheme) = address::app_link_scheme(&link) else {
                    log::info!("an app link was not put to the user: it is never handed over");
                    return;
                };
                if !self.app_links.may_ask(tab, by_user) {
                    log::info!(
                        "a {scheme} link was not put to the user: the page went alone again"
                    );
                    return;
                }
                // One link at a time: the last one followed is the one
                // meant.
                self.waiting.retain(|waiting| {
                    waiting.tab != tab || !matches!(waiting.request, Waited::AppLink(_))
                });
                match system::program_for(scheme) {
                    // Asking would promise what cannot be done.
                    system::Program::Missing => {
                        self.tell(tab, format!("No app can open {scheme} links"), cx);
                    }
                    // The user agreed to every link of this scheme already.
                    _ if self.browser.read(cx).settings().always_opens(scheme) => {
                        log::info!("a {scheme} link is handed to the system without asking");
                        cx.open_url(&link);
                    }
                    program => {
                        let asked = dialog_prompt::Asked {
                            site: address::site_of(&url).to_string(),
                            question: Question::AppLink {
                                scheme: scheme.to_string(),
                                program: match program {
                                    system::Program::Named(name) => Some(name),
                                    system::Program::Unnamed | system::Program::Missing => None,
                                },
                            },
                            message: link,
                            again: false,
                        };
                        self.app_link_followed(tab, asked, window, cx);
                    }
                }
            }
            // The page closed: the user agreed to it, or a script closed
            // the page a script opened. Closed because the browser is
            // closing, it leaves its tab: see [`Quitting`].
            // One closed for its tab to sleep leaves it too, asleep.
            PageEvent::Closed => {
                // Nothing plays in a page that is gone.
                self.media_page_gone(tab);
                match self.quitting.closed(tab) {
                    Closed::OnItsOwn if self.closing_for_good.remove(&tab) => {
                        self.session.close_pinned(tab);
                    }
                    Closed::OnItsOwn => {
                        if !self.fell_asleep(tab, window, cx) {
                            self.session.close(tab);
                        }
                    }
                    Closed::Kept => self.session.put_to_sleep(tab),
                    Closed::Last => {
                        self.session.put_to_sleep(tab);
                        return self.quit(window, cx);
                    }
                }
            }
            PageEvent::DialogWithdrawn(request) => {
                self.waiting
                    .retain(|waiting| waiting.request != Waited::Dialog(request));
            }
            PageEvent::StayedOpen => {
                self.closing_for_good.remove(&tab);
                self.stayed_awake(tab, cx);
            }
            PageEvent::Capturing { video, audio } => self.capturing(tab, video || audio),
            PageEvent::Sound(sound) => {
                self.media_found(tab, sound);
                self.sleep_heard(tab, sound, cx);
            }
            PageEvent::Media(media) => self.media_told(tab, media, cx),
            PageEvent::Notified(notification) => self
                .browser
                .update(cx, |browser, _| browser.notify(tab, page, notification)),
            PageEvent::NotificationClosed(id) => self
                .browser
                .update(cx, |browser, _| browser.notification_closed(tab, page, id)),
            PageEvent::Audible => self.media_heard(tab, cx),
            PageEvent::KeyPressed(press) => {
                if self.login_list_key(&press, window, cx)
                    || self.autofill_list_key(&press, window, cx)
                {
                    return self.settle(window, cx);
                }
                // Escape the page made nothing of leaves the tabs picked
                // together.
                let escape =
                    press.key == "escape" && !(press.ctrl || press.shift || press.alt || press.cmd);
                if escape && self.leave_selection(cx) {
                    return self.settle(window, cx);
                }
                let contexts = self.key_contexts(true);
                let command = self
                    .keymap(cx)
                    .action_for(&keys::chord_of_press(&press), &contexts)
                    .cloned();
                match command {
                    Some(command) => return self.invoke_key(&command, window, cx),
                    None => crate::app_menu::key_taken(&keys::chord_of_press(&press), cx),
                }
            }
            PageEvent::OpenRequested { url, background } => {
                // A link clicked in the page.
                self.session
                    .open(url, Placement::OpenedBy(tab), !background);
            }
            // A link followed with Shift held: it is peeked at.
            PageEvent::WindowRequested { url } => {
                self.peek(tab, &url);
            }
            PageEvent::StoppedWorking(stoppage) => {
                let stoppage = match stoppage {
                    Stoppage::Failed => session::Stoppage::Failed,
                    Stoppage::OutOfMemory => session::Stoppage::OutOfMemory,
                    Stoppage::ClosedFromOutside => session::Stoppage::ClosedFromOutside,
                };
                self.session
                    .update(tab, PageUpdate::StoppedWorking(stoppage));
                // It is covered again until the document it loads next.
                self.pages.mark_blank(tab);
            }
            PageEvent::LoadFailed { url, failure } => {
                let failure = match failure {
                    LoadFailure::NoConnection => session::LoadFailure::NoConnection,
                    LoadFailure::UnknownName => session::LoadFailure::UnknownName,
                    LoadFailure::Refused => session::LoadFailure::Refused,
                    LoadFailure::TimedOut => session::LoadFailure::TimedOut,
                    LoadFailure::Untrusted => session::LoadFailure::Untrusted,
                    LoadFailure::NotAllowed => session::LoadFailure::NotAllowed,
                    LoadFailure::NotSecure => session::LoadFailure::NotSecure,
                    LoadFailure::Other => session::LoadFailure::Other,
                };
                self.session
                    .update(tab, PageUpdate::LoadFailed { url, failure });
                // What the engine keeps in it meanwhile is not the site's:
                // it is covered until the document it loads next.
                self.pages.mark_blank(tab);
            }
        }
        self.settle(window, cx);
    }

    /// Gives the browser what is kept of the window, which writes it with
    /// the other windows, and writes the history to the profile. Nothing of
    /// a private window is kept, nor of a mini window.
    fn save(&mut self, cx: &mut Context<Self>) {
        let snapshot = self.shares().then(|| self.session.window_snapshot());
        let (handle, placement) = (self.handle, self.placement.clone());
        self.browser.update(cx, |browser, _| {
            if let Some(snapshot) = snapshot {
                browser.window_saved(handle, snapshot, placement);
            }
            browser.save();
        });
    }

    /// The keys of the browser, which all its windows share.
    fn keymap<'a>(&self, cx: &'a App) -> &'a Keymap {
        self.browser.read(cx).keymap()
    }

    /// Opens a tab on the address `tab` is on, next to it, and goes to it.
    /// A built-in page is open once: its tab is not duplicated.
    fn duplicate(&mut self, tab: TabId) {
        let page = self.session.tab(tab).filter(|tab| tab.built_in().is_none());
        if let Some(url) = page.map(|tab| tab.url().to_string()) {
            self.session.open(url, Placement::OpenedBy(tab), true);
        }
    }

    /// Shows a built-in page that is open once: in its tab if it has one.
    /// A tab that went nowhere yet becomes it, rather than being left behind.
    /// A private tab does not, among tabs that are kept: the settings and
    /// the history are the browser's own, kept as any tab is. In a private
    /// window, where every tab is private, it does.
    fn show(&mut self, page: BuiltIn) {
        let private = self.session.is_private();
        let blank = self
            .session
            .active()
            .filter(|tab| tab.built_in() == Some(BuiltIn::NewTab) && tab.is_private() == private)
            .map(|tab| tab.id());
        match (self.tab_on(page), blank) {
            (Some(tab), _) => self.session.activate(tab),
            (None, Some(tab)) => self.session.navigate(tab, page.url()),
            (None, None) => {
                self.session.open(page.url(), Placement::End, true);
            }
        }
        self.bar = None;
    }

    /// The tab that is on a built-in page, if one is. A private tab is not
    /// counted among tabs that are kept: a new tab does not land in it. In a
    /// private window every tab is private, and counted.
    ///
    /// A new tab is looked for in the space shown: one in another space is
    /// that space's. The settings and the history are the window's, in
    /// whichever space they are.
    fn tab_on(&self, page: BuiltIn) -> Option<TabId> {
        let private = self.session.is_private();
        let on_page = |tab: &&Tab| tab.built_in() == Some(page) && tab.is_private() == private;
        match page {
            BuiltIn::NewTab => self.session.tabs().iter().find(on_page),
            _ => self.session.all_tabs().find(on_page),
        }
        .map(|tab| tab.id())
    }

    /// Makes the shell and the pages look as the settings ask, the system
    /// having gone light or dark.
    fn apply_appearance(&self, cx: &mut Context<Self>) {
        self.browser
            .update(cx, |browser, cx| browser.apply_appearance(cx));
        self.sync_backdrop(cx);
    }

    /// Chooses what shows where the active tab's page has drawn nothing yet,
    /// as happens for a few frames while it is resized: the page's own
    /// background, so that the strip it has not reached reads as more of it.
    fn sync_backdrop(&self, cx: &mut App) {
        let active = self.session.active_id();
        let backdrop = active
            .and_then(|tab| self.pages.background(tab))
            .unwrap_or_else(|| appearance::empty_page_color(cx));
        crate::material::set_page_backdrop(backdrop, cx);
        if let Some(tab) = active {
            self.pages.set_view_backdrop(tab, backdrop, cx);
        }
    }

    /// Acts on the page in view, when the engine holds one for it: the
    /// page of the active tab, or of the peek over it.
    fn with_page(&self, act: impl FnOnce(&Pages, TabId)) {
        if let Some(tab) = self.session.in_view_id()
            && self.pages.has_page(tab)
        {
            act(&self.pages, tab);
        }
    }

    /// The peek in view: the one over the active tab.
    fn peek_in_view(&self) -> Option<TabId> {
        let active = self.session.active_id()?;
        self.session.peek_over(active).map(Tab::id)
    }

    /// Shows `url` in a peek over the tab `from` is, or is over. Where
    /// there is nothing to peek over or at, it opens in a tab next to
    /// `from` instead.
    fn peek(&mut self, from: TabId, url: &str) {
        match self.session.peek(from, url) {
            // A peek that was there already is sent to the address. One
            // made for it has no page yet, and loads it once it has.
            Some(peek) => self.pages.navigate(peek, url),
            None => {
                self.session.open(url, Placement::OpenedBy(from), true);
            }
        }
    }

    /// Brings everything in line with the session after it changed: the
    /// engine's pages, who has the keyboard, the window's title, what is
    /// drawn and, a little later, what is saved.
    fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A mini window keeps to its one tab, before pages are made for
        // others.
        self.mini_keeps_one_tab(cx);
        // The pages of the pinned tabs and favorites it has awake come
        // here, and the other windows follow what it changed of them.
        self.share(window, cx);
        // A tab closed since is dated: Ctrl+Shift+T reopens it or a window
        // closed later.
        self.session.date_closed(browser_core::store::seconds_now());
        // Said before the pages are made: what a private tab's page is
        // refused is not written down.
        let private = self
            .session
            .all_tabs()
            .chain(self.session.peeks())
            .filter(|tab| tab.is_private())
            .map(|tab| pages::page_of(tab.id()))
            .collect();
        let this_window = self.handle.window_id();
        self.browser.update(cx, |browser, cx| {
            browser.keep_private(this_window, private, cx);
        });
        let closed = self.pages.sync(&self.session);
        self.pages.attach_views(window, cx);
        // The extensions' buttons show what they show on the page in view.
        self.read_extension_actions(window);
        for page in &closed {
            self.media_page_gone(pages::tab_of(*page));
        }
        self.media_follow_view(cx);
        self.forget_logins_of_closed_tabs();
        self.forget_forms_of_closed_tabs();
        let mut last_closed = false;
        for page in closed {
            self.browser.read(cx).forget_page(page, cx);
            self.patience.forget(pages::tab_of(page));
            self.app_links.forget(pages::tab_of(page));
            // A page the browser waits on to close has closed, whoever
            // closed it: one closed here says nothing of it afterwards, as
            // the page of a peek whose tab went.
            last_closed |= self.quitting.closed(pages::tab_of(page)) == Closed::Last;
        }
        if last_closed {
            return self.quit(window, cx);
        }
        // A private window closes with its last tab, as its close button
        // would: the user is asked first about the downloads it would stop.
        // So does a mini window.
        if (self.session.is_private() || self.mini.closes_without_tab())
            && self.session.tabs().is_empty()
            && self.downloads_at_quit == DownloadsAtQuit::NotAsked
            && self.close_asked(window, cx) == Closing::Closed
        {
            return window.remove_window();
        }
        // The blocker's panel is for the page in view: it goes with it, and
        // when the command bar comes.
        let in_view = self
            .session
            .in_view()
            .filter(|tab| tab.has_page())
            .map(|tab| tab.id());
        if self.bar.is_some() || self.blocking_panel != in_view {
            self.blocking_panel = None;
        }
        if self.bar.is_some() || self.site_panel != in_view {
            self.site_panel = None;
        }
        if self.bar.is_some() {
            self.downloads_open = false;
        } else {
            // Nothing is kept of what was typed in a bar that closed, nor
            // asked about it any more.
            self.search_suggestions.forget();
        }
        // A page that stopped working is not shown: the shell says so in
        // its place. The find bar goes with the page it looks in.
        let shown = self
            .session
            .in_view()
            .filter(|tab| tab.has_working_page())
            .map(|tab| tab.id());
        if self.find.is_some() && self.find != shown {
            self.close_find(true);
        }
        // A page has the screen while it is the one in view, with nothing of
        // the shell's over it. One that is gone says nothing more: the
        // window does not wait for it.
        if let Some(tab) = self
            .full_screen
            .filter(|tab| Some(*tab) != shown || self.bar.is_some())
        {
            self.pages.leave_full_screen(tab);
            self.end_full_screen(window);
        }
        // A page that is gone took what it asked with it: the engine has
        // refused it, and says nothing of it.
        let session = &self.session;
        self.asking
            .retain(|asking| session.tab(asking.tab).is_some_and(|tab| tab.has_page()));
        // What a page that is gone waited on is given nothing. The engine
        // does so for a page it closes, and a page may outlive its tab, for
        // what it downloads.
        let (asked, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|waiting| session.tab(waiting.tab).is_some_and(|tab| tab.has_page()));
        self.waiting = asked;
        for waiting in gone {
            match waiting.request {
                Waited::SignIn(request) => self.pages.answer_sign_in(request, None),
                Waited::Dialog(request) => self.pages.answer_dialog(request, DialogAnswer::Dismiss),
                // No page waits on what becomes of an app link.
                Waited::AppLink(_) => {}
            }
        }
        // The prompt of what a page waits on takes the keys when it comes
        // into view, and they leave it with its question.
        let in_view = self.waiting_in_view().map(|waiting| waiting.request);
        if self.waiting_seen != in_view {
            self.waiting_seen = in_view;
            self.typing = in_view;
        }
        if self.typing != in_view {
            self.typing = None;
        }
        // The tabs picked together are those still listed in the space
        // shown.
        self.keep_selection();
        // A menu goes with what it is about, and closes for the command
        // bar.
        let gone = self.menu.as_ref().is_some_and(|menu| match menu.about {
            About::Tab(tab) => self.bar.is_some() || self.session.tab(tab).is_none(),
            About::Tabs(ref tabs) => {
                self.bar.is_some() || tabs.iter().all(|tab| self.session.tab(*tab).is_none())
            }
            // A page that is not shown, another being in view or this one
            // having stopped working, has no place to have a menu at.
            About::Page(tab) => self.bar.is_some() || shown != Some(tab),
            // The command bar's own field has a menu as any other has.
            About::Field(_) => false,
            About::Spaces | About::Sidebar | About::App => self.bar.is_some(),
            About::Space(space) => self.bar.is_some() || self.session.space(space).is_none(),
            About::Folder(folder) => self.bar.is_some() || self.session.folder(folder).is_none(),
            About::LiveFolder(folder) => {
                self.bar.is_some() || self.session.live_folder(folder).is_none()
            }
            About::WebPanel(panel) => self.bar.is_some() || self.web_panel_gone(panel, cx),
        });
        if gone {
            self.menu = None;
        }
        self.forget_gone_folders();
        self.forget_renaming_out_of_view(cx);
        // The keys leave the prompt with its question, and for the command
        // bar.
        if let Some((request, _)) = self.answering {
            let still_asked = self
                .prompt_in_view()
                .is_some_and(|asking| asking.asked.request == request);
            if self.bar.is_some() || !still_asked {
                self.answering = None;
            }
        }
        // The pointer is the shell's while something of its own lies over
        // the page.
        // So it is over a page that waits on its dialog: nothing in that
        // page answers before the user does, so there is nothing to leave
        // it the pointer for.
        let on_dialog = self
            .waiting_in_view()
            .is_some_and(|waiting| matches!(waiting.request, Waited::Dialog(_)));
        self.pages.set_inert(
            self.bar.is_some()
                || self.blocking_panel.is_some()
                || self.site_panel.is_some()
                || self.translation_panel_open()
                || self.downloads_open
                || self.extensions.is_open()
                || self.menu.is_some()
                || self.spaces.is_open()
                || self.folders.is_open()
                || self.importing.is_open()
                || self.clearing.is_open()
                || self.engine_card.is_open()
                || self.installing.is_open()
                || self.put_aside.is_open()
                || self.layout_views.overlay.is_some()
                || self.agent_asking()
                || self.capturing.is_selecting()
                || on_dialog,
        );
        self.keep_sidebar_keys(cx);
        self.sync_backdrop(cx);

        if self.keyboard != Some(self.keyboard_owner()) {
            self.give_keyboard(window, cx);
        }

        let title = self
            .session
            .active()
            .map_or(WINDOW_TITLE, |tab| tab.label());
        // The system lists a private window as such among the others.
        let title = if self.session.is_private() {
            format!("{title} (Private)")
        } else {
            title.to_string()
        };
        if self.window_title != title {
            window.set_window_title(&title);
            self.window_title = title;
        }

        self.follow_sleep(cx);
        self.follow_archive(cx);
        self.views_follow_window(cx);
        self.schedule_save(cx);
        cx.notify();
    }

    /// What the page in view asks and the user has not answered: the
    /// oldest of it, which is what the prompt shows.
    fn prompt_in_view(&self) -> Option<&Asking> {
        // What the page waits on comes first: its prompt stands in the
        // same place, and what the page asks permission for waits.
        if self.waiting_in_view().is_some() {
            return None;
        }
        let tab = self.session.in_view().filter(|tab| tab.has_page())?;
        self.asking.iter().find(|asking| asking.tab == tab.id())
    }

    /// Whether closing this window ends the browser: it is the last one, or
    /// the user asked the browser to quit.
    fn closing_ends_browser(&self, cx: &App) -> bool {
        let browser = self.browser.read(cx);
        browser.is_quitting() || browser.is_last_window(self.handle)
    }

    /// The names of the downloads that closing this window would stop: all
    /// of them when the browser ends with it, else those of its own pages.
    fn downloads_stopped_by_closing(&self, cx: &App) -> Vec<String> {
        let browser = self.browser.read(cx);
        let ends_browser = self.closing_ends_browser(cx);
        browser
            .downloads()
            .receiving()
            .filter(|download| {
                ends_browser
                    || self
                        .downloading
                        .contains_key(&engine::DownloadId(download.id()))
            })
            .map(|download| download.name())
            .collect()
    }

    /// Whether what arrived of every download under way is kept when the
    /// browser quits, to go on from: none is a private tab's.
    fn downloads_kept_at_quit(&self, cx: &App) -> bool {
        self.browser
            .read(cx)
            .downloads()
            .receiving()
            .all(|download| download.url().is_some())
    }

    /// The user asks for the window to be closed: whether it may close now.
    /// It may not while a page is still to have its say: see [`Quitting`].
    fn asked_to_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.close_asked(window, cx) == Closing::Closed
    }

    /// The user asks for the window to be closed, or for the browser to
    /// quit: closes it now, unless the user or its pages are asked first.
    fn close_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Closing {
        // A download that has not ended stops with the page it came from,
        // and does not pick up where it was: the user says whether that is
        // what they want.
        let agreed = self.downloads_at_quit == DownloadsAtQuit::Agreed
            || self.browser.read(cx).downloads_agreed();
        if !agreed && !self.downloads_stopped_by_closing(cx).is_empty() {
            self.downloads_at_quit = DownloadsAtQuit::Asking;
            window.activate_window();
            cx.notify();
            return Closing::AskingAboutDownloads;
        }
        if self.quitting.is_waiting() {
            // Asked again while a page has the user asked whether to stay:
            // the question stands, and is theirs to answer.
            if self.asked_whether_to_stay() {
                window.activate_window();
                return Closing::WaitingOnPages;
            }
            // Asked again with nothing to answer: a page is slow to close,
            // and the user is not kept waiting on it.
            log::info!("the browser closes without waiting on its pages any longer");
        } else {
            // The page of a peek has its say as the page of a tab has, and
            // so has the page of a tab of a space not shown.
            let with_pages: Vec<TabId> = self
                .session
                .all_tabs()
                .chain(self.session.peeks())
                .filter(|tab| tab.has_working_page())
                .map(|tab| tab.id())
                .collect();
            // A page whose tab was being closed has the user asked already:
            // their answer to that is waited on, and it is not asked twice.
            let asked_already: HashSet<TabId> = self
                .waiting
                .iter()
                .filter(|waiting| match &waiting.prompt {
                    WaitedPrompt::Dialog(prompt) => prompt.read(cx).is_about_closing(),
                    WaitedPrompt::SignIn(_) => false,
                })
                .map(|waiting| waiting.tab)
                .collect();
            let asked: Vec<TabId> = with_pages
                .into_iter()
                .filter(|tab| asked_already.contains(tab) || self.pages.close_if_agreed(*tab))
                .collect();
            if !asked.is_empty() {
                log::info!("the browser closes once {} page(s) agreed", asked.len());
                self.quitting.ask(asked);
                self.watch_closing(window, cx);
                self.settle(window, cx);
                return Closing::WaitingOnPages;
            }
        }
        self.closing(window, cx);
        Closing::Closed
    }

    /// Whether a page the window waits on to close has the user asked
    /// something.
    fn asked_whether_to_stay(&self) -> bool {
        self.waiting.iter().any(|waiting| {
            matches!(waiting.request, Waited::Dialog(_)) && self.quitting.waits_on(waiting.tab)
        })
    }

    /// Looks, while the window waits on its pages to close, that it does not
    /// wait forever on one that says nothing: see
    /// [`Quitting::waited_enough`].
    fn watch_closing(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.watching_closing = Some(cx.spawn_in(window, async move |shell, cx| {
            loop {
                let goes_on = shell.update_in(cx, |shell, window, cx| {
                    if !shell.quitting.is_waiting() {
                        return false;
                    }
                    let asked = shell.asked_whether_to_stay();
                    if !shell.quitting.waited_enough(Instant::now(), asked) {
                        return true;
                    }
                    log::warn!("a page did not close in time: the window closes without it");
                    shell.quit(window, cx);
                    false
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
                cx.background_executor().timer(CLOSING_LOOKED_AT).await;
            }
        }));
    }

    /// The window closes: what it has is kept, the session of the main
    /// window only. The pages of another window close with it, and its
    /// downloads stop: the engine says nothing of them once their page is
    /// gone. The browser ends with its last window.
    fn closing(&mut self, window: &Window, cx: &mut Context<Self>) {
        crate::link_drop::forget_window(window);
        crate::aimed_tab::forget_window(window);
        crate::space_swipe::forget_drawn(window);
        self.save(cx);
        if !self.closing_ends_browser(cx) {
            for download in std::mem::take(&mut self.downloading).into_keys() {
                self.engine.cancel_download(download);
                self.browser.update(cx, |browser, cx| {
                    browser.download_ended(download.0, DownloadState::Cancelled, cx)
                });
            }
            self.pages.close_all();
            self.close_translator();
        }
        self.keep_closed_window(cx);
        let handle = self.handle;
        self.browser
            .update(cx, |browser, cx| browser.window_closing(handle, cx));
    }

    /// The user asked the browser to quit: the window closes as when its
    /// own button is pressed, pages that would lose something asked first.
    pub fn quit_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Closing {
        let closing = self.close_asked(window, cx);
        if closing == Closing::Closed {
            window.remove_window();
        }
        closing
    }

    /// Undoes or redoes in the page that has the keyboard, for the system's
    /// menu: a page has no other way to hear of it.
    fn edit_page(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.session.active_id()
            && self.pages.has_keyboard(tab, window, cx)
        {
            self.pages.edit(tab, edit);
        }
    }

    /// Closes the window: every page asked has closed.
    fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.closing(window, cx);
        window.remove_window();
    }

    /// The question asked before the window closes on downloads that have
    /// not ended: before the browser quits, when it ends with the window.
    fn downloads_at_quit_dialog(&self, cx: &mut Context<Self>) -> AlertDialog {
        let receiving = self.downloads_stopped_by_closing(cx);
        let (title, action, stops) = if self.closing_ends_browser(cx) {
            ("Quit while downloading?", "Quit", "Quitting")
        } else {
            (
                "Close window while downloading?",
                "Close window",
                "Closing the window",
            )
        };
        // Quitting keeps what arrived of each, but a private tab's, to go
        // on from at the next start.
        let resumable = self.closing_ends_browser(cx) && self.downloads_kept_at_quit(cx);
        let description = match (receiving.as_slice(), resumable) {
            ([one], true) => {
                format!(
                    "“{one}” is still downloading. It stops, and you can resume it from Downloads."
                )
            }
            (many, true) => format!(
                "{} files are still downloading. They stop, and you can resume them from Downloads.",
                many.len()
            ),
            ([one], false) => format!(
                "“{one}” is still downloading. {stops} cancels it, and you will have to start it again."
            ),
            (many, false) => format!(
                "{} files are still downloading. {stops} cancels them, and you will have to start them again.",
                many.len()
            ),
        };
        let shell = cx.weak_entity();
        let answer = move |quit: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_downloads_at_quit(quit, window, cx)
                    })
                    .ok();
            }
        };
        AlertDialog::new(
            "downloads-at-quit",
            self.downloads_at_quit == DownloadsAtQuit::Asking,
        )
        .title(title)
        .description(description)
        .action(action)
        .danger()
        .on_cancel(answer(false))
        .on_action(answer(true))
    }

    /// The user answered the question about the downloads that have not
    /// ended: to quit all the same, or not.
    fn answered_downloads_at_quit(
        &mut self,
        quit: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !quit {
            self.downloads_at_quit = DownloadsAtQuit::NotAsked;
            // Staying, the user is not restarting either.
            self.browser.update(cx, |browser, _| browser.stay());
            // A private window that stays has a tab to show: it was closing
            // with its last one.
            if self.session.is_private() && self.session.tabs().is_empty() {
                self.session
                    .open(BuiltIn::NewTab.url(), Placement::End, true);
                self.settle(window, cx);
            }
        } else if self.browser.read(cx).is_quitting() {
            // The answer is for every window: each goes on closing, this one
            // among them, from outside of it.
            self.downloads_at_quit = DownloadsAtQuit::NotAsked;
            self.browser
                .update(cx, |browser, _| browser.agree_to_stop_downloads());
            let browser = self.browser.clone();
            cx.defer(move |cx| browser::quit(&browser, cx));
        } else {
            self.downloads_at_quit = DownloadsAtQuit::Agreed;
            self.quit_asked(window, cx);
        }
        cx.notify();
    }

    /// The question asked before the settings forget all of `forgetting`.
    /// The words do not count what is lost: they would change under the
    /// dialog as it fades, once it is forgotten.
    fn forgetting_dialog(&self, forgetting: Forgetting, cx: &mut Context<Self>) -> AlertDialog {
        let (id, title, description, action) = match forgetting {
            Forgetting::Decisions => (
                "forget-all-decisions",
                "Reset site settings?",
                "Every site goes back to the defaults and asks again the next time it needs a permission.",
                "Reset settings",
            ),
            Forgetting::Downloads => (
                "forget-all-downloads",
                "Clear download list?",
                "Finished downloads leave the list. The files stay on your computer.",
                "Clear list",
            ),
            Forgetting::BlockingCounts => (
                "start-counting-over",
                "Reset blocking stats?",
                "Clears the total, the last 30 days and the most blocked sites.",
                "Reset stats",
            ),
        };
        let shell = cx.weak_entity();
        let answer = move |forget: bool| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        shell.answered_forgetting(forgetting, forget, window, cx)
                    })
                    .ok();
            }
        };
        AlertDialog::new(id, self.asking_to_forget == Some(forgetting))
            .title(title)
            .description(description)
            .action(action)
            .danger()
            .on_cancel(answer(false))
            .on_action(answer(true))
    }

    /// The user answered whether to forget all of `forgetting`: it is
    /// forgotten only if they said to.
    fn answered_forgetting(
        &mut self,
        forgetting: Forgetting,
        forget: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.asking_to_forget = None;
        if forget {
            self.handle(forgetting.intent(), window, cx);
        }
        cx.notify();
    }

    /// The user would rather stay on the page of a tab that was about to
    /// close. If the browser was closing, it stays: see [`Quitting`].
    fn stayed(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.quitting.stayed(tab);
        // Staying, the user is not restarting either, and is asked about
        // their downloads again the next time.
        self.browser.update(cx, |browser, _| browser.stay());
        self.downloads_at_quit = DownloadsAtQuit::NotAsked;
        // The page in view may have closed for a browser that stays: its
        // tab wakes, as it would when gone to.
        if let Some(active) = self.session.active_id() {
            self.session.activate(active);
        }
    }

    /// Closes a tab the user asked to close. A page that says that what
    /// was done in it may be lost has them asked first, and its tab stays
    /// until they agree: see [`Pages::close_if_agreed`].
    fn close_tab(&mut self, tab: TabId) {
        if !self.page_closes_first(tab) {
            self.session.close(tab);
        }
    }

    /// Closes `tab`, pinned, for good: see [`Session::close_pinned`].
    fn close_tab_for_good(&mut self, tab: TabId) {
        if self.page_closes_first(tab) {
            self.closing_for_good.insert(tab);
        } else {
            self.session.close_pinned(tab);
        }
    }

    /// Has the page of `tab` close before its tab does, once it agrees,
    /// when it has one: says whether it was asked. The peek over a tab
    /// goes with it, and goes first: what the tab's page asks before it
    /// closes is asked where the peek was.
    fn page_closes_first(&mut self, tab: TabId) -> bool {
        if let Some(peek) = self.session.peek_over(tab).map(Tab::id) {
            self.session.close(peek);
        }
        let has_page = self
            .session
            .tab(tab)
            .is_some_and(|tab| tab.has_working_page());
        has_page && self.pages.close_if_agreed(tab)
    }

    /// What the page in view waits on the user for: the oldest of it,
    /// whose prompt is the one that shows.
    fn waiting_in_view(&self) -> Option<&Waiting> {
        let tab = self
            .session
            .in_view()
            .filter(|tab| tab.has_working_page())?;
        self.waiting.iter().find(|waiting| waiting.tab == tab.id())
    }

    /// A page is asked to sign in: a prompt is made for it, which shows
    /// while the page is in view and nothing older stands there.
    fn sign_in_asked(
        &mut self,
        tab: TabId,
        request: SignInRequestId,
        asked: sign_in_prompt::Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shell = cx.weak_entity();
        let on_bounds: sign_in_prompt::BoundsHandler = Rc::new(move |bounds, window, cx| {
            let scale = window.scale_factor();
            // The prompt cannot outlive the shell that shows it.
            let _ = shell.update(cx, |shell: &mut Shell, _| {
                // Not while it comes or goes: the page shows through it.
                let in_view = shell.waiting_in_view().map(|waiting| waiting.request);
                if shell.waiting_settled && in_view == Some(Waited::SignIn(request)) {
                    let overlay = Some((bounds, px(sign_in_prompt::RADIUS)));
                    shell.pages.set_overlay(Over::SignInPrompt, overlay, scale);
                }
            });
        });
        let shortcut = crate::navigation::shortcut(self.keymap(cx), Command::GoToPrompt);
        let again = WaitedAsk::SignIn(asked.clone());
        // The logins saved for who asks are offered in the prompt.
        let origin = Self::origin_asking(&asked);
        let logins = origin.clone().map(|origin| {
            self.sign_in_asks_again(tab, &origin);
            let passwords = self.browser.read(cx).passwords().clone();
            passwords.update(cx, |passwords, cx| passwords.wake(cx));
            (passwords, origin)
        });
        let prompt = cx.new(|cx| SignInPrompt::new(asked, logins, shortcut, on_bounds, window, cx));
        cx.subscribe_in(&prompt, window, move |shell, prompt, event, window, cx| {
            let told = match event {
                SignInPromptEvent::Chose(entry) => {
                    if let Some(origin) = origin.clone() {
                        shell.fill_sign_in_prompt(tab, origin, entry.clone(), prompt, window, cx);
                    }
                    return;
                }
                SignInPromptEvent::Answered(credentials) => {
                    let credentials = credentials.clone();
                    if let (Some(origin), Some(login)) = (&origin, &credentials) {
                        shell.sign_in_given(tab, origin, login);
                    }
                    Told::Answered(Box::new(move |pages| {
                        pages.answer_sign_in(request, credentials)
                    }))
                }
                SignInPromptEvent::Pressed => Told::Pressed,
                SignInPromptEvent::Left => Told::Left,
            };
            shell.waited_told(Waited::SignIn(request), told, window, cx)
        })
        .detach();
        self.waiting.push(Waiting {
            tab,
            request: Waited::SignIn(request),
            asked: again,
            prompt: WaitedPrompt::SignIn(prompt),
        });
    }

    /// A page puts a dialog to the user: a prompt is made for it, which
    /// shows while the page is in view and nothing older stands there.
    fn dialog_asked(
        &mut self,
        tab: TabId,
        request: DialogRequestId,
        asked: dialog_prompt::Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shortcut = crate::navigation::shortcut(self.keymap(cx), Command::GoToPrompt);
        let closing = asked.is_about_closing();
        let again = WaitedAsk::Dialog(asked.clone());
        let prompt = cx.new(|cx| DialogPrompt::new(asked, shortcut, window, cx));
        cx.subscribe_in(&prompt, window, move |shell, _, event, window, cx| {
            let told = match event {
                // The choice the page's own questions offer is to stop it
                // from asking.
                DialogPromptEvent::Answered {
                    answer,
                    chosen: silence,
                } => {
                    if *silence {
                        shell.patience.silence(tab);
                    }
                    if closing && matches!(answer, DialogAnswer::Dismiss) {
                        shell.stayed(tab, cx);
                    }
                    let answer = answer.clone();
                    Told::Answered(Box::new(move |pages| pages.answer_dialog(request, answer)))
                }
                DialogPromptEvent::Pressed => Told::Pressed,
                DialogPromptEvent::Left => Told::Left,
            };
            shell.waited_told(Waited::Dialog(request), told, window, cx)
        })
        .detach();
        self.waiting.push(Waiting {
            tab,
            request: Waited::Dialog(request),
            asked: again,
            prompt: WaitedPrompt::Dialog(prompt),
        });
    }

    /// The page of a tab followed an app link: the user is asked, as
    /// `asked` has it, whether another program is to open it, in the prompt
    /// a page's own questions come in. Agreed to, the link is handed to the
    /// system, which knows the program for it, and the user may have every
    /// link of its scheme opened without asking from then on. A refusal is
    /// never kept.
    fn app_link_followed(
        &mut self,
        tab: TabId,
        asked: dialog_prompt::Asked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.last_app_link += 1;
        let request = Waited::AppLink(self.last_app_link);
        let link = asked.message.clone();
        let scheme = asked.app_link_scheme().map(str::to_string);
        let again = WaitedAsk::AppLink(asked.clone());
        let shortcut = crate::navigation::shortcut(self.keymap(cx), Command::GoToPrompt);
        let prompt = cx.new(|cx| DialogPrompt::new(asked, shortcut, window, cx));
        cx.subscribe_in(&prompt, window, move |shell, _, event, window, cx| {
            let told = match event {
                // The choice an app link offers is to open its scheme
                // without asking.
                DialogPromptEvent::Answered {
                    answer,
                    chosen: always,
                } => {
                    if matches!(answer, DialogAnswer::Accept { .. }) {
                        if let Some(scheme) = scheme.as_deref().filter(|_| *always) {
                            log::info!("{scheme} links are opened without asking from now on");
                            let mut settings = shell.browser.read(cx).settings().clone();
                            settings.set_always_opens(scheme, true);
                            shell.change_settings(settings, cx);
                        }
                        log::info!("an app link is handed to the system");
                        cx.open_url(&link);
                    }
                    Told::Answered(Box::new(|_| {}))
                }
                DialogPromptEvent::Pressed => Told::Pressed,
                DialogPromptEvent::Left => Told::Left,
            };
            shell.waited_told(request, told, window, cx)
        })
        .detach();
        self.waiting.push(Waiting {
            tab,
            request,
            asked: again,
            prompt: WaitedPrompt::Dialog(prompt),
        });
    }

    /// Takes in what the prompt of `request` reports.
    fn waited_told(
        &mut self,
        request: Waited,
        told: Told,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A prompt on its way out answers nothing, and takes no keys.
        let Some(at) = self
            .waiting
            .iter()
            .position(|waiting| waiting.request == request)
        else {
            return;
        };
        match told {
            Told::Answered(give) => {
                self.waiting.remove(at);
                give(&self.pages);
            }
            Told::Pressed => {
                self.typing = Some(request);
                // The page may have taken the keys since: the prompt has
                // them again.
                self.keyboard = None;
            }
            Told::Left => {
                if self.typing != Some(request) {
                    return;
                }
                self.typing = None;
            }
        }
        self.settle(window, cx);
    }

    /// Opens the menu of a tab's page, for what the user pointed at in it.
    /// Asked for `with_keys`, it is there at once with its first action
    /// under the highlight, as a menu of the system is: the next key takes
    /// it or moves on.
    fn open_menu(&mut self, tab: TabId, pointed: Pointed, with_keys: bool, cx: &App) {
        let Some(shown) = self.session.in_view().filter(|shown| shown.id() == tab) else {
            return;
        };
        let here = Here {
            can_go_back: shown.can_go_back(),
            can_go_forward: shown.can_go_forward(),
            in_peek: self.session.peeked_from(tab).is_some(),
            image_engines: pointed
                .image
                .as_deref()
                .map(|image| self.image_engines(image, cx))
                .unwrap_or_default(),
        };
        let groups = page_menu::groups(&pointed, here, self.keymap(cx));
        let highlighted = with_keys.then(|| context_menu::first(&groups)).flatten();
        self.menu = Some(Menu {
            about: About::Page(tab),
            at: self.pages.in_window(tab, pointed.at),
            groups,
            highlighted,
            sub: None,
        });
    }

    /// Does what was chosen in a menu: `chosen` is what the menu was about
    /// and the action taken, or nothing when nothing could be taken.
    fn take_menu_choice(
        &mut self,
        chosen: Option<(About, Action)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match chosen {
            Some((About::Tab(tab) | About::Page(tab), action)) => {
                self.take(tab, action, window, cx)
            }
            Some((About::Tabs(tabs), action)) => self.take_on_picked(tabs, action, window, cx),
            // A field's menu offers what is done to its text, and
            // no more.
            Some((About::Field(field), Action::Edit(edit))) => {
                let edit = match edit {
                    Edit::Cut => Some(TextEdit::Cut),
                    Edit::Copy => Some(TextEdit::Copy),
                    Edit::Paste => Some(TextEdit::Paste),
                    Edit::SelectAll => Some(TextEdit::SelectAll),
                    // A field's menu offers neither.
                    Edit::Undo | Edit::Redo => None,
                };
                if let Some(edit) = edit {
                    field.update(cx, |field, cx| field.edit(edit, window, cx));
                }
            }
            Some((About::Spaces, Action::ShowSpace(space))) => {
                self.go_to_space(space, window, cx);
            }
            Some((About::Spaces, Action::Run(command))) => self.run(command, window, cx),
            Some((About::Space(space), action)) => self.take_on_space(space, action, cx),
            Some((About::Folder(folder), action)) => {
                self.take_on_folder(folder, action, window, cx)
            }
            Some((About::Sidebar, Action::Run(command))) => self.run(command, window, cx),
            Some((About::Sidebar, Action::NewGroup)) => self.new_group(cx),
            Some((About::LiveFolder(folder), action)) => {
                self.take_on_live_folder(folder, action, window, cx)
            }
            Some((About::WebPanel(panel), action)) => {
                self.take_on_web_panel(panel, action, window, cx)
            }
            Some((About::App, action)) => self.take_on_app(action, window, cx),
            Some((About::Field(_) | About::Spaces | About::Sidebar, _)) | None => {}
        }
    }

    /// Has the system show the menu that is open, where it has menus of its
    /// own. What the user chooses in it, or that they chose nothing, comes
    /// back as from the menu the shell draws.
    fn hand_menu_to_system(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu_with_system {
            return;
        }
        let Some(menu) = &self.menu else {
            return;
        };
        let groups = system_entries(&menu.groups);
        // Light or dark as the browser is, which the settings may choose.
        let mode = cx.theme().mode();
        let Some(chosen) = system_menu::pop_up(window, menu.at, groups, mode) else {
            return;
        };
        self.menu_with_system = true;
        cx.spawn_in(window, async move |shell, cx| {
            let chosen = chosen.await.ok().flatten();
            // Fails only when the browser is closing.
            let _ = shell.update_in(cx, |shell, window, cx| {
                shell.menu_with_system = false;
                let intent = match chosen {
                    Some(system_menu::Chosen::Line(line)) => Intent::ChooseInMenu(line),
                    Some(system_menu::Chosen::InSubMenu { of, line }) => {
                        Intent::ChooseInSubMenu { of, line }
                    }
                    None => Intent::DismissMenu,
                };
                shell.handle(intent, window, cx);
            });
        })
        .detach();
    }

    /// Opens the menu of a tab, where the user pointed at it: of all the
    /// tabs picked with it, when it is picked with others.
    fn open_tab_menu(&mut self, tab: TabId, at: Point<Pixels>, window: &Window, cx: &App) {
        if self.open_picked_menu(tab, at, cx) {
            return;
        }
        // Asked for with the keys on the tab's row, which they stay on.
        let on_row = matches!(
            self.keyed_row(window),
            Some(Spot::Tab(keyed) | Spot::Favorite(keyed)) if *keyed == tab
        );
        let keys = tab_menu::Keys {
            keymap: self.keymap(cx),
            on_row,
        };
        // Muting goes with putting to sleep: what is done to the tab's page
        // as it runs on.
        let muted = self.pages.has_page(tab).then(|| self.is_muted(tab));
        let windows = self.other_windows(cx);
        let Some(groups) = self.session.tab(tab).map(|tab| {
            let groups = tab_menu::groups(&self.session, tab, muted, &windows);
            tab_menu::keyed(groups, &self.session, tab, keys)
        }) else {
            return;
        };
        self.menu = Some(Menu {
            about: About::Tab(tab),
            at,
            groups,
            highlighted: None,
            sub: None,
        });
    }

    /// Opens the menu of a text field of the browser's own: what can be
    /// done to its text, as in the menu of a field in a page.
    /// A text field of the browser's own, in this window, asks for its menu.
    pub fn field_menu_asked(
        &mut self,
        asked: TextFieldMenu,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_field_menu(asked, cx);
        self.settle(window, cx);
    }

    fn open_field_menu(&mut self, asked: TextFieldMenu, cx: &App) {
        let field = asked.field.read(cx);
        let groups = vec![page_menu::edits(Editable {
            can_cut: field.can(TextEdit::Cut, cx),
            can_copy: field.can(TextEdit::Copy, cx),
            can_paste: field.can(TextEdit::Paste, cx),
            can_select_all: field.can(TextEdit::SelectAll, cx),
        })];
        let highlighted = asked
            .with_keys
            .then(|| context_menu::first(&groups))
            .flatten();
        self.menu = Some(Menu {
            about: About::Field(asked.field),
            at: asked.at,
            groups,
            highlighted,
            sub: None,
        });
    }

    /// Whether a key goes no further than the menu of a text field: the
    /// field has the keys, and none of them is the field's while its menu
    /// is open.
    fn field_menu_takes_keys(&self) -> bool {
        self.menu.as_ref().is_some_and(Menu::is_of_field)
    }

    /// Takes an action of a menu about `tab`.
    fn take(&mut self, tab: TabId, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            // An item that opens a sub-menu is never taken itself.
            Action::OpenSubMenu => {}
            Action::Open(url) => {
                self.session.open(url, Placement::OpenedBy(tab), false);
            }
            Action::Peek(url) => self.peek(tab, &url),
            Action::Download(url) => self.pages.download(tab, &url),
            Action::Copy { text, told } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                // Told over the page in view, as a tab out of view, whose
                // menu it was, would have it told over nothing.
                self.tell_in_view(told, cx);
            }
            Action::CopyImage(url) => self.copy_page_image(tab, url, cx),
            Action::Search(text) => {
                let url = self.browser.read(cx).search().chosen().url_for(&text);
                self.session.open(url, Placement::OpenedBy(tab), true);
            }
            Action::SearchImage { engine, image } => {
                self.search_page_image(tab, engine, image, window, cx)
            }
            Action::Edit(edit) => self.pages.edit(tab, edit),
            Action::Correct(word) => self.pages.correct_spelling(tab, &word),
            Action::LearnWord(word) => self.pages.learn_word(tab, &word),
            Action::Run(command) => return self.run(command, window, cx),
            // Offered by the menu of the spaces only.
            Action::ShowSpace(space) => self.go_to_space(space, window, cx),
            Action::Inspect(at) => self.pages.inspect(tab, at),
            Action::ReloadTab => {
                if self.pages.has_page(tab) {
                    self.pages.reload(tab, false);
                }
            }
            Action::DuplicateTab => self.duplicate(tab),
            Action::PinTab => self.session.pin(tab),
            Action::UnpinTab => self.session.unpin(tab),
            Action::AddToFavorites => self.on_favorite(FavoriteAsk::Place(tab, None)),
            Action::RemoveFromFavorites => self.on_favorite(FavoriteAsk::Remove(tab, None)),
            Action::SleepTab => self.put_tab_to_sleep(tab, cx),
            Action::ToggleMuted => self.toggle_muted(tab),
            Action::CloseTab => self.close_tab(tab),
            Action::UnpinAndClose => self.close_tab_for_good(tab),
            Action::MoveToSpace(space) => {
                // A tab in a split asks first, where its menu was.
                if self.session.split_of(tab).is_some() {
                    let at = self
                        .menu_last
                        .as_ref()
                        .filter(|menu| matches!(menu.about, About::Tab(about) if about == tab))
                        .map_or_else(|| window.mouse_position(), |menu| menu.at);
                    self.ask_how_split_moves(tab, space, at);
                } else {
                    self.move_tab_to_space(tab, space, cx);
                }
            }
            Action::MoveToNewWindow => self.move_tabs(&[tab], MoveTo::NewWindow, window, cx),
            Action::MoveToWindow(key) => self.move_tabs(&[tab], MoveTo::Window(key), window, cx),
            Action::MoveSplitToSpace(space) => self.move_split_to_space(tab, space, cx),
            Action::MoveTabAloneToSpace(space) => self.move_tab_to_space(tab, space, cx),
            Action::ClaimSite(claim) => self.claim_site(tab, claim, cx),
            Action::BackToPinned => self.session.back_to_pin(tab),
            Action::PinHere => self.session.pin_here(tab),
            Action::RenameTab => {
                // The card, where it has to be, stands by the menu.
                let at = self
                    .menu_last
                    .as_ref()
                    .filter(|menu| matches!(menu.about, About::Tab(about) if about == tab))
                    .map(|menu| menu.at);
                self.rename_tab(tab, at, cx);
            }
            Action::ResetTabName => self.session.reset_tab_name(tab),
            Action::GroupTab => self.group_tabs(&[tab], cx),
            Action::RemoveFromGroup => self.session.remove_from_group(tab),
            // Offered by the menu of a folder or a group, or of the
            // sidebar, only.
            Action::RenameFolder
            | Action::DeleteFolder
            | Action::PinGroup
            | Action::UnpinFolder
            | Action::Ungroup
            | Action::EditFolder
            | Action::CloseGroup
            | Action::NewGroup => {}
            // Offered by the menu of a live folder only.
            Action::Live(_) => {}
            // Offered by the menu of a space's mark only.
            Action::EditSpace | Action::DeleteSpace => {}
            Action::AddToNotes(quote) => return self.add_to_notes(tab, quote, window, cx),
            // Offered by the menu of an app window only.
            Action::OpenAppInBrowser | Action::UninstallApp => {}
            // Offered by the menu of a web panel only.
            Action::ShiftPanel { .. } | Action::PanelMobile(_) | Action::RemovePanel => {}
            Action::SplitWith => return self.split_with(tab, window, cx),
            Action::Unsplit => {
                self.session.unsplit(tab);
            }
            Action::LeaveSplit => {
                self.session.leave_split_alone(tab);
            }
            Action::CloseOtherTabs => {
                // The pinned tabs are kept: each is closed on its own.
                let others: Vec<TabId> = self
                    .session
                    .others_to_close(tab)
                    .map(|other| other.id())
                    .collect();
                for other in others {
                    self.close_tab(other);
                }
            }
        }
        self.settle(window, cx);
    }

    fn keyboard_owner(&self) -> Keyboard {
        // Going through the tabs with Ctrl+Tab hears the keys until Ctrl is
        // let go.
        if self.switching.takes_keys() {
            return Keyboard::Shell;
        }
        // A question about the spaces, the folders, an import, an app or
        // clearing is answered before anything else.
        if self.spaces.is_open()
            || self.folders.is_open()
            || self.importing.is_open()
            || self.installing.is_open()
            || self.put_aside.is_open()
            || self.clearing.is_open()
            || self.engine_card.is_open()
        {
            return Keyboard::Dialog;
        }
        // The menu of a text field leaves the keys where they are; any
        // other has them.
        if let (None, Some(menu)) = (
            self.bar,
            self.menu.as_ref().filter(|menu| !menu.is_of_field()),
        ) {
            return Keyboard::Menu(menu.tab());
        }
        if let (None, Some(request)) = (self.bar, self.typing) {
            return Keyboard::Waited(request);
        }
        if let (None, Some(_), Some(asking)) = (self.bar, self.answering, self.prompt_in_view()) {
            return Keyboard::Prompt(asking.tab);
        }
        if let (None, Some(tab)) = (self.bar, self.password_offer_with_keys()) {
            return Keyboard::PasswordOffer(tab);
        }
        if self.bar.is_none() && self.panel_open() {
            return Keyboard::Panel;
        }
        if self.bar.is_none() && self.chat_ui.has_keys() {
            return Keyboard::Chat;
        }
        if self.bar.is_none() && self.notes_ui.has_keys() {
            return Keyboard::Notes;
        }
        if self.bar.is_none() && self.sidebar_keys.is_some() {
            return Keyboard::Sidebar;
        }
        if let (None, Some(area)) = (self.bar, self.controls_keys) {
            return Keyboard::Controls(area);
        }
        // The peek over a tab has the keys, not the page under it.
        match (self.bar, self.session.in_view()) {
            (Some(_), _) => Keyboard::Bar,
            (None, Some(tab)) if self.find == Some(tab.id()) => Keyboard::Find(tab.id()),
            // A page that stopped working takes no keys: the shell hears
            // those that bring it back.
            // Nor does a page while a tab is carried: Escape puts the tab
            // back, and a page would keep that key to itself.
            // Nor while an area of it is drawn to capture: Escape puts the
            // layer away.
            (None, Some(tab))
                if tab.has_working_page() && !self.carrying && !self.capture_takes_keys() =>
            {
                Keyboard::Page(tab.id())
            }
            (None, _) => Keyboard::Shell,
        }
    }

    fn give_keyboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = self.keyboard_owner();
        // A dialog, a menu or the bar over a page the shell draws gives the
        // keys back to the control of the page that had them.
        if self.keyboard == Some(Keyboard::Shell) {
            let over = matches!(
                owner,
                Keyboard::Dialog | Keyboard::Menu(_) | Keyboard::Bar | Keyboard::Panel
            );
            self.keys_before = window
                .focused(cx)
                .filter(|focused| over && *focused != self.page_focus)
                .filter(|focused| self.page_focus.contains(focused, window));
        }
        match owner {
            Keyboard::Bar => {
                self.pages.take_keyboard();
                let bar = self.command_bar.focus_handle(cx);
                window.focus(&bar, cx);
            }
            Keyboard::Menu(_) => {
                self.pages.take_keyboard();
                window.focus(&self.menu_focus, cx);
            }
            Keyboard::Prompt(_) => {
                self.pages.take_keyboard();
                window.focus(&self.prompt_focus, cx);
            }
            Keyboard::Waited(request) => {
                self.pages.take_keyboard();
                let prompt = self
                    .waiting
                    .iter()
                    .find(|waiting| waiting.request == request)
                    .map(|waiting| waiting.prompt.clone());
                if let Some(prompt) = prompt {
                    prompt.take_keys(window, cx);
                }
            }
            Keyboard::PasswordOffer(tab) => {
                self.pages.take_keyboard();
                self.give_password_offer_keys(tab, window, cx);
            }
            Keyboard::Find(_) => {
                self.pages.take_keyboard();
                // On a button of the bar, the keys stay there.
                if !self.find_bar.read(cx).has_keys(window, cx) {
                    let bar = self.find_bar.focus_handle(cx);
                    window.focus(&bar, cx);
                }
            }
            Keyboard::Page(tab) => {
                window.focus(&self.focus_handle, cx);
                self.pages.give_keyboard(tab, window, cx);
            }
            Keyboard::Shell => {
                self.pages.take_keyboard();
                // A control of a page the shell draws keeps them, or has
                // them back.
                let back = self.keys_before.take();
                if !self.page_focus.contains_focused(window, cx) {
                    window.focus(back.as_ref().unwrap_or(&self.focus_handle), cx);
                }
            }
            // A panel takes them itself as it opens, and gives them back
            // as it closes.
            Keyboard::Panel => self.pages.take_keyboard(),
            Keyboard::Sidebar => {
                self.pages.take_keyboard();
                if !self.sidebar_focus.contains_focused(window, cx) {
                    window.focus(&self.focus_handle, cx);
                }
            }
            // On the first of the area's controls, or the one they were on.
            Keyboard::Controls(area) => {
                self.pages.take_keyboard();
                let scope = self.controls_focus(area).clone();
                if !scope.contains_focused(window, cx)
                    && !fndn::focus::cycle(&scope, true, window, cx)
                {
                    // A bar that hides is drawn from the next frame on.
                    cx.on_next_frame(window, move |shell, window, cx| {
                        if shell.controls_keys == Some(area) && !scope.contains_focused(window, cx)
                        {
                            fndn::focus::cycle(&scope, true, window, cx);
                            cx.notify();
                        }
                    });
                }
            }
            Keyboard::Dialog => {
                self.pages.take_keyboard();
                self.spaces.take_keys(window, cx);
                self.folders.take_keys(window, cx);
                self.put_aside.take_keys(window, cx);
                self.importing.take_keys(window, cx);
                self.installing.take_keys(window, cx);
                self.engine_card.take_keys(window, cx);
            }
            Keyboard::Chat => {
                self.pages.take_keyboard();
                self.give_chat_keys(window, cx);
            }
            Keyboard::Notes => {
                self.pages.take_keyboard();
                self.give_notes_keys(window, cx);
            }
        }
        // The keys that went elsewhere than a menu or a question asked
        // from the sidebar leave its rows.
        if !matches!(
            owner,
            Keyboard::Sidebar | Keyboard::Menu(_) | Keyboard::Dialog | Keyboard::Panel
        ) {
            self.sidebar_keys = None;
        }
        // So do they the bar at the top and the strip.
        if !matches!(
            owner,
            Keyboard::Controls(_) | Keyboard::Menu(_) | Keyboard::Dialog | Keyboard::Panel
        ) {
            self.controls_keys = None;
        }
        self.keyboard = Some(owner);
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.save_scheduled, true) {
            return;
        }
        cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            // The shell is gone when its window closed, which saves too.
            let _ = shell.update(cx, |shell, cx| {
                shell.save_scheduled = false;
                shell.save(cx);
            });
        })
        .detach();
    }

    /// Tells the user the zoom their page was just given, for a moment.
    fn tell_zoom(&mut self, tab: TabId, zoom: f32, cx: &mut Context<Self>) {
        self.tell(tab, format!("{}%", (zoom * 100.).round() as u32), cx);
    }

    /// Keeps the tabs of the site of `tab` from sleeping by themselves, or
    /// lets them sleep again: a choice of its site settings.
    fn keep_awake(&mut self, tab: TabId, keep: bool, cx: &mut Context<Self>) {
        if let Some(url) = self.session.tab(tab).map(|tab| tab.url().to_string()) {
            let mut choices = self.browser.read(cx).site_settings().choices(&url);
            choices.keep_awake = keep;
            self.browser.update(cx, |browser, cx| {
                browser.set_site_choices(&url, choices, cx)
            });
        }
    }

    /// Keeps the site of `tab` awake, or lets it sleep again when it was
    /// kept awake, and says which. Only a site of the web has tabs to keep
    /// awake; a private tab leaves nothing of its site in the profile.
    fn toggle_kept_awake(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(about) = self.session.tab(tab) else {
            return;
        };
        let url = about.url().to_string();
        let web = url.starts_with("https://") || url.starts_with("http://");
        if !web || about.built_in().is_some() || about.is_private() {
            return self.tell(tab, "Only a site's tabs can be kept awake", cx);
        }
        let keep = !self.browser.read(cx).site_settings().kept_awake(&url);
        self.keep_awake(tab, keep, cx);
        let site = browser_core::space::site_to_claim(&url)
            .unwrap_or_else(|| browser_core::address::display(&url).to_string());
        let told = match keep {
            true => format!("{site} stays awake"),
            false => format!("{site} can sleep again"),
        };
        self.tell(tab, told, cx);
    }

    /// Tells `text` over the page of `tab` for a moment, in place of what
    /// was being told there.
    fn tell(&mut self, tab: TabId, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.tell_with_keys(tab, text, None, cx);
    }

    /// Tells a notice that names the keys for what it tells of: they are
    /// shown as every key hint is, not written into the sentence.
    fn tell_with_keys(
        &mut self,
        tab: TabId,
        text: impl Into<SharedString>,
        keys: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.tell_for(Some(tab), text, keys, None, NOTICE_TIME, cx);
    }

    /// Tells a notice a mod's view asked for over the page in view, with
    /// the button of its action if it has one.
    fn tell_for_mod(
        &mut self,
        views: &Entity<ModViews>,
        id: &str,
        text: &str,
        action: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        // A window with no tab shows where a new one would start, views
        // of the new tab page among it: the notice is told over that.
        let tab = self.session.in_view_id();
        let action = action.map(|label| {
            (
                SharedString::from(label.to_string()),
                NoticeDoes::Mod(views.downgrade(), id.to_string()),
            )
        });
        let time = if action.is_some() {
            MOD_TOAST_TIME
        } else {
            MOD_NOTICE_TIME
        };
        self.tell_for(tab, text.to_string(), None, action, time, cx);
    }

    /// Puts away the notice being told, if it is still `turn`.
    fn put_notice_away(&mut self, turn: u64, cx: &mut Context<Self>) {
        if let Some(notice) = self.notice.as_mut().filter(|notice| notice.turn == turn) {
            notice.showing = false;
            self.pages.set_overlay(Over::Toast, None, 1.);
            cx.notify();
        }
    }

    fn tell_for(
        &mut self,
        tab: Option<TabId>,
        text: impl Into<SharedString>,
        keys: Option<SharedString>,
        action: Option<(SharedString, NoticeDoes)>,
        time: Duration,
        cx: &mut Context<Self>,
    ) {
        self.tell_notice(tab, text, keys, action, false, time, cx);
    }

    /// Tells a notice of the browser's about the window, over
    /// whatever is in view, with a button that runs `command`.
    fn tell_window_notice(
        &mut self,
        text: impl Into<SharedString>,
        label: &'static str,
        command: Command,
        cx: &mut Context<Self>,
    ) {
        let action = Some((SharedString::from(label), NoticeDoes::Run(command)));
        let tab = self.session.in_view_id();
        self.tell_notice(tab, text, None, action, true, WINDOW_NOTICE_TIME, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn tell_notice(
        &mut self,
        tab: Option<TabId>,
        text: impl Into<SharedString>,
        keys: Option<SharedString>,
        action: Option<(SharedString, NoticeDoes)>,
        of_window: bool,
        time: Duration,
        cx: &mut Context<Self>,
    ) {
        let turn = self.notice.as_ref().map_or(0, |notice| notice.turn + 1);
        if action.is_none() {
            self.pages.set_overlay(Over::Toast, None, 1.);
        }
        self.notice = Some(PageNotice {
            tab,
            text: text.into(),
            keys,
            turn,
            showing: true,
            action,
            of_window,
        });
        cx.notify();
        cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(time).await;
            // A later notice waits its own time.
            let _ = shell.update(cx, |shell, cx| shell.put_notice_away(turn, cx));
        })
        .detach();
    }

    /// Opens the command bar: on the address of the page in view, to go
    /// somewhere else, or on the commands.
    fn open_bar(&mut self, listing: Listing, window: &mut Window, cx: &mut Context<Self>) {
        let text = match (listing, self.session.in_view()) {
            // A new tab page is nowhere yet: there is no address to edit.
            (Listing::Places, Some(tab)) if tab.built_in() != Some(BuiltIn::NewTab) => tab.url(),
            _ => "",
        }
        .to_string();
        self.bar = Some(listing);
        self.command_bar
            .update(cx, |bar, cx| bar.reset(listing, &text, cx));
        self.offer_suggestions(cx);
        self.settle(window, cx);
    }

    fn offer_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(listing) = self.bar else {
            return;
        };
        let text = self.command_bar.read(cx).text(cx);
        if self.command_bar.read(cx).has_image() {
            return self.offer_image_searches(&text, cx);
        }
        // An engine named, and nothing to search on it yet.
        if self.command_bar.read(cx).awaits_words(cx) {
            self.search_suggestions.forget();
            return self.command_bar.update(cx, |bar, cx| {
                bar.set_note(None, cx);
                bar.offer(Vec::new(), cx);
            });
        }
        let mut suggested = Vec::new();
        let now = now();
        // The site whose name is being typed: the field shows the rest of
        // it, and Enter goes there.
        let completion = (listing == Listing::Places
            && self.command_bar.read(cx).takes_completion(cx))
        .then(|| suggest::completion(&text, self.browser.read(cx).history(), now))
        .flatten();
        // The rows the mods add, and which of them cannot run here now.
        let palette = self.browser.read(cx).mods().mods().palette();
        let idle = self.idle_mods(cx);
        let rows = match listing {
            Listing::Places => {
                let shared = self.browser.read(cx);
                let closed_windows: Vec<_> = shared.closed_windows().collect();
                // The own tabs of the other windows of this one's kind.
                let elsewhere: Vec<&Tab> = match self.mini.is_on() {
                    true => Vec::new(),
                    false => shared
                        .windows_to_move_to(self.handle)
                        .into_iter()
                        .filter_map(|(_, handle)| handle.read(cx).ok())
                        .flat_map(|shell| shell.session.all_tabs())
                        .filter(|tab| tab.pinned_address().is_none())
                        .collect(),
                };
                let sources = Sources {
                    session: &self.session,
                    history: shared.history(),
                    search: shared.search(),
                    now,
                    palette: &palette,
                    closed_windows: &closed_windows,
                    elsewhere: &elsewhere,
                    filling: self.filling(),
                    completion: completion.as_ref(),
                };
                let rows = suggest::suggestions(&text, &sources, SUGGESTIONS);
                self.ask_search_engine(&text, cx);
                // What the engine suggested for this text already, or for
                // the text before it and that still completes this one.
                suggested = self.search_suggestions.rows().to_vec();
                rows
            }
            // All of them: the list scrolls.
            Listing::Commands => {
                // The name of a command is not a search.
                self.search_suggestions.forget();
                let mut rows = suggest::commands(&text, &palette, usize::MAX);
                rows.extend(suggest::settings(&text, usize::MAX));
                rows
            }
        };
        self.command_bar.update(cx, |bar, cx| {
            bar.set_idle(idle);
            bar.set_note(None, cx);
            bar.complete(
                completion.as_ref().map_or("", |site| site.rest.as_str()),
                cx,
            );
            bar.offer(rows, cx);
            bar.offer_after(suggested, cx);
        });
    }

    /// Has the search engine asked what it suggests for `text`, typed in
    /// the command bar among the places to go, once the user stopped typing
    /// for a moment. Only for a user who turned this on, and never from a
    /// private tab: what is typed there is sent nowhere before Enter. What
    /// comes back is taken in by [`Shell::search_suggested`].
    fn ask_search_engine(&mut self, text: &str, cx: &mut Context<Self>) {
        let private = self.session.active().is_some_and(|tab| tab.is_private());
        let shared = self.browser.read(cx);
        let question = (shared.settings().search_suggestions && !private)
            .then(|| browser_core::search_suggestions::Question::of(text, shared.search()))
            .flatten();
        let Some(pause) = self.search_suggestions.typed(question) else {
            return;
        };
        cx.spawn(async move |shell, cx| {
            cx.background_executor()
                .timer(search_suggestions::PAUSE)
                .await;
            // Fails only when the browser is closing.
            let _ = shell.update(cx, |shell, _| {
                // Not when the text changed during the pause, or the bar
                // closed.
                if let Some((fetch, question)) = shell.search_suggestions.pause_over(pause) {
                    log::debug!("asking {} what it suggests", question.engine().name);
                    shell.engine.fetch(fetch, question.url());
                }
            });
        })
        .detach();
    }

    /// Has the page the find bar is open for searched for the bar's text:
    /// from its start, or with `next` on from the place last found.
    fn search(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(tab) = self.find else {
            return;
        };
        let text = self.find_bar.read(cx).text(cx);
        if text.is_empty() {
            self.pages.stop_finding(tab);
            self.find_bar.update(cx, |bar, cx| bar.tell(None, cx));
        } else {
            self.pages.find(tab, &text, forward);
        }
    }

    /// No page has the whole screen any more: the window is as it was,
    /// unless the user gave it the screen themselves.
    fn end_full_screen(&mut self, window: &mut Window) {
        self.full_screen = None;
        self.fill_screen(window);
    }

    /// Has the window fill the screen while the user or a page has it do
    /// so, and be as it was once neither does. A window that filled the
    /// screen before either asked is left to.
    fn fill_screen(&mut self, window: &mut Window) {
        let wanted = self.screen_given || self.full_screen.is_some();
        if wanted && !self.window_filled {
            if !window.is_fullscreen() {
                window.toggle_fullscreen();
                self.window_filled = true;
            }
        } else if !wanted && std::mem::take(&mut self.window_filled) && window.is_fullscreen() {
            window.toggle_fullscreen();
        }
    }

    /// The user gives the whole screen to what is in view, or takes it
    /// back: from a page that took it, and from what they gave it to.
    fn toggle_full_screen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let had = self.screen_given || self.full_screen.is_some();
        if let Some(tab) = self.full_screen.take() {
            self.pages.leave_full_screen(tab);
        }
        self.screen_given = !had;
        self.fill_screen(window);
        // Nothing on the screen says how to get the browser back: the user
        // is told, as when a page takes it.
        if let (true, Some(tab)) = (self.screen_given, self.session.in_view_id()) {
            let keys = crate::navigation::shortcut(self.keymap(cx), Command::ToggleFullScreen);
            self.tell_with_keys(tab, "Leave full screen", keys, cx);
        }
    }

    /// A page asks for permission: it is answered as the user decided for
    /// its site, and when they decided nothing, they are asked.
    fn permission_requested(
        &mut self,
        tab: TabId,
        url: &str,
        request: PermissionRequestId,
        origin: String,
        permissions: Vec<Permission>,
        cx: &App,
    ) {
        // A decision is kept when all that is asked has a name to keep it
        // under, and the engine knows who asks.
        let named: Option<Vec<_>> = permissions
            .iter()
            .map(|permission| permission_prompt::kept(*permission))
            .collect();
        // In a private tab nothing decided before holds, and nothing is
        // kept of what is decided there.
        let private = self.session.tab(tab).is_some_and(|tab| tab.is_private());
        let named = named.filter(|_| !private && !address::site_of(&origin).is_empty());
        let decided = named.as_ref().and_then(|named| {
            self.browser
                .read(cx)
                .decision_for(&origin, named.iter().copied())
        });
        match decided {
            Some(Decision::Allowed) => self
                .pages
                .answer_permission(request, PermissionAnswer::Allow),
            Some(Decision::Refused) => self
                .pages
                .answer_permission(request, PermissionAnswer::Refuse),
            None => {
                // A frame of the page may be who asks: the user is told its
                // site, and the page's own when the engine knows no better.
                let site = match address::site_of(&origin) {
                    "" => address::site_of(url),
                    site => site,
                };
                self.asking.push(Asking {
                    tab,
                    asked: Asked {
                        request,
                        site: site.to_string().into(),
                        permissions,
                        kept: named.is_some(),
                    },
                    origin,
                });
            }
        }
    }

    /// The user answered a prompt: the page is told, and what they decided
    /// is kept for the site, unless they put it off.
    fn answer_permission(
        &mut self,
        request: PermissionRequestId,
        answer: PermissionAnswer,
        cx: &mut Context<Self>,
    ) {
        // A prompt on its way out answers nothing.
        let Some(at) = self
            .asking
            .iter()
            .position(|asking| asking.asked.request == request)
        else {
            return;
        };
        let asking = self.asking.remove(at);
        let decision = match answer {
            PermissionAnswer::Allow => Some(Decision::Allowed),
            PermissionAnswer::Refuse => Some(Decision::Refused),
            PermissionAnswer::NotNow => None,
        };
        if let Some(decision) = decision.filter(|_| asking.asked.kept) {
            let kept = asking
                .asked
                .permissions
                .iter()
                .filter_map(|permission| permission_prompt::kept(*permission));
            self.browser.update(cx, |browser, cx| {
                browser.decide(&asking.origin, kept, decision, cx);
            });
        }
        self.pages.answer_permission(request, answer);
    }

    /// Closes the find bar and leaves nothing marked in the page. `at_once`
    /// when the page it was over is no longer the one in view.
    fn close_find(&mut self, at_once: bool) {
        if let Some(tab) = self.find.take() {
            self.find_at_once = at_once;
            self.find_settled = false;
            self.pages.stop_finding(tab);
            self.pages.set_overlay(Over::FindBar, None, 1.);
            // The bar keeps what it found while it leaves.
        }
    }

    fn find_event(
        &mut self,
        _: &Entity<FindBar>,
        event: &FindBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find.is_none() {
            return;
        }
        match event {
            FindBarEvent::Edited => return self.search(true, cx),
            FindBarEvent::Step { forward } => return self.search(*forward, cx),
            // The page may have taken the keys since, or the prompt of
            // what it waits on: the bar has them again.
            FindBarEvent::Pressed => {
                self.typing = None;
                self.keyboard = None;
            }
            FindBarEvent::Dismissed => self.close_find(false),
        }
        self.settle(window, cx);
    }

    /// Does what a view of a mod asked for.
    fn mod_views_event(
        &mut self,
        views: &Entity<ModViews>,
        event: &ModViewsEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ModViewsEvent::Run(command) => self.invoke(command, window, cx),
            ModViewsEvent::Open(url) => {
                self.session.open(url.clone(), Placement::End, true);
                self.bar = None;
                self.settle(window, cx);
            }
            // The mods are read again, as whenever they are shown.
            ModViewsEvent::ShowMods => self.run(Command::ShowMods, window, cx),
            // Their place makes their room, or takes it back.
            ModViewsEvent::Shown => cx.notify(),
            ModViewsEvent::Toast { id, text, action } => {
                self.tell_for_mod(views, id, text, action.as_deref(), cx)
            }
            ModViewsEvent::Overlay { id, view, from } => {
                let from = from.clone().map(|part| (views.downgrade(), part));
                self.open_overlay((id.clone(), view.clone()), from, window, cx);
                self.settle(window, cx);
            }
            ModViewsEvent::CloseOverlay => {
                self.close_overlay(cx);
                self.settle(window, cx);
            }
        }
    }

    /// Tells the views of mods what the window's tabs and spaces are now.
    fn views_follow_window(&mut self, cx: &mut Context<Self>) {
        let seen = self.seen(cx);
        let all: Vec<_> = [&self.mod_views, &self.new_tab_views]
            .into_iter()
            .chain(self.layout_views.all())
            .cloned()
            .collect();
        for views in all {
            views.update(cx, |views, cx| views.window_is(seen.clone(), cx));
        }
    }

    fn bar_event(
        &mut self,
        _: &Entity<CommandBar>,
        event: &CommandBarEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.bar.is_none() {
            return;
        }
        match event {
            CommandBarEvent::Edited => return self.offer_suggestions(cx),
            // A press beside the bar while its field's menu is open is on
            // the menu, which is not drawn inside the bar.
            CommandBarEvent::Dismissed if self.field_menu_takes_keys() => return,
            CommandBarEvent::Dismissed => {}
            CommandBarEvent::Chosen(Suggestion::SwitchToTab { tab, .. })
                if self.session.tab(*tab).is_none() =>
            {
                // A tab of another window: that window comes forward on it.
                self.bar = None;
                let (browser, tab) = (self.browser.clone(), *tab);
                cx.defer(move |cx| browser::reveal_tab(&browser, tab, cx));
            }
            CommandBarEvent::Chosen(Suggestion::SwitchToTab { tab, .. }) => {
                self.session.activate(*tab)
            }
            CommandBarEvent::Chosen(Suggestion::PutInSplit { tab, .. }) => {
                self.fill_split_blank(*tab, cx)
            }
            CommandBarEvent::Chosen(Suggestion::Go(destination)) => self.go(&destination.url()),
            CommandBarEvent::Chosen(Suggestion::Visited { url, .. }) => self.go(url),
            CommandBarEvent::Chosen(Suggestion::SearchImage { engine, words }) => {
                self.search_with_image(engine, words, cx)
            }
            CommandBarEvent::Chosen(Suggestion::Run(command)) => {
                // The command may open the bar again, for something else.
                self.bar = None;
                return self.run(*command, window, cx);
            }
            CommandBarEvent::Chosen(Suggestion::Entry(entry)) => {
                self.bar = None;
                return self.invoke(&entry.runs, window, cx);
            }
            CommandBarEvent::Chosen(Suggestion::Setting(place)) => {
                self.bar = None;
                return self.open_setting(place, window, cx);
            }
            CommandBarEvent::Chosen(Suggestion::Reopen(closed)) => {
                self.bar = None;
                let which = match closed {
                    suggest::Closed::Tab { back, .. } => history_page::Reopen::Tab(*back),
                    suggest::Closed::Window { back, .. } => history_page::Reopen::Window(*back),
                };
                return self.reopen_listed(which, window, cx);
            }
        }
        self.bar = None;
        self.settle(window, cx);
    }

    /// Sends what is in view to `url`, the active tab or the peek over it,
    /// or opens a tab on it when there is none.
    /// A new tab, and the one opened when there is none, goes first to the
    /// space that claims the site of `url`.
    fn go(&mut self, url: &str) {
        match self.session.in_view_id() {
            Some(tab) => {
                self.session.send_to_claimant(tab, url);
                self.session.navigate(tab, url);
                self.pages.navigate(tab, url);
            }
            None => {
                self.session.open_claimed(url);
            }
        }
    }

    /// Hears a key before what has the keys does. Escape, while a tab is
    /// carried, puts the tab back where it was and does nothing else: what
    /// is open stays open.
    fn key_down_first(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.switching_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        if event.keystroke.key == "escape" && tab_drag::cancel(window, cx) {
            self.carry_home(cx);
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // The menu of a text field has no keys of its own: they are the
        // field's, and heard here on their way to it.
        let Some(menu) = self.menu.as_ref().filter(|menu| menu.is_of_field()) else {
            return;
        };
        let items: Vec<&context_menu::Item> = menu.groups.iter().flatten().collect();
        match context_menu::keyed(event, &items, menu.highlighted, menu.sub) {
            Some(intent) => {
                cx.stop_propagation();
                if let Some(intent) = intent {
                    self.handle(intent, window, cx);
                }
            }
            // Any other key closes the menu, and does what it does.
            None => {
                self.menu = None;
                cx.notify();
            }
        }
    }

    /// Whether the keys that edit text are for what has the keys: a text
    /// field of the shell, or a page, which undoes and pastes as it
    /// pleases. Only elsewhere (the sidebar, a button, nothing in
    /// particular) may they run a command.
    fn edits_text_here(&self, window: &Window) -> bool {
        fndn::editing_text(window) || matches!(self.keyboard, Some(Keyboard::Page(_)))
    }

    /// Undo, from the system's menu or its key on a Mac: the page that has
    /// the keyboard undoes, and a text field of the shell keeps it to
    /// itself. Anywhere else, the key does what the keymap says, as at
    /// another keyboard: it reopens the tab closed last.
    fn undo_asked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.session.active_id()
            && self.pages.has_keyboard(tab, window, cx)
        {
            return self.pages.edit(tab, Edit::Undo);
        }
        if self.edits_text_here(window) {
            return;
        }
        let undo = Chord::primary("z", browser_core::Keyboard::here());
        let contexts = self.key_contexts(false);
        if let Some(command) = self.keymap(cx).action_for(&undo, &contexts).cloned() {
            self.invoke_key(&command, window, cx);
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The rows of the sidebar hear their keys before the commands do.
        if self.sidebar_key(event, window, cx) {
            cx.stop_propagation();
            return;
        }
        // Escape, with no page to have it, leaves the tabs picked together.
        let escape = event.keystroke.key == "escape" && !event.keystroke.modifiers.modified();
        if escape && self.keyboard == Some(Keyboard::Shell) && self.leave_selection(cx) {
            cx.stop_propagation();
            return;
        }
        // Escape in the bar at the top or the strip gives the keys back to
        // the page.
        if escape && matches!(self.keyboard, Some(Keyboard::Controls(_))) {
            self.controls_keys = None;
            cx.stop_propagation();
            return self.settle(window, cx);
        }
        let contexts = self.key_contexts(false);
        let command = keys::chord_of_keystroke(&event.keystroke, cx)
            .filter(|chord| !(keys::edits_text(chord) && self.edits_text_here(window)))
            .and_then(|chord| self.keymap(cx).action_for(&chord, &contexts).cloned());
        if let Some(command) = command {
            cx.stop_propagation();
            self.invoke_key(&command, window, cx);
        } else if self.tab_through(event, window, cx) {
            cx.stop_propagation();
        }
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let began = std::time::Instant::now();
        #[cfg(feature = "rehearsal")]
        rehearsal::frame(window, cx);
        let colors = cx.theme().colors();
        // The lists of tabs say where they are as they are drawn.
        crate::link_drop::forget_lists(window);
        // An image dropped on the command bar is not the page's under it.
        crate::link_drop::cover_pages(window, self.bar.is_some());
        // So do the tabs, for a key to find the one under the pointer.
        crate::aimed_tab::forget_drawn(window);
        // And the sidebar, how it goes to another space.
        crate::space_swipe::forget_drawn(window);
        self.note_tab_in_use();
        // The window as its layout has it, with the views of mods that
        // layout and the tabs ask for running.
        let arranged = self.browser.read(cx).layout().clone();
        self.follow_layout_views(&arranged, window, cx);
        let settings = self.browser.read(cx).settings();
        let tint = settings
            .is_translucent(arranged.look.material)
            .then_some(settings.tint);
        crate::material::follow(tint, window, cx);

        // The keys are kept from the page while a tab is carried, and go
        // back to it once the tab is let go. The drag is GPUI's, which has
        // the window drawn when one starts and when it ends: that is all it
        // tells of it.
        let carrying = tab_drag::in_progress(window, cx);
        if carrying != self.carrying {
            self.carrying = carrying;
            if !carrying {
                tab_drag::forget_taken(window, cx);
            }
            // The engine is told once the frame is drawn, not from inside
            // it.
            cx.defer_in(window, |shell, window, cx| {
                if shell.keyboard != Some(shell.keyboard_owner()) {
                    shell.give_keyboard(window, cx);
                }
            });
        }
        // A tab carried out of the window whose drag ended unseen: the
        // window it was over forgets it.
        if !carrying && self.carried_out.is_some() {
            cx.defer_in(window, |shell, _, cx| shell.carry_home(cx));
        }

        // A context menu comes as a popup does and leaves faster, and at
        // once when a key closed it.
        if self.menu.is_some() && system_menu::available() {
            self.hand_menu_to_system(window, cx);
        }
        // What the system shows is not drawn here.
        let menu_open = self.menu.is_some() && !self.menu_with_system;
        if menu_open {
            self.menu_last = self.menu.clone();
        }
        let bar_shown = motion::follow_from(
            "command-bar-shown",
            0.,
            if self.bar.is_some() { 1. } else { 0. },
            if self.bar.is_some() {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        let menu_shown = motion::follow_from(
            "context-menu-shown",
            0.,
            if menu_open { 1. } else { 0. },
            if menu_open {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );

        // The find bar comes as a popup does and leaves faster. It is asked
        // for by name, so it comes the same way from the keyboard.
        let finding = self.find.is_some();
        let find_shown = motion::follow_from(
            "find-bar-shown",
            0.,
            if finding { 1. } else { 0. },
            if finding {
                Timing::POPUP
            } else {
                Timing::FAST_OUT.unless(self.find_at_once)
            },
            window,
            cx,
        );
        self.find_settled = finding && find_shown >= 1.;

        // The prompt of the page in view: it comes as a popup does and
        // leaves faster, showing what it asked while it goes.
        let asked = self
            .prompt_in_view()
            .map(|asking| (asking.tab, asking.asked.clone()));
        let asking = asked.is_some();
        if asking {
            self.asked_last = asked;
        }
        let asking_shown = motion::follow_from(
            "permission-prompt-shown",
            0.,
            if asking { 1. } else { 0. },
            if asking {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        // Not while it comes or goes: the page shows through it.
        self.asking_settled = asking && asking_shown >= 1.;
        if !self.asking_settled {
            self.pages.set_overlay(Over::PermissionPrompt, None, 1.);
        }

        // The prompt of what the page in view waits on comes and goes the
        // same way, and at once when a key answered it.
        let waited = self
            .waiting_in_view()
            .map(|waiting| (waiting.tab, waiting.prompt.clone()));
        let is_waited = waited.is_some();
        if is_waited {
            self.waiting_last = waited;
        }
        let waited_shown = motion::follow_from(
            "waited-prompt-shown",
            0.,
            if is_waited { 1. } else { 0. },
            if is_waited {
                Timing::POPUP
            } else {
                Timing::FAST_OUT
            },
            window,
            cx,
        );
        self.waiting_settled = is_waited && waited_shown >= 1.;
        if !self.waiting_settled {
            self.pages.set_overlay(Over::SignInPrompt, None, 1.);
        }
        // Once it has left, the prompt is let go, with what was typed in
        // it.
        if !is_waited && waited_shown <= 0. {
            self.waiting_last = None;
        }

        // The card of a peek arrives over the dimmed page as a dialog does,
        // and leaves faster. It is there or gone at once when a key asked,
        // and with the tab it is over, which is in view or not at once.
        let peeking = self.peek_in_view().is_some();
        let under = self.session.active_id();
        let with_its_tab = std::mem::replace(&mut self.peek_under, under) != under;
        let peek_shown = motion::follow_from(
            "peek-shown",
            0.,
            if peeking { 1. } else { 0. },
            if peeking {
                Timing::SLOW
            } else {
                Timing::FAST_OUT
            }
            .unless(with_its_tab),
            window,
            cx,
        );
        self.peek_settled = peeking && peek_shown >= 1.;
        // The engine's page neither fades nor rises: it is put in the card
        // once the card is in its place. A peek that is gone is left to
        // the engine, which closes its page or shows it as a tab's.
        if peeking && !self.peek_settled {
            self.pages.place_above(None, 1.);
        }

        // The offer to save a password comes and goes the same way, where
        // the permission prompt would be.
        let password_offered = self.password_prompt_in_view(window, cx);
        let on_password_prompt = self.password_prompt_bounds(cx);
        let login_list = self.login_list(window, cx);
        // The offer to save an address or a card, after the password's.
        let autofill_offered = self.autofill_prompt_in_view(window, cx);
        let on_autofill_prompt = self.autofill_prompt_bounds(cx);
        let autofill_list = self.autofill_list(window, cx);

        let shell = cx.weak_entity();
        // The restyle panel stands where the find bar does, when it is not.
        let restyle_panel = std::cell::RefCell::new(self.restyle_floating(shell.clone(), cx));
        let on_prompt: permission_prompt::BoundsHandler = Rc::new({
            let shell = shell.clone();
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let _ = shell.update(cx, |shell: &mut Shell, _| {
                    if shell.asking_settled {
                        let overlay = Some((bounds, px(permission_prompt::RADIUS)));
                        shell
                            .pages
                            .set_overlay(Over::PermissionPrompt, overlay, scale);
                    }
                });
            }
        });
        let on_intent: IntentHandler = Rc::new({
            let shell = shell.clone();
            move |intent, window, cx| {
                // A view cannot outlive the shell that drew it.
                let _ = shell.update(cx, |shell, cx| shell.handle(intent, window, cx));
            }
        });
        let on_menu_intent = on_intent.clone();
        let on_peek_area: AreaHandler = Rc::new({
            let shell = shell.clone();
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let _ = shell.update(cx, |shell, _| {
                    // Not while the card comes: see where it is drawn.
                    if shell.peek_settled {
                        // A page that has the screen has the screen's
                        // corners.
                        let whole = shell.full_screen.is_some()
                            && shell.full_screen == shell.peek_in_view();
                        let radius = if whole { 0. } else { peek_card::RADIUS };
                        shell.pages.place_above(Some((bounds, px(radius))), scale);
                    }
                });
            }
        });
        // Each pane of the page area tells where the page at its place goes,
        // once it is in its place. One that closes has no page to tell of.
        let on_area_at = |place: Option<usize>| -> AreaHandler {
            let shell = shell.clone();
            Rc::new(move |bounds, window, cx| {
                let scale = window.scale_factor();
                let _ = shell.update(cx, |shell, _| {
                    if let Some(place) = place
                        && shell.split_view.is_settled()
                    {
                        shell.pages.set_area(place, Some(bounds), scale)
                    }
                });
            })
        };
        let (shown, shape) = self.shown_with_shares();
        let layout = self.split_view.lay_out(shown.clone(), shape, window, cx);
        // A page that took the whole screen has all of the window: the
        // shell shows nothing around it, nor the pages beside it.
        let whole = self.screen_given
            || (self.full_screen.is_some() && self.full_screen == self.session.in_view_id());
        let rounded = crate::material::blurred(cx) && !whole;
        let radius = if rounded {
            crate::page_area::RADIUS
        } else {
            0.
        };
        self.pages.round_corners(px(radius), window.scale_factor());
        let active_id = self.session.active_id();
        let drawn = move |pane: &split::Pane| !whole || Some(pane.tab) == active_id;
        // The engine's pages at places with no pane in its place are kept
        // out of sight: under a pane on its way, or where nothing is drawn.
        for place in layout.places_unseen(shown.len(), drawn) {
            self.pages.set_area(place, None, 1.);
        }
        self.pages.keep_places(shown.len());
        // What hides until the pointer reaches its edge: nothing while a
        // page has the whole screen.
        // A mini window has its own bar, which never hides.
        let hidden = arranged
            .frame
            .hidden()
            .filter(|_| !whole && !self.mini.is_on());
        match hidden {
            Some(_) => {
                let in_use = self.hidden_in_use(cx);
                self.follow_hidden(in_use, cx);
            }
            None => self.forget_hidden(),
        }

        let active = self.session.active();
        // The peek over the active tab is what the user is on: what is
        // said of the page in view, around the page and over it, is said
        // of the peek.
        let peek = active.and_then(|tab| self.session.peek_over(tab.id()));
        let in_view = peek.or(active);
        // What is being told over the page in view.
        let mut notice = self
            .notice
            .as_ref()
            .filter(|notice| notice.is_over(in_view.map(|tab| tab.id()), &self.session))
            .map(|notice| Notice {
                text: notice.text.clone(),
                keys: notice.keys.clone(),
                showing: notice.showing,
                action: notice.action.as_ref().map(|(label, does)| {
                    let turn = notice.turn;
                    let shell = cx.weak_entity();
                    let run: crate::page_area::NoticeHandler = match does {
                        NoticeDoes::Mod(views, id) => {
                            let (views, id) = (views.clone(), id.clone());
                            let shell = shell.clone();
                            Rc::new(move |_, cx| {
                                let _ = views.update(cx, |views, cx| views.toast_action(&id, cx));
                                let _ =
                                    shell.update(cx, |shell, cx| shell.put_notice_away(turn, cx));
                            })
                        }
                        NoticeDoes::PutEngineBack {
                            entry,
                            searched,
                            for_images,
                        } => {
                            let entry = entry.clone();
                            let (searched, for_images) = (*searched, *for_images);
                            let shell = shell.clone();
                            Rc::new(move |_, cx| {
                                let _ = shell.update(cx, |shell, cx| {
                                    shell.put_notice_away(turn, cx);
                                    let entry = (*entry).clone();
                                    shell.put_engine_back(entry, searched, for_images, cx);
                                });
                            })
                        }
                        NoticeDoes::Run(command) => {
                            let command = *command;
                            let shell = shell.clone();
                            Rc::new(move |window, cx| {
                                let _ = shell.update(cx, |shell, cx| {
                                    shell.put_notice_away(turn, cx);
                                    shell.run(command, window, cx);
                                });
                            })
                        }
                    };
                    NoticeAction {
                        label: label.clone(),
                        run,
                        close: Rc::new({
                            let shell = shell.clone();
                            move |_, cx| {
                                let _ =
                                    shell.update(cx, |shell, cx| shell.put_notice_away(turn, cx));
                            }
                        }),
                        on_bounds: Rc::new(move |bounds, window, cx| {
                            let scale = window.scale_factor();
                            let _ = shell.update(cx, |shell: &mut Shell, _| {
                                let showing = shell
                                    .notice
                                    .as_ref()
                                    .is_some_and(|notice| notice.turn == turn && notice.showing);
                                if showing {
                                    let overlay = Some((bounds, px(tokens::RADIUS_CARD)));
                                    shell.pages.set_overlay(Over::Toast, overlay, scale);
                                }
                            });
                        }),
                    }
                }),
            });
        // The history page shows the history as it is now.
        let history_shown = shown.iter().any(|(tab, _)| {
            self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::History)
        });
        if history_shown {
            let history_page = self.history_page.clone();
            let closed = self.closed_rows(cx);
            self.browser.update(cx, |browser, cx| {
                history_page.update(cx, |page, cx| {
                    let (history, icons) = (browser.history(), browser.icons());
                    page.show(history, icons, browser.visits_revision(), clock(), cx);
                    page.show_closed(closed, cx);
                });
            });
        }
        // The downloads page shows the downloads as they are now.
        let downloads_shown = shown.iter().any(|(tab, _)| {
            self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::Downloads)
        });
        if downloads_shown {
            let downloads_page = self.downloads_page.clone();
            let on_intent = on_intent.clone();
            self.browser.update(cx, |browser, cx| {
                downloads_page.update(cx, |page, cx| {
                    page.show(browser.downloads(), on_intent, cx);
                });
            });
        }
        // The archive's page shows the archive as it is now.
        let archive_shown = shown.iter().any(|(tab, _)| {
            self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::Archive)
        });
        if archive_shown {
            let archive_page = self.archive_page.clone();
            let on_intent = on_intent.clone();
            self.browser.update(cx, |browser, cx| {
                archive_page.update(cx, |page, cx| {
                    let revision = (browser.archive_revision(), browser.visits_revision());
                    let after = browser.settings().archive_tabs_after;
                    let (archive, icons) = (browser.archive(), browser.icons());
                    page.show(archive, icons, revision, after, clock(), on_intent, cx);
                });
            });
        }
        // The passwords page changes the settings it is drawn with.
        let passwords_shown = shown.iter().any(|(tab, _)| {
            self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::Passwords)
        });
        // The mods page changes the settings through the shell.
        let mods_shown = shown
            .iter()
            .any(|(tab, _)| self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::Mods));
        if mods_shown {
            self.mods_page
                .update(cx, |page, _| page.follow(on_intent.clone()));
        }
        if passwords_shown {
            let settings = self.browser.read(cx).settings().clone();
            self.passwords_page
                .update(cx, |page, _| page.follow(&settings, on_intent.clone()));
        } else {
            self.passwords_page.update(cx, |page, _| page.left());
        }
        // So does the page of the addresses and cards.
        let autofill_shown = shown.iter().any(|(tab, _)| {
            self.session.tab(*tab).and_then(Tab::built_in) == Some(BuiltIn::Autofill)
        });
        if autofill_shown {
            let settings = self.browser.read(cx).settings().clone();
            self.autofill_page
                .update(cx, |page, _| page.follow(&settings, on_intent.clone()));
        }
        let frame = arranged.frame;
        // The sidebar stands beside the page only while it does not hide.
        let docked = frame.sidebar.filter(|_| hidden.is_none());
        // The sidebar's edge was let go: the width it was dragged to is
        // kept, for every window.
        let resizing = self.sidebar_resizing && cx.has_active_drag();
        if self.sidebar_resizing && !resizing {
            self.sidebar_resizing = false;
            if let Some(width) = self.sidebar_dragged.take() {
                let mut settings = self.browser.read(cx).settings().clone();
                settings.sidebar_width = Some(width.round() as u16);
                cx.defer_in(window, move |shell, _, cx| {
                    shell.change_settings(settings, cx)
                });
            }
        }
        let sidebar_width = self.sidebar_dragged.unwrap_or_else(|| {
            sidebar::chosen_width(self.browser.read(cx).settings().sidebar_width)
        });
        // Where the system draws the window's buttons itself, they are at
        // its top left corner: over a sidebar on the left, which keeps
        // their room, and over the bar at the top for what of them the
        // sidebar is not under, which is all of them without one.
        let lights = window_controls::leading_room(window);
        let lights_on_bar = match docked {
            Some(Side::Left) if lights > 0. => {
                let sidebar = Sidebar::width_now(self.sidebar_folded, sidebar_width, window, cx);
                (lights - sidebar).max(0.)
            }
            Some(Side::Left) => 0.,
            _ => lights,
        };
        let controls = window_controls(window, cx);
        // Whether the agents are signed in is found out as the settings
        // show them.
        if self
            .session
            .active()
            .is_some_and(|tab| tab.built_in() == Some(BuiltIn::Settings))
        {
            let installs = self.browser.read(cx).installs().clone();
            installs.update(cx, |installs, cx| installs.check_signed_in(cx));
            // The models the helpers' agent offers, for their select.
            let browser = self.browser.read(cx);
            let key_kept = crate::chat::ApiKeyStore::of(browser.profile()).is_kept();
            let helpers = crate::helpers::model::way(
                browser.settings().helpers_agent.as_deref(),
                key_kept,
                |kind| kind.find().is_some(),
            );
            if let Some(crate::chat::Way::Agent(kind)) = helpers {
                installs.update(cx, |installs, cx| installs.find_models(kind, cx));
            }
        }
        // What all the windows share, read for what is drawn of it.
        let browser = self.browser.clone();
        let shared = browser.read(cx);
        let keymap = shared.keymap();
        let new_tab_views = self
            .new_tab_views
            .read(cx)
            .shows_anything()
            .then(|| self.new_tab_views.clone());
        // What stands where the page of a site is, a tab's or a peek's:
        // the page with what the shell has over it, or what the shell says
        // in its place. A page that could not be loaded, or that stopped
        // working, is hidden: the shell says what happened where it would
        // be.
        let password_fields = password_offered
            .as_ref()
            .and_then(|(_, offered, _)| self.password_offer_fields(offered.number));
        let site_content = |tab: &Tab, notice: Option<Notice>, pending: bool| {
            let message = {
                let on_intent = on_intent.clone();
                if let Some(failure) = tab.load_failed() {
                    let failed = FailedPage::new(failure, tab.url(), keymap, on_intent);
                    Some(failed.into_any_element())
                } else {
                    tab.stopped_working().map(|stoppage| {
                        StoppedPage::new(stoppage, keymap, on_intent).into_any_element()
                    })
                }
            };
            if let Some(message) = message {
                return Content::Message {
                    tab: tab.id(),
                    message,
                    notice,
                };
            }
            Content::Page {
                tab: tab.id(),
                view: self.pages.view(tab.id()),
                inert: self.pages.is_inert(),
                pending,
                progress: tab.is_loading().then(|| tab.progress()),
                notice,
                floating: (find_shown > 0. && self.find_last == Some(tab.id()))
                    .then(|| Floating {
                        element: self.find_bar.clone().into_any_element(),
                        shown: find_shown,
                    })
                    .or_else(|| {
                        let panel = restyle_panel
                            .borrow_mut()
                            .take_if(|(over, _)| *over == tab.id());
                        panel.map(|(_, panel)| panel)
                    }),
                asking: self
                    .asked_last
                    .as_ref()
                    .filter(|(over, _)| *over == tab.id() && asking_shown > 0.)
                    .map(|(_, asked)| Floating {
                        element: PermissionPrompt::new(
                            asked.clone(),
                            self.prompt_focus.clone(),
                            on_intent.clone(),
                            on_prompt.clone(),
                        )
                        .choice(
                            self.answering
                                .filter(|(request, _)| *request == asked.request)
                                .map(|(_, choice)| choice),
                        )
                        .shortcut(crate::navigation::shortcut(keymap, Command::GoToPrompt))
                        .into_any_element(),
                        shown: asking_shown,
                    })
                    .or_else(|| {
                        let (_, offered, shown) = password_offered
                            .as_ref()
                            .filter(|(over, _, _)| *over == tab.id())?;
                        let fields = password_fields.clone()?;
                        Some(Floating {
                            element: PasswordPrompt::new(
                                offered.clone(),
                                fields,
                                on_intent.clone(),
                                on_password_prompt.clone(),
                            )
                            .into_any_element(),
                            shown: *shown,
                        })
                    })
                    .or_else(|| {
                        let (_, offered, shown) = autofill_offered
                            .as_ref()
                            .filter(|(over, _, _)| *over == tab.id())?;
                        Some(Floating {
                            element: AutofillPrompt::new(
                                offered.clone(),
                                on_intent.clone(),
                                on_autofill_prompt.clone(),
                            )
                            .into_any_element(),
                            shown: *shown,
                        })
                    }),
                waited: self
                    .waiting_last
                    .as_ref()
                    .filter(|(over, _)| *over == tab.id() && waited_shown > 0.)
                    .map(|(_, prompt)| Floating {
                        element: prompt.element(),
                        shown: waited_shown,
                    }),
            }
        };
        // The page of a peek has the whole screen: its card is not drawn.
        let peek_whole = peek.is_some_and(|peek| self.full_screen == Some(peek.id()));
        // A peek that is closed leaves as its card came, empty: its page is
        // gone at once. One kept as a tab has its page in the tab's place
        // at once, and nothing of it is left to leave.
        if let Some(peek) = peek {
            self.peek_leaving = Some(peek.clone());
        } else if peek_shown <= 0. {
            self.peek_leaving = None;
        }
        let leaving = self.peek_leaving.as_ref().filter(|leaving| {
            peek.is_none() && !self.session.all_tabs().any(|tab| tab.id() == leaving.id())
        });
        let peeked = peek.or(leaving).map(|peek| {
            // The card is filled until its page is in it, with something
            // to show.
            let pending = !self.pages.has_started(peek.id()) || !self.peek_settled;
            let radius = if peek_whole { 0. } else { peek_card::RADIUS };
            Peeked {
                face: TabFace::of(peek, None, shared.icons()),
                site: address::site_of(peek.url()).to_string().into(),
                summary: self.peek_summary(peek.id()),
                summarize: shared.settings().claude_helpers.summarize_links && !peek.is_private(),
                body: PageArea::new(
                    site_content(peek, notice.take(), pending),
                    on_peek_area.clone(),
                )
                .within(radius)
                .link(self.link_status(peek.id()))
                .into_any_element(),
                whole: peek_whole,
            }
        });
        // What stands in the place of a tab: the active one's, or one shown
        // beside it.
        let content_of = |tab: Option<&Tab>, notice: Option<Notice>, under_peek: bool| match tab
            .map(|tab| (tab, tab.built_in()))
        {
            // Nothing is drawn over the page under a peek but its dimming:
            // the shell draws over every page, and what it drew here would
            // lie over the peek's too.
            Some((tab, None)) if under_peek => Content::Page {
                tab: tab.id(),
                view: self.pages.view(tab.id()),
                // The peek has the mouse and the keys.
                inert: true,
                pending: false,
                progress: None,
                notice: None,
                floating: None,
                asking: None,
                waited: None,
            },
            Some((tab, None)) => site_content(tab, notice, !self.pages.has_started(tab.id())),
            Some((tab, Some(BuiltIn::Settings))) => Content::BuiltIn(
                SettingsPage::new(
                    Section::of_url(tab.url()).unwrap_or_default(),
                    shared.settings(),
                    shared.mods().mods(),
                    BlockingReport::of(shared.blocking().read(cx), &clock()),
                    shared.permissions(),
                    keymap,
                    on_intent.clone(),
                )
                .scroll(self.settings_scroll.of(tab))
                .base_keymap(shared.base_keymap())
                .engine_icons(
                    shared
                        .search()
                        .engines()
                        .iter()
                        .filter_map(|engine| {
                            let site = address::site_of(engine.template());
                            Some((site.to_string(), shared.icons().get(site)?.clone()))
                        })
                        .collect(),
                )
                .site_settings(shared.site_settings())
                .pages_remembered(shared.history().len())
                .stopped_views(shared.mods().stopped_views().clone())
                .updates(shared.updating().read(cx).status().clone())
                .default_browser(shared.is_default_browser())
                .downloads_remembered(shared.downloads().ended())
                .translations(crate::settings_page::TranslationReport::of(
                    shared.translations().read(cx),
                ))
                .ai_tools(crate::settings_page::AiTools::with_agents(
                    crate::settings_page::AiTools {
                        trying_profile: shared
                            .profile()
                            .is_for_trying()
                            .then(|| shared.profile().directory().to_path_buf()),
                        connected: shared.agent().connected(),
                        problem: shared.agent().problem().map(str::to_string),
                        chat_key: crate::chat::ApiKeyStore::of(shared.profile()),
                        agent_setups: crate::chat::AgentKind::ALL
                            .into_iter()
                            .map(|kind| (kind, shared.installs().read(cx).setup(kind)))
                            .collect(),
                        agent_models: crate::chat::AgentKind::ALL
                            .into_iter()
                            .filter_map(|kind| {
                                Some((kind, shared.installs().read(cx).models(kind)?.clone()))
                            })
                            .collect(),
                        finding_models: crate::chat::AgentKind::ALL
                            .into_iter()
                            .filter(|kind| shared.installs().read(cx).is_finding_models(*kind))
                            .collect(),
                        agent_signed_in: crate::chat::AgentKind::ALL
                            .into_iter()
                            .filter_map(|kind| {
                                Some((kind, shared.installs().read(cx).is_signed_in(kind)?))
                            })
                            .collect(),
                        agent_problems: crate::chat::AgentKind::ALL
                            .into_iter()
                            .filter_map(|kind| {
                                let problem = shared.installs().read(cx).sign_in_problem(kind)?;
                                Some((kind, problem.to_string()))
                            })
                            .collect(),
                        chat_agents: Vec::new(),
                    },
                ))
                .into_any_element(),
            ),
            Some((_, Some(BuiltIn::History))) => {
                Content::BuiltIn(self.history_page.clone().into_any_element())
            }
            Some((_, Some(BuiltIn::Downloads))) => {
                Content::BuiltIn(self.downloads_page.clone().into_any_element())
            }
            Some((_, Some(BuiltIn::Archive))) => {
                Content::BuiltIn(self.archive_page.clone().into_any_element())
            }
            Some((_, Some(BuiltIn::Passwords))) => {
                Content::BuiltIn(self.passwords_page.clone().into_any_element())
            }
            Some((_, Some(BuiltIn::Autofill))) => {
                Content::BuiltIn(self.autofill_page.clone().into_any_element())
            }
            Some((_, Some(BuiltIn::Mods))) => {
                Content::BuiltIn(self.mods_page.clone().into_any_element())
            }
            Some((tab, Some(BuiltIn::ModPage))) => Content::BuiltIn(self.mod_page(tab.id(), cx)),
            Some((_, Some(BuiltIn::Apps))) => Content::BuiltIn(
                crate::apps_page::AppsPage::new(
                    shared
                        .apps()
                        .iter()
                        .map(|app| (app.clone(), shared.app_icon(app.id)))
                        .collect(),
                    on_intent.clone(),
                )
                .into_any_element(),
            ),
            Some((_, Some(BuiltIn::Sessions))) => {
                Content::BuiltIn(self.sessions_page(on_intent.clone(), cx).into_any_element())
            }
            Some((_, Some(BuiltIn::Welcome))) => {
                Content::BuiltIn(self.welcome_page(shared, on_intent.clone()))
            }
            Some((_, Some(BuiltIn::WhatsNew))) => {
                Content::BuiltIn(crate::whats_new::WhatsNewPage::new().into_any_element())
            }
            Some((tab, Some(BuiltIn::NoSuchPage))) => Content::BuiltIn(
                crate::no_such_page::NoSuchPage::new(tab.url(), on_intent.clone())
                    .into_any_element(),
            ),
            Some((_, Some(BuiltIn::PrivacyReport))) => Content::BuiltIn(
                PrivacyReportPage::new(
                    shared.settings(),
                    shared.blocking().read(cx),
                    clock(),
                    on_intent.clone(),
                )
                .into_any_element(),
            ),
            // With no tab open, the window shows where a new one would start:
            // a private window, a private one.
            Some((tab, Some(BuiltIn::NewTab))) if tab.is_private() => Content::NewTab(
                NewTabPage::private(keymap, on_intent.clone())
                    .views(new_tab_views.clone())
                    .image_over(self.image_is_over(ImageZone::NewTab))
                    .into_any_element(),
            ),
            None if self.session.is_private() => Content::NewTab(
                NewTabPage::private(keymap, on_intent.clone())
                    .views(new_tab_views.clone())
                    .image_over(self.image_is_over(ImageZone::NewTab))
                    .into_any_element(),
            ),
            Some((_, Some(BuiltIn::NewTab))) | None => Content::NewTab(
                NewTabPage::new(
                    shared.history(),
                    shared.icons(),
                    keymap,
                    now(),
                    on_intent.clone(),
                )
                .views(new_tab_views.clone())
                .image_over(self.image_is_over(ImageZone::NewTab))
                .into_any_element(),
            ),
        };
        let mut faces = TabFace::all(&self.session, shared.icons(), shared.site_settings());
        self.mark_sound(&mut faces);
        let media_deck = self.media_deck(shared.icons());
        let spaces = Spaces {
            under_menu: menu_open,
            ..Spaces::of(&self.session)
        };
        let mut favorite_faces =
            TabFace::favorites(&self.session, shared.icons(), shared.site_settings());
        for face in faces.iter_mut().chain(&mut favorite_faces) {
            face.under_menu = menu_open;
        }
        // The row of the sidebar the keys are on wears the ring.
        let keyed = self.keyed_row(window).cloned();
        for face in &mut faces {
            face.keyed = keyed == Some(Spot::Tab(face.id));
        }
        for face in &mut favorite_faces {
            face.keyed = keyed == Some(Spot::Favorite(face.id));
        }
        // The tabs picked together look so, and one of them carried takes
        // the others along.
        let picked = self.selection.in_order(&self.pickable());
        for face in &mut faces {
            face.picked = picked.contains(&face.id);
            face.carries = if face.picked { picked.len() } else { 1 };
            face.picked_at_once = self.selection_by_keys;
        }
        // A tab is named in its row while the sidebar shows its rows.
        let rows_shown = frame.sidebar.is_some()
            && !self.sidebar_folded
            && (docked.is_some() || self.compact.is_shown());
        let lists_tabs = rows_shown && !faces.is_empty();
        self.mark_naming(&mut faces, rows_shown);
        let blocker = in_view.filter(|tab| tab.has_page()).map(|tab| {
            let refused = shared
                .blocking()
                .read(cx)
                .on_page(pages::page_of(tab.id()), tab.url());
            BlockerHere {
                at_work: blocking_panel::at_work(shared.settings(), tab.url()),
                refused: refused.counts().total(),
                panel: BlockingPanel::new(
                    self.blocking_panel == Some(tab.id()),
                    tab.url(),
                    shared.settings(),
                    refused,
                    on_intent.clone(),
                ),
            }
        });
        // The address is in the sidebar or in the bar at the top, with the
        // buttons that go with it. They are those of the page in view, as
        // the commands they run are.
        let navigation = NavButtons::new(in_view, keymap, on_intent.clone());
        let field = AddressField::new(
            in_view,
            if frame.top == Top::Bare {
                Shown::Site
            } else {
                Shown::Address
            },
            TopBar::field_height(frame.top),
            blocker,
            keymap,
            on_intent.clone(),
        )
        .image_over(self.image_is_over(ImageZone::Address))
        .trusted_anyway(in_view.is_some_and(|tab| shared.is_trusted_anyway(tab.url())))
        .reader(in_view.and_then(|tab| self.reader_offered(tab.id())))
        .site_panel(in_view.filter(|tab| tab.has_page()).map(|tab| {
            SitePanel::new(
                self.site_panel == Some(tab.id()),
                tab.url(),
                shared.site_settings().choices(tab.url()),
                shared.permissions(),
                shared
                    .engine()
                    .zoom_of(pages::page_of(tab.id()))
                    .unwrap_or(1.),
                on_intent.clone(),
            )
        }))
        .translate(in_view.and_then(|tab| self.translate_here(tab, cx)));
        // The downloads have their button once there is one, or when asked for.
        let downloads = (!shared.downloads().is_empty() || self.downloads_open).then(|| {
            DownloadsButton::new(
                shared.downloads(),
                self.downloads_open,
                keymap,
                on_intent.clone(),
            )
        });
        // A version that is ready has its button until the browser restarts.
        let update = match shared.updating().read(cx).status() {
            UpdateStatus::Ready(version) => Some(UpdateButton::new(*version, on_intent.clone())),
            // Safe mode says so until the browser restarts out of it.
            _ => shared
                .is_in_safe_mode()
                .then(|| UpdateButton::safe_mode(on_intent.clone())),
        };
        // The extensions have their button where they run.
        let extensions = engine::EXTENSIONS.then(|| {
            ExtensionsButton::new(
                &self.extensions,
                shared.settings().pinned_extensions(),
                self.in_private_tab(),
                on_intent.clone(),
                self.extension_popup_bounds(cx),
            )
        });
        let tools = extensions.as_ref().map_or(0, ExtensionsButton::tools)
            + usize::from(downloads.is_some())
            + usize::from(update.is_some());
        let top_bar = TopBar::new(frame.top, controls)
            .leading(lights_on_bar)
            .keys(self.top_bar_focus.clone());
        // The views of mods are drawn where they show something.
        let showing =
            |views: &Entity<ModViews>| views.read(cx).shows_anything().then(|| views.clone());
        // The toolbar's views go with the buttons of the address.
        let toolbar_views = showing(&self.layout_views.toolbar);
        let (bar_views, sidebar_views) = match frame.top {
            Top::Bare => (None, toolbar_views),
            _ => (toolbar_views, None),
        };
        let blocks: Vec<sidebar::Block> = arranged
            .sidebar
            .iter()
            .filter_map(|placed| {
                Some(match placed {
                    Placed::Native(Native::Toolbar) => sidebar::Block::Toolbar,
                    Placed::Native(Native::Address) => sidebar::Block::Address,
                    Placed::Native(Native::NewTab) => sidebar::Block::NewTab,
                    Placed::Native(Native::Tabs) => sidebar::Block::Tabs,
                    Placed::Native(Native::Spaces) => sidebar::Block::Spaces,
                    Placed::Native(Native::Spacer) => sidebar::Block::Spacer,
                    Placed::Slot(ViewPlace::SidebarTop) => {
                        sidebar::Block::Views(showing(&self.layout_views.top)?)
                    }
                    Placed::Slot(_) => sidebar::Block::Views(showing(&self.mod_views)?),
                    Placed::View { id, view } => sidebar::Block::Views(
                        self.layout_views.block(&(id.clone(), view.clone()), cx)?,
                    ),
                })
            })
            .collect();
        // The tabs a closed folder holds are listed in neither the sidebar
        // nor the strip.
        let mut outline = self.outline();
        outline.keyed = match keyed {
            Some(Spot::Folder(folder)) => Some(folder),
            _ => None,
        };
        outline.unread = self.folders_unread(&outline, &faces);
        let strip_faces = crate::sidebar_folders::listed(&faces, &outline);
        let mut live_folders = self.live_faces(cx);
        for folder in &mut live_folders {
            folder.keyed = keyed == Some(Spot::LiveFolder(folder.id));
            for item in &mut folder.items {
                item.keyed = keyed == Some(Spot::LiveItem(folder.id, item.id.clone()));
            }
        }
        let sidebar = frame.sidebar.map(|side| {
            Sidebar::new(faces.clone(), keymap, on_intent.clone())
                .favorites(favorite_faces.clone())
                .outline(outline.clone())
                .live_folders(live_folders.clone())
                .media(media_deck.clone())
                .links_over(self.links_over.clone())
                .spaces(spaces.clone())
                .folded(self.sidebar_folded && docked.is_some())
                .sized(sidebar_width, side, resizing)
                .blocks(blocks)
                .toolbar_views(sidebar_views)
                .lights(side == Side::Left && lights > 0. && docked.is_some())
                // The window's buttons are at its top right corner: a bar
                // that holds them runs over a sidebar on the right. One that
                // lies over the page is a card under that bar, with an edge
                // of its own all round: it keeps its room at the top.
                .under_top_bar(side == Side::Right && docked.is_some())
                .floating(docked.is_none())
                // Docked, it runs to the window's foot, past the page's,
                // and on the left beside the bar at the top, which the
                // page starts under.
                .page_span(
                    match docked {
                        Some(Side::Left) => TopBar::height(frame.top),
                        _ => 0.,
                    },
                    if docked.is_some() { GUTTER } else { 0. },
                )
                .keys(self.sidebar_focus.clone(), keyed == Some(Spot::NewTab))
        });
        let (top_bar, sidebar) = match (frame.top, sidebar) {
            (Top::Bare, Some(sidebar)) => (
                top_bar,
                Some(
                    sidebar
                        .address(navigation, field)
                        .extensions(extensions)
                        .downloads(downloads)
                        .update(update),
                ),
            ),
            (Top::TabsOverAddress | Top::OneRow, sidebar) => (
                top_bar
                    .address(navigation, field)
                    .extensions(extensions)
                    .downloads(downloads)
                    .update(update)
                    .views(bar_views)
                    .tabs(
                        TabStrip::new(
                            strip_faces,
                            TopBar::room_for_tabs(
                                frame.top,
                                window.viewport_size().width,
                                tools,
                                lights_on_bar,
                            ),
                            keymap,
                            on_intent.clone(),
                        )
                        .favorites(favorite_faces.clone())
                        .links_over(self.links_over.clone())
                        .spaces(spaces),
                    ),
                sidebar,
            ),
            (_, sidebar) => (
                top_bar
                    .address(navigation, field)
                    .extensions(extensions)
                    .downloads(downloads)
                    .update(update)
                    .views(bar_views),
                sidebar,
            ),
        };
        // Beside a sidebar on the left, the bar starts where the page does.
        let top_bar = match docked {
            Some(Side::Left) => top_bar.inset(0.),
            _ => top_bar.inset(GUTTER),
        };
        // What hides is drawn over the page, out of the window's flow.
        let mut sidebar = sidebar;
        let (top_bar, hidden_content) = match hidden {
            Some(Hidden::Sidebar(_)) => (
                Some(top_bar),
                sidebar.take().map(IntoElement::into_any_element),
            ),
            Some(Hidden::Top) => (None, Some(top_bar.into_any_element())),
            None => (Some(top_bar), None),
        };
        // What stays around the page is on the window's own background; what
        // hides comes over the page, on an opaque one.
        let top_bar = top_bar.map(|bar| crate::material::frame(bar, cx));
        let sidebar = sidebar.map(|sidebar| crate::material::frame(sidebar, cx));

        // The page keeps a gutter on the sides the sidebar is not on.
        let canvas = crate::material::canvas(cx);
        let gutter = || div().flex_none().w(px(GUTTER)).h_full().bg(canvas);
        let mut peeked = peeked;
        let panes = layout
            .panes
            .iter()
            .filter(|pane| drawn(pane))
            .map(|pane| {
                let focused = Some(pane.tab) == active_id;
                let tab = self.session.tab(pane.tab).filter(|_| pane.place.is_some());
                // A built-in page takes the notice over it as the area's.
                let mut told = None;
                let content = match tab {
                    Some(tab) if focused && tab.built_in().is_some() && peek.is_none() => {
                        told = notice.take();
                        content_of(Some(tab), None, false)
                    }
                    Some(tab) if focused => content_of(Some(tab), notice.take(), peek.is_some()),
                    Some(tab) => content_of(Some(tab), None, false),
                    // A pane that closes is a frame: its tab is out of view.
                    None => Content::Page {
                        tab: pane.tab,
                        view: None,
                        inert: true,
                        pending: true,
                        progress: None,
                        notice: None,
                        floating: None,
                        asking: None,
                        waited: None,
                    },
                };
                let page = PageArea::new(content, on_area_at(pane.place))
                    .keys(focused.then(|| self.page_focus.clone()))
                    .notice(told)
                    .link(tab.and_then(|tab| self.link_status(tab.id())))
                    .whole(whole)
                    .moving(!layout.settled)
                    .into_any_element();
                // The card of a peek lies over the page it was opened from,
                // and so does what is left of its dimming once the peek is
                // gone.
                let page = if focused && (peeked.is_some() || peek_shown > 0.) {
                    let card = PeekCard::new(peeked.take(), peek_shown, keymap, on_intent.clone());
                    div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(page)
                        .child(card.rounded(!whole))
                        .into_any_element()
                } else {
                    page
                };
                (pane.tab, page, focused)
            })
            .collect();
        let page = if active.is_some() {
            let panes = split::Panes {
                panes,
                layout,
                catch_presses: peek.is_some(),
                dragging: self.split_view.is_dragging(),
                shell: shell.clone(),
                on_intent: on_intent.clone(),
            }
            .render(window, cx);
            self.split_drop(panes, shell.clone(), on_intent.clone(), window, cx)
        } else {
            // With no tab, the page area shows where a new one would start.
            PageArea::new(content_of(None, None, false), on_area_at(Some(0)))
                .keys(Some(self.page_focus.clone()))
                .notice(notice.take())
                .into_any_element()
        };
        let layout = if whole {
            // No panel is beside a page that has the whole window.
            self.web_panel_column(false, window, cx);
            div().flex().size_full().child(page)
        } else if self.mini.is_on() {
            div()
                .flex()
                .size_full()
                .child(self.mini_layout(page, window, cx))
        } else {
            let panel = self.web_panel_column(true, window, cx);
            let notes = self.notes_column(true, window, cx);
            let chat = self.chat_column(window, cx);
            let ends_window = docked != Some(Side::Right);
            let strip = self.web_panel_strip(ends_window, window, cx);
            // The strip holds the gutter after it: see `panel_strip`.
            let gutter_after = ends_window && strip.is_none();
            let page_row = div()
                .flex()
                .flex_1()
                .min_h_0()
                .when(docked != Some(Side::Left), |row| row.child(gutter()))
                // A web panel and the chat narrow before the page is made
                // narrower than a pane can be: they never push the strip
                // out of the window.
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w(px(split::LEAST_WIDTH))
                        .h_full()
                        .child(page),
                )
                .children(panel)
                .children(notes)
                .children(chat)
                .children(strip)
                .when(gutter_after, |row| row.child(gutter()));
            // A bar at the top that hides leaves a strip along the top, the
            // one that brings it.
            let top_strip = (hidden == Some(Hidden::Top))
                .then(|| div().flex_none().h(px(Self::top_edge(window))).bg(canvas));
            let page_column = |top_bar: Option<fndn::Toned>| {
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .children(top_bar)
                    .children(top_strip)
                    .child(page_row)
                    .child(div().flex_none().h(px(GUTTER)).bg(canvas))
            };
            // A sidebar on the left stands beside the bar at the top; one on the
            // right stands under it.
            let window_box = match (docked, sidebar) {
                (Some(Side::Left), Some(sidebar)) => div()
                    .flex()
                    .size_full()
                    .child(sidebar)
                    .child(page_column(top_bar)),
                (_, sidebar) => div().flex().flex_col().size_full().children(top_bar).child(
                    div()
                        .flex()
                        .flex_1()
                        .min_h_0()
                        .child(page_column(None))
                        .children(sidebar),
                ),
            };
            // The sidebar's edge follows the pointer, as far from the
            // window's side as the pointer is, the middle of its band
            // under it.
            let side = frame.sidebar.unwrap_or(Side::Left);
            window_box
                .when(resizing, |window_box| window_box.cursor_col_resize())
                .on_drag_move::<SidebarEdge>(cx.listener(
                    move |shell, event: &DragMoveEvent<SidebarEdge>, _, cx| {
                        let (bounds, at) = (event.bounds, event.event.position.x);
                        let reach = match side {
                            Side::Left => at - bounds.left(),
                            Side::Right => bounds.right() - at,
                        };
                        shell.sidebar_resizing = true;
                        match sidebar::Dragged::to(f32::from(reach) + sidebar::PADDING / 2.) {
                            // Folded, it keeps the width it had: opened
                            // again, it is as wide as before the drag.
                            sidebar::Dragged::Folded => {
                                shell.sidebar_folded = true;
                                shell.sidebar_dragged = None;
                            }
                            sidebar::Dragged::Open(width) => {
                                shell.sidebar_folded = false;
                                shell.sidebar_dragged = Some(width);
                            }
                        }
                        cx.notify();
                    },
                ))
        };

        let agent_dialog = self.agent_dialog(window, cx);
        let agent_bar = self.agent_bar(cx);
        // What hides, over the page, and the strip that brings it.
        let (hidden_edge, hidden_panel) = match (hidden, hidden_content) {
            (Some(hidden), Some(content)) => {
                let top = TopBar::height(frame.top);
                let place = match hidden {
                    Hidden::Sidebar(side) => compact::Place::Sidebar {
                        side,
                        top,
                        width: sidebar_width,
                    },
                    Hidden::Top => compact::Place::Top { height: top },
                };
                (
                    Some(self.hidden_edge(hidden, top, window, cx)),
                    self.hidden_panel(place, content, window, cx),
                )
            }
            _ => (None, None),
        };
        let tab_switcher = self.tab_switcher(cx);
        let capture_layers = self.capture_layers(shell.clone(), window, cx);
        // No background of its own: where the page shows, nothing is drawn.
        div()
            .id("shell")
            .relative()
            .size_full()
            .font_family(cx.theme().font_family())
            .text_size(px(tokens::TEXT_SM))
            .text_color(colors.ink)
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::key_down_first))
            .on_key_down(cx.listener(Self::key_down))
            // What a Mac's menu bar asks of the page the user is in.
            .on_action(cx.listener(|shell, _: &app_menu::Undo, window, cx| {
                shell.undo_asked(window, cx);
            }))
            .on_action(cx.listener(|shell, _: &app_menu::Redo, window, cx| {
                shell.edit_page(Edit::Redo, window, cx);
            }))
            .child(layout)
            .children(hidden_edge)
            .children(hidden_panel)
            .child(self.downloads_at_quit_dialog(cx))
            .children(Forgetting::ALL.map(|forgetting| self.forgetting_dialog(forgetting, cx)))
            .child(self.space_dialogs(cx))
            .child(self.folder_dialogs(cx))
            .child(self.tab_name_card(cx))
            .child(self.import_dialog(cx))
            .child(self.clearing_dialogs(cx))
            .child(self.engine_dialog(cx))
            .children(self.install_dialogs(cx))
            .children(self.put_aside_dialogs(cx))
            // What AI tools do: the bar while one acts, the question before.
            .children(agent_bar)
            .child(agent_dialog)
            // A view of a mod opened over the window.
            .children(self.overlay(frame, window, cx))
            // Under the field the user is in, over the page.
            .children(login_list)
            .children(autofill_list)
            // What captures the page in view, and its QR code.
            .children(capture_layers)
            // Drawn after everything else, so over it, and kept inside the
            // window: a menu asked for near an edge opens inward.
            .children(
                self.menu_last
                    .as_ref()
                    .filter(|_| menu_shown > 0.)
                    .map(|menu| {
                        let panel = ContextMenu::new(
                            menu.groups.clone(),
                            self.menu.as_ref().and_then(|menu| menu.highlighted),
                            menu_open,
                            (!menu.is_of_field()).then(|| self.menu_focus.clone()),
                            on_menu_intent,
                        )
                        .sub_menu(self.menu.as_ref().and_then(|menu| menu.sub));
                        // While it is open nothing else is under the pointer:
                        // no row lights up behind it and no tooltip comes.
                        layer(
                            div()
                                .absolute()
                                .inset_0()
                                .when(menu_open, |behind| behind.occlude())
                                .child(
                                    anchored()
                                        .position(menu.at)
                                        // It hangs from the pointer, and comes
                                        // from it as a popover from its trigger.
                                        .offset(Point::new(
                                            px(0.),
                                            -motion::popup_shift(menu_shown, cx),
                                        ))
                                        .snap_to_window_with_margin(px(MENU_MARGIN))
                                        .child(div().opacity(menu_shown).child(panel)),
                                ),
                        )
                        .with_priority(1)
                    }),
            )
            // The command bar comes as a popup does, rising into its place
            // while the window dims behind it, and leaves faster. It has the
            // keys from the first frame: what is typed while it comes is
            // typed in it. Leaving, it is drawn with what it last had and
            // takes nothing from the pointer.
            .when(bar_shown > 0., |shell| {
                let bar_open = self.bar.is_some();
                // Reduced motion keeps the fade and drops the travel.
                let rise = if cx.theme().reduced_motion() {
                    0.
                } else {
                    tokens::MOTION_ENTER_SHIFT * (1. - bar_shown)
                };
                // The bar opens over the page, where the new tab page has its
                // field: on that page it takes the field's place.
                let top = TopBar::height(frame.top);
                let page_height = window.viewport_size().height - px(top + GUTTER);
                let from_top = px(top) + page_height * new_tab_page::FIELD_FROM_TOP;
                // The bar is in the middle of the page, whatever is beside it.
                // A mini window has no sidebar, whatever the layout.
                let mini = self.mini.is_on();
                let beside = |side: Side| match docked {
                    Some(at) if at == side && !mini => {
                        px(Sidebar::width(self.sidebar_folded, sidebar_width) + tokens::SPACE_4)
                    }
                    _ => px(GUTTER + tokens::SPACE_4),
                };
                let over_page = div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .pt(from_top + px(rise))
                    .pl(beside(Side::Left))
                    .pr(beside(Side::Right))
                    .child(div().opacity(bar_shown).child(self.command_bar.clone()));
                let scrim = div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .bg(motion::faded(colors.scrim, bar_shown))
                    .when(bar_open, |scrim| scrim.occlude());
                shell.child(scrim.child(over_page))
            })
            // The tabs Ctrl+Tab goes through, while it is held.
            .children(tab_switcher)
            // The pointer, outside the window too, while it carries a tab
            // taken here.
            .children(self.carry_listeners(window, cx))
            // Last, to tell once the frame is painted.
            .child(self.frames.marker(began, lists_tabs))
    }
}

/// The time it is where the user is.
fn clock() -> Clock {
    Clock {
        now: now(),
        utc_offset: system::utc_offset(),
    }
}

/// The time, as the history counts it.
fn now() -> u64 {
    system::now()
}
