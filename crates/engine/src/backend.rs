//! The CEF side: process setup, the queue of what was asked, the pages and
//! the handlers through which CEF reports what happens in them.
//!
//! CEF runs on the main thread with an external message pump, so the
//! application decides when it works. CEF calls the handlers back from inside
//! the calls made here, which is why the state below is never borrowed across
//! a call into CEF or Win32.

use crate::{
    Answer, ColorScheme, Config, Credentials, Dialog, DialogAnswer, DialogRequestId, Document,
    DownloadEnd, DownloadEvent, DownloadId, Edit, Editable, Event, FetchError, FetchId, FormFill,
    Hider, Hiding, HostWindow, KeyPress, Leaving, LoadFailure, LoginFrame, MediaControl,
    MoreHiding, Overlay, PageEvent, PageId, PageLook, Permission, PermissionAnswer,
    PermissionRequestId, Pointed, PopupEvent, Rect, RequestFilter, ResourceKind, ResourceRequest,
    Scripter, SignInRequestId, SiteRules, Sound, StartError, Stoppage, Storage, Styler, Zoom,
    app_link::is_app_link,
    autofill_forms, background, chrome_ui, clearing, dev_tools, extension_popup, extensions,
    hiding, keys, languages,
    layout::{Arrangement, Placement},
    links, local_files, login_forms,
    menu_keys::MenuKeys,
    notifications, platform, playing, privacy,
    renderer::RendererSide,
    site_rules,
    sound::{self, Listening},
    storages,
};
use cef::{args::Args, *};
use futures::channel::mpsc::UnboundedSender;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    fs::File,
    io::{BufWriter, Seek, Write},
    os::raw::c_int,
    path::PathBuf,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};

/// The name of the file the engine logs to, in its profile folder. It
/// starts afresh at each start.
pub const LOG: &str = "engine.log";

/// The folder of the profile in which Chromium keeps what sites store.
pub(crate) const STORAGE: &str = "default";
/// The switch the browser is started with to open an installed app, as
/// Chromium writes it without its dashes: see `on_already_running_app_relaunch`.
const APP_SWITCH: &str = "app";

/// One request of the application, waiting for the next pump.
#[derive(Debug)]
pub enum Op {
    ReserveKeys(Vec<KeyPress>),
    TakeUnusedKeys(Vec<KeyPress>),
    SetLook(PageLook),
    /// Give the documents shown the styles the user adds now.
    Restyle,
    Open {
        page: PageId,
        host: HostWindow,
        url: String,
        storage: Storage,
        /// It is never shown and never takes the keyboard.
        unseen: bool,
    },
    Close(PageId),
    /// An extension's popup to open over the pages of a window.
    OpenPopup {
        host: HostWindow,
        url: String,
        storage: Storage,
    },
    ClosePopup(HostWindow),
    /// The extensions the user added are to be told.
    ListExtensions,
    /// What the buttons of these extensions show on a page, or for every
    /// tab, is to be told for a window.
    ReadExtensionActions {
        host: HostWindow,
        page: Option<PageId>,
        ids: Vec<String>,
        scale: f32,
    },
    /// Move a page, made already, to another window of the application.
    Move(PageId, HostWindow),
    /// CEF is done making a page: see `on_after_created`.
    Made(PageId),
    /// The pages to make the visible ones of a window, at their places
    /// from the left.
    Show(HostWindow, Vec<Option<PageId>>),
    HideAll(HostWindow),
    /// The page to show above the visible one of its window.
    ShowAbove(PageId),
    /// No page is shown above the visible one of this window.
    HideAbove(HostWindow),
    SetOverlays(HostWindow, Vec<Overlay>),
    SetInert(HostWindow, bool),
    FocusPage(PageId),
    FocusHost(HostWindow),
    Navigate(PageId, String),
    ImageOfPage {
        id: FetchId,
        page: PageId,
        url: String,
    },
    GoBack(PageId),
    GoForward(PageId),
    Stop(PageId),
    LeaveFullScreen(PageId),
    Reload {
        page: PageId,
        fresh: bool,
    },
    TrustAnyway {
        page: PageId,
        url: String,
    },
    GoWithoutHttps {
        page: PageId,
        url: String,
    },
    Zoom(PageId, Zoom),
    AnswerPermission(PermissionRequestId, PermissionAnswer),
    ForgetPermissions(Vec<String>),
    SetSiteRules(Vec<String>, SiteRules),
    ClickNotification(PageId, crate::NotificationId),
    BlockAutoplayOn(Vec<String>),
    AnswerSignIn(SignInRequestId, Option<Credentials>),
    AnswerDialog(DialogRequestId, DialogAnswer),
    CloseIfAgreed(PageId),
    CloseQuietly(PageId),
    /// Look for what plays in a page.
    Listen(PageId),
    KeepPrivateStorage(bool),
    /// Delete the separate storage named so.
    ForgetStorage(u64),
    /// Clear what sites stored, as asked.
    Clear(crate::ClearingId, crate::Clearing),
    Find {
        page: PageId,
        text: String,
        forward: bool,
    },
    StopFinding(PageId),
    OpenDevTools(PageId, Option<(i32, i32)>),
    Edit(PageId, Edit),
    CorrectSpelling(PageId, String),
    LearnWord(PageId, String),
    Print(PageId),
    Download(PageId, String),
    FillLogin(PageId, LoginFrame, Credentials),
    ReadPasskeys(PageId, LoginFrame),
    /// The passkey named, or one kept elsewhere with none.
    UsePasskey(PageId, LoginFrame, Option<String>),
    FillCode(PageId, LoginFrame, String),
    /// The password alone: credentials, which are not written in a log.
    FillStrongPassword(PageId, LoginFrame, Credentials),
    FillForm(PageId, LoginFrame, Vec<FormFill>),
    /// A call of the developer tools protocol the application makes.
    CallDevTools {
        page: PageId,
        call: crate::DevToolsCall,
        method: String,
        params: dev_tools::Params,
    },
    /// Mute a page, or let it be heard.
    Mute(PageId, bool),
    ControlMedia(PageId, MediaControl),
    /// Show a page's video in picture in picture, or bring it back.
    PictureInPicture(PageId, bool),
    Fetch {
        id: FetchId,
        url: String,
        /// The file the content goes to and the most of it taken, when it
        /// is not held in memory.
        into: Option<(PathBuf, u64)>,
        /// The user agent the request names, in place of the engine's.
        user_agent: Option<String>,
    },
    Request {
        id: FetchId,
        request: crate::Request,
    },
    Stream {
        id: FetchId,
        request: crate::Request,
    },
    CancelFetch(FetchId),
    SaveDownload(DownloadId, PathBuf),
    CancelDownload(DownloadId),
    PauseDownload(DownloadId),
    ResumeDownload(DownloadId),
    /// Fetch the rest of a download of an earlier run into its file.
    ContinueDownload {
        id: FetchId,
        url: String,
        file: PathBuf,
        from: u64,
    },
    BlockThirdPartyCookies(bool),
    LookUpNames(crate::NameLookup),
    CheckSpellingIn(Vec<String>),
}

/// A download between the moment a page asks for it and its end.
#[derive(Default)]
struct Download {
    /// What says where the file goes, until it was said.
    place: Option<BeforeDownloadCallback>,
    /// What stops, pauses and resumes the download: Chromium gives it
    /// with each of its reports.
    stop: Option<DownloadItemCallback>,
    /// It is to stop as soon as there is something to stop it with.
    cancelled: bool,
    /// What the application was last told of it, that it waits or broke:
    /// told once each time it comes to that.
    halted: Option<Halt>,
}

/// Why a download that has not ended receives nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Halt {
    Paused,
    Interrupted,
}

/// Something being fetched for the application.
#[derive(Default)]
struct Fetch {
    /// Keeps the request going.
    request: Option<Urlrequest>,
    body: Vec<u8>,
    /// More arrived than is fetched this way; the request was cancelled.
    too_large: bool,
    /// Where the content goes when it is not held in `body`.
    sink: Option<Sink>,
    /// The most bytes taken of a request's answer, which is told whatever
    /// its status: see [`request`].
    answering: Option<usize>,
    /// The answer is told in pieces as they arrive, and not kept.
    streamed: bool,
    /// How many bytes of a streamed answer arrived.
    received: usize,
}

/// The file what is fetched is written to as it arrives.
struct Sink {
    path: PathBuf,
    /// `None` once writing failed.
    file: Option<BufWriter<File>>,
    /// The most bytes taken.
    limit: u64,
    written: u64,
    /// When the application was last told how far it is.
    told: Instant,
    /// The file goes on from what it holds, this many bytes, if the server
    /// sends what comes after them: decided as the first bytes come.
    /// Such a file is never removed.
    continues: Option<Continuing>,
}

/// Where a file that goes on from an earlier run stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Continuing {
    /// Nothing arrived yet: whether the server sends the rest or the whole
    /// is not known.
    From(u64),
    /// Writing goes on.
    Decided,
}

/// How often the application is told how far a file is, at most.
const SAVING_TOLD_EVERY: Duration = Duration::from_millis(200);

impl Sink {
    fn open(path: PathBuf, limit: u64) -> Self {
        let file = File::create(&path).map(BufWriter::new);
        if let Err(error) = &file {
            log::warn!("{} could not be made: {error}", path.display());
        }
        Self {
            path,
            file: file.ok(),
            limit,
            written: 0,
            told: Instant::now(),
            continues: None,
        }
    }

    /// A file that holds the first `from` bytes of what is fetched, to go
    /// on from. Nothing in it changes before the first bytes come.
    fn continuing(path: PathBuf, from: u64) -> Self {
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .map(BufWriter::new);
        if let Err(error) = &file {
            log::warn!("{} could not be opened: {error}", path.display());
        }
        Self {
            path,
            file: file.ok(),
            limit: u64::MAX,
            written: from,
            told: Instant::now(),
            continues: Some(Continuing::From(from)),
        }
    }

    /// Before the first bytes of a file that goes on: what the server
    /// answered says whether they follow what the file holds, or are the
    /// start of the whole. `false` when the file cannot take them.
    fn begin(&mut self, status: c_int, range: Option<&str>) -> bool {
        let Some(Continuing::From(from)) = self.continues else {
            return true;
        };
        self.continues = Some(Continuing::Decided);
        let at = match (status, range) {
            (206, Some(range)) if range_starts_at(range) == Some(from) => from,
            (200, _) => 0,
            _ => {
                log::warn!("a download does not go on: {status} {range:?}");
                self.file = None;
                return false;
            }
        };
        log::debug!("{} goes on from {at}", self.path.display());
        let placed = self.file.as_mut().map(|file| {
            file.get_mut().set_len(at)?;
            file.seek(std::io::SeekFrom::Start(at))
        });
        if !matches!(placed, Some(Ok(_))) {
            self.file = None;
            return false;
        }
        self.written = at;
        true
    }

    /// Writes what arrived. `false` when no more is to come: the file
    /// could not be written, or the content went past the limit.
    fn take(&mut self, bytes: &[u8]) -> bool {
        self.written += bytes.len() as u64;
        if self.written > self.limit {
            return false;
        }
        let Some(file) = &mut self.file else {
            return false;
        };
        if let Err(error) = file.write_all(bytes) {
            log::warn!("{} could not be written: {error}", self.path.display());
            self.file = None;
            return false;
        }
        true
    }

    /// The bytes written, when it is time to tell of them again.
    fn progress(&mut self) -> Option<u64> {
        (self.told.elapsed() >= SAVING_TOLD_EVERY).then(|| {
            self.told = Instant::now();
            self.written
        })
    }

    /// Ends the file: whole when the transfer `finished` with a `status`
    /// that gives the content, and removed otherwise.
    fn end(mut self, finished: bool, status: c_int) -> Result<u64, FetchError> {
        let flushed = self.file.take().map(|mut file| file.flush());
        let result = if self.written > self.limit {
            Err(FetchError::TooLarge)
        } else if !matches!(flushed, Some(Ok(()))) {
            Err(FetchError::Unwritten)
        } else if !finished {
            Err(FetchError::Network)
        } else if !(200..300).contains(&status) {
            Err(FetchError::Status(u16::try_from(status).unwrap_or(0)))
        } else {
            Ok(self.written)
        };
        // A file that goes on keeps what it holds, to go on from later.
        if result.is_err() && self.continues.is_none() {
            let _ = std::fs::remove_file(&self.path);
        }
        result
    }
}

/// Where the part a server sends begins, as its `Content-Range` says:
/// `bytes 500-999/1000` begins at 500.
fn range_starts_at(range: &str) -> Option<u64> {
    let rest = range.trim().strip_prefix("bytes")?.trim_start();
    rest.split('-').next()?.trim().parse().ok()
}

/// Whether a download that broke for `reason` can go on, from what arrived
/// or from the start, as Chromium resumes them; `false` for what going on
/// cannot mend: the server refused the file, or the system did.
fn can_go_on(reason: DownloadInterruptReason) -> bool {
    use DownloadInterruptReason as Reason;
    ![
        Reason::FILE_NAME_TOO_LONG,
        Reason::FILE_TOO_LARGE,
        Reason::FILE_VIRUS_INFECTED,
        Reason::FILE_BLOCKED,
        Reason::FILE_SECURITY_CHECK_FAILED,
        Reason::FILE_SAME_AS_SOURCE,
        Reason::NETWORK_INVALID_REQUEST,
        Reason::SERVER_BAD_CONTENT,
        Reason::SERVER_UNAUTHORIZED,
        Reason::SERVER_FORBIDDEN,
        Reason::SERVER_CROSS_ORIGIN_REDIRECT,
        Reason::USER_CANCELED,
    ]
    .contains(&reason)
}

/// The most that is fetched for the application in one request.
const FETCH_LIMIT: usize = 32 * 1024 * 1024;

struct Page {
    /// The window of the application the page is in.
    host: HostWindow,
    /// `None` until CEF has created the browser, which it does a little after
    /// being asked.
    browser: Option<Browser>,
    /// Where the page's window was last put.
    placed: Option<Placement>,
    /// An address asked for before the browser existed.
    pending_url: Option<String>,
    /// Where the application last sent the page: what it is loaded with
    /// again when it stopped working with no document to reload.
    sent_to: String,
    /// A document has taken its place in the page: Chromium has one to
    /// load again.
    has_document: bool,
    /// The page stopped working, and no document has taken its place since.
    stopped: bool,
    /// What the page could not load, and no document has taken its place
    /// since.
    failed: Option<Failed>,
    /// Where the page last said its icon is. A page may name the same icon
    /// many times over; it is fetched once.
    icon_url: Option<String>,
    /// The background last reported for the page. `None` until one was.
    background: Option<Option<[u8; 3]>>,
    /// Keeps the page's answers coming to what the engine asks it.
    answers: Option<Registration>,
    /// The site the page was on and its zoom level, when last looked at.
    zoom: Option<(String, f64)>,
    /// How the page's document is asked for the classes and ids it has,
    /// when the application wants them.
    naming: Option<Naming>,
    /// The application asked for the page to be closed if the user agrees,
    /// and they have not said that they would rather stay.
    closing: bool,
    /// It asked for that without the user, who is not to be asked: a page
    /// that would ask them stays open.
    quietly: bool,
    /// The look for what plays in the page, while it has not answered.
    listening: Option<Listening>,
    /// Where the page keeps what sites store.
    storage: Storage,
    /// A page of the application's own that is never shown: it never
    /// takes the keyboard, which Chromium gives a page as it loads.
    unseen: bool,
    /// What the page's keys said about asking for its menu.
    menu_keys: MenuKeys,
    /// The application muted the page.
    muted: bool,
}

/// A load of a page that failed, for as long as Chromium's own document about
/// the failure is what the page holds.
struct Failed {
    /// The address that could not be loaded.
    url: String,
    failure: LoadFailure,
    /// The page loads again since, and nothing has come of it yet.
    loading_again: bool,
}

impl Failed {
    fn new(url: String, failure: LoadFailure) -> Self {
        Self {
            url,
            failure,
            loading_again: false,
        }
    }

    /// The page says that it loads, or that it loads no more. Tells whether
    /// the failure stands and is to be told again: the page was loading
    /// again and is done with nothing, neither a document nor another
    /// failure, so it is as it was.
    fn stands_after(&mut self, loading: bool) -> bool {
        let was_loading = std::mem::replace(&mut self.loading_again, loading);
        was_loading && !loading
    }
}

/// How the addresses of Chromium's own documents about failed loads start.
const ERROR_DOCUMENT: &str = "chrome-error:";

/// Whether an address Chromium names for a page is the page's to tell. The
/// address of its own document about a failed load is not, nor is the
/// address that failed, named again for that document. Named while the page
/// loads again, an address is that of what it loads.
fn is_told(url: &str, failed: Option<&Failed>) -> bool {
    !url.starts_with(ERROR_DOCUMENT)
        && failed.is_none_or(|failed| failed.loading_again || failed.url != url)
}

/// What the address of a page's source starts with: the address of the page
/// comes after it.
const SOURCE: &str = "view-source:";

/// The address to tell for a page whose document came from `url`.
///
/// Chromium names where a document came from, which for the source of a
/// page is the page's own address: told as it is, the source would pass for
/// a visit to the page. How Chromium would show the address says that it is
/// the source, and that is what is told then. `entry` is what Chromium
/// keeps of what the page shows: the address it is at, and that address as
/// shown. It is heeded only when it is at `url`: the page may be on its way
/// elsewhere already.
fn told_as(url: String, entry: Option<(String, String)>) -> String {
    match entry {
        Some((at, shown))
            if at == url
                && shown
                    .get(..SOURCE.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(SOURCE)) =>
        {
            shown
        }
        _ => url,
    }
}

/// What Chromium keeps of what a page shows: the address it is at, and that
/// address as it would show it.
fn shown_entry(browser: &Browser) -> Option<(String, String)> {
    let entry = browser.host()?.visible_navigation_entry()?;
    let text = |text: CefStringUserfree| CefString::from(&text).to_string();
    (entry.is_valid() != 0).then(|| (text(entry.url()), text(entry.display_url())))
}

/// How a page's own document is asked for the classes and ids it has, until
/// another document takes its place.
struct Naming {
    /// What the application makes of the names.
    more: MoreHiding,
    /// The request the document has yet to answer.
    awaited: c_int,
    /// The document's watcher, by the name the developer tools protocol
    /// gives it. `None` until the document gave one.
    watcher: Option<String>,
    /// How much the document told so far, as `hiding::Told` weighs it.
    told: usize,
}

#[derive(Default)]
struct State {
    /// CEF's context is initialized: browsers can be created.
    ready: bool,
    /// The engine was shut down: nothing more is asked of CEF.
    stopped: bool,
    queue: VecDeque<Op>,
    pages: HashMap<PageId, Page>,
    /// The sites whose certificate the user chose to go on with, though it
    /// is not trusted, until the browser quits: see [`trusted_site`].
    trusted_anyway: HashSet<String>,
    fetches: HashMap<FetchId, Fetch>,
    downloads: HashMap<DownloadId, Download>,
    /// How pages look where they have not decided for themselves.
    look: PageLook,
    /// The folder of the profile where Chromium keeps what sites store, once
    /// the engine started.
    storage: Option<PathBuf>,
    /// What the application asked of the pages of each of its windows.
    arrangements: HashMap<HostWindow, Arrangement>,
    reserved_keys: HashSet<KeyPress>,
    /// The keys the application takes when a page left them unused.
    unused_keys: HashSet<KeyPress>,
    /// The page the application gave the keyboard to.
    keyboard: Option<PageId>,
    /// The page that had the keyboard last, whoever gave it.
    focused_last: Option<PageId>,
    /// What pages asked permission for and the application has not answered.
    permissions: HashMap<PermissionRequestId, PendingPermission>,
    /// The id of the last request for permission.
    last_permission: u64,
    /// Who asked the user to sign in and the application has not answered.
    sign_ins: HashMap<SignInRequestId, PendingSignIn>,
    /// The id of the last request to sign in.
    last_sign_in: u64,
    /// The dialogs pages put to the user and the application has not
    /// answered.
    dialogs: HashMap<DialogRequestId, PendingDialog>,
    /// The id of the last dialog.
    last_dialog: u64,
    /// The number of the last request made of a page about hiding.
    last_hiding_request: c_int,
    /// The number of the last request made of a page about its sound.
    last_sound_request: c_int,
    /// What private pages store is kept though none is open.
    private_storage_kept: bool,
    /// The browsers CEF has created and not yet destroyed.
    live_browsers: usize,
    /// The separate storage of each of those browsers in one, by the
    /// browser's identifier: a storage is not let go while a browser of it
    /// is still closing.
    separate_browsers: HashMap<c_int, u64>,
    /// Where the private pages keep what sites store, while there is one.
    /// See `private_context`.
    private_context: Option<RequestContext>,
    /// The sites where nothing plays by itself: each page is given them as
    /// it is made. See `site_rules`.
    autoplay_blocked: Vec<String>,
    /// What the user chose for JavaScript and pop-ups, by origin, where it
    /// is not the default: given to each request context as it is made.
    site_rules: HashMap<String, SiteRules>,
    /// The windows of browsers that are done closing, to destroy at the next
    /// pump. See `do_close`.
    doomed_windows: Vec<isize>,
    pumping: bool,
    pump_again: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Reads or changes the state. `f` must not call into CEF or Win32.
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with_borrow_mut(f)
}

/// What decides which requests pages may make. Global because CEF asks on
/// its network thread.
static FILTER: OnceLock<RequestFilter> = OnceLock::new();

/// What says what documents are not to display.
static HIDER: OnceLock<Hider> = OnceLock::new();
static STYLER: OnceLock<Styler> = OnceLock::new();
static SCRIPTER: OnceLock<Scripter> = OnceLock::new();

/// Where events go. Global because CEF asks for pump work from any thread.
static EVENTS: OnceLock<UnboundedSender<Event>> = OnceLock::new();

fn send(event: Event) {
    if let Some(events) = EVENTS.get() {
        // The receiver is gone only while the application shuts down.
        let _ = events.unbounded_send(event);
    }
}

/// What the button of an extension shows may have changed.
pub(crate) fn send_extension_action_changed(extension_id: String) {
    send(Event::ExtensionActionChanged(extension_id));
}

pub(crate) fn send_page(page: PageId, event: PageEvent) {
    send(Event::Page(page, event));
}

/// An address to open in a tab of the application's, which Chrome would
/// have opened in a window of its own.
pub(crate) fn open_in_tab(url: String, private: bool) {
    send(Event::Shown { url, private });
}

pub(crate) fn send_popup(host: HostWindow, event: PopupEvent) {
    send(Event::Popup(host, event));
}

/// A browser other than a page's was made: the engine waits for it to
/// close before it stops.
pub(crate) fn browser_born() {
    state(|state| state.live_browsers += 1);
}

/// A browser counted by [`browser_born`] closed.
pub(crate) fn browser_gone() {
    state(|state| state.live_browsers = state.live_browsers.saturating_sub(1));
}

/// The window of a browser that finished closing, to be destroyed from the
/// pump.
pub(crate) fn doom_window(window: isize) {
    state(|state| state.doomed_windows.push(window));
    wake_now();
}

fn wake_now() {
    send(Event::Wake {
        delay: Duration::ZERO,
    });
}

/// Has the engine pumped again soon: from any thread.
pub(crate) fn wake() {
    wake_now();
}

/// Tells the application `event`.
pub(crate) fn tell(event: Event) {
    send(event);
}

/// What Chromium's sandbox launcher gave the process, if it was started by
/// one: see [`crate::use_sandbox`].
static SANDBOX_INFO: std::sync::atomic::AtomicPtr<std::ffi::c_void> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[cfg(windows)]
pub fn use_sandbox(info: *mut std::ffi::c_void) {
    SANDBOX_INFO.store(info, std::sync::atomic::Ordering::Relaxed);
}

/// What the sandbox needs from the process, for Chromium: none where the
/// process was not started by the sandbox's launcher.
fn sandbox_info() -> *mut u8 {
    SANDBOX_INFO
        .load(std::sync::atomic::Ordering::Relaxed)
        .cast()
}

pub fn run_subprocess() -> Option<i32> {
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    // The renderers run the pages, and hear their login forms: see
    // `RendererSide`.
    let mut app = EngineApp::new();
    let code = execute_process(Some(args.as_main_args()), Some(&mut app), sandbox_info());
    (code >= 0).then_some(code)
}

pub fn start(config: &Config, events: UnboundedSender<Event>) -> Result<(), StartError> {
    EVENTS.set(events).map_err(|_| StartError::Failed)?;
    if let Some(filter) = &config.request_filter {
        // Set once: the engine starts once in the life of a process.
        let _ = FILTER.set(filter.clone());
    }
    if let Some(hider) = &config.hider {
        let _ = HIDER.set(hider.clone());
    }
    if let Some(styler) = &config.styler {
        let _ = STYLER.set(styler.clone());
    }
    if let Some(scripter) = &config.scripter {
        let _ = SCRIPTER.set(scripter.clone());
    }
    SYSTEM_SECRETS.store(config.system_secrets, std::sync::atomic::Ordering::Relaxed);
    privacy::configure(config);
    languages::configure(&config.languages.told, &config.languages.spelled);
    storages::configure(&config.profile_dir);
    // Says which version of CEF's interface the engine was written
    // against. A helper process says so as it starts; so does the program
    // itself where it is one of them, but not where they are a program of
    // their own, and saying it again costs nothing.
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    #[cfg(target_os = "macos")]
    platform::prepare_application();
    chrome_ui::forget_sessions(&config.profile_dir);
    let args = Args::new();
    let mut app = EngineApp::new();
    let path = |path: &std::path::Path| CefString::from(path.to_string_lossy().as_ref());
    // What a page is drawn on before its document, and under a document that
    // names no background. A page in Chrome's style takes it from here and
    // not from its own settings (see `open`).
    let background = opaque(DOCUMENT_BACKGROUND);
    let settings = Settings {
        // The helper processes run in Chromium's sandbox. On Windows only
        // where the process was started by the sandbox's launcher, as the
        // application ships: run otherwise, as in development, they are
        // not sandboxed. On macOS always: each helper starts it itself.
        no_sandbox: c_int::from(!cfg!(target_os = "macos") && sandbox_info().is_null()),
        external_message_pump: 1,
        root_cache_path: path(&config.profile_dir),
        // Without a cache path of its own, CEF keeps cookies and site data in
        // memory only and forgets them when the application closes.
        cache_path: path(&config.profile_dir.join(STORAGE)),
        // Tabs are restored between runs, so the sessions of their sites are
        // too. Each separate storage is made the same.
        persist_session_cookies: storages::PERSIST_SESSION_COOKIES,
        log_file: path(&config.profile_dir.join(LOG)),
        accept_language_list: CefString::from(languages::told_now()),
        background_color: background,
        ..Default::default()
    };
    let started = initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        sandbox_info(),
    );
    if started != 1 {
        let handed_over = get_exit_code()
            == sys::cef_resultcode_t::CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED as i32;
        return Err(if handed_over {
            StartError::AlreadyRunning
        } else {
            StartError::Failed
        });
    }
    state(|state| {
        state.look = config.look;
        state.storage = Some(config.profile_dir.join(STORAGE));
    });
    Ok(())
}

/// What a document is drawn on when it names no background of its own.
const DOCUMENT_BACKGROUND: [u8; 3] = [255, 255, 255];

/// A colour as CEF writes it, fully opaque.
pub(crate) fn opaque([red, green, blue]: [u8; 3]) -> u32 {
    let [red, green, blue] = [red, green, blue].map(u32::from);
    0xFF00_0000 | red << 16 | green << 8 | blue
}

/// Closes every page and shuts CEF down, once `clearing`, if any, is
/// done, or has taken as long as it may. Tells whether it was done.
pub fn stop(clearing: Option<crate::Clearing>) -> bool {
    let browsers: Option<Vec<Browser>> = state(|state| {
        if std::mem::replace(&mut state.stopped, true) {
            return None;
        }
        state.queue.clear();
        Some(
            state
                .pages
                .drain()
                .filter_map(|(_, page)| page.browser)
                .collect(),
        )
    });
    let Some(browsers) = browsers else {
        return clearing.is_none();
    };
    extension_popup::close_all();
    chrome_ui::close_windows();
    refuse_permissions(|_| true);
    cancel_sign_ins(|_| true);
    end_dialogs(|_| true);
    for browser in &browsers {
        if let Some(host) = browser.host() {
            // Its developer tools are a browser too, in a window of their
            // own: left open, they keep the process alive.
            host.close_dev_tools();
            host.close_browser(1);
        }
    }
    // What is to be cleared as the browser quits is, before it goes.
    let clearing = clearing.map(|clearing| clearing::start(None, clearing));
    let started = Instant::now();
    let clearing_until = started + CLEARING_AT_QUIT_WAIT;
    // The browsers have as long to close once it is done.
    let closing_until = match clearing {
        Some(_) => clearing_until + CLOSING_WAIT,
        None => Instant::now() + CLOSING_WAIT,
    };
    // CEF must see its browsers closed before it shuts down.
    let mut ask_again = Instant::now() + CLOSING_ASKED_AGAIN;
    let cleared = loop {
        destroy_doomed_windows();
        do_message_loop_work();
        clearing::pump();
        let now = Instant::now();
        // A page that was being asked whether the user would rather stay,
        // and hangs, makes nothing of being closed meanwhile. Chromium gives
        // up on its answer after a while, but only looks when asked again.
        if now >= ask_again {
            ask_again = now + CLOSING_ASKED_AGAIN;
            for browser in browsers.iter().filter(|browser| browser.is_valid() != 0) {
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
            }
        }
        let under_way = clearing.is_some_and(clearing::is_under_way);
        if under_way && now < clearing_until {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        if state(|state| state.live_browsers == 0) || now >= closing_until {
            break !under_way;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if !cleared {
        log::warn!(
            "what was to be cleared at quit was not all cleared in {:?}",
            started.elapsed()
        );
    } else if clearing.is_some() {
        log::debug!("cleared at quit in {:?}", started.elapsed());
    }
    drop(browsers);
    let left = state(|state| state.live_browsers);
    if left > 0 {
        // Chromium takes its profile down with it, and crashes on a browser
        // that still uses it. The process is about to end: the system takes
        // back what is left.
        log::warn!("{left} browser(s) did not close in time: the engine is left as it is");
        return cleared;
    }
    shutdown();
    if let Some(storage) = state(|state| state.storage.take())
        && let Some(storages) = storage.parent()
    {
        chrome_ui::forget_sessions(storages);
    }
    cleared
}

/// How long the browsers are waited for to close as the engine stops: well
/// past the second and more that Chromium gives a page that no longer
/// answers. The application's windows are to be gone by then.
const CLOSING_WAIT: Duration = Duration::from_secs(6);

/// How often the browsers still open are asked again to close as the engine
/// stops: past the half second Chromium waits for a page's answer.
const CLOSING_ASKED_AGAIN: Duration = Duration::from_millis(600);

/// How long what is cleared as the browser quits is waited for.
const CLEARING_AT_QUIT_WAIT: Duration = Duration::from_secs(15);

/// Puts the visible page at `place` of the page area of `host` in `area`,
/// now. Moving a window needs nothing from CEF's own loop, so this does not
/// wait for the pump.
pub fn set_area(host: HostWindow, place: usize, area: Option<Rect>) {
    let stopped = state(|state| {
        if !state.stopped {
            state
                .arrangements
                .entry(host)
                .or_default()
                .set_area(place, area);
        }
        state.stopped
    });
    if !stopped {
        lay_out();
    }
}

/// Rounds the corners of the visible pages of `host` by `corners`, now.
pub fn set_corners(host: HostWindow, corners: crate::Corners) {
    let stopped = state(|state| {
        if !state.stopped {
            state.arrangements.entry(host).or_default().corners = corners;
        }
        state.stopped
    });
    if !stopped {
        lay_out();
    }
}

/// Puts the page shown above the visible one of `host` in `area`, now, as
/// `set_area` does the visible one. With `None` it has no place, and is not
/// seen.
pub fn set_area_above(host: HostWindow, area: Option<(Rect, crate::Corners)>) {
    let stopped = state(|state| {
        if !state.stopped {
            state.arrangements.entry(host).or_default().above_area = area;
        }
        state.stopped
    });
    if !stopped {
        lay_out();
    }
}

pub fn ask(op: Op) {
    let asked = state(|state| {
        if !state.stopped {
            state.queue.push_back(op);
        }
        !state.stopped
    });
    if asked {
        wake_now();
    }
}

pub fn pump() {
    let entered = state(|state| {
        if state.stopped {
            return false;
        }
        if state.pumping {
            // CEF dispatched a message that led back here. The work is done
            // once the pump under way returns.
            state.pump_again = true;
            return false;
        }
        state.pumping = true;
        true
    });
    if !entered {
        return;
    }
    while let Some(op) = state(|state| state.ready.then(|| state.queue.pop_front()).flatten()) {
        carry_out(op);
    }
    destroy_doomed_windows();
    do_message_loop_work();
    clearing::pump();
    // Outside CEF's callbacks, which letting go of a storage must be.
    storages::retire_due();
    report_zoom();
    let again = state(|state| {
        state.pumping = false;
        std::mem::take(&mut state.pump_again)
    });
    if again {
        wake_now();
    }
}

/// Tells the application when the zoom of the page in view of one of its
/// windows changed.
///
/// CEF does not say when it does, and the application is not alone in
/// changing it: the mouse wheel does too, in the page. So it is looked at
/// after each round of work.
fn report_zoom() {
    // Each page in view may be zoomed with the wheel, the one above as the
    // ones beside each other.
    let in_view: Vec<PageId> = state(|state| {
        state
            .arrangements
            .values()
            .flat_map(|arrangement| {
                arrangement
                    .shown
                    .iter()
                    .flatten()
                    .chain(&arrangement.above)
                    .copied()
            })
            .collect()
    });
    for page in in_view {
        report_zoom_of(page);
    }
}

/// Tells the application when the zoom of `page`, which is in view, changed.
fn report_zoom_of(page: PageId) {
    let Some(now) = browser_of(page).and_then(|browser| zoom_of(&browser)) else {
        return;
    };
    let level = state(|state| {
        let page = state.pages.get_mut(&page)?;
        if page.zoom.as_ref() == Some(&now) {
            return None;
        }
        let level = now.1;
        let before = page.zoom.replace(now)?;
        // Each site has its own zoom: going to another site is not zooming.
        (Some(&before.0) == page.zoom.as_ref().map(|now| &now.0)).then_some(level)
    });
    if let Some(level) = level {
        // A level is a power of 1.2.
        send_page(page, PageEvent::Zoomed(1.2f64.powf(level) as f32));
    }
}

/// The site a page is on and its zoom level.
fn zoom_of(browser: &Browser) -> Option<(String, f64)> {
    let url = CefString::from(&browser.main_frame()?.url()).to_string();
    Some((site_of(&url).to_string(), browser.host()?.zoom_level()))
}

/// The part of an address that names its site: `https://example.org`.
fn site_of(url: &str) -> &str {
    match url.match_indices('/').nth(2) {
        Some((end, _)) => &url[..end],
        None => url,
    }
}

/// The site a certificate is trusted anyway for: the scheme, host and port
/// of `url`, without what it carries to sign in with, in lower case. Going
/// on at one port of a host says nothing of another.
pub fn trusted_site(url: &str) -> String {
    let site = site_of(url);
    let site = match (site.find("://"), site.rfind('@')) {
        (Some(scheme), Some(at)) if at > scheme => {
            format!("{}{}", &site[..scheme + 3], &site[at + 1..])
        }
        _ => site.to_string(),
    };
    site.to_ascii_lowercase()
}

/// Loads the addresses of the pages a clearing held back, now that it is
/// done (see [`clearing::holds_pages`]).
pub(crate) fn release_held_pages() {
    let held: Vec<(Browser, String)> = state(|state| {
        state
            .pages
            .values_mut()
            .filter_map(|page| {
                let browser = page.browser.clone()?;
                Some((browser, page.pending_url.take()?))
            })
            .collect()
    });
    for (browser, url) in held {
        load(&browser, &url);
    }
}

/// Has the window of `host`, a browser that is ready to close, destroyed
/// from the pump: see `do_close` of the pages.
pub(crate) fn doom_window_of(host: &BrowserHost) {
    let window = platform::window_of(host) as isize;
    if window != 0 {
        state(|state| state.doomed_windows.push(window));
        wake_now();
    }
}

/// Destroys the windows of the browsers that finished closing, which is what
/// lets CEF destroy the browsers themselves.
fn destroy_doomed_windows() {
    for window in state(|state| std::mem::take(&mut state.doomed_windows)) {
        platform::destroy(window as _);
    }
}

pub(crate) fn browser_of(page: PageId) -> Option<Browser> {
    state(|state| state.pages.get(&page)?.browser.clone())
}

fn carry_out(op: Op) {
    log::debug!("carrying out {op:?}");
    match op {
        Op::ReserveKeys(keys) => state(|state| state.reserved_keys = keys.into_iter().collect()),
        Op::TakeUnusedKeys(keys) => state(|state| state.unused_keys = keys.into_iter().collect()),
        Op::Open {
            page,
            host,
            url,
            storage,
            unseen,
        } => open(page, host, &url, storage, unseen),
        Op::Close(page) => {
            playing::forget(page, true);
            refuse_permissions(|pending| pending.page == page);
            cancel_sign_ins(|pending| pending.page == page);
            end_dialogs(|pending| pending.page == page);
            let (browser, was_shown) = state(|state| {
                let mut was_shown = false;
                for arrangement in state.arrangements.values_mut() {
                    was_shown |= arrangement.forget(page);
                }
                let browser = state.pages.remove(&page).and_then(|page| page.browser);
                (browser, was_shown)
            });
            // The pages left are placed without it: a peek that closes
            // gives the mouse back to the page it was over.
            if was_shown {
                lay_out();
            }
            leave_storages();
            if let Some(host) = browser.and_then(|browser| browser.host()) {
                // The tools of a page that is gone have nothing to show.
                host.close_dev_tools();
                host.close_browser(1);
            }
        }
        Op::Move(page, host) => {
            let browser = state(|state| {
                // No window of the application shows it any longer: the
                // one it goes to shows it once it says so.
                for arrangement in state.arrangements.values_mut() {
                    let _ = arrangement.forget(page);
                }
                let entry = state.pages.get_mut(&page)?;
                entry.host = host;
                entry.placed = None;
                entry.browser.clone()
            });
            if let Some(browser) = browser.and_then(|browser| browser.host()) {
                let window = platform::window_of(&browser);
                if !window.is_null() {
                    platform::adopt(window, host);
                }
            }
            lay_out();
        }
        Op::Made(page) => {
            let has_keyboard = state(|state| {
                if let Some(entry) = state.pages.get_mut(&page) {
                    entry.placed.take_if(|placed| *placed == Placement::Hidden);
                }
                state.keyboard == Some(page)
            });
            lay_out();
            if has_keyboard {
                carry_out(Op::FocusPage(page));
            }
        }
        Op::Show(host, shown) => {
            let coming = state(|state| {
                let arrangement = state.arrangements.entry(host).or_default();
                let coming: Vec<PageId> = shown
                    .iter()
                    .flatten()
                    .filter(|page| !arrangement.shows(**page))
                    .copied()
                    .collect();
                // A page that is gone shows nowhere.
                arrangement.shown = shown
                    .into_iter()
                    .map(|page| page.filter(|page| state.pages.contains_key(page)))
                    .collect();
                for page in &coming {
                    // Its zoom may have changed while it was out of sight,
                    // with another page of its site: that is not news.
                    if let Some(entry) = state.pages.get_mut(page) {
                        entry.zoom = None;
                    }
                }
                coming
            });
            lay_out();
            // They may have changed their colours while out of sight.
            for page in coming {
                if let Some(browser) = browser_of(page) {
                    ask_background(&browser);
                }
            }
        }
        Op::SetLook(look) => {
            let browsers: Vec<Browser> = state(|state| {
                state.look = look;
                state
                    .pages
                    .values()
                    .filter_map(|page| page.browser.clone())
                    .collect()
            });
            for browser in browsers {
                prefer_scheme(&browser, look.scheme);
            }
        }
        Op::Restyle => {
            let pages: Vec<(PageId, Browser)> = state(|state| {
                state
                    .pages
                    .iter()
                    .filter_map(|(page, entry)| Some((*page, entry.browser.clone()?)))
                    .collect()
            });
            for (page, browser) in pages {
                restyle_in(page, &browser);
            }
        }
        Op::HideAll(host) => {
            state(|state| state.arrangements.entry(host).or_default().shown.clear());
            lay_out();
        }
        Op::ShowAbove(page) => {
            state(|state| {
                let Some(entry) = state.pages.get_mut(&page) else {
                    return;
                };
                // As for a page made the visible one: its zoom is not news.
                entry.zoom = None;
                let host = entry.host;
                state.arrangements.entry(host).or_default().above = Some(page);
            });
            lay_out();
            if let Some(browser) = browser_of(page) {
                ask_background(&browser);
            }
        }
        Op::HideAbove(host) => {
            state(|state| state.arrangements.entry(host).or_default().above = None);
            lay_out();
        }
        Op::OpenPopup { host, url, storage } => extension_popup::open(host, &url, storage),
        Op::ClosePopup(host) => extension_popup::close(host),
        Op::ListExtensions => {
            // What their buttons show is told from now on.
            crate::extension_actions::follow();
            let listed = state(|state| state.storage.clone())
                .map(|storage| extensions::list(&storage))
                .unwrap_or_default();
            send(Event::Extensions(listed));
        }
        Op::ReadExtensionActions {
            host,
            page,
            ids,
            scale,
        } => {
            let browser = page
                .and_then(browser_of)
                .map(|browser| browser.identifier());
            send(crate::extension_actions::tell(host, browser, ids, scale));
        }
        Op::SetOverlays(host, overlays) => {
            state(|state| state.arrangements.entry(host).or_default().overlays = overlays);
            lay_out();
        }
        Op::SetInert(host, inert) => {
            state(|state| state.arrangements.entry(host).or_default().inert = inert);
            lay_out();
        }
        // The keyboard goes to a window behind another only once it comes
        // to the front: focusing it would bring it there. Asked from
        // several windows at once, as when they open together, the windows
        // would otherwise take turns at the front for as long as each, once
        // in front, gave the keyboard again. A window hands it on itself
        // when it comes to the front.
        Op::FocusPage(page) => {
            let host_window = state(|state| state.pages.get(&page).map(|entry| entry.host));
            if host_window.is_none_or(platform::in_front) {
                state(|state| state.keyboard = Some(page));
                if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                    host.set_focus(1);
                }
            }
        }
        Op::FocusHost(host) => {
            if platform::in_front(host) {
                state(|state| state.keyboard = None);
                platform::focus(host);
            }
        }
        Op::ImageOfPage { id, page, url } => {
            let host = state(|state| state.pages.get(&page)?.browser.clone())
                .and_then(|browser| browser.host());
            // CEF says nothing of an address it cannot read.
            match host.filter(|_| url::Url::parse(&url).is_ok()) {
                Some(host) => {
                    let mut read = ImageOfPageRead::new(id);
                    host.download_image(
                        Some(&CefString::from(url.as_str())),
                        0,
                        0,
                        0,
                        Some(&mut read),
                    );
                }
                None => send(Event::ImageOfPage(id, None)),
            }
        }
        Op::Navigate(page, url) => {
            let held = clearing::holds_pages();
            let browser = state(|state| {
                let page = state.pages.get_mut(&page)?;
                page.sent_to.clone_from(&url);
                if page.browser.is_none() || held {
                    page.pending_url = Some(url.clone());
                    return None;
                }
                page.browser.clone()
            });
            if let Some(browser) = browser {
                load(&browser, &url);
            }
        }
        Op::GoBack(page) => {
            if let Some(browser) = browser_of(page) {
                browser.go_back();
            }
        }
        Op::GoForward(page) => {
            if let Some(browser) = browser_of(page) {
                browser.go_forward();
            }
        }
        Op::Stop(page) => {
            if let Some(browser) = browser_of(page) {
                browser.stop_load();
            }
        }
        Op::LeaveFullScreen(page) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                leave_full_screen(&host);
            }
        }
        Op::TrustAnyway { page, url } => {
            let site = trusted_site(&url);
            log::info!("{site} is trusted anyway, until the browser quits");
            state(|state| state.trusted_anyway.insert(site));
            carry_out(Op::Reload { page, fresh: false });
        }
        Op::GoWithoutHttps { page, url } => {
            privacy::allow_http(&url);
            // The refused load left nothing for Chromium to load again: the
            // address is loaded anew.
            if let Some(browser) = browser_of(page) {
                load(&browser, &url);
            }
        }
        Op::Reload { page, fresh } => {
            let found = state(|state| {
                let page = state.pages.get(&page)?;
                // Chromium reloads the document a page last showed, and
                // does nothing for a page that never showed one. A page
                // that stopped working that early is sent where it was
                // going instead.
                let lost = page.stopped && !page.has_document;
                Some((page.browser.clone()?, lost.then(|| page.sent_to.clone())))
            });
            match found {
                Some((browser, Some(url))) => load(&browser, &url),
                Some((browser, None)) if fresh => browser.reload_ignore_cache(),
                Some((browser, None)) => browser.reload(),
                None => {}
            }
        }
        Op::Find {
            page,
            text,
            forward,
        } => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                // Chromium tells a new search from a step of the last one by
                // the text. What CEF calls a follow-up is what makes it mark
                // a place and bring it into view: without it, the places are
                // only counted.
                host.find(
                    Some(&CefString::from(text.as_str())),
                    c_int::from(forward),
                    0,
                    1,
                );
            }
        }
        Op::StopFinding(page) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                // Nothing stays selected where the last place found was.
                host.stop_finding(1);
            }
        }
        Op::Zoom(page, zoom) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                // Chromium's own steps: 90%, 100%, 110%, 125%, and so on.
                host.zoom(match zoom {
                    Zoom::In => ZoomCommand::IN,
                    Zoom::Out => ZoomCommand::OUT,
                    Zoom::Reset => ZoomCommand::RESET,
                });
            }
        }
        Op::AnswerPermission(request, answer) => {
            // Gone when the request was over before the answer came.
            if let Some(pending) = state(|state| state.permissions.remove(&request)) {
                pending.reply.give(answer);
            }
        }
        Op::ForgetPermissions(origins) => forget_permissions(&origins),
        Op::SetSiteRules(origins, rules) => set_site_rules(&origins, rules),
        Op::ClickNotification(page, notification) => click_notification(page, &notification),
        Op::BlockAutoplayOn(sites) => block_autoplay_on(sites),
        Op::AnswerSignIn(request, credentials) => {
            // Gone when the request was over before the answer came.
            if let Some(pending) = state(|state| state.sign_ins.remove(&request)) {
                pending.give(credentials);
            }
        }
        Op::AnswerDialog(request, answer) => {
            // Gone when the dialog was over before the answer came.
            let pending = state(|state| {
                let pending = state.dialogs.remove(&request)?;
                // Whatever the user answers to a page that was closing:
                // either it closes, or they stay and it is not closing.
                if let Some(page) = state.pages.get_mut(&pending.page) {
                    page.closing = false;
                }
                Some(pending)
            });
            if let Some(pending) = pending {
                pending.give(answer);
            }
        }
        Op::CloseIfAgreed(page) | Op::CloseQuietly(page) => {
            let quietly = matches!(op, Op::CloseQuietly(_));
            let browser = state(|state| {
                let entry = state.pages.get_mut(&page)?;
                entry.closing = true;
                // Asked by the user, it is theirs to answer, whoever asked
                // before.
                entry.quietly = quietly;
                Some(entry.browser.clone())
            });
            match browser.map(|browser| browser.and_then(|browser| browser.host())) {
                // The page has its say first, and closes from `do_close`.
                Some(Some(host)) => host.close_browser(0),
                // Its browser is not made yet: there is nothing in it to
                // lose. It is closed as soon as it is made.
                Some(None) => {
                    state(|state| state.pages.remove(&page));
                    platform::page_gone(page);
                    leave_storages();
                    send_page(page, PageEvent::Closed);
                }
                None => {}
            }
        }
        Op::Listen(page) => listen(page),
        Op::KeepPrivateStorage(kept) => {
            state(|state| state.private_storage_kept = kept);
            leave_storages();
        }
        Op::ForgetStorage(id) => {
            storages::forget(id);
            leave_storages();
        }
        Op::Clear(id, clearing) => {
            clearing::start(Some(id), clearing);
        }
        Op::BlockThirdPartyCookies(block) => privacy::block_third_party_cookies(block),
        Op::LookUpNames(lookup) => privacy::look_up_names(&lookup),
        Op::CheckSpellingIn(spelled) => languages::check_spelling_in(&spelled),
        Op::Fetch {
            id,
            url,
            into,
            user_agent,
        } => fetch(id, &url, into, user_agent.as_deref()),
        Op::Request { id, request } => send_request(id, request, false),
        Op::Stream { id, request } => send_request(id, request, true),
        Op::CancelFetch(id) => {
            let request = state(|state| state.fetches.get_mut(&id)?.request.clone());
            if let Some(request) = request {
                request.cancel();
            }
        }
        Op::SaveDownload(id, path) => {
            let place = state(|state| state.downloads.get_mut(&id)?.place.take());
            if let Some(place) = place {
                // Chromium takes a whole path written as the system writes
                // its own, and no other.
                let path = std::path::absolute(&path).unwrap_or(path);
                // Chromium does not make the directory. Where it cannot be
                // made the download fails, and is told as failed.
                if let Some(directory) = path.parent()
                    && let Err(error) = std::fs::create_dir_all(directory)
                {
                    log::warn!("{} could not be made: {error}", directory.display());
                }
                let path = CefString::from(path.to_string_lossy().as_ref());
                // Without Chromium's own dialog: the application chose.
                place.cont(Some(&path), 0);
            }
        }
        Op::CancelDownload(id) => {
            let stop = state(|state| {
                let download = state.downloads.get_mut(&id)?;
                download.cancelled = true;
                download.stop.clone()
            });
            if let Some(stop) = stop {
                stop.cancel();
            }
        }
        Op::PauseDownload(id) => {
            let control = state(|state| state.downloads.get(&id)?.stop.clone());
            if let Some(control) = control {
                control.pause();
            }
        }
        Op::ResumeDownload(id) => {
            let control = state(|state| state.downloads.get(&id)?.stop.clone());
            if let Some(control) = control {
                // Chromium goes on from what is in the file where the server
                // says the file did not change, and from the start where it
                // cannot tell.
                control.resume();
            }
        }
        Op::ContinueDownload {
            id,
            url,
            file,
            from,
        } => continue_download(id, &url, file, from),
        Op::OpenDevTools(page, at) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                let window = platform::tools_window();
                let at = at.map(|(x, y)| Point { x, y });
                host.show_dev_tools(
                    Some(&window),
                    Some(&mut ToolsClient::new()),
                    Some(&BrowserSettings::default()),
                    at.as_ref(),
                );
            }
        }
        Op::Edit(page, edit) => {
            // The frame the user is in: a field of a frame inside the page
            // is edited there.
            let frame = browser_of(page).and_then(|browser| browser.focused_frame());
            if let Some(frame) = frame {
                match edit {
                    Edit::Undo => frame.undo(),
                    Edit::Redo => frame.redo(),
                    Edit::Cut => frame.cut(),
                    Edit::Copy => frame.copy(),
                    Edit::Paste => frame.paste(),
                    Edit::SelectAll => frame.select_all(),
                }
            }
        }
        Op::CorrectSpelling(page, word) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                host.replace_misspelling(Some(&CefString::from(word.as_str())));
            }
        }
        Op::LearnWord(page, word) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                host.add_word_to_dictionary(Some(&CefString::from(word.as_str())));
            }
        }
        Op::Print(page) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                host.print();
            }
        }
        Op::Download(page, url) => {
            if let Some(host) = browser_of(page).and_then(|browser| browser.host()) {
                host.start_download(Some(&CefString::from(url.as_str())));
            }
        }
        Op::FillLogin(page, at, login) => login_forms::fill(page, &at, login),
        Op::ReadPasskeys(page, at) => crate::passkeys::read(page, at),
        Op::UsePasskey(page, at, id) => crate::passkeys::choose(page, &at, id.as_deref()),
        Op::FillCode(page, at, code) => login_forms::fill_code(page, &at, code),
        Op::FillStrongPassword(page, at, login) => {
            login_forms::fill_strong(page, &at, login.password)
        }
        Op::FillForm(page, at, fills) => autofill_forms::fill(page, &at, &fills),
        Op::CallDevTools {
            page,
            call,
            method,
            params,
        } => call_dev_tools(page, call, &method, &params.0),
        Op::Mute(page, muted) => {
            let browser = state(|state| {
                let entry = state.pages.get_mut(&page)?;
                entry.muted = muted;
                entry.browser.clone()
            });
            // A browser not made yet is muted once it is.
            if let Some(browser) = browser {
                playing::mute(&browser, muted);
            }
        }
        Op::ControlMedia(page, control) => playing::control(page, control),
        Op::PictureInPicture(page, enter) => playing::picture_in_picture(page, enter),
    }
}

fn open(page: PageId, host: HostWindow, url: &str, storage: Storage, unseen: bool) {
    // A page told which colour scheme the user prefers is told once it is
    // created, and its first document must not come before: a site that
    // reads the preference once, as it starts, would keep the system's.
    // Such a page is created on no address and given its own then.
    // One opened while a clearing holds the pages back loads once it is
    // done (see [`clearing::holds_pages`]).
    let told_scheme = state(|state| state.look.scheme != ColorScheme::System);
    let (first_url, pending_url) = if told_scheme || clearing::holds_pages() {
        ("", Some(url.to_string()))
    } else {
        (url, None)
    };
    state(|state| {
        state.pages.insert(
            page,
            Page {
                host,
                browser: None,
                placed: None,
                pending_url,
                sent_to: url.to_string(),
                has_document: false,
                stopped: false,
                failed: None,
                icon_url: None,
                background: None,
                answers: None,
                zoom: None,
                naming: None,
                closing: false,
                quietly: false,
                listening: None,
                storage,
                unseen,
                menu_keys: MenuKeys::default(),
                muted: false,
            },
        )
    });
    let window = platform::page_window(host, page);
    let mut client = PageClient::new(page, Arc::new(AtomicU32::new(0)));
    // A document that names no background is drawn on the web's own: white,
    // or what Chromium picks for one that says it is dark. Any other colour
    // here would be painted behind such a document, under text that expects
    // white.
    let settings = BrowserSettings {
        background_color: opaque(DOCUMENT_BACKGROUND),
        // A page in Chrome's style would show where a link goes, and how
        // far it is zoomed, in bubbles of Chrome's own, over the
        // application's window: neither is shown.
        chrome_status_bubble: cef::State::DISABLED,
        chrome_zoom_bubble: cef::State::DISABLED,
        ..Default::default()
    };
    let mut context = context_of(storage);
    if context.is_none() && storage != Storage::Profile {
        // Opened with the profile's storage, it would leave there what the
        // user was told is kept apart, and find there what they were told
        // is not.
        log::error!("{page:?} is not opened: there is nowhere apart to keep what it stores");
        state(|state| state.pages.remove(&page));
        platform::page_gone(page);
        return send_page(page, PageEvent::Closed);
    }
    if context.is_none() {
        log::warn!("{page:?} is opened without its workers' requests asked about");
    }
    browser_host_create_browser(
        Some(&window),
        Some(&mut client),
        Some(&CefString::from(first_url)),
        Some(&settings),
        None,
        context.as_mut(),
    );
}

/// Makes a call of the application's in a page's developer tools session:
/// its answer comes to the page's [`PageAnswers`]. One that cannot be made
/// is answered with why at once.
fn call_dev_tools(page: PageId, call: crate::DevToolsCall, method: &str, params: &str) {
    let Some(host) = browser_of(page).and_then(|browser| browser.host()) else {
        return send(Event::DevToolsAnswered(
            call,
            Err("the page is not open".to_string()),
        ));
    };
    match dev_tools::message(call, method, params) {
        Ok(message) => {
            if host.send_dev_tools_message(Some(message.as_bytes())) == 0 {
                dev_tools::not_sent(&message);
                send(Event::DevToolsAnswered(
                    call,
                    Err("the page did not take the call".to_string()),
                ));
            }
        }
        Err(error) => send(Event::DevToolsAnswered(call, Err(error))),
    }
}

/// Tells a page which colour scheme the user prefers.
///
/// Chromium takes the preference from the system, and lets it be overridden
/// in one way only: page by page, as its developer tools do. The override
/// holds for the life of the page, across the documents it loads.
fn prefer_scheme(browser: &Browser, scheme: ColorScheme) {
    let preferred = match scheme {
        // No override: the page follows the system again.
        ColorScheme::System => "",
        ColorScheme::Light => "light",
        ColorScheme::Dark => "dark",
    };
    let message = format!(
        r#"{{"id":1,"method":"Emulation.setEmulatedMedia","params":{{"features":[{{"name":"prefers-color-scheme","value":"{preferred}"}}]}}}}"#
    );
    if let Some(host) = browser.host() {
        host.send_dev_tools_message(Some(message.as_bytes()));
    }
}

/// Asks a page for the colour behind its content. The answer comes to its
/// [`PageAnswers`].
fn ask_background(browser: &Browser) {
    if let Some(host) = browser.host() {
        host.send_dev_tools_message(Some(background::request().as_bytes()));
    }
}

/// Starts looking for what plays in a page: the answers come to its
/// [`PageAnswers`], which tells the application once it knows. A look
/// already under way starts again: its answers are no longer heard.
fn listen(page: PageId) {
    let browser = state(|state| state.pages.get(&page).map(|page| page.browser.clone()));
    let Some(host) = browser.map(|browser| browser.and_then(|browser| browser.host())) else {
        // A page that is gone has nothing to say.
        return;
    };
    let Some(host) = host else {
        // A page whose browser is not made yet has nothing to play.
        return send_page(page, PageEvent::Sound(Sound::Silent));
    };
    let (listening, send) = Listening::start(&mut || state(next_sound_request));
    let started = state(|state| {
        let entry = state.pages.get_mut(&page)?;
        entry.listening = Some(listening);
        Some(())
    });
    if started.is_some() {
        for message in send {
            host.send_dev_tools_message(Some(message.as_bytes()));
        }
    }
}

fn next_sound_request(state: &mut State) -> c_int {
    state.last_sound_request = sound::request_after(state.last_sound_request);
    state.last_sound_request
}

/// Takes in a message of a page's developer tools session when it is one
/// of the look for what plays in it: says whether it was, and tells the
/// application the answer once there is one.
fn heard(page: PageId, browser: Option<&mut Browser>, message: &[u8]) -> bool {
    // Out of the state while the message is read.
    let Some(mut listening) = state(|state| state.pages.get_mut(&page)?.listening.take()) else {
        return false;
    };
    let mut next = || state(next_sound_request);
    let Some(heard) = listening.heard(message, &mut next) else {
        state(|state| {
            if let Some(entry) = state.pages.get_mut(&page) {
                entry.listening.get_or_insert(listening);
            }
        });
        return false;
    };
    let mut send = heard.send;
    match heard.sound {
        Some(_) => send.extend(listening.ending(&mut next)),
        None => state(|state| {
            if let Some(entry) = state.pages.get_mut(&page) {
                entry.listening.get_or_insert(listening);
            }
        }),
    }
    // Sent once this message has been heard: sent from here, an answer
    // could come back while the observers are still being told of it.
    if let Some(browser) = browser.filter(|_| !send.is_empty()) {
        let mut task = SendLater::new(browser.clone(), send);
        post_task(ThreadId::UI, Some(&mut task));
    }
    if let Some(sound) = heard.sound {
        log::debug!("{page:?} is heard: {sound:?}");
        send_page(page, PageEvent::Sound(sound));
    }
    true
}

/// Starts fetching `url` for the application, into a file when one is
/// named with the most bytes it may take.
fn fetch(id: FetchId, url: &str, into: Option<(PathBuf, u64)>, user_agent: Option<&str>) {
    let saved = into.is_some();
    let failed = move || {
        send(if saved {
            Event::Saved(id, Err(FetchError::Network))
        } else {
            Event::Fetched(id, Err(FetchError::Network))
        })
    };
    let Some(mut request) = request_create() else {
        return failed();
    };
    request.set_url(Some(&CefString::from(url)));
    request.set_method(Some(&CefString::from("GET")));
    if let Some(user_agent) = user_agent {
        let mut headers = CefStringMultimap::new();
        headers.append("User-Agent", user_agent);
        request.set_header_map(Some(&mut headers));
    }
    // Neither read from the cache the pages use nor written to it: what the
    // browser asks for itself leaves no trace there.
    request.set_flags(sys::cef_urlrequest_flags_t::UR_FLAG_DISABLE_CACHE.0 as c_int);
    let fetch = Fetch {
        sink: into.map(|(path, limit)| Sink::open(path, limit)),
        ..Fetch::default()
    };
    state(|state| state.fetches.insert(id, fetch));
    let mut client = FetchClient::new(id);
    // Without a request context of its own, the request uses the engine's
    // network settings. Stored credentials are not sent unless a flag asks
    // for them, and none does.
    let running = urlrequest_create(Some(&mut request), Some(&mut client), None);
    let started = running.is_some();
    // Dropped out of the state's borrow when the fetch is already over.
    let _over = state(|state| match state.fetches.get_mut(&id) {
        Some(fetch) if started => {
            fetch.request = running;
            None
        }
        _ => state.fetches.remove(&id).map(|fetch| (fetch, running)),
    });
    if !started {
        // `_over` holds the fetch that never ran: its file goes with it.
        if let Some((
            Fetch {
                sink: Some(sink), ..
            },
            _,
        )) = _over
        {
            let _ = sink.end(false, 0);
        }
        failed();
    }
}

/// Fetches the rest of a download of an earlier run into `file`, which
/// holds its first `from` bytes. See [`crate::Engine::continue_download`].
fn continue_download(id: FetchId, url: &str, file: PathBuf, from: u64) {
    let failed = || send(Event::Saved(id, Err(FetchError::Network)));
    let Some(mut request) = request_create() else {
        return failed();
    };
    request.set_url(Some(&CefString::from(url)));
    request.set_method(Some(&CefString::from("GET")));
    if from > 0 {
        let mut headers = CefStringMultimap::new();
        headers.append("Range", &format!("bytes={from}-"));
        request.set_header_map(Some(&mut headers));
    }
    // The user's download, as the page's was: with their cookies and the
    // credentials stored for the site, and kept out of the pages' cache.
    let flags = sys::cef_urlrequest_flags_t::UR_FLAG_DISABLE_CACHE.0
        | sys::cef_urlrequest_flags_t::UR_FLAG_ALLOW_STORED_CREDENTIALS.0;
    request.set_flags(flags as c_int);
    let fetch = Fetch {
        sink: Some(Sink::continuing(file, from)),
        ..Fetch::default()
    };
    state(|state| state.fetches.insert(id, fetch));
    let mut client = FetchClient::new(id);
    let running = urlrequest_create(Some(&mut request), Some(&mut client), None);
    let started = running.is_some();
    let _over = state(|state| match state.fetches.get_mut(&id) {
        Some(fetch) if started => {
            fetch.request = running;
            None
        }
        _ => state.fetches.remove(&id),
    });
    if !started {
        failed();
    }
}

/// Sends a request of the application's own, whose answer is told whatever
/// its status: whole, or in pieces as it arrives when `streamed`.
fn send_request(id: FetchId, asked: crate::Request, streamed: bool) {
    let failed = || send(Event::Answered(id, Err(FetchError::Network)));
    let Some(mut request) = request_create() else {
        return failed();
    };
    request.set_url(Some(&CefString::from(asked.url.as_str())));
    request.set_method(Some(&CefString::from(asked.method.as_str())));
    if !asked.headers.is_empty() {
        let mut headers = CefStringMultimap::new();
        for (name, value) in &asked.headers {
            headers.append(name, value);
        }
        request.set_header_map(Some(&mut headers));
    }
    if let Some(body) = &asked.body {
        let (Some(mut data), Some(mut element)) = (post_data_create(), post_data_element_create())
        else {
            return failed();
        };
        element.set_to_bytes(body.len(), body.as_ptr());
        data.add_element(Some(&mut element));
        request.set_post_data(Some(&mut data));
    }
    // Neither the cache the pages use, nor a redirect to elsewhere than
    // what was asked: the application checked the address it asked for.
    // Without the flag that allows them, no cookie or stored credential is
    // sent, and none is kept. Each request is sent once: a server that
    // fails (5xx) is told as it answered, not asked twice more at once.
    let flags = sys::cef_urlrequest_flags_t::UR_FLAG_DISABLE_CACHE.0
        | sys::cef_urlrequest_flags_t::UR_FLAG_STOP_ON_REDIRECT.0
        | sys::cef_urlrequest_flags_t::UR_FLAG_NO_RETRY_ON_5XX.0;
    request.set_flags(flags as c_int);
    state(|state| {
        state.fetches.insert(
            id,
            Fetch {
                answering: Some(asked.limit),
                streamed,
                ..Fetch::default()
            },
        )
    });
    let mut client = FetchClient::new(id);
    let running = urlrequest_create(Some(&mut request), Some(&mut client), None);
    let started = running.is_some();
    let _over = state(|state| match state.fetches.get_mut(&id) {
        Some(fetch) if started => {
            fetch.request = running;
            None
        }
        _ => state.fetches.remove(&id),
    });
    if !started {
        failed();
    }
}

/// The headers of a response, by their names in lower case, but the
/// cookies it sets.
fn headers_of(response: &Response) -> Vec<(String, String)> {
    let mut map = CefStringMultimap::new();
    response.header_map(Some(&mut map));
    map.into_iter()
        .map(|(name, values)| (name.to_ascii_lowercase(), values.join(", ")))
        .filter(|(name, _)| name != "set-cookie" && name != "set-cookie2")
        .collect()
}

wrap_urlrequest_client! {
    struct FetchClient {
        id: FetchId,
    }

    impl UrlrequestClient {
        fn on_download_data(
            &self,
            request: Option<&mut Urlrequest>,
            data: *const u8,
            data_length: usize,
        ) {
            if data.is_null() || data_length == 0 {
                return;
            }
            // SAFETY: CEF gives `data_length` bytes at `data`, which stay
            // valid until this call returns.
            let bytes = unsafe { std::slice::from_raw_parts(data, data_length) };
            let id = self.id;
            // What the server answered, for a file that goes on: read
            // before the state is borrowed, as it calls into CEF.
            let continues = state(|state| {
                let sink = state.fetches.get(&id)?.sink.as_ref()?;
                matches!(sink.continues, Some(Continuing::From(_))).then_some(())
            });
            let answered = continues.and_then(|()| {
                let response = request.as_ref()?.response()?;
                let range = CefString::from(&response.header_by_name(Some(&CefString::from(
                    "Content-Range",
                ))))
                .to_string();
                Some((response.status(), (!range.is_empty()).then_some(range)))
            });
            let mut progress = None;
            let mut piece = false;
            let too_large = state(|state| {
                let Some(fetch) = state.fetches.get_mut(&id) else {
                    return false;
                };
                if fetch.streamed {
                    fetch.received += bytes.len();
                    fetch.too_large =
                        fetch.received > fetch.answering.unwrap_or(FETCH_LIMIT);
                    piece = !fetch.too_large;
                    return fetch.too_large;
                }
                if let Some(sink) = &mut fetch.sink {
                    if let Some((status, range)) = &answered
                        && !sink.begin(*status, range.as_deref())
                    {
                        return true;
                    }
                    let goes_on = sink.take(bytes);
                    progress = sink.progress().filter(|_| goes_on);
                    return !goes_on;
                }
                if fetch.body.len() + bytes.len() > fetch.answering.unwrap_or(FETCH_LIMIT) {
                    fetch.too_large = true;
                    fetch.body = Vec::new();
                } else if !fetch.too_large {
                    fetch.body.extend_from_slice(bytes);
                }
                fetch.too_large
            });
            if let Some(bytes) = progress {
                send(Event::Saving(id, bytes));
            }
            if piece {
                let status = request
                    .as_ref()
                    .and_then(|request| request.response())
                    .map_or(0, |response| response.status());
                send(Event::Received(
                    id,
                    u16::try_from(status).unwrap_or(0),
                    bytes.to_vec(),
                ));
            }
            if too_large && let Some(request) = request {
                request.cancel();
            }
        }

        fn on_request_complete(&self, request: Option<&mut Urlrequest>) {
            let id = self.id;
            let Some(fetch) = state(|state| state.fetches.remove(&id)) else {
                return;
            };
            let finished = request
                .as_ref()
                .is_some_and(|request| request.request_status() == UrlrequestStatus::SUCCESS);
            let response = request.and_then(|request| request.response());
            let status = response.as_ref().map_or(0, |response| response.status());
            if fetch.answering.is_some() {
                // A redirect stops the request there: it is the answer.
                let redirected = (300..400).contains(&status);
                let result = if fetch.too_large {
                    Err(FetchError::TooLarge)
                } else if !(finished || redirected) || status <= 0 {
                    Err(FetchError::Network)
                } else {
                    Ok(Answer {
                        status: u16::try_from(status).unwrap_or(0),
                        headers: response.as_ref().map(headers_of).unwrap_or_default(),
                        body: fetch.body,
                    })
                };
                log::debug!("{id:?} is answered: {:?}", result.as_ref().map(|answer| answer.status));
                return send(Event::Answered(id, result));
            }
            if let Some(sink) = fetch.sink {
                let result = sink.end(finished, status);
                log::debug!("{id:?} is over: {result:?}");
                return send(Event::Saved(id, result));
            }
            let result = if fetch.too_large {
                Err(FetchError::TooLarge)
            } else if !finished {
                Err(FetchError::Network)
            } else if !(200..300).contains(&status) {
                Err(FetchError::Status(u16::try_from(status).unwrap_or(0)))
            } else {
                Ok(fetch.body)
            };
            log::debug!("{id:?} is over: {:?}", result.as_ref().map(Vec::len));
            send(Event::Fetched(id, result));
        }
    }
}

/// What a request is for, as the application is told. `None` for the page
/// itself, which the application is not asked about.
fn kind_of(resource: ResourceType) -> Option<ResourceKind> {
    Some(match resource {
        ResourceType::MAIN_FRAME | ResourceType::NAVIGATION_PRELOAD_MAIN_FRAME => return None,
        ResourceType::SUB_FRAME | ResourceType::NAVIGATION_PRELOAD_SUB_FRAME => ResourceKind::Frame,
        ResourceType::STYLESHEET => ResourceKind::Stylesheet,
        ResourceType::SCRIPT
        | ResourceType::WORKER
        | ResourceType::SHARED_WORKER
        | ResourceType::SERVICE_WORKER => ResourceKind::Script,
        ResourceType::IMAGE | ResourceType::FAVICON => ResourceKind::Image,
        ResourceType::FONT_RESOURCE => ResourceKind::Font,
        ResourceType::MEDIA => ResourceKind::Media,
        ResourceType::OBJECT | ResourceType::PLUGIN_RESOURCE => ResourceKind::Object,
        ResourceType::XHR => ResourceKind::Fetch,
        ResourceType::PING | ResourceType::CSP_REPORT => ResourceKind::Ping,
        _ => ResourceKind::Other,
    })
}

/// What a page tells of an address it wants opened outside itself: in a new
/// tab, unless it is an app link, which no tab loads, or the user asked for
/// a window of its own.
fn opened(url: String, disposition: WindowOpenDisposition, by_user: bool) -> PageEvent {
    if is_app_link(&url) {
        return PageEvent::AppLinkFollowed { url, by_user };
    }
    // Chromium has a link followed with Shift held ask for a window. A
    // script that asks for one is not the user asking: it gets a tab.
    if disposition == WindowOpenDisposition::NEW_WINDOW && by_user {
        return PageEvent::WindowRequested { url };
    }
    PageEvent::OpenRequested {
        url,
        background: disposition == WindowOpenDisposition::NEW_BACKGROUND_TAB,
    }
}

// Refuses the request it is made for.
wrap_resource_request_handler! {
    struct Refusal;

    impl ResourceRequestHandler {
        fn on_before_resource_load(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _request: Option<&mut Request>,
            _callback: Option<&mut Callback>,
        ) -> ReturnValue {
            ReturnValue::CANCEL
        }
    }
}

// What a page answers to what the engine asks it through the developer
// tools protocol: its background, the names its document has, and what
// plays in it.
wrap_dev_tools_message_observer! {
    struct PageAnswers {
        page: PageId,
    }

    impl DevToolsMessageObserver {
        /// The look for what plays in the page reads its messages whole:
        /// those of the frames attached for it carry the name of their
        /// session, which CEF does not give.
        fn on_dev_tools_message(&self, browser: Option<&mut Browser>, message: Option<&[u8]>) -> c_int {
            c_int::from(message.is_some_and(|message| heard(self.page, browser, message)))
        }

        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            message_id: c_int,
            success: c_int,
            result: Option<&[u8]>,
        ) {
            if dev_tools::is_call(message_id) {
                if let Some(event) = dev_tools::answered(message_id, success != 0, result) {
                    send(event);
                }
                return;
            }
            if message_id >= hiding::FIRST_REQUEST {
                return names_answered(self.page, message_id, success != 0, result);
            }
            if message_id != background::REQUEST || success == 0 {
                return;
            }
            let Some(Ok(color)) = result.map(background::read) else {
                return;
            };
            if let (Some(browser), Some(color)) = (browser, color) {
                paint_behind(browser, color);
            }
            let page = self.page;
            let changed = state(|state| {
                state
                    .pages
                    .get_mut(&page)
                    .is_some_and(|entry| entry.background.replace(color) != Some(color))
            });
            if changed {
                send_page(page, PageEvent::Background(color));
            }
        }
    }
}

/// Paints `color` behind a page in Chrome's style. Chrome leaves such a page
/// transparent wherever its document draws nothing, over a window of its own
/// that it paints in its theme's colour: what the document expects to show
/// there, its background or its canvas, is painted there instead. A page in
/// Alloy's style has no such window, and draws its canvas itself.
fn paint_behind(browser: &mut Browser, color: [u8; 3]) {
    let Some(view) = browser_view_get_for_browser(Some(browser)) else {
        return;
    };
    let color = opaque(color);
    view.set_background_color(color);
    if let Some(window) = view.window() {
        window.set_background_color(color);
    }
}

/// A document takes its place in a page or in a frame of it: asks the
/// application what it is not to display, and has the document hide it.
///
/// The page's own document is told through the developer tools protocol,
/// which brings back the watcher by which it is asked for its names. A
/// frame's is not asked for them, and is told through CEF, which reaches
/// every frame and brings nothing back.
fn hide_in(page: PageId, browser: &Browser, frame: &Frame, main: bool) {
    if main {
        // The document before is gone, and what it was asked with it.
        forget_naming(page);
    }
    if HIDER.get().is_none() && STYLER.get().is_none() {
        return;
    }
    let text = |text: CefStringUserfree| CefString::from(&text).to_string();
    let url = text(frame.url());
    if !hiding::is_for(&url) {
        return;
    }
    let page_url = if main {
        url.clone()
    } else {
        browser
            .main_frame()
            .map(|frame| text(frame.url()))
            .unwrap_or_default()
    };
    let document = Document {
        page,
        url,
        page_url,
    };
    // What the user adds to the document's looks, and what is hidden in it.
    let styles = STYLER
        .get()
        .and_then(|styler| styler(&document))
        .unwrap_or_default();
    let hiding = HIDER.get().and_then(|hider| hider(&document));
    if styles.is_empty() && hiding.is_none() {
        return;
    }
    let Hiding { stylesheet, more } = hiding.unwrap_or(Hiding {
        stylesheet: String::new(),
        more: None,
    });
    log::debug!(
        "{page:?} hides {} bytes of rules and adds {} bytes of styles in {}{}",
        stylesheet.len(),
        styles.len(),
        document.url,
        match (main, more.is_some()) {
            (false, _) => ", a frame",
            (true, true) => ", and asks for its names",
            (true, false) => "",
        }
    );
    if !main {
        if !stylesheet.is_empty() || !styles.is_empty() {
            let script = hiding::script(&stylesheet, &styles, false);
            frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
        }
        return;
    }
    if stylesheet.is_empty() && styles.is_empty() && more.is_none() {
        return;
    }
    let Some(host) = browser.host() else { return };
    let request = state(next_hiding_request);
    let watch = more.is_some();
    if let Some(more) = more {
        keep_naming(
            page,
            Naming {
                more,
                awaited: request,
                watcher: None,
                told: 0,
            },
        );
    }
    host.send_dev_tools_message(Some(
        hiding::start(request, &stylesheet, &styles, watch).as_bytes(),
    ));
}

/// Gives the documents shown in `page`, its own and those of its frames,
/// the styles the user adds to them now, in place of those they took as
/// they loaded: as `Styler` says, for each.
fn restyle_in(page: PageId, browser: &Browser) {
    let Some(styler) = STYLER.get() else {
        return;
    };
    let text = |text: CefStringUserfree| CefString::from(&text).to_string();
    let page_url = browser
        .main_frame()
        .map(|frame| text(frame.url()))
        .unwrap_or_default();
    let mut identifiers = CefStringList::new();
    browser.frame_identifiers(Some(&mut identifiers));
    for identifier in identifiers {
        let Some(frame) = browser.frame_by_identifier(Some(&CefString::from(identifier.as_str())))
        else {
            continue;
        };
        let url = text(frame.url());
        if !hiding::is_for(&url) {
            continue;
        }
        let document = Document {
            page,
            url,
            page_url: page_url.clone(),
        };
        let styles = styler(&document).unwrap_or_default();
        log::debug!(
            "{page:?} takes {} bytes of styles again in {}",
            styles.len(),
            document.url
        );
        let script = hiding::restyle(&styles);
        frame.execute_java_script(Some(&CefString::from(script.as_str())), None, 0);
    }
}

/// Runs the scripts the user adds to the document just taking its place
/// in `page`, as `Scripter` says. They are run as soon as the document is
/// there, and each waits for it to be read.
fn run_scripts_in(page: PageId, frame: &Frame) {
    let Some(scripter) = SCRIPTER.get() else {
        return;
    };
    let url = CefString::from(&frame.url()).to_string();
    if !hiding::is_for(&url) {
        return;
    }
    let document = Document {
        page,
        page_url: url.clone(),
        url,
    };
    for script in scripter(&document) {
        log::debug!("{page:?} runs {} in {}", script.name, document.url);
        let source = waiting_for_the_document(&script.source);
        frame.execute_java_script(
            Some(&CefString::from(source.as_str())),
            Some(&CefString::from(
                format!("{SCRIPT_SCHEME}://{}", script.name).as_str(),
            )),
            1,
        );
    }
}

/// The scheme of the address a script the user adds is known by in the
/// page's developer tools.
const SCRIPT_SCHEME: &str = "navi-mod";

/// `script`, made to run once the document it is run in is read, in a
/// function of its own: what it declares is its own, and it may `await`.
/// It starts on the first line, as its author wrote it, so that the lines
/// its errors give are those of its file.
fn waiting_for_the_document(script: &str) -> String {
    format!(
        "(() => {{ const run = async () => {{ {script}\n}}; \
         if (document.readyState === 'loading') \
         document.addEventListener('DOMContentLoaded', run, {{ once: true }}); \
         else run(); }})();"
    )
}

/// A page's document answered what it was asked about its names. The first
/// answer gives its watcher. Those after tell names: the application says
/// what they lead to, and the document is given that and asked for the
/// names to come.
fn names_answered(page: PageId, request: c_int, success: bool, answer: Option<&[u8]>) {
    // Out of the state while the application is asked. An answer to what
    // another document was asked finds nothing here.
    let naming = state(|state| {
        let naming = &mut state.pages.get_mut(&page)?.naming;
        naming.take_if(|naming| naming.awaited == request)
    });
    let Some(mut naming) = naming else { return };
    // A failure reads as no answer at all.
    let answer = answer.filter(|_| success).unwrap_or_default();
    let (watcher, stylesheet) = match naming.watcher.take() {
        None => match hiding::watcher(answer) {
            Some(watcher) => (watcher, String::new()),
            None => {
                log::debug!("{page:?} gave no watcher for its names");
                return;
            }
        },
        Some(watcher) => match hiding::Told::read(answer) {
            Ok(told) => {
                naming.told += told.weight;
                let stylesheet = if told.is_empty() {
                    String::new()
                } else {
                    (naming.more)(&told.classes, &told.ids)
                };
                log::debug!(
                    "{page:?} told {} classes and {} ids: {} bytes of rules more",
                    told.classes.len(),
                    told.ids.len(),
                    stylesheet.len()
                );
                (watcher, stylesheet)
            }
            Err(hiding::Unreadable) => {
                // Its document is gone, most often.
                log::debug!("{page:?} is no longer asked for its names: it did not tell any");
                return;
            }
        },
    };
    let Some(host) = browser_of(page).and_then(|browser| browser.host()) else {
        return;
    };
    let request = state(next_hiding_request);
    let message = hiding::ask(request, &watcher, &stylesheet);
    if naming.told < hiding::TOLD_IN_ALL {
        naming.awaited = request;
        naming.watcher = Some(watcher);
        keep_naming(page, naming);
    } else {
        log::debug!("{page:?} is no longer asked for its names: it told all a document may");
        if stylesheet.is_empty() {
            return;
        }
        // Asked once more all the same: that is how it is given the rules.
    }
    host.send_dev_tools_message(Some(message.as_bytes()));
}

fn next_hiding_request(state: &mut State) -> c_int {
    state.last_hiding_request = hiding::request_after(state.last_hiding_request);
    state.last_hiding_request
}

/// Keeps how a page's document is asked for its names, unless the page is
/// gone or already has another. What is not kept comes back: it holds
/// something of the application's, which is not dropped inside the state.
fn keep_naming(page: PageId, naming: Naming) -> Option<Naming> {
    state(|state| match state.pages.get_mut(&page) {
        Some(entry) if entry.naming.is_none() => {
            entry.naming = Some(naming);
            None
        }
        _ => Some(naming),
    })
}

/// A page's document is no longer asked for its names. What asked comes
/// back, for the same reason as from `keep_naming`.
fn forget_naming(page: PageId) -> Option<Naming> {
    state(|state| state.pages.get_mut(&page)?.naming.take())
}

fn load(browser: &Browser, url: &str) {
    if let Some(frame) = browser.main_frame() {
        frame.load_url(Some(&CefString::from(url)));
    }
}

/// Puts every page's window where the arrangement of its window says,
/// touching only the pages whose placement changed.
fn lay_out() {
    let moved: Vec<(Browser, Placement)> = state(|state| {
        let State {
            pages,
            arrangements,
            ..
        } = state;
        // CEF creates a browser a moment after being asked. Until the page to
        // show in a window has one, the page it replaces stays: the user
        // never sees the gap between the two.
        let awaited: HashSet<HostWindow> = arrangements
            .iter()
            .filter(|(_, arrangement)| {
                arrangement
                    .shown
                    .iter()
                    .flatten()
                    .filter_map(|shown| pages.get(shown))
                    .any(|page| page.browser.is_none())
            })
            .map(|(host, _)| *host)
            .collect();
        let nothing_asked = Arrangement::default();
        pages
            .iter_mut()
            .filter_map(|(id, page)| {
                let browser = page.browser.clone()?;
                let arrangement = arrangements.get(&page.host).unwrap_or(&nothing_asked);
                let awaited = awaited.contains(&page.host);
                let wanted = arrangement.placement_of(*id);
                if page.placed.as_ref() == Some(&wanted) {
                    return None;
                }
                // The page shown above another does not wait with it: it
                // comes and goes when it is told to.
                let above =
                    wanted.is_above() || page.placed.as_ref().is_some_and(Placement::is_above);
                // Nor does one that was never in view: it is replaced by
                // none.
                let never_seen = page.placed.is_none() && wanted == Placement::Hidden;
                if awaited && !above && !never_seen {
                    return None;
                }
                page.placed = Some(wanted.clone());
                Some((browser, wanted))
            })
            .collect()
    });
    for (browser, placement) in moved {
        let Some(host) = browser.host() else { continue };
        let window = platform::window_of(&host);
        if window.is_null() {
            continue;
        }
        platform::place(window, &placement);
        // A hidden page stops drawing and slows its timers down.
        host.was_hidden(c_int::from(placement == Placement::Hidden));
    }
}

/// Switches that stop Chromium's own background traffic to Google services.
const QUIET_SWITCHES: &[&str] = &[
    "disable-background-networking",
    "disable-component-update",
    "disable-domain-reliability",
    "disable-sync",
    "no-pings",
    "no-default-browser-check",
    // Chromium installs no extension the user did not add: none another
    // program on the computer names for Chrome in the system's registry or
    // in its folders, and none of those Chrome comes with.
    "disable-default-apps",
];

/// The switch by which CEF hands every request to sign in to
/// `get_auth_credentials`, in place of Chromium's own prompt.
const ASK_SIGN_IN_HERE: &str = "disable-chrome-login-prompt";

/// Whether Chromium keeps its key in the system's keeper of secrets: see
/// [`crate::Config::system_secrets`]. Set as the engine starts, before
/// Chromium reads its command line.
static SYSTEM_SECRETS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Keeps Chromium off the system's keeper of secrets: on macOS its mock
/// keychain, which answers with a fixed key; on Linux its own store, as
/// plain as the mock. On Windows the key is sealed for the user's account
/// without a word to them, and there is nothing to keep it off.
fn keep_off_system_secrets(command_line: &CommandLine) {
    if cfg!(target_os = "macos") {
        command_line.append_switch(Some(&CefString::from("use-mock-keychain")));
    } else if cfg!(target_os = "linux") {
        command_line.append_switch_with_value(
            Some(&CefString::from("password-store")),
            Some(&CefString::from("basic")),
        );
    }
}

wrap_app! {
    struct EngineApp;

    impl App {
        fn browser_process_handler(&self) -> Option<BrowserProcessHandler> {
            Some(EngineProcessHandler::new())
        }

        fn render_process_handler(&self) -> Option<RenderProcessHandler> {
            Some(RendererSide::new())
        }

        fn on_before_command_line_processing(
            &self,
            process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            // An empty process type is the application's own process.
            let in_browser_process = process_type.is_none_or(|kind| kind.to_string().is_empty());
            if let (true, Some(command_line)) = (in_browser_process, command_line) {
                for switch in QUIET_SWITCHES {
                    command_line.append_switch(Some(&CefString::from(*switch)));
                }
                // Scrollbars that lie over the page and show while scrolling,
                // instead of a permanent gutter with arrows.
                command_line.append_switch_with_value(
                    Some(&CefString::from("enable-features")),
                    Some(&CefString::from("OverlayScrollbar")),
                );
                // Who is to sign in is asked through the page's handler,
                // whatever the style of the page's browser: CEF can leave
                // it to a prompt of Chromium's own interface instead, which
                // the application neither draws nor hears of.
                command_line.append_switch(Some(&CefString::from(ASK_SIGN_IN_HERE)));
                command_line.append_switch(Some(&CefString::from(chrome_ui::NO_PRINT_PREVIEW)));
                if !SYSTEM_SECRETS.load(std::sync::atomic::Ordering::Relaxed) {
                    keep_off_system_secrets(command_line);
                }
                privacy::add_to_command_line(command_line);
            }
        }
    }
}

wrap_browser_process_handler! {
    struct EngineProcessHandler;

    impl BrowserProcessHandler {
        /// What a browser Chrome makes by itself is given: see
        /// `chrome_ui::ChromeWindows`.
        fn default_client(&self) -> Option<Client> {
            Some(chrome_ui::ChromeWindows::new())
        }

        /// A renderer is started: it is told where nothing plays by itself
        /// before its first document. Those that run already are told by a
        /// message when that changes. See `site_rules`.
        fn on_before_child_process_launch(&self, command_line: Option<&mut CommandLine>) {
            let Some(command_line) = command_line else { return };
            let kind = CefString::from(&command_line.switch_value(Some(&CefString::from("type"))))
                .to_string();
            if kind != "renderer" {
                return;
            }
            let blocked = state(|state| site_rules::sites_said(&state.autoplay_blocked));
            if !blocked.is_empty() {
                command_line.append_switch_with_value(
                    Some(&CefString::from(site_rules::AUTOPLAY_BLOCKED)),
                    Some(&CefString::from(blocked.as_str())),
                );
            }
        }

        fn on_context_initialized(&self) {
            privacy::set_preferences();
            state(|state| state.ready = true);
            wake_now();
        }

        /// The browser is started again on the profile this one runs on.
        /// Left to itself, CEF opens a window of its own for it, with
        /// Chromium's interface: the start is taken here and told instead.
        fn on_already_running_app_relaunch(
            &self,
            command_line: Option<&mut CommandLine>,
            _current_directory: Option<&CefString>,
        ) -> std::os::raw::c_int {
            let mut arguments = CefStringList::new();
            // The one switch the application starts with: the installed app
            // to open, as `--app <id>` or `--app=<id>`, told before the rest
            // as it was written.
            let mut app = Vec::new();
            if let Some(command_line) = command_line {
                command_line.arguments(Some(&mut arguments));
                let switch = CefString::from(APP_SWITCH);
                if command_line.has_switch(Some(&switch)) != 0 {
                    app.push(format!("--{APP_SWITCH}"));
                    let value = CefString::from(&command_line.switch_value(Some(&switch))).to_string();
                    if !value.is_empty() {
                        app.push(value);
                    }
                }
            }
            let arguments: Vec<String> = app.into_iter().chain(arguments).collect();
            log::debug!("started again, with {arguments:?}");
            send(Event::Launched { arguments });
            1
        }

        fn on_schedule_message_pump_work(&self, delay_ms: i64) {
            send(Event::Wake {
                delay: Duration::from_millis(delay_ms.max(0).unsigned_abs()),
            });
        }
    }
}

wrap_client! {
    struct PageClient {
        page: PageId,
        // Counts the times the page in the tab was fetched.
        loads: Arc<AtomicU32>,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(PageLifeSpan::new(self.page))
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(PageDisplay::new(self.page))
        }

        fn load_handler(&self) -> Option<LoadHandler> {
            Some(PageLoad::new(self.page))
        }

        fn permission_handler(&self) -> Option<PermissionHandler> {
            Some(PagePermissions::new(self.page))
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(PageRequests::new(self.page, self.loads.clone()))
        }

        fn keyboard_handler(&self) -> Option<KeyboardHandler> {
            Some(PageKeyboard::new(self.page))
        }

        fn find_handler(&self) -> Option<FindHandler> {
            Some(PageFind::new(self.page))
        }

        fn jsdialog_handler(&self) -> Option<JsdialogHandler> {
            Some(PageDialogs::new(self.page))
        }

        fn download_handler(&self) -> Option<DownloadHandler> {
            Some(PageDownloads::new(self.page))
        }

        fn focus_handler(&self) -> Option<FocusHandler> {
            Some(PageFocus::new(self.page))
        }

        fn context_menu_handler(&self) -> Option<ContextMenuHandler> {
            Some(PageMenus::new(self.page))
        }

        fn command_handler(&self) -> Option<CommandHandler> {
            Some(chrome_ui::ChromeCommands::new())
        }

        fn audio_handler(&self) -> Option<AudioHandler> {
            Some(playing::PageAudio::new(self.page))
        }

        /// A frame of the page tells something of its login forms, or of
        /// what plays in it. CEF gives the frame the message came from: see
        /// `logins` for why that is the frame's word and no other's.
        fn on_process_message_received(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _source_process: ProcessId,
            message: Option<&mut ProcessMessage>,
        ) -> c_int {
            let Some(message) = message else { return 0 };
            let frame = frame.map(|frame| &*frame);
            if playing::heard(self.page, frame, message) {
                return 1;
            }
            if notification_heard(self.page, frame, message) {
                return 1;
            }
            let browser = browser.map(|browser| &*browser);
            let heard = login_forms::heard(self.page, browser, frame, message)
                || autofill_forms::heard(self.page, browser, frame, message);
            c_int::from(heard)
        }
    }
}

// The client of a page's developer tools. They are a browser of the
// engine's as a page is: it must see them closed before it shuts down.
wrap_client! {
    struct ToolsClient;

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(ToolsLifeSpan::new())
        }
    }
}

wrap_life_span_handler! {
    struct ToolsLifeSpan;

    impl LifeSpanHandler {
        fn on_after_created(&self, _browser: Option<&mut Browser>) {
            state(|state| state.live_browsers += 1);
        }

        fn on_before_close(&self, _browser: Option<&mut Browser>) {
            state(|state| state.live_browsers = state.live_browsers.saturating_sub(1));
        }
    }
}

wrap_context_menu_handler! {
    struct PageMenus {
        page: PageId,
    }

    impl ContextMenuHandler {
        /// The user asks for the menu of what they point at. CEF shows the
        /// menu it is left with, and none when it is left with nothing: it
        /// is emptied, and the application told what was pointed at.
        fn on_before_context_menu(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            params: Option<&mut ContextMenuParams>,
            model: Option<&mut MenuModel>,
        ) {
            if let Some(model) = model {
                model.clear();
            }
            let Some(params) = params else { return };
            let pointed = pointed(params);
            let with_keys = state(|state| {
                let page = state.pages.get_mut(&self.page);
                page.is_some_and(|page| page.menu_keys.asked(Instant::now()))
            });
            log::debug!(
                "{:?} is asked for its menu (with the keys: {with_keys}): {pointed:?}",
                self.page
            );
            send_page(self.page, PageEvent::MenuAsked { pointed, with_keys });
        }
    }
}

/// What CEF says was pointed at, in the engine's words.
fn pointed(params: &ContextMenuParams) -> Pointed {
    use sys::cef_context_menu_edit_state_flags_t as Can;
    let text = |text: CefStringUserfree| CefString::from(&text).to_string();
    let named = |address: String| Some(address).filter(|address| !address.is_empty());
    let is_image =
        *params.media_type().as_ref() == sys::cef_context_menu_media_type_t::CM_MEDIATYPE_IMAGE;
    let field = (params.is_editable() != 0).then(|| {
        let can = params.edit_state_flags().as_ref().0;
        Editable {
            can_cut: can & Can::CM_EDITFLAG_CAN_CUT.0 != 0,
            can_copy: can & Can::CM_EDITFLAG_CAN_COPY.0 != 0,
            can_paste: can & Can::CM_EDITFLAG_CAN_PASTE.0 != 0,
            can_select_all: can & Can::CM_EDITFLAG_CAN_SELECT_ALL.0 != 0,
        }
    });
    let misspelling = Some(text(params.misspelled_word()))
        .filter(|word| !word.trim().is_empty())
        .map(|word| {
            let mut suggestions = CefStringList::new();
            params.dictionary_suggestions(Some(&mut suggestions));
            crate::Misspelling {
                word,
                suggestions: suggestions.into_iter().collect(),
            }
        });
    Pointed {
        misspelling,
        at: (params.xcoord(), params.ycoord()),
        link: named(text(params.link_url())),
        image: named(text(params.source_url())).filter(|_| is_image),
        selection: Some(text(params.selection_text())).filter(|text| !text.trim().is_empty()),
        field,
    }
}

wrap_focus_handler! {
    struct PageFocus {
        page: PageId,
    }

    impl FocusHandler {
        /// A page that is never shown is kept from the keyboard.
        fn on_set_focus(&self, _browser: Option<&mut Browser>, _source: FocusSource) -> c_int {
            state(|state| state.pages.get(&self.page).is_some_and(|page| page.unseen)).into()
        }

        /// The page has the keyboard. That is news when the application
        /// did not give it: the user pressed in the page. Not when the
        /// application is about to give the keyboard somewhere. Nor when
        /// the system gave it back to the page that had it last, as it does
        /// once pages are no longer inert, while the application gave it to
        /// another page of the same window: that page has it again. A page
        /// of another window is not given it back, which would bring that
        /// window to the front again.
        ///
        /// A page out of sight has it only because CEF gives it to each page
        /// it makes: the keyboard goes back where it was, and the
        /// application hears nothing of it.
        fn on_got_focus(&self, _browser: Option<&mut Browser>) {
            let page = self.page;
            if let Some(back) = state(|state| {
                let host = state.pages.get(&page)?.host;
                let in_view = |page| {
                    state
                        .arrangements
                        .get(&host)
                        .is_some_and(|arrangement| arrangement.has_in_view(page))
                };
                if in_view(page) {
                    return None;
                }
                Some(match state.keyboard.filter(|keyboard| in_view(*keyboard)) {
                    Some(keyboard) => Op::FocusPage(keyboard),
                    None => Op::FocusHost(host),
                })
            }) {
                log::debug!("{page:?} is out of sight and leaves the keyboard: {back:?}");
                return ask(back);
            }
            let (by_itself, give_back) = state(|state| {
                let came_back = state.focused_last == Some(page);
                state.focused_last = Some(page);
                let given = state
                    .queue
                    .iter()
                    .any(|op| matches!(op, Op::FocusPage(_) | Op::FocusHost(_)));
                let Some(host) = state.pages.get(&page).map(|entry| entry.host) else {
                    return (false, None);
                };
                if state.keyboard == Some(page) || given {
                    return (false, None);
                }
                let host_of = |other: PageId| state.pages.get(&other).map(|entry| entry.host);
                match state.keyboard {
                    Some(keyboard) if came_back && host_of(keyboard) == Some(host) => {
                        (false, Some(keyboard))
                    }
                    _ => (true, None),
                }
            });
            if let Some(host) = give_back
                .and_then(browser_of)
                .and_then(|browser| browser.host())
            {
                host.set_focus(1);
            }
            if by_itself {
                log::debug!("{page:?} took the keyboard");
                send_page(page, PageEvent::TookKeyboard);
            }
        }
    }
}

wrap_download_handler! {
    struct PageDownloads {
        page: PageId,
    }

    impl DownloadHandler {
        /// Chromium asks whether the page may give a file at all, before
        /// anything else. It may: where the file goes is asked next.
        fn can_download(
            &self,
            _browser: Option<&mut Browser>,
            _url: Option<&CefString>,
            _request_method: Option<&CefString>,
        ) -> c_int {
            1
        }

        /// A page gives a file to keep. The application is asked where it
        /// goes, and answers later: see `Op::SaveDownload`.
        fn on_before_download(
            &self,
            browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            suggested_name: Option<&CefString>,
            callback: Option<&mut BeforeDownloadCallback>,
        ) -> c_int {
            let (Some(item), Some(callback)) = (download_item, callback) else {
                return 0;
            };
            let page_url = browser
                .as_deref()
                .and_then(Browser::main_frame)
                .map(|frame| CefString::from(&frame.url()).to_string())
                .unwrap_or_default();
            if extensions::is_from_web_store(&CefString::from(&item.original_url()).to_string(), &page_url) {
                log::debug!("the extension asked in {page_url} is left to Chrome to add");
                return 0;
            }
            let id = DownloadId(item.id());
            state(|state| {
                state.downloads.entry(id).or_default().place = Some(callback.clone());
            });
            // What the page shows is where its last document came from: a
            // page that has shown none has no such address, or a blank one.
            // A page whose load failed is on the address that failed, which
            // Chromium's document about it does not give.
            let page = self.page;
            let failed = state(|state| Some(state.pages.get(&page)?.failed.as_ref()?.url.clone()));
            let page_shows = failed
                .or_else(|| {
                    let frame = browser.and_then(|browser| browser.main_frame())?;
                    Some(CefString::from(&frame.url()).to_string())
                })
                .filter(|url| !url.is_empty() && url != "about:blank");
            send(Event::Download(
                id,
                DownloadEvent::Asked {
                    page: self.page,
                    url: CefString::from(&item.url()).to_string(),
                    name: suggested_name.map(ToString::to_string).unwrap_or_default(),
                    page_shows,
                },
            ));
            // Handled here: Chromium shows nothing of its own.
            1
        }

        /// Chromium tells how a download goes, from before it asks where
        /// the file goes until after it has ended.
        fn on_download_updated(
            &self,
            _browser: Option<&mut Browser>,
            download_item: Option<&mut DownloadItem>,
            callback: Option<&mut DownloadItemCallback>,
        ) {
            let Some(item) = download_item else {
                return;
            };
            let id = DownloadId(item.id());
            let broke = (item.is_interrupted() != 0).then(|| item.interrupt_reason());
            let end = if item.is_complete() != 0 {
                Some(DownloadEnd::Saved)
            } else if item.is_canceled() != 0 {
                Some(DownloadEnd::Cancelled)
            } else if let Some(reason) = broke.filter(|reason| !can_go_on(*reason)) {
                log::warn!("a download broke for good: {reason:?}");
                Some(DownloadEnd::Failed)
            } else {
                None
            };
            let halt = if broke.is_some() {
                Some(Halt::Interrupted)
            } else if item.is_paused() != 0 {
                Some(Halt::Paused)
            } else {
                None
            };
            // What the application knows of the download, whether it asked
            // to stop it before there was a way to, and whether it is told
            // that it halted: once each time it does.
            let (known, placed, stop_now, newly_halted) = state(|state| {
                if end.is_some() {
                    let known = state.downloads.remove(&id);
                    return (known.is_some(), true, false, false);
                }
                let Some(download) = state.downloads.get_mut(&id) else {
                    // Not asked for yet: `on_before_download` comes first
                    // for the application.
                    return (false, false, false, false);
                };
                let first = download.stop.is_none();
                download.stop = callback.as_deref().cloned();
                let newly_halted = halt.is_some() && download.halted != halt;
                download.halted = halt;
                (
                    true,
                    download.place.is_none(),
                    download.cancelled && first,
                    newly_halted,
                )
            });
            if let Some(callback) = callback {
                // One that broke for good keeps nothing of what arrived.
                if stop_now || (end == Some(DownloadEnd::Failed) && broke.is_some()) {
                    callback.cancel();
                }
            }
            if !known {
                return;
            }
            match (end, halt) {
                (Some(end), _) => send(Event::Download(id, DownloadEvent::Ended(end))),
                (None, Some(halt)) if newly_halted => {
                    if let Some(reason) = broke {
                        log::info!("a download broke and can go on: {reason:?}");
                    }
                    send(Event::Download(
                        id,
                        match halt {
                            Halt::Paused => DownloadEvent::Paused,
                            Halt::Interrupted => DownloadEvent::Interrupted,
                        },
                    ));
                }
                // Nothing arrives before the application said where to.
                (None, None) if placed => send(Event::Download(
                    id,
                    DownloadEvent::Received {
                        bytes: u64::try_from(item.received_bytes()).unwrap_or(0),
                        // Chromium says 0 for a size the server did not give.
                        of: u64::try_from(item.total_bytes()).ok().filter(|&of| of > 0),
                        per_second: u64::try_from(item.current_speed()).unwrap_or(0),
                    },
                )),
                _ => {}
            }
        }
    }
}

wrap_find_handler! {
    struct PageFind {
        page: PageId,
    }

    impl FindHandler {
        /// Chromium tells what it has found as it goes through the page.
        fn on_find_result(
            &self,
            _browser: Option<&mut Browser>,
            identifier: c_int,
            count: c_int,
            _selection_rect: Option<&cef::Rect>,
            active_match_ordinal: c_int,
            final_update: c_int,
        ) {
            log::debug!(
                "{:?} found {count}, at {active_match_ordinal} (search {identifier}, final: {final_update})",
                self.page
            );
            let (current, total) = found(count, active_match_ordinal);
            send_page(self.page, PageEvent::Found { current, total });
        }
    }
}

/// What a find result says, as counts: Chromium says -1 for what it does
/// not know yet.
fn found(count: c_int, active: c_int) -> (u32, u32) {
    let total = u32::try_from(count).unwrap_or(0);
    (u32::try_from(active).unwrap_or(0).min(total), total)
}

wrap_life_span_handler! {
    struct PageLifeSpan {
        page: PageId,
    }

    impl LifeSpanHandler {
        /// A page that asks for a new window gets a new tab instead, which
        /// the application opens: the engine never makes windows of its own.
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: c_int,
            target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut c_int>,
        ) -> c_int {
            if let Some(url) = target_url.map(CefString::to_string).filter(|url| !url.is_empty()) {
                send_page(self.page, opened(url, target_disposition, user_gesture != 0));
            }
            1
        }

        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(mut browser) = browser.cloned() else { return };
            let page = self.page;
            // Until the page says what it shows, the canvas of a document
            // that names no background.
            paint_behind(&mut browser, DOCUMENT_BACKGROUND);
            let answers = browser.host().and_then(|host| {
                host.add_dev_tools_message_observer(Some(&mut PageAnswers::new(page)))
            });
            let held = clearing::holds_pages();
            let wanted = state(|state| {
                state.live_browsers += 1;
                let entry = state.pages.get_mut(&page)?;
                if let Storage::Separate(id) = entry.storage {
                    state.separate_browsers.insert(browser.identifier(), id);
                }
                entry.browser = Some(browser.clone());
                entry.answers = answers;
                Some((
                    if held { None } else { entry.pending_url.take() },
                    state.keyboard == Some(page),
                    state.look.scheme,
                    entry.muted,
                ))
            });
            let Some((pending_url, has_keyboard, scheme, muted)) = wanted else {
                // The page was closed while CEF was creating its browser.
                if let Some(host) = browser.host() {
                    host.close_browser(1);
                }
                return;
            };
            lay_out();
            // CEF shows the window of a page in Chrome's style once this
            // returns, whatever it was asked for: one made in the background
            // would lie over the others at CEF's own size, unseen for it does
            // not draw, and take the mouse. It is hidden again after that,
            // and one the application gave the keyboard to takes it then.
            ask(Op::Made(page));
            if scheme != ColorScheme::System {
                prefer_scheme(&browser, scheme);
            }
            if muted {
                playing::mute(&browser, true);
            }
            if let Some(url) = pending_url {
                load(&browser, &url);
            }
            if has_keyboard && let Some(host) = browser.host() {
                host.set_focus(1);
            }
        }

        /// A browser is ready to close. Left to itself, CEF would now ask the
        /// top-level window to close, as if the browser were the whole
        /// application. The engine closes only the page: it takes the closing
        /// upon itself and destroys the browser's own window, from the pump
        /// rather than from inside this call.
        fn do_close(&self, browser: Option<&mut Browser>) -> c_int {
            let host = browser.and_then(|browser| browser.host());
            // The tools of a page that goes have nothing left to show.
            if let Some(host) = &host {
                host.close_dev_tools();
            }
            let window = host.map(|host| platform::window_of(&host) as isize);
            if let Some(window) = window.filter(|window| *window != 0) {
                state(|state| state.doomed_windows.push(window));
                wake_now();
            }
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            let page = self.page;
            let closed = browser.as_ref().map(|browser| browser.identifier());
            let left_storage = state(|state| {
                closed.and_then(|closed| state.separate_browsers.remove(&closed))
            });
            let gone = state(|state| {
                state.live_browsers = state.live_browsers.saturating_sub(1);
                // The entry is still there when the window was destroyed from
                // outside, with the host window. A page reopened under the
                // same id has another browser and is left alone.
                let same_browser = match (state.pages.get(&page), browser) {
                    (Some(Page { browser: Some(known), .. }), Some(closing)) => {
                        known.identifier() == closing.identifier()
                    }
                    _ => false,
                };
                if same_browser {
                    state.pages.remove(&page);
                }
                same_browser
            });
            if gone {
                platform::page_gone(page);
                login_forms::closed(page);
                crate::passkeys::forget(page);
                playing::forget(page, true);
                leave_storages();
                refuse_permissions(|pending| pending.page == page);
                cancel_sign_ins(|pending| pending.page == page);
                end_dialogs(|pending| pending.page == page);
                // Not one the application closed: it is told.
                send_page(page, PageEvent::Closed);
            } else if left_storage.is_some() {
                // The last browser of a storage forgotten may be this one.
                leave_storages();
            }
        }
    }
}

/// Has the page of `host` give the screen back, when it has it. The area
/// it is shown in changes with that.
fn leave_full_screen(host: &BrowserHost) {
    if host.is_fullscreen() != 0 {
        host.exit_fullscreen(1);
    }
}

wrap_display_handler! {
    struct PageDisplay {
        page: PageId,
    }

    impl DisplayHandler {
        /// Chromium sizes the content to the page's window and no more: the
        /// application is who makes that window fill the screen.
        fn on_fullscreen_mode_change(&self, _browser: Option<&mut Browser>, fullscreen: c_int) {
            send_page(self.page, PageEvent::FullScreen(fullscreen != 0));
        }

        /// Video is the camera or the screen, audio the microphone or the
        /// sound of the computer.
        fn on_media_access_change(
            &self,
            _browser: Option<&mut Browser>,
            has_video_access: c_int,
            has_audio_access: c_int,
        ) {
            send_page(
                self.page,
                PageEvent::Capturing {
                    video: has_video_access != 0,
                    audio: has_audio_access != 0,
                },
            );
        }

        fn on_title_change(&self, browser: Option<&mut Browser>, title: Option<&CefString>) {
            let title = title.map(CefString::to_string).unwrap_or_default();
            let page = self.page;
            // What Chromium calls its own document about a failed load is
            // no title of the page's.
            let failed = state(|state| state.pages.get(&page).is_some_and(|page| page.failed.is_some()));
            if !failed {
                send_page(page, PageEvent::Title(title));
            }
            // A page tells nobody when its colours change. It is asked at the
            // moments it is most likely to have changed them: as it loads,
            // and when it changes what it calls itself.
            if let Some(browser) = browser {
                ask_background(browser);
            }
        }

        fn on_address_change(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            url: Option<&CefString>,
        ) {
            if frame.is_some_and(|frame| frame.is_main() != 0) {
                let url = url.map(CefString::to_string).unwrap_or_default();
                let page = self.page;
                let told = state(|state| {
                    let failed = state.pages.get(&page).and_then(|page| page.failed.as_ref());
                    is_told(&url, failed)
                });
                if told {
                    let entry = browser.and_then(|browser| shown_entry(browser));
                    send_page(page, PageEvent::Url(told_as(url, entry)));
                }
            }
        }

        /// Chromium tells the address of the link under the pointer, and an
        /// empty one when the pointer leaves it.
        fn on_status_message(&self, _browser: Option<&mut Browser>, value: Option<&CefString>) {
            let value = value.map(CefString::to_string).filter(|value| !value.is_empty());
            send_page(self.page, PageEvent::LinkHovered(value));
        }

        fn on_loading_progress_change(&self, browser: Option<&mut Browser>, progress: f64) {
            send_page(self.page, PageEvent::Progress(progress as f32));
            if let Some(browser) = browser {
                ask_background(browser);
            }
        }

        fn on_favicon_urlchange(
            &self,
            browser: Option<&mut Browser>,
            icon_urls: Option<&mut CefStringList>,
        ) {
            // The list is read by taking it: a clone of it reads as empty.
            let url = icon_urls.and_then(|urls| std::mem::take(urls).into_iter().next());
            let host = browser.and_then(|browser| browser.host());
            log::debug!("{:?} names its icon: {url:?}", self.page);
            // Some pages name their icon again and again, as they are resized
            // for one. The same address is the same icon.
            let page = self.page;
            let known = state(|state| {
                let Some(entry) = state.pages.get_mut(&page) else {
                    return true;
                };
                let known = entry.icon_url == url;
                entry.icon_url.clone_from(&url);
                known
            });
            if known {
                return;
            }
            if let (Some(url), Some(host)) = (url, host) {
                // Fetched by the engine like the page's other resources: it
                // goes through the same cache, cookies and blocking.
                let mut downloaded = IconDownloaded::new(self.page);
                host.download_image(Some(&CefString::from(url.as_str())), 1, 64, 0, Some(&mut downloaded));
            }
        }
    }
}

wrap_download_image_callback! {
    struct IconDownloaded {
        page: PageId,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: c_int,
            image: Option<&mut Image>,
        ) {
            let Some(image) = image else {
                log::debug!("the icon of {:?} was not fetched: status {http_status_code}", self.page);
                // Not known after all: the page may name it again.
                let page = self.page;
                state(|state| {
                    if let Some(entry) = state.pages.get_mut(&page) {
                        entry.icon_url = None;
                    }
                });
                return;
            };
            let (mut width, mut height) = (0, 0);
            let Some(png) = image.as_png(1., 1, Some(&mut width), Some(&mut height)) else {
                log::debug!("the icon of {:?} could not be read as an image", self.page);
                return;
            };
            let mut bytes = vec![0u8; png.size()];
            let read = png.data(Some(&mut bytes), 0);
            bytes.truncate(read);
            log::debug!("the icon of {:?}: {width}x{height}, {read} bytes", self.page);
            if !bytes.is_empty() {
                send_page(self.page, PageEvent::Icon(bytes));
            }
        }
    }
}

wrap_download_image_callback! {
    struct ImageOfPageRead {
        id: FetchId,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: c_int,
            image: Option<&mut Image>,
        ) {
            let bitmap = image.and_then(|image| bitmap_of(image));
            if bitmap.is_none() {
                log::debug!("an image of a page was not read: status {http_status_code}");
            }
            send(Event::ImageOfPage(self.id, bitmap));
        }
    }
}

/// The points of an image CEF read, as they are drawn at its own size.
fn bitmap_of(image: &Image) -> Option<crate::Bitmap> {
    let (mut width, mut height) = (0, 0);
    let points = image.as_bitmap(
        1.,
        ColorType::RGBA_8888,
        AlphaType::POSTMULTIPLIED,
        Some(&mut width),
        Some(&mut height),
    )?;
    let mut rgba = vec![0u8; points.size()];
    let read = points.data(Some(&mut rgba), 0);
    let (width, height) = (u32::try_from(width).ok()?, u32::try_from(height).ok()?);
    let whole = read == rgba.len() && read as u64 == u64::from(width) * u64::from(height) * 4;
    (whole && read > 0).then_some(crate::Bitmap {
        width,
        height,
        rgba,
    })
}

wrap_load_handler! {
    struct PageLoad {
        page: PageId,
    }

    impl LoadHandler {
        fn on_loading_state_change(
            &self,
            browser: Option<&mut Browser>,
            is_loading: c_int,
            can_go_back: c_int,
            can_go_forward: c_int,
        ) {
            if let Some(browser) = browser {
                ask_background(browser);
            }
            let page = self.page;
            let loading = is_loading != 0;
            // A page whose load failed may load again and get nothing for
            // it: it was stopped, or what came is a file to keep. The
            // application heard that it loads, which ended the failure for
            // it, and is told that the failure stands.
            let stands = state(|state| {
                let failed = state.pages.get_mut(&page)?.failed.as_mut()?;
                failed
                    .stands_after(loading)
                    .then(|| (failed.url.clone(), failed.failure))
            });
            if let Some((url, failure)) = stands {
                send_page(page, PageEvent::LoadFailed { url, failure });
            }
            send_page(page, PageEvent::Load {
                loading,
                can_go_back: can_go_back != 0,
                can_go_forward: can_go_forward != 0,
            });
        }

        /// Another document takes its place, in the page or in a frame of
        /// it. In the page, what the one before asked permission for is
        /// over: CEF says so itself, except for the camera, the microphone
        /// and the screen. In both, this is the first the engine hears of
        /// the document, so the soonest it can hide anything in it.
        fn on_load_start(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            _transition_type: TransitionType,
        ) {
            let Some(frame) = frame else { return };
            let main = frame.is_main() != 0;
            let page = self.page;
            if main {
                // A page that had stopped working works again from here,
                // and one whose load had failed has a document of its own.
                state(|state| {
                    if let Some(entry) = state.pages.get_mut(&page) {
                        entry.has_document = true;
                        entry.stopped = false;
                        entry.failed = None;
                    }
                });
                leave_document(page);
                send_page(page, PageEvent::NewDocument);
            }
            if !main {
                playing::frame_loads(page, frame);
            }
            if let Some(browser) = browser {
                hide_in(page, browser, frame, main);
            }
            if main {
                run_scripts_in(page, frame);
            }
        }

        /// A load failed or was given up, in the page or in a frame of it.
        /// For the page, Chromium has by now put a document of its own in
        /// the place of the one that did not come, and the page is on the
        /// address that failed: see `PageEvent::LoadFailed` for what
        /// becomes of the page here. No `on_load_start` comes for that
        /// document.
        fn on_load_error(
            &self,
            browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            error_code: Errorcode,
            error_text: Option<&CefString>,
            failed_url: Option<&CefString>,
        ) {
            // What a frame could not load is missing from a page that is
            // there all the same.
            if !frame.is_some_and(|frame| frame.is_main() != 0) {
                return;
            }
            let url = failed_url.map(CefString::to_string).unwrap_or_default();
            // The engine itself refused it, which Chromium tells as a load
            // given up: see `privacy::is_kept_from`.
            let kept_from = privacy::is_kept_from(&url)
                && matches!(error_code, Errorcode::ABORTED | Errorcode::BLOCKED_BY_CLIENT);
            // Given up, not failed: the load was stopped, another took its
            // place, or what came is a file to keep. The page is as it was.
            if error_code == Errorcode::ABORTED && !kept_from {
                return;
            }
            let page = self.page;
            let failure = if kept_from {
                LoadFailure::NotSecure
            } else {
                load_failure(error_code)
            };
            // A browser the application closed says nothing more, also when
            // its page was opened again since, with another browser.
            let ours = state(|state| {
                let Some(entry) = state.pages.get_mut(&page) else {
                    return false;
                };
                let ours = match (&entry.browser, &browser) {
                    (Some(known), Some(failing)) => known.identifier() == failing.identifier(),
                    _ => false,
                };
                if ours {
                    entry.failed = Some(Failed::new(url.clone(), failure));
                }
                ours
            });
            if !ours {
                return;
            }
            log::warn!(
                "{page:?} could not be loaded: {} (code {})",
                error_text.map(CefString::to_string).unwrap_or_default(),
                error_code.get_raw()
            );
            log::debug!("{page:?} was to load {url}");
            // The document before is gone, and what it was asked with it.
            // Dropped here, out of the state.
            drop(forget_naming(page));
            leave_document(page);
            send_page(page, PageEvent::LoadFailed { url, failure });
        }
    }
}

/// The document a page showed gives way, to another or to none: what it
/// asked the user and was not answered is over. CEF says so itself of what
/// it asked permission for, except for the camera, the microphone and the
/// screen.
fn leave_document(page: PageId) {
    login_forms::forget(page);
    crate::passkeys::forget(page);
    playing::forget(page, false);
    let over = refuse_permissions(|pending| {
        pending.page == page && matches!(pending.reply, PermissionReply::Media { .. })
    });
    for request in over {
        send_page(page, PageEvent::PermissionWithdrawn(request));
    }
    // Whoever asked the user to sign in asked the document before, or what
    // was on its way to take its place.
    withdraw_sign_ins(page);
}

/// Why a load failed, from what Chromium calls the error. Chromium tells
/// hundreds apart, most of which say nothing to a person: those a person
/// can do something about have a reason of their own.
fn load_failure(error: Errorcode) -> LoadFailure {
    match error {
        Errorcode::INTERNET_DISCONNECTED => LoadFailure::NoConnection,
        Errorcode::NAME_NOT_RESOLVED | Errorcode::NAME_RESOLUTION_FAILED => {
            LoadFailure::UnknownName
        }
        Errorcode::CONNECTION_REFUSED => LoadFailure::Refused,
        Errorcode::TIMED_OUT | Errorcode::CONNECTION_TIMED_OUT => LoadFailure::TimedOut,
        // The second is a certificate that is in order, and not the one
        // Chromium was told to expect of that site.
        error
            if is_certificate_error(error)
                || error == Errorcode::SSL_PINNED_KEY_NOT_IN_CERT_CHAIN =>
        {
            LoadFailure::Untrusted
        }
        Errorcode::UNSAFE_PORT
        | Errorcode::INVALID_URL
        | Errorcode::ADDRESS_INVALID
        | Errorcode::UNKNOWN_URL_SCHEME
        | Errorcode::DISALLOWED_URL_SCHEME
        | Errorcode::UNSAFE_REDIRECT
        // Nothing of the application's refuses the page itself: it is not
        // asked about it (see `kind_of`). Should Chromium ever say this of
        // a page, it is an address the browser did not go to.
        | Errorcode::BLOCKED_BY_CLIENT
        | Errorcode::BLOCKED_BY_ADMINISTRATOR => LoadFailure::NotAllowed,
        _ => LoadFailure::Other,
    }
}

/// Whether an error is about the certificate of who answered. Chromium
/// numbers those in one run, down to `CERT_END`, which is none of them.
fn is_certificate_error(error: Errorcode) -> bool {
    let first = Errorcode::CERT_COMMON_NAME_INVALID.get_raw();
    let past_last = Errorcode::CERT_END.get_raw();
    (past_last + 1..=first).contains(&error.get_raw())
}

/// A page's request for permission, waiting for the application's answer.
struct PendingPermission {
    page: PageId,
    reply: PermissionReply,
}

/// How CEF takes the answer. It asks in two ways: in one for the camera, the
/// microphone and the screen, in the other for everything else.
enum PermissionReply {
    Media {
        callback: MediaAccessCallback,
        /// What was asked for, as CEF said it.
        asked: u32,
    },
    Prompt {
        callback: PermissionPromptCallback,
        /// CEF's own name for the request, by which it says when it is over.
        prompt: u64,
        /// Who asked, as CEF named them.
        origin: String,
    },
}

impl PermissionReply {
    /// Gives CEF the answer. CEF may call the handlers back from in here,
    /// so this is not for inside `state`.
    fn give(self, answer: PermissionAnswer) {
        match self {
            PermissionReply::Media { callback, asked } => match media_grant(asked, answer) {
                Some(granted) => callback.cont(granted),
                None => callback.cancel(),
            },
            PermissionReply::Prompt {
                callback, origin, ..
            } => {
                callback.cont(prompt_result(answer));
                // Chromium counts the times a prompt was put off, and after
                // a few refuses by itself for a week. Putting off decides
                // nothing here: the count is not kept.
                if answer == PermissionAnswer::NotNow {
                    forgive(&origin);
                }
            }
        }
    }
}

/// What CEF is to grant of the media a page asked for: all of it, since CEF
/// takes no less, or `None` to grant nothing.
fn media_grant(asked: u32, answer: PermissionAnswer) -> Option<u32> {
    (answer == PermissionAnswer::Allow).then_some(asked)
}

/// An answer as CEF's prompts take it. A page is always told something:
/// what CEF calls ignoring could leave it waiting.
fn prompt_result(answer: PermissionAnswer) -> PermissionRequestResult {
    match answer {
        PermissionAnswer::Allow => PermissionRequestResult::ACCEPT,
        PermissionAnswer::Refuse => PermissionRequestResult::DENY,
        PermissionAnswer::NotNow => PermissionRequestResult::DISMISS,
    }
}

/// What a bit of CEF's that has no name here is told as. It is granted with
/// the rest of what a page asks, so the user must hear of it.
const UNNAMED_PERMISSION: &str = "use a feature this browser doesn't recognize";

/// What a page asks for when it asks for media, from CEF's bits.
fn media_permissions(asked: u32) -> Vec<Permission> {
    use MediaAccessPermissionTypes as Media;
    permissions_in(
        asked,
        [
            (Media::DEVICE_VIDEO_CAPTURE.get_raw(), Permission::Camera),
            (
                Media::DEVICE_AUDIO_CAPTURE.get_raw(),
                Permission::Microphone,
            ),
            (
                Media::DESKTOP_VIDEO_CAPTURE.get_raw(),
                Permission::ScreenCapture,
            ),
            (
                Media::DESKTOP_AUDIO_CAPTURE.get_raw(),
                Permission::ScreenCapture,
            ),
        ],
    )
}

/// What a page asks for in a prompt, from CEF's bits.
fn prompt_permissions(asked: u32) -> Vec<Permission> {
    use Permission::Other;
    use PermissionRequestTypes as Prompt;
    permissions_in(
        asked,
        [
            (Prompt::CAMERA_STREAM.get_raw(), Permission::Camera),
            (Prompt::MIC_STREAM.get_raw(), Permission::Microphone),
            (Prompt::GEOLOCATION.get_raw(), Permission::Location),
            (Prompt::NOTIFICATIONS.get_raw(), Permission::Notifications),
            (Prompt::CLIPBOARD.get_raw(), Permission::Clipboard),
            (
                Prompt::CAMERA_PAN_TILT_ZOOM.get_raw(),
                Other("move and zoom your camera"),
            ),
            (
                Prompt::CAPTURED_SURFACE_CONTROL.get_raw(),
                Other("scroll and zoom a tab you share"),
            ),
            (
                Prompt::FILE_SYSTEM_ACCESS.get_raw(),
                Other("read and change files on this computer"),
            ),
            (
                Prompt::LOCAL_FONTS.get_raw(),
                Other("see the fonts installed on this computer"),
            ),
            (
                Prompt::DISK_QUOTA.get_raw(),
                Other("store large amounts of data on this computer"),
            ),
            (
                Prompt::MULTIPLE_DOWNLOADS.get_raw(),
                Other("download multiple files"),
            ),
            (
                Prompt::LOCAL_NETWORK.get_raw(),
                Other("access devices on your local network"),
            ),
            (
                Prompt::LOCAL_NETWORK_ACCESS_DEPRECATED.get_raw(),
                Other("access devices on your local network"),
            ),
            (
                Prompt::LOOPBACK_NETWORK.get_raw(),
                Other("access apps running on this computer"),
            ),
            (
                Prompt::MIDI_SYSEX.get_raw(),
                Other("control your MIDI devices"),
            ),
            (Prompt::SENSORS.get_raw(), Other("use motion sensors")),
            (
                Prompt::IDLE_DETECTION.get_raw(),
                Other("know when you're using this computer"),
            ),
            (
                Prompt::KEYBOARD_LOCK.get_raw(),
                Other("capture all keys you press, including system shortcuts"),
            ),
            (
                Prompt::POINTER_LOCK.get_raw(),
                Other("lock and hide your mouse pointer"),
            ),
            (
                Prompt::WINDOW_MANAGEMENT.get_raw(),
                Other("manage windows on all your displays"),
            ),
            (
                Prompt::STORAGE_ACCESS.get_raw(),
                Other("use its cookies on another site"),
            ),
            (
                Prompt::TOP_LEVEL_STORAGE_ACCESS.get_raw(),
                Other("let an embedded site use its own cookies"),
            ),
            (
                Prompt::IDENTITY_PROVIDER.get_raw(),
                Other("sign you in with another site's account"),
            ),
            (
                Prompt::PROTECTED_MEDIA_IDENTIFIER.get_raw(),
                Other("identify this computer to play protected content"),
            ),
            (
                Prompt::REGISTER_PROTOCOL_HANDLER.get_raw(),
                Other("handle a type of link"),
            ),
            (
                Prompt::WEB_APP_INSTALLATION.get_raw(),
                Other("install an app"),
            ),
            (
                Prompt::AR_SESSION.get_raw(),
                Other("start an augmented reality session"),
            ),
            (
                Prompt::VR_SESSION.get_raw(),
                Other("start a virtual reality session"),
            ),
            (
                Prompt::HAND_TRACKING.get_raw(),
                Other("track your hand movements"),
            ),
        ],
    )
}

/// One of CEF's flags as the bit it is. The bindings give a flag the type
/// its system's compiler gives a C enumeration, signed or not.
fn flag<Raw: TryInto<u32>>(raw: Raw) -> u32 {
    raw.try_into().unwrap_or(0)
}

/// The permissions whose bit is among `asked`, in the order of `names` and
/// each once. A bit that `names` does not know is told too.
fn permissions_in<Raw: TryInto<u32>>(
    asked: u32,
    names: impl IntoIterator<Item = (Raw, Permission)>,
) -> Vec<Permission> {
    let mut unnamed = asked;
    let mut permissions = Vec::new();
    for (bit, permission) in names {
        let bit = flag(bit);
        unnamed &= !bit;
        if asked & bit != 0 && !permissions.contains(&permission) {
            permissions.push(permission);
        }
    }
    if unnamed != 0 {
        permissions.push(Permission::Other(UNNAMED_PERMISSION));
    }
    permissions
}

/// Tells the application that a page asks for permission, and keeps how to
/// answer until it does. A page that cannot be asked about is refused at
/// once: one the application closed, or one that asks for nothing.
fn ask_permission(
    page: PageId,
    origin: Option<&CefString>,
    permissions: Vec<Permission>,
    reply: PermissionReply,
) {
    let asked = state(|state| {
        if permissions.is_empty() || state.stopped || !state.pages.contains_key(&page) {
            return Err(reply);
        }
        state.last_permission += 1;
        let request = PermissionRequestId(state.last_permission);
        state
            .permissions
            .insert(request, PendingPermission { page, reply });
        Ok(request)
    });
    match asked {
        Ok(request) => {
            let origin = origin.map(CefString::to_string).unwrap_or_default();
            log::debug!("{page:?} asks for {permissions:?} as {origin:?}: {request:?}");
            send_page(
                page,
                PageEvent::PermissionRequested {
                    request,
                    origin,
                    permissions,
                },
            );
        }
        Err(reply) => reply.give(PermissionAnswer::NotNow),
    }
}

/// Ends the requests for permission that `over` picks among those not
/// answered yet: their pages are refused, with nothing kept of it. Says
/// which requests they were.
fn refuse_permissions(over: impl Fn(&PendingPermission) -> bool) -> Vec<PermissionRequestId> {
    let ended: Vec<(PermissionRequestId, PendingPermission)> = state(|state| {
        state
            .permissions
            .extract_if(|_, pending| over(pending))
            .collect()
    });
    ended
        .into_iter()
        .map(|(request, pending)| {
            pending.reply.give(PermissionAnswer::NotNow);
            request
        })
        .collect()
}

/// Who asks the user to sign in, as CEF names them.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Challenge {
    host: String,
    port: u16,
    realm: String,
    proxy: bool,
    unencrypted: bool,
}

impl Challenge {
    /// `address` is the one CEF gives with the request: its scheme says how
    /// the server is reached.
    fn new(address: &str, proxy: bool, host: &str, port: c_int, realm: &str) -> Self {
        Self {
            host: host.to_string(),
            // A port is never outside of these; 0 says it is not known.
            port: u16::try_from(port).unwrap_or(0),
            realm: realm.to_string(),
            proxy,
            unencrypted: proxy || !is_encrypted(address),
        }
    }
}

/// Whether what is sent to `address` is kept from others on the way: only
/// where its scheme says so. An address that cannot be read is not trusted
/// to be.
fn is_encrypted(address: &str) -> bool {
    address.split_once(':').is_some_and(|(scheme, _)| {
        scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("wss")
    })
}

/// A request to sign in, waiting for the application's answer.
struct PendingSignIn {
    page: PageId,
    callback: AuthCallback,
}

impl PendingSignIn {
    /// Gives CEF the answer: who the user is, or nothing. CEF may call the
    /// handlers back from in here, so this is not for inside `state`.
    fn give(self, credentials: Option<Credentials>) {
        match credentials {
            Some(Credentials { name, password }) => self.callback.cont(
                Some(&CefString::from(name.as_str())),
                Some(&CefString::from(password.as_str())),
            ),
            None => self.callback.cancel(),
        }
    }
}

// Sends messages of the developer tools protocol to a page, from CEF's own
// loop rather than from where they were written.
wrap_task! {
    struct SendLater {
        browser: Browser,
        messages: Vec<String>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(host) = self.browser.host() {
                for message in &self.messages {
                    host.send_dev_tools_message(Some(message.as_bytes()));
                }
            }
        }
    }
}

// Brings a request to sign in from CEF's network thread, where it is made,
// to the main thread, where the engine's state is. CEF runs it there from
// its own loop, during a pump.
wrap_task! {
    struct AskSignIn {
        page: PageId,
        challenge: Challenge,
        callback: AuthCallback,
    }

    impl Task {
        fn execute(&self) {
            ask_sign_in(self.page, self.challenge.clone(), self.callback.clone());
        }
    }
}

/// Tells the application that the user is asked to sign in, and keeps how
/// to answer until it does. Who asks a page the application closed is given
/// nothing at once. On the main thread.
fn ask_sign_in(page: PageId, challenge: Challenge, callback: AuthCallback) {
    let asked = state(|state| {
        if state.stopped || !state.pages.contains_key(&page) {
            return Err(callback);
        }
        state.last_sign_in += 1;
        let request = SignInRequestId(state.last_sign_in);
        state
            .sign_ins
            .insert(request, PendingSignIn { page, callback });
        Ok(request)
    });
    match asked {
        Ok(request) => {
            log::debug!("{page:?} is asked to sign in by {challenge:?}: {request:?}");
            let Challenge {
                host,
                port,
                realm,
                proxy,
                unencrypted,
            } = challenge;
            send_page(
                page,
                PageEvent::SignInAsked {
                    request,
                    host,
                    port,
                    realm,
                    proxy,
                    unencrypted,
                },
            );
        }
        Err(callback) => callback.cancel(),
    }
}

/// Ends the requests to sign in that `over` picks among those not answered
/// yet: who asked is given nothing. Says which requests they were.
///
/// CEF does not say when a request is over by itself, as it does for a
/// prompt: one whose page went elsewhere is still here, and giving it
/// nothing does nothing.
fn cancel_sign_ins(over: impl Fn(&PendingSignIn) -> bool) -> Vec<SignInRequestId> {
    let ended: Vec<(SignInRequestId, PendingSignIn)> = state(|state| {
        state
            .sign_ins
            .extract_if(|_, pending| over(pending))
            .collect()
    });
    ended
        .into_iter()
        .map(|(request, pending)| {
            pending.give(None);
            request
        })
        .collect()
}

/// Ends what a page was asked to sign in for, and tells the application,
/// which may be showing it to the user.
fn withdraw_sign_ins(page: PageId) {
    for request in cancel_sign_ins(|pending| pending.page == page) {
        log::debug!("{page:?} is no longer asked to sign in: {request:?}");
        send_page(page, PageEvent::SignInWithdrawn(request));
    }
}

/// A dialog a page put to the user, waiting for the application's answer.
struct PendingDialog {
    page: PageId,
    callback: JsdialogCallback,
}

impl PendingDialog {
    /// Gives CEF the answer, and the page goes on. CEF may call the
    /// handlers back from in here, so this is not for inside `state`.
    fn give(self, answer: DialogAnswer) {
        match answer {
            DialogAnswer::Accept { entered } => self
                .callback
                .cont(1, Some(&CefString::from(entered.as_str()))),
            DialogAnswer::Dismiss => self.callback.cont(0, None),
        }
    }
}

// Has the application put to the user what a page says and asks through the
// browser, in place of the dialogs Chromium draws by itself. Called on the
// main thread.
wrap_jsdialog_handler! {
    struct PageDialogs {
        page: PageId,
    }

    impl JsdialogHandler {
        fn on_jsdialog(
            &self,
            _browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            dialog_type: JsdialogType,
            message_text: Option<&CefString>,
            default_prompt_text: Option<&CefString>,
            callback: Option<&mut JsdialogCallback>,
            _suppress_message: Option<&mut c_int>,
        ) -> c_int {
            let Some(callback) = callback else { return 0 };
            let text = |text: Option<&CefString>| text.map(CefString::to_string).unwrap_or_default();
            let dialog = if dialog_type == JsdialogType::CONFIRM {
                Dialog::Question
            } else if dialog_type == JsdialogType::PROMPT {
                Dialog::Entry {
                    suggested: text(default_prompt_text),
                }
            } else {
                Dialog::Notice
            };
            ask_dialog(
                self.page,
                text(origin_url),
                dialog,
                text(message_text),
                callback.clone(),
            );
            // The application answers, now or later.
            1
        }

        fn on_before_unload_dialog(
            &self,
            browser: Option<&mut Browser>,
            _message_text: Option<&CefString>,
            is_reload: c_int,
            callback: Option<&mut JsdialogCallback>,
        ) -> c_int {
            let Some(callback) = callback else { return 0 };
            let origin = browser
                .and_then(|browser| browser.main_frame())
                .map(|frame| CefString::from(&frame.url()).to_string())
                .unwrap_or_default();
            let page = self.page;
            let (closing, quietly) = state(|state| {
                let Some(entry) = state.pages.get_mut(&page) else {
                    return (false, false);
                };
                if entry.closing && entry.quietly {
                    // It stays: it is no longer closing.
                    entry.closing = false;
                    entry.quietly = false;
                    return (false, true);
                }
                (entry.closing, false)
            });
            if quietly {
                // Nobody is asked: the page stays, and says so.
                log::debug!("{page:?} would ask the user before it closes: it stays open");
                callback.cont(0, None);
                send_page(page, PageEvent::StayedOpen);
                return 1;
            }
            let dialog = Dialog::Leaving(match (closing, is_reload != 0) {
                (true, _) => Leaving::Closing,
                (false, true) => Leaving::Reloading,
                (false, false) => Leaving::Elsewhere,
            });
            ask_dialog(self.page, origin, dialog, String::new(), callback.clone());
            1
        }

        /// The page went elsewhere, or is closing: what it asked has no one
        /// left to hear the answer. Called whether or not it asked anything.
        fn on_reset_dialog_state(&self, _browser: Option<&mut Browser>) {
            withdraw_dialogs(self.page);
        }
    }
}

/// Tells the application of a dialog a page puts to the user, and keeps how
/// to answer until it does. The dialog of a page the application closed is
/// dismissed at once.
fn ask_dialog(
    page: PageId,
    origin: String,
    dialog: Dialog,
    message: String,
    callback: JsdialogCallback,
) {
    let asked = state(|state| {
        if state.stopped || !state.pages.contains_key(&page) {
            return Err(callback);
        }
        state.last_dialog += 1;
        let request = DialogRequestId(state.last_dialog);
        state
            .dialogs
            .insert(request, PendingDialog { page, callback });
        Ok(request)
    });
    match asked {
        Ok(request) => {
            // What the page says is the user's business, not the log's.
            log::debug!("{page:?} puts {dialog:?} to the user: {request:?}");
            send_page(
                page,
                PageEvent::DialogAsked {
                    request,
                    origin,
                    dialog,
                    message,
                },
            );
        }
        Err(callback) => callback.cont(0, None),
    }
}

/// Ends the dialogs that `over` picks among those not answered yet, as if
/// the user had dismissed them. Says which they were.
fn end_dialogs(over: impl Fn(&PendingDialog) -> bool) -> Vec<DialogRequestId> {
    let ended: Vec<(DialogRequestId, PendingDialog)> = state(|state| {
        state
            .dialogs
            .extract_if(|_, pending| over(pending))
            .collect()
    });
    ended
        .into_iter()
        .map(|(request, pending)| {
            pending.give(DialogAnswer::Dismiss);
            request
        })
        .collect()
}

/// Ends the dialogs of a page, and tells the application, which may be
/// showing one to the user.
fn withdraw_dialogs(page: PageId) {
    for request in end_dialogs(|pending| pending.page == page) {
        log::debug!("{page:?} no longer waits on its dialog: {request:?}");
        send_page(page, PageEvent::DialogWithdrawn(request));
    }
}

/// Where Chromium keeps the answer to each thing a prompt can ask (see
/// `prompt_permissions`): the content setting it then answers from by
/// itself, for who asked. `None` where resetting a setting for an origin
/// does not reach the answer.
///
/// The settings are those of Chromium's `RequestTypeToContentSettingsType`.
/// Each must be one Chromium knows as a content setting on this system:
/// asked to set another, it stops the browser. The location has a second
/// setting, kept with how exact it may be, that is not one and that Chromium
/// does not use on a computer yet: it is not here.
const PROMPT_ANSWERS: [(PermissionRequestTypes, Option<ContentSettingTypes>); 29] = {
    use ContentSettingTypes as Setting;
    use PermissionRequestTypes as Prompt;
    [
        (Prompt::CAMERA_STREAM, Some(Setting::MEDIASTREAM_CAMERA)),
        (Prompt::MIC_STREAM, Some(Setting::MEDIASTREAM_MIC)),
        (Prompt::GEOLOCATION, Some(Setting::GEOLOCATION)),
        (Prompt::NOTIFICATIONS, Some(Setting::NOTIFICATIONS)),
        (Prompt::CLIPBOARD, Some(Setting::CLIPBOARD_READ_WRITE)),
        (
            Prompt::CAMERA_PAN_TILT_ZOOM,
            Some(Setting::CAMERA_PAN_TILT_ZOOM),
        ),
        (
            Prompt::CAPTURED_SURFACE_CONTROL,
            Some(Setting::CAPTURED_SURFACE_CONTROL),
        ),
        // Kept with the files the page was given, not as a setting.
        (Prompt::FILE_SYSTEM_ACCESS, None),
        (Prompt::LOCAL_FONTS, Some(Setting::LOCAL_FONTS)),
        // Not kept.
        (Prompt::DISK_QUOTA, None),
        // Kept by what limits the downloads of a page, as this setting.
        (
            Prompt::MULTIPLE_DOWNLOADS,
            Some(Setting::AUTOMATIC_DOWNLOADS),
        ),
        (Prompt::LOCAL_NETWORK, Some(Setting::LOCAL_NETWORK)),
        // What the network was asked as before Chromium told its two
        // halves apart.
        (
            Prompt::LOCAL_NETWORK_ACCESS_DEPRECATED,
            Some(Setting::LOCAL_NETWORK_ACCESS),
        ),
        (Prompt::LOOPBACK_NETWORK, Some(Setting::LOOPBACK_NETWORK)),
        (Prompt::MIDI_SYSEX, Some(Setting::MIDI_SYSEX)),
        (Prompt::SENSORS, Some(Setting::SENSORS)),
        (Prompt::IDLE_DETECTION, Some(Setting::IDLE_DETECTION)),
        (Prompt::KEYBOARD_LOCK, Some(Setting::KEYBOARD_LOCK)),
        (Prompt::POINTER_LOCK, Some(Setting::POINTER_LOCK)),
        (Prompt::WINDOW_MANAGEMENT, Some(Setting::WINDOW_MANAGEMENT)),
        // Kept for a site inside another: one origin does not name it.
        (Prompt::STORAGE_ACCESS, None),
        (Prompt::TOP_LEVEL_STORAGE_ACCESS, None),
        // Kept with the accounts the user signs in with.
        (Prompt::IDENTITY_PROVIDER, None),
        // Among computers, Chromium knows this one on Windows only.
        (
            Prompt::PROTECTED_MEDIA_IDENTIFIER,
            Some(Setting::PROTECTED_MEDIA_IDENTIFIER),
        ),
        // Kept with the kinds of link and who opens them.
        (Prompt::REGISTER_PROTOCOL_HANDLER, None),
        (
            Prompt::WEB_APP_INSTALLATION,
            Some(Setting::WEB_APP_INSTALLATION),
        ),
        (Prompt::AR_SESSION, Some(Setting::AR)),
        (Prompt::VR_SESSION, Some(Setting::VR)),
        (Prompt::HAND_TRACKING, Some(Setting::HAND_TRACKING)),
    ]
};

/// The content settings in which Chromium keeps its answers to what a
/// prompt asked, from CEF's bits: each once, in the order of
/// `PROMPT_ANSWERS`.
fn kept_settings(asked: u32) -> Vec<ContentSettingTypes> {
    let mut settings = Vec::new();
    for (prompt, setting) in PROMPT_ANSWERS {
        if asked & flag(prompt.get_raw()) != 0
            && let Some(setting) = setting
            && !settings.contains(&setting)
        {
            settings.push(setting);
        }
    }
    settings
}

/// Has Chromium forget what it kept about permissions for `origins`: its
/// answers to prompts, and how often each origin's prompts were put off,
/// which it counts to refuse by itself for a week after the third time.
///
/// Each profile the pages use keeps its own: that of the global context,
/// which the pages of the profile's storage share, the private pages' one,
/// and each separate storage's. Permissions are the user's for a site,
/// whichever storage its page is in: all of them forget.
fn forget_permissions(origins: &[String]) {
    let shared = request_context_get_global_context();
    let private = state(|state| state.private_context.clone());
    for context in shared.iter().chain(&private) {
        forget_permissions_in(context, origins);
    }
    storages::forget_permissions(origins);
}

/// Has the profile of `context` forget what it kept about permissions for
/// `origins`: see [`forget_permissions`].
pub(crate) fn forget_permissions_in(context: &RequestContext, origins: &[String]) {
    let settings = kept_settings(u32::MAX);
    // Without an address CEF sets what holds for every origin.
    for origin in origins.iter().filter(|origin| !origin.is_empty()) {
        let origin = CefString::from(origin.as_str());
        // Chromium keeps each of these by who asked alone. The default is
        // no answer: the page that asks next has the application asked.
        for setting in &settings {
            context.set_content_setting(
                Some(&origin),
                Some(&origin),
                *setting,
                ContentSettingValues::DEFAULT,
            );
        }
    }
    for origin in origins {
        forgive_in(context, origin);
    }
}

/// A message came from a frame of `page`. `true` when it was one about
/// its notifications, which the application is told.
fn notification_heard(page: PageId, frame: Option<&Frame>, message: &ProcessMessage) -> bool {
    let text = |text: CefStringUserfree| CefString::from(&text).to_string();
    if text(message.name()) != notifications::REPORT {
        return false;
    }
    let (Some(frame), Some(arguments)) = (frame, message.argument_list()) else {
        return true;
    };
    let Some(report) = notifications::read(&text(arguments.string(0))) else {
        log::debug!("a frame of {page:?} told of a notification in a form not read");
        return true;
    };
    log::debug!("a frame of {page:?} shows or closes a notification");
    let frame_id = text(frame.identifier());
    let event = match report {
        notifications::Report::Shown {
            number,
            title,
            body,
            tag,
        } => PageEvent::Notified(crate::Notification {
            id: crate::NotificationId {
                frame: frame_id,
                number,
            },
            url: text(frame.url()),
            title,
            body,
            tag,
        }),
        notifications::Report::Closed(number) => {
            PageEvent::NotificationClosed(crate::NotificationId {
                frame: frame_id,
                number,
            })
        }
    };
    send_page(page, event);
    true
}

/// Tells the frame of `page` that showed `notification` that the user
/// clicked it. A frame that is gone hears nothing.
fn click_notification(page: PageId, notification: &crate::NotificationId) {
    let Some(frame) = browser_of(page).and_then(|browser| {
        browser.frame_by_identifier(Some(&CefString::from(notification.frame.as_str())))
    }) else {
        return;
    };
    let Some(mut message) = process_message_create(Some(&CefString::from(notifications::CLICK)))
    else {
        return;
    };
    if let Some(list) = message.argument_list() {
        list.set_string(
            0,
            Some(&CefString::from(notification.number.to_string().as_str())),
        );
    }
    frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
}

/// Every request context the pages use, each keeping its own cookies and
/// site settings: the profile's, which the pages of the profile share, and
/// the one of the private pages while there is one. What is set for a
/// site goes to each.
fn every_context() -> Vec<RequestContext> {
    let mut contexts: Vec<RequestContext> =
        request_context_get_global_context().into_iter().collect();
    contexts.extend(state(|state| state.private_context.clone()));
    // Those of separate spaces that Chromium has made; one made later is
    // given the rules as it is (see [`storages::initialized`]).
    contexts.extend(storages::ready_contexts());
    contexts
}

/// Sets Chromium's settings for JavaScript and pop-ups for `origins`, in
/// every request context, and keeps them for those made later.
fn set_site_rules(origins: &[String], rules: SiteRules) {
    let default = SiteRules {
        javascript: true,
        popups: false,
    };
    state(|state| {
        for origin in origins {
            if rules == default {
                state.site_rules.remove(origin);
            } else {
                state.site_rules.insert(origin.clone(), rules);
            }
        }
    });
    for context in every_context() {
        apply_site_rules(&context, origins, rules);
    }
}

/// Gives a request context just made what the user chose for each site.
/// Any context the pages use is to be given them.
pub(crate) fn give_site_rules(context: &RequestContext) {
    let rules: Vec<(String, SiteRules)> = state(|state| {
        state
            .site_rules
            .iter()
            .map(|(origin, rules)| (origin.clone(), *rules))
            .collect()
    });
    for (origin, rules) in rules {
        apply_site_rules(context, &[origin], rules);
    }
}

/// Sets Chromium's settings for JavaScript and pop-ups for `origins` in
/// `context`. A default is set as no setting of the site's own.
fn apply_site_rules(context: &RequestContext, origins: &[String], rules: SiteRules) {
    let javascript = if rules.javascript {
        ContentSettingValues::DEFAULT
    } else {
        ContentSettingValues::BLOCK
    };
    let popups = if rules.popups {
        ContentSettingValues::ALLOW
    } else {
        ContentSettingValues::DEFAULT
    };
    // Without an address CEF sets what holds for every origin.
    for origin in origins.iter().filter(|origin| !origin.is_empty()) {
        let origin = CefString::from(origin.as_str());
        context.set_content_setting(
            Some(&origin),
            Some(&origin),
            ContentSettingTypes::JAVASCRIPT,
            javascript,
        );
        context.set_content_setting(
            Some(&origin),
            Some(&origin),
            ContentSettingTypes::POPUPS,
            popups,
        );
    }
}

/// Keeps the sites where nothing plays by itself, for the pages made from
/// now on, and tells every frame of the pages open: their renderers run
/// what they load next under it.
fn block_autoplay_on(sites: Vec<String>) {
    let said = site_rules::sites_said(&sites);
    let browsers: Vec<Browser> = state(|state| {
        state.autoplay_blocked = sites;
        state
            .pages
            .values()
            .filter_map(|page| page.browser.clone())
            .collect()
    });
    for browser in browsers {
        let mut identifiers = CefStringList::new();
        browser.frame_identifiers(Some(&mut identifiers));
        for identifier in identifiers {
            let Some(frame) =
                browser.frame_by_identifier(Some(&CefString::from(identifier.as_str())))
            else {
                continue;
            };
            let Some(mut message) =
                process_message_create(Some(&CefString::from(site_rules::AUTOPLAY_BLOCKED)))
            else {
                continue;
            };
            if let Some(list) = message.argument_list() {
                list.set_string(0, Some(&CefString::from(said.as_str())));
            }
            frame.send_process_message(ProcessId::RENDERER, Some(&mut message));
        }
    }
}

/// The zoom of `page` now, as a factor: a level is a power of 1.2.
pub fn zoom_now(page: PageId) -> Option<f32> {
    let level = browser_of(page)?.host()?.zoom_level();
    Some(1.2f64.powf(level) as f32)
}

/// Takes away Chromium's count of the prompts `origin` had put off or left
/// unanswered, by which it comes to refuse without asking: in every
/// profile the pages use, which keeps its own count.
fn forgive(origin: &str) {
    let shared = request_context_get_global_context();
    let private = state(|state| state.private_context.clone());
    for context in shared
        .into_iter()
        .chain(private)
        .chain(storages::ready_contexts())
    {
        forgive_in(&context, origin);
    }
}

/// Takes away the count of [`forgive`] in the profile of `context`.
fn forgive_in(context: &RequestContext, origin: &str) {
    // Without an address CEF sets what holds for every origin.
    if origin.is_empty() {
        return;
    }
    let origin = CefString::from(origin);
    // No value takes the count away: Chromium removes it so itself.
    context.set_website_setting(
        Some(&origin),
        Some(&origin),
        ContentSettingTypes::PERMISSION_AUTOBLOCKER_DATA,
        None,
    );
}

// Nothing is granted to a page here: the application is asked, and CEF is
// not left to decide by itself what the engine can answer.
wrap_permission_handler! {
    struct PagePermissions {
        page: PageId,
    }

    impl PermissionHandler {
        /// A page asks for the camera, the microphone or the screen.
        fn on_request_media_access_permission(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut MediaAccessCallback>,
        ) -> c_int {
            // Without a way to answer, the page is left to CEF, which grants
            // nothing by itself to pages made as the engine makes them.
            let Some(callback) = callback.cloned() else { return 0 };
            ask_permission(
                self.page,
                requesting_origin,
                media_permissions(requested_permissions),
                PermissionReply::Media { callback, asked: requested_permissions },
            );
            1
        }

        /// A page asks for anything else.
        fn on_show_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            prompt_id: u64,
            requesting_origin: Option<&CefString>,
            requested_permissions: u32,
            callback: Option<&mut PermissionPromptCallback>,
        ) -> c_int {
            let Some(callback) = callback.cloned() else { return 0 };
            ask_permission(
                self.page,
                requesting_origin,
                prompt_permissions(requested_permissions),
                PermissionReply::Prompt {
                    callback,
                    prompt: prompt_id,
                    origin: requesting_origin
                        .map(CefString::to_string)
                        .unwrap_or_default(),
                },
            );
            1
        }

        /// CEF is done with a prompt: it was answered, or the page went
        /// elsewhere before it was. Only the second is news.
        fn on_dismiss_permission_prompt(
            &self,
            _browser: Option<&mut Browser>,
            prompt_id: u64,
            _result: PermissionRequestResult,
        ) {
            let page = self.page;
            let over: Vec<(PermissionRequestId, PendingPermission)> = state(|state| {
                state
                    .permissions
                    .extract_if(|_, pending| {
                        pending.page == page
                            && matches!(pending.reply, PermissionReply::Prompt { prompt, .. } if prompt == prompt_id)
                    })
                    .collect()
            });
            // CEF has answered the page itself: there is nothing to give it.
            // It counts a prompt left unanswered as it does one put off.
            for (request, unanswered) in over {
                if let PermissionReply::Prompt { origin, .. } = &unanswered.reply {
                    forgive(origin);
                }
                log::debug!("{page:?} no longer waits for {request:?}");
                send_page(page, PageEvent::PermissionWithdrawn(request));
            }
        }
    }
}

// Asks the application about the requests that no page makes: those of a
// site's worker, which serves its pages from the background. Without this
// a site would only have to ask through its worker for what the application
// refuses its pages.
//
// The requests of pages come here as well, once their own `PageRequests`
// let them through: those were asked about, and are left alone.
//
// The handler of a separate storage also hears when Chromium has made its
// profile, which is then given what the engine sets in one.
wrap_request_context_handler! {
    struct WorkerRequests {
        separate: Option<u64>,
    }

    impl RequestContextHandler {
        /// On the main thread, before any browser of the context is made.
        fn on_request_context_initialized(&self, request_context: Option<&mut RequestContext>) {
            if let (Some(id), Some(context)) = (self.separate, request_context) {
                storages::initialized(id, context);
            }
        }

        /// Called on CEF's network thread: nothing here touches the
        /// engine's state.
        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _is_navigation: c_int,
            _is_download: c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut c_int>,
        ) -> Option<ResourceRequestHandler> {
            if browser.is_some() {
                return None;
            }
            let request = request?;
            let filter = FILTER.get()?;
            let kind = kind_of(request.resource_type())?;
            let text = |text: CefStringUserfree| CefString::from(&text).to_string();
            let asked = ResourceRequest {
                page: None,
                load: 0,
                url: text(request.url()),
                // Who asks says its port, which the site the request is
                // made for does not.
                page_url: request_initiator
                    .map(CefString::to_string)
                    .filter(|url| !url.is_empty())
                    .unwrap_or_else(|| text(request.first_party_for_cookies())),
                kind,
            };
            if filter(&asked) {
                return None;
            }
            log::debug!(
                "a worker of {} was refused {:?} {}",
                asked.page_url,
                asked.kind,
                asked.url
            );
            Some(Refusal::new())
        }
    }
}

/// The origins of the pages open in `storage`, as their documents are now.
pub(crate) fn origins_open_in(storage: Storage) -> Vec<String> {
    let browsers: Vec<Browser> = state(|state| {
        state
            .pages
            .values()
            .filter(|page| page.storage == storage)
            .filter_map(|page| page.browser.clone())
            .collect()
    });
    browsers
        .iter()
        .filter_map(|browser| browser.main_frame())
        .filter_map(|frame| {
            let url = CefString::from(&frame.url()).to_string();
            let (scheme, rest) = url.split_once("://")?;
            if scheme != "https" && scheme != "http" {
                return None;
            }
            let host = rest.split(['/', '?', '#']).next()?;
            (!host.is_empty()).then(|| format!("{scheme}://{host}"))
        })
        .collect()
}

/// A hidden page the engine opened for itself, in the separate storage
/// `separate` if one, was made: the engine sees it closed before it shuts
/// down, and does not let go of its storage while it is open.
pub(crate) fn hidden_page_opened(browser: &Browser, separate: Option<u64>) {
    state(|state| {
        state.live_browsers += 1;
        if let Some(id) = separate {
            state.separate_browsers.insert(browser.identifier(), id);
        }
    });
}

/// A hidden page of the engine's closes.
pub(crate) fn hidden_page_closed(browser: &Browser) {
    let left = state(|state| {
        state.live_browsers = state.live_browsers.saturating_sub(1);
        state.separate_browsers.remove(&browser.identifier())
    });
    if left.is_some() {
        leave_storages();
    }
}

/// Where pages keep what they store, with the requests of their sites'
/// workers asked about. It shares everything with CEF's own context, which
/// is the one the engine sets up; only who is asked differs.
fn pages_context() -> Option<RequestContext> {
    let mut shared = request_context_get_global_context()?;
    let mut workers = WorkerRequests::new(None);
    request_context_cef_create_context_shared(Some(&mut shared), Some(&mut workers))
}

/// What asks about the requests of the workers of a storage's sites: that
/// of the separate storage `separate`, or of another.
pub(crate) fn worker_requests(separate: Option<u64>) -> RequestContextHandler {
    WorkerRequests::new(separate)
}

/// Where a page, or a popup over pages, with `storage` keeps what sites
/// store. `None` when there is nowhere: a private or separate one that CEF
/// could not make, or a separate one forgotten.
pub(crate) fn context_of(storage: Storage) -> Option<RequestContext> {
    match storage {
        Storage::Profile => pages_context(),
        Storage::Private => private_context(),
        Storage::Separate(id) => storages::context(id),
    }
}

/// The private pages' storage, if there is one now: none is made for it.
pub(crate) fn private_context_if_any() -> Option<RequestContext> {
    state(|state| state.private_context.clone())
}

/// Where the private pages keep what sites store: in memory, apart from the
/// profile. One for all the private pages open at one time, made for the
/// first of them. The requests of their sites' workers are asked about as
/// everywhere.
fn private_context() -> Option<RequestContext> {
    if let Some(context) = state(|state| state.private_context.clone()) {
        return Some(context);
    }
    // With no place on disk, CEF keeps everything in memory.
    let settings = RequestContextSettings::default();
    let mut workers = WorkerRequests::new(None);
    let context = request_context_create_context(Some(&settings), Some(&mut workers))?;
    log::debug!("private pages have a storage of their own");
    state(|state| state.private_context = Some(context.clone()));
    give_site_rules(&context);
    Some(context)
}

/// Lets go of the storages no page uses that are not wanted any more: the
/// private pages' one, once the application does not keep it, which CEF
/// does away with, and all that was kept there, when the last of their
/// browsers is closed, so that private pages opened later start from
/// nothing; and the separate ones the application forgot, whose folders
/// are deleted (see [`storages::release`]).
fn leave_storages() {
    let left = state(|state| {
        let used = state
            .pages
            .values()
            .any(|page| page.storage == Storage::Private);
        if used || state.private_storage_kept {
            None
        } else {
            state.private_context.take()
        }
    });
    if left.is_some() {
        log::debug!("the private pages' storage is let go");
    }
    // In use by a page, or by a browser that is still closing.
    let in_use: HashSet<u64> = state(|state| {
        state
            .pages
            .values()
            .filter_map(|page| match page.storage {
                Storage::Separate(id) => Some(id),
                _ => None,
            })
            .chain(state.separate_browsers.values().copied())
            .collect()
    });
    storages::release(|id| in_use.contains(&id));
}

wrap_request_handler! {
    struct PageRequests {
        page: PageId,
        loads: Arc<AtomicU32>,
    }

    impl RequestHandler {
        /// Asks the application whether the page may make a request. Called
        /// on CEF's network thread: nothing here touches the engine's state.
        fn resource_request_handler(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _is_navigation: c_int,
            is_download: c_int,
            request_initiator: Option<&CefString>,
            _disable_default_handling: Option<&mut c_int>,
        ) -> Option<ResourceRequestHandler> {
            let request = request?;
            // A page of the browser's own loads its own files.
            if let Some(local) =
                local_files::handler_for(self.page, &CefString::from(&request.url()).to_string())
            {
                return Some(local);
            }
            // The search with an image the user sent the page off with.
            if let Some(form) = crate::forms::handler_for(self.page, request) {
                return Some(form);
            }
            // A page that could not be had over HTTPS is not had over HTTP
            // either, while pages are kept to HTTPS.
            if request.resource_type() == ResourceType::MAIN_FRAME
                && privacy::is_kept_from(&CefString::from(&request.url()).to_string())
            {
                log::debug!("{:?} is kept from loading over HTTP", self.page);
                return Some(Refusal::new());
            }
            // Where the user goes is never refused, but it may be given a
            // cleaner address to go to. That makes a request of its own,
            // which is the one counted and asked about below.
            if let Some(cleaner) = privacy::cleaner_for(request) {
                return Some(cleaner);
            }
            let filter = FILTER.get()?;
            let resource = request.resource_type();
            // A download leaves the page where it is.
            if matches!(resource, ResourceType::MAIN_FRAME) && is_download == 0 {
                self.loads.fetch_add(1, Ordering::Relaxed);
            }
            let kind = kind_of(resource)?;
            let text = |text: CefStringUserfree| CefString::from(&text).to_string();
            // The page in the tab, or failing that who the engine says the
            // request is for.
            let page_url = browser
                .and_then(|browser| browser.main_frame())
                .map(|frame| text(frame.url()))
                .filter(|url| !url.is_empty())
                .or_else(|| Some(text(request.first_party_for_cookies())).filter(|url| !url.is_empty()))
                .or_else(|| request_initiator.map(CefString::to_string))
                .unwrap_or_default();
            let asked = ResourceRequest {
                page: Some(self.page),
                load: self.loads.load(Ordering::Relaxed),
                url: text(request.url()),
                page_url,
                kind,
            };
            if filter(&asked) {
                // The engine handles the request as it would have.
                return None;
            }
            log::debug!("{:?} was refused {:?} {}", self.page, asked.kind, asked.url);
            Some(Refusal::new())
        }

        /// What answered for a page cannot be trusted: its certificate is
        /// not in order. The load goes on only for a site the user chose to
        /// trust anyway; otherwise it fails, and the application says why.
        fn on_certificate_error(
            &self,
            _browser: Option<&mut Browser>,
            cert_error: Errorcode,
            request_url: Option<&CefString>,
            _ssl_info: Option<&mut Sslinfo>,
            callback: Option<&mut Callback>,
        ) -> c_int {
            let url = request_url.map(CefString::to_string).unwrap_or_default();
            let site = trusted_site(&url);
            let trusted = state(|state| state.trusted_anyway.contains(&site));
            match callback {
                Some(callback) if trusted => {
                    log::warn!("{site} goes on despite its certificate: {cert_error:?}");
                    callback.cont();
                    1
                }
                _ => 0,
            }
        }

        /// The page is about to be sent somewhere: by the user, the
        /// application or the page itself. What it was asked to sign in for
        /// is over with where it was going, or with the document it leaves.
        /// A server that sends it on is part of the same journey.
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            user_gesture: c_int,
            is_redirect: c_int,
        ) -> c_int {
            // An app link is not the engine's to load: the page stays where
            // it is, and the application hears of the link. So it is when a
            // server sends the page on to one.
            let (url, link) = request
                .map(|request| {
                    let url = CefString::from(&request.url()).to_string();
                    let method = CefString::from(&request.method()).to_string();
                    // Signed on Windows, unsigned elsewhere: its bits are
                    // what count.
                    #[allow(clippy::unnecessary_cast)]
                    let transition = request.transition_type().get_raw() as u32;
                    let link = links::is_followed_link(
                        transition,
                        &method,
                        user_gesture != 0,
                        is_redirect != 0,
                    );
                    (url, link)
                })
                .unwrap_or_default();
            let main_frame = frame.as_ref().is_some_and(|frame| frame.is_main() != 0);
            // A link out of the part of the web the page keeps to is the
            // application's to open elsewhere.
            if link && main_frame && links::leads_out(self.page, &url) {
                log::debug!("{:?} hands a link out", self.page);
                send_page(self.page, PageEvent::OpenRequested {
                    url,
                    background: false,
                });
                return 1;
            }
            if is_app_link(&url) {
                log::debug!(
                    "{:?} followed an app link (by the user: {}, sent on: {})",
                    self.page,
                    user_gesture != 0,
                    is_redirect != 0
                );
                send_page(self.page, PageEvent::AppLinkFollowed {
                    url,
                    by_user: user_gesture != 0,
                });
                return 1;
            }
            if is_redirect == 0 && main_frame {
                withdraw_sign_ins(self.page);
            }
            // Nothing is decided here: the page goes where it was sent.
            0
        }

        /// A server, or a proxy on the way to it, wants the user to sign in
        /// before it answers. Called on CEF's network thread, so the
        /// request is taken to the main thread, and answered from there
        /// once the application has asked the user: see `ask_sign_in`.
        fn auth_credentials(
            &self,
            _browser: Option<&mut Browser>,
            origin_url: Option<&CefString>,
            is_proxy: c_int,
            host: Option<&CefString>,
            port: c_int,
            realm: Option<&CefString>,
            _scheme: Option<&CefString>,
            callback: Option<&mut AuthCallback>,
        ) -> c_int {
            // Without a way to answer, nothing is given.
            let Some(callback) = callback.cloned() else { return 0 };
            let text = |text: Option<&CefString>| text.map(CefString::to_string).unwrap_or_default();
            let challenge = Challenge::new(
                &text(origin_url),
                is_proxy != 0,
                &text(host),
                port,
                &text(realm),
            );
            let mut task = AskSignIn::new(self.page, challenge, callback);
            // Handled when the main thread will hear of it: CEF then waits
            // for the answer. Otherwise it gives nothing by itself.
            c_int::from(post_task(ThreadId::UI, Some(&mut task)) != 0)
        }

        /// A link the user opened for a new tab, with the middle button or
        /// a modifier.
        fn on_open_urlfrom_tab(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            target_url: Option<&CefString>,
            target_disposition: WindowOpenDisposition,
            user_gesture: c_int,
        ) -> c_int {
            if let Some(url) = target_url.map(CefString::to_string).filter(|url| !url.is_empty()) {
                send_page(self.page, opened(url, target_disposition, user_gesture != 0));
            }
            1
        }

        /// The process that ran the page is gone, and the page was not
        /// being closed: it crashed, ran out of memory or was killed. CEF
        /// keeps the browser, with nothing in it, until it is sent
        /// somewhere: see `PageEvent::StoppedWorking` for what becomes of
        /// the page here.
        fn on_render_process_terminated(
            &self,
            browser: Option<&mut Browser>,
            status: TerminationStatus,
            error_code: c_int,
            error_string: Option<&CefString>,
        ) {
            let page = self.page;
            // A browser the application closed says nothing more, also when
            // its page was opened again since, with another browser.
            let ours = state(|state| {
                let Some(entry) = state.pages.get_mut(&page) else {
                    return false;
                };
                let ours = match (&entry.browser, &browser) {
                    (Some(known), Some(gone)) => known.identifier() == gone.identifier(),
                    _ => false,
                };
                if ours {
                    entry.stopped = true;
                }
                ours
            });
            if !ours {
                return;
            }
            log::warn!(
                "{page:?} stopped working: {status:?}, code {error_code} ({})",
                error_string.map(CefString::to_string).unwrap_or_default()
            );
            // Its document is gone, and what it was asked with it. Dropped
            // here, out of the state.
            drop(forget_naming(page));
            // Chromium may leave what the page asked permission for waiting
            // on a page that will never use the answer.
            for request in refuse_permissions(|pending| pending.page == page) {
                send_page(page, PageEvent::PermissionWithdrawn(request));
            }
            // What it was asked to sign in for had nowhere left to show.
            withdraw_sign_ins(page);
            // Nothing is left to wait for the answer to its dialog.
            withdraw_dialogs(page);
            send_page(page, PageEvent::StoppedWorking(stoppage(status)));
        }
    }
}

/// How a page stopped working, from what CEF says became of its process.
/// CEF tells more apart than a user would: a process that could not start
/// or that the system would not run did not work either.
fn stoppage(status: TerminationStatus) -> Stoppage {
    match status {
        // The second is Chromium ending the process itself, so that the
        // whole browser does not run out.
        TerminationStatus::PROCESS_OOM | TerminationStatus::EVICTED_FOR_MEMORY => {
            Stoppage::OutOfMemory
        }
        TerminationStatus::PROCESS_WAS_KILLED => Stoppage::ClosedFromOutside,
        _ => Stoppage::Failed,
    }
}

wrap_keyboard_handler! {
    struct PageKeyboard {
        page: PageId,
    }

    impl KeyboardHandler {
        /// The page sees keys before the application does. The application's
        /// reserved keys are taken here, before the page can use them.
        fn on_pre_key_event(
            &self,
            browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: platform::KeyEventHandle<'_>,
            _is_keyboard_shortcut: Option<&mut c_int>,
        ) -> c_int {
            let Some(event) = event else { return 0 };
            // What the keys say about the page's menu, should one be asked
            // for next.
            let key = event.windows_key_code;
            match event.type_ {
                KeyEventType::RAWKEYDOWN => {
                    let shift = keys::has_shift(event.modifiers);
                    state(|state| {
                        if let Some(page) = state.pages.get_mut(&self.page) {
                            page.menu_keys.pressed(key, shift);
                        }
                    });
                }
                KeyEventType::KEYUP => {
                    state(|state| {
                        if let Some(page) = state.pages.get_mut(&self.page) {
                            page.menu_keys.released(key, Instant::now());
                        }
                    });
                    return 0;
                }
                _ => return 0,
            }
            let Some(press) = keys::key_press(event.windows_key_code, event.modifiers) else {
                return 0;
            };
            // Escape is the way out of a page that took the whole screen,
            // whatever the page makes of its keys: nobody else is told of it.
            if press == keys::escape() {
                let host = browser.and_then(|browser| browser.host());
                if let Some(host) = host.filter(|host| host.is_fullscreen() != 0) {
                    leave_full_screen(&host);
                    return 1;
                }
            }
            if !state(|state| state.reserved_keys.contains(&press)) {
                return 0;
            }
            send_page(self.page, PageEvent::KeyPressed(press));
            1
        }

        /// Called with a key the page made nothing of. Those the application
        /// asked for when unused are its own from here.
        fn on_key_event(
            &self,
            _browser: Option<&mut Browser>,
            event: Option<&KeyEvent>,
            _os_event: platform::KeyEventHandle<'_>,
        ) -> c_int {
            let Some(event) = event.filter(|event| event.type_ == KeyEventType::RAWKEYDOWN) else {
                return 0;
            };
            let Some(press) = keys::key_press(event.windows_key_code, event.modifiers) else {
                return 0;
            };
            if !state(|state| state.unused_keys.contains(&press)) {
                return 0;
            }
            send_page(self.page, PageEvent::KeyPressed(press));
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_is_counted_from_what_chromium_says() {
        assert_eq!(found(12, 3), (3, 12));
        // Not known yet, or nowhere in the page.
        assert_eq!(found(-1, -1), (0, 0));
        assert_eq!(found(0, 0), (0, 0));
        // The place marked is one of those found.
        assert_eq!(found(2, 5), (2, 2));
    }

    #[test]
    fn a_page_stops_for_one_of_three_reasons() {
        use TerminationStatus as Status;
        assert_eq!(stoppage(Status::PROCESS_CRASHED), Stoppage::Failed);
        assert_eq!(stoppage(Status::ABNORMAL_TERMINATION), Stoppage::Failed);
        // It never ran, or the system would not let it.
        assert_eq!(stoppage(Status::LAUNCH_FAILED), Stoppage::Failed);
        assert_eq!(stoppage(Status::INTEGRITY_FAILURE), Stoppage::Failed);
        assert_eq!(stoppage(Status::PROCESS_OOM), Stoppage::OutOfMemory);
        assert_eq!(stoppage(Status::EVICTED_FOR_MEMORY), Stoppage::OutOfMemory);
        assert_eq!(
            stoppage(Status::PROCESS_WAS_KILLED),
            Stoppage::ClosedFromOutside
        );
    }

    #[test]
    fn a_load_fails_for_a_reason_a_person_can_tell() {
        use Errorcode as Error;
        use LoadFailure as Failure;
        let reasons = [
            (Error::INTERNET_DISCONNECTED, Failure::NoConnection),
            (Error::NAME_NOT_RESOLVED, Failure::UnknownName),
            (Error::NAME_RESOLUTION_FAILED, Failure::UnknownName),
            (Error::CONNECTION_REFUSED, Failure::Refused),
            (Error::CONNECTION_TIMED_OUT, Failure::TimedOut),
            (Error::TIMED_OUT, Failure::TimedOut),
            (Error::UNSAFE_PORT, Failure::NotAllowed),
            (Error::UNKNOWN_URL_SCHEME, Failure::NotAllowed),
            (Error::INVALID_URL, Failure::NotAllowed),
            (Error::BLOCKED_BY_CLIENT, Failure::NotAllowed),
            // What has no reason of its own is still a failure.
            (Error::CONNECTION_RESET, Failure::Other),
            (Error::EMPTY_RESPONSE, Failure::Other),
            (Error::FILE_NOT_FOUND, Failure::Other),
            (Error::SSL_PROTOCOL_ERROR, Failure::Other),
            (Error::FAILED, Failure::Other),
        ];
        for (error, failure) in reasons {
            assert_eq!(load_failure(error), failure, "{error:?}");
        }
    }

    #[test]
    fn every_error_of_a_certificate_is_one_of_trust() {
        use Errorcode as Error;
        for error in [
            Error::CERT_COMMON_NAME_INVALID,
            Error::CERT_DATE_INVALID,
            Error::CERT_AUTHORITY_INVALID,
            Error::CERT_REVOKED,
            Error::CERT_INVALID,
            Error::CERTIFICATE_TRANSPARENCY_REQUIRED,
            Error::CERT_SELF_SIGNED_LOCAL_NETWORK,
            Error::SSL_PINNED_KEY_NOT_IN_CERT_CHAIN,
        ] {
            assert_eq!(load_failure(error), LoadFailure::Untrusted, "{error:?}");
        }
        // The errors numbered around them are about something else.
        for error in [
            Error::CERT_END,
            Error::MULTICAST_NOT_ALLOWED,
            Error::INVALID_RESPONSE,
        ] {
            assert_ne!(load_failure(error), LoadFailure::Untrusted, "{error:?}");
        }
    }

    #[test]
    fn the_source_of_a_page_is_told_at_the_address_that_says_so() {
        let entry = |at: &str, shown: &str| Some((at.to_string(), shown.to_string()));
        let page = "https://a.example/";
        assert_eq!(
            told_as(page.into(), entry(page, "view-source:https://a.example/")),
            "view-source:https://a.example/"
        );
        // A page is told where its document came from, however Chromium
        // would shorten that for show.
        assert_eq!(told_as(page.into(), entry(page, "a.example")), page);
        assert_eq!(told_as(page.into(), None), page);
        // What Chromium keeps is about another address: the page is on its
        // way there, and is not there yet.
        assert_eq!(
            told_as(
                page.into(),
                entry("https://b.example/", "view-source:https://b.example/")
            ),
            page
        );
        // An address that says so already is told as it is.
        let source = "view-source:https://a.example/";
        assert_eq!(told_as(source.into(), entry(page, source)), source);
    }

    #[test]
    fn a_failure_is_told_again_when_loading_again_brings_nothing() {
        let mut failed = Failed::new("https://a.example/".into(), LoadFailure::Refused);
        // The load that failed ends: that was told already.
        assert!(!failed.stands_after(false));
        // Loaded again and stopped, or given a file to keep.
        assert!(!failed.stands_after(true));
        assert!(failed.stands_after(false));
        // Told once.
        assert!(!failed.stands_after(false));
    }

    #[test]
    fn nothing_of_chromiums_own_document_about_a_failure_is_an_address_to_tell() {
        let mut failed = Failed::new("https://a.example/".into(), LoadFailure::Refused);
        assert!(!is_told("chrome-error://chromewebdata/", None));
        assert!(!is_told("chrome-error://chromewebdata/", Some(&failed)));
        // The address that failed, named again for that document.
        assert!(!is_told("https://a.example/", Some(&failed)));
        // A page with nothing failed tells where it is.
        assert!(is_told("https://a.example/", None));
        // Loading again, the page tells where it gets to, also when that is
        // where it failed before.
        failed.stands_after(true);
        assert!(is_told("https://a.example/", Some(&failed)));
        assert!(is_told("https://b.example/", Some(&failed)));
    }

    #[test]
    fn media_is_asked_for_as_the_camera_the_microphone_or_the_screen() {
        use MediaAccessPermissionTypes as Media;
        let bit = |kind: Media| flag(kind.get_raw());
        assert_eq!(
            media_permissions(bit(Media::DEVICE_VIDEO_CAPTURE)),
            [Permission::Camera]
        );
        assert_eq!(
            media_permissions(bit(Media::DEVICE_AUDIO_CAPTURE)),
            [Permission::Microphone]
        );
        // A call asks for both at once.
        assert_eq!(
            media_permissions(bit(Media::DEVICE_AUDIO_CAPTURE) | bit(Media::DEVICE_VIDEO_CAPTURE)),
            [Permission::Camera, Permission::Microphone]
        );
        // The screen and the sound of the computer are one thing to ask.
        assert_eq!(
            media_permissions(
                bit(Media::DESKTOP_VIDEO_CAPTURE) | bit(Media::DESKTOP_AUDIO_CAPTURE)
            ),
            [Permission::ScreenCapture]
        );
        assert_eq!(
            media_permissions(bit(Media::DESKTOP_AUDIO_CAPTURE)),
            [Permission::ScreenCapture]
        );
    }

    #[test]
    fn what_a_prompt_asks_for_is_named_in_one_order() {
        use PermissionRequestTypes as Prompt;
        let bit = |kind: Prompt| flag(kind.get_raw());
        let all_named = bit(Prompt::NOTIFICATIONS)
            | bit(Prompt::CLIPBOARD)
            | bit(Prompt::GEOLOCATION)
            | bit(Prompt::MIC_STREAM)
            | bit(Prompt::CAMERA_STREAM);
        assert_eq!(
            prompt_permissions(all_named),
            [
                Permission::Camera,
                Permission::Microphone,
                Permission::Location,
                Permission::Notifications,
                Permission::Clipboard,
            ]
        );
        assert_eq!(
            prompt_permissions(bit(Prompt::GEOLOCATION)),
            [Permission::Location]
        );
    }

    #[test]
    fn what_has_no_name_of_its_own_is_asked_for_in_words() {
        use PermissionRequestTypes as Prompt;
        let bit = |kind: Prompt| flag(kind.get_raw());
        assert_eq!(
            prompt_permissions(bit(Prompt::MIDI_SYSEX) | bit(Prompt::NOTIFICATIONS)),
            [
                Permission::Notifications,
                Permission::Other("control your MIDI devices")
            ]
        );
        // Two of CEF's bits for the same thing are told once.
        assert_eq!(
            prompt_permissions(
                bit(Prompt::LOCAL_NETWORK) | bit(Prompt::LOCAL_NETWORK_ACCESS_DEPRECATED)
            ),
            [Permission::Other("access devices on your local network")]
        );
    }

    #[test]
    fn a_bit_without_a_name_here_is_still_told() {
        assert_eq!(
            prompt_permissions(1 << 31),
            [Permission::Other(UNNAMED_PERMISSION)]
        );
        let camera = flag(MediaAccessPermissionTypes::DEVICE_VIDEO_CAPTURE.get_raw());
        assert_eq!(
            media_permissions(camera | 1 << 8),
            [Permission::Camera, Permission::Other(UNNAMED_PERMISSION)]
        );
    }

    #[test]
    fn a_page_that_asks_for_nothing_is_said_to_ask_for_nothing() {
        assert!(media_permissions(0).is_empty());
        assert!(prompt_permissions(0).is_empty());
    }

    #[test]
    fn media_is_granted_whole_or_not_at_all() {
        assert_eq!(media_grant(0b11, PermissionAnswer::Allow), Some(0b11));
        assert_eq!(media_grant(0b11, PermissionAnswer::Refuse), None);
        assert_eq!(media_grant(0b11, PermissionAnswer::NotNow), None);
    }

    #[test]
    fn only_allowing_has_a_prompt_accepted() {
        assert_eq!(
            prompt_result(PermissionAnswer::Allow),
            PermissionRequestResult::ACCEPT
        );
        assert_eq!(
            prompt_result(PermissionAnswer::Refuse),
            PermissionRequestResult::DENY
        );
        // Refused without the user having decided.
        assert_eq!(
            prompt_result(PermissionAnswer::NotNow),
            PermissionRequestResult::DISMISS
        );
    }

    #[test]
    fn an_answer_is_forgotten_where_chromium_keeps_it() {
        use ContentSettingTypes as Setting;
        use PermissionRequestTypes as Prompt;
        let bit = |kind: Prompt| flag(kind.get_raw());
        assert_eq!(
            kept_settings(bit(Prompt::GEOLOCATION)),
            [Setting::GEOLOCATION]
        );
        // Several at once, in one order.
        assert_eq!(
            kept_settings(
                bit(Prompt::CLIPBOARD) | bit(Prompt::NOTIFICATIONS) | bit(Prompt::CAMERA_STREAM)
            ),
            [
                Setting::MEDIASTREAM_CAMERA,
                Setting::NOTIFICATIONS,
                Setting::CLIPBOARD_READ_WRITE,
            ]
        );
        // What is asked for in words is kept as well.
        assert_eq!(
            kept_settings(bit(Prompt::MIDI_SYSEX)),
            [Setting::MIDI_SYSEX]
        );
        assert_eq!(
            kept_settings(bit(Prompt::MULTIPLE_DOWNLOADS)),
            [Setting::AUTOMATIC_DOWNLOADS]
        );
        assert!(kept_settings(0).is_empty());
    }

    #[test]
    fn what_a_setting_of_one_origin_does_not_keep_is_left_alone() {
        use ContentSettingTypes as Setting;
        use PermissionRequestTypes as Prompt;
        let bit = |kind: Prompt| flag(kind.get_raw());
        assert!(
            kept_settings(
                bit(Prompt::STORAGE_ACCESS)
                    | bit(Prompt::TOP_LEVEL_STORAGE_ACCESS)
                    | bit(Prompt::FILE_SYSTEM_ACCESS)
                    | bit(Prompt::REGISTER_PROTOCOL_HANDLER)
                    | bit(Prompt::IDENTITY_PROVIDER)
                    | bit(Prompt::DISK_QUOTA)
            )
            .is_empty()
        );
        // Nor a bit without a name here.
        assert!(kept_settings(1 << 31).is_empty());

        let all = kept_settings(u32::MAX);
        // Kept for two sites together, which one origin does not name.
        assert!(!all.contains(&Setting::STORAGE_ACCESS));
        assert!(!all.contains(&Setting::TOP_LEVEL_STORAGE_ACCESS));
        // Not content settings: set as one, they stop Chromium.
        assert!(!all.contains(&Setting::GEOLOCATION_WITH_OPTIONS));
        assert!(!all.contains(&Setting::PERMISSION_AUTOBLOCKER_DATA));
    }

    #[test]
    fn everything_forgotten_is_each_setting_once() {
        let all = kept_settings(u32::MAX);
        assert_eq!(all.len(), 23);
        for (place, setting) in all.iter().enumerate() {
            assert!(
                !all[..place].contains(setting),
                "{setting:?} is reset twice"
            );
        }
    }

    #[test]
    fn each_thing_a_prompt_can_ask_says_where_its_answer_is_kept() {
        for bit in (0..32).map(|place| 1u32 << place) {
            let named = prompt_permissions(bit) != [Permission::Other(UNNAMED_PERMISSION)];
            let placed = PROMPT_ANSWERS
                .iter()
                .filter(|(prompt, _)| flag(prompt.get_raw()) == bit)
                .count();
            assert_eq!(placed, usize::from(named), "bit {bit:#x}");
        }
    }

    #[test]
    fn a_connection_is_encrypted_only_where_its_address_says_so() {
        assert!(is_encrypted("https://example.org/private"));
        assert!(is_encrypted("HTTPS://example.org/"));
        assert!(is_encrypted("wss://example.org/socket"));
        assert!(!is_encrypted("http://example.org/private"));
        assert!(!is_encrypted("ws://example.org/socket"));
        assert!(!is_encrypted("ftp://example.org/file"));
        // Not known, or not an address: not trusted to be.
        assert!(!is_encrypted(""));
        assert!(!is_encrypted("example.org"));
        assert!(!is_encrypted("httpsx://example.org/"));
    }

    #[test]
    fn who_asks_to_sign_in_is_told_as_cef_names_them() {
        assert_eq!(
            Challenge::new(
                "https://example.org/private",
                false,
                "example.org",
                443,
                "Staff"
            ),
            Challenge {
                host: "example.org".to_string(),
                port: 443,
                realm: "Staff".to_string(),
                proxy: false,
                unencrypted: false,
            }
        );
        let plain = Challenge::new("http://example.org:8080/", false, "example.org", 8080, "");
        assert_eq!(plain.port, 8080);
        assert!(plain.realm.is_empty());
        assert!(plain.unencrypted);
    }

    #[test]
    fn a_proxy_is_taken_as_reached_without_encryption() {
        // The address is the one of what was asked for through it, which
        // says nothing of the way to the proxy.
        let proxy = Challenge::new("https://example.org/", true, "proxy.example", 3128, "");
        assert!(proxy.proxy);
        assert!(proxy.unencrypted);
    }

    #[test]
    fn a_port_that_is_none_is_told_as_not_known() {
        let port =
            |port| Challenge::new("https://example.org/", false, "example.org", port, "").port;
        assert_eq!(port(-1), 0);
        assert_eq!(port(70_000), 0);
        assert_eq!(port(65_535), 65_535);
    }

    #[test]
    fn what_the_user_signs_in_with_is_never_written_out() {
        let credentials = Credentials {
            name: "ada".to_string(),
            password: "correct horse".to_string(),
        };
        let written = format!("{credentials:?}");
        assert!(!written.contains("ada"), "{written}");
        assert!(!written.contains("correct"), "{written}");
        // Nor in what the engine logs of what it carries out.
        let op = Op::AnswerSignIn(SignInRequestId(7), Some(credentials));
        let written = format!("{op:?}");
        assert!(written.contains("AnswerSignIn"), "{written}");
        assert!(!written.contains("ada"), "{written}");
        assert!(!written.contains("correct"), "{written}");
    }

    #[test]
    fn a_site_is_named_by_the_start_of_its_addresses() {
        assert_eq!(site_of("https://example.org/a/b?c"), "https://example.org");
        assert_eq!(site_of("https://example.org"), "https://example.org");
        assert_eq!(site_of("about:blank"), "about:blank");
    }

    #[test]
    fn the_application_is_asked_about_resources_and_not_about_the_page() {
        assert_eq!(kind_of(ResourceType::MAIN_FRAME), None);
        assert_eq!(kind_of(ResourceType::SUB_FRAME), Some(ResourceKind::Frame));
        assert_eq!(kind_of(ResourceType::SCRIPT), Some(ResourceKind::Script));
        assert_eq!(kind_of(ResourceType::XHR), Some(ResourceKind::Fetch));
        assert_eq!(kind_of(ResourceType::PING), Some(ResourceKind::Ping));
        assert_eq!(kind_of(ResourceType::PREFETCH), Some(ResourceKind::Other));
    }

    #[test]
    fn a_part_sent_is_found_where_it_begins() {
        assert_eq!(range_starts_at("bytes 500-999/1000"), Some(500));
        assert_eq!(range_starts_at("bytes 0-99/*"), Some(0));
        assert_eq!(range_starts_at(" bytes  42-"), Some(42));
        assert_eq!(range_starts_at("bytes */1000"), None);
        assert_eq!(range_starts_at("items 1-2/3"), None);
    }

    #[test]
    fn a_download_refused_for_good_is_not_taken_up_again() {
        assert!(can_go_on(DownloadInterruptReason::NETWORK_FAILED));
        assert!(can_go_on(DownloadInterruptReason::NETWORK_DISCONNECTED));
        assert!(can_go_on(DownloadInterruptReason::FILE_NO_SPACE));
        assert!(!can_go_on(DownloadInterruptReason::SERVER_FORBIDDEN));
        assert!(!can_go_on(DownloadInterruptReason::USER_CANCELED));
    }
}
