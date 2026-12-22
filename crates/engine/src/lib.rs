//! The web engine behind the browser.
//!
//! The rest of the application knows the engine only through this crate's
//! interface: it asks for pages by [`PageId`], says where they go in its
//! window, and receives what happens in them as [`Event`]s. That the engine
//! is Chromium, embedded with CEF, and that a page is a child window on
//! Windows, stays in here.
//!
//! # How to use it
//!
//! * The executable calls [`run_subprocess`] first thing in `main`: the engine
//!   runs its renderer and utility processes from the same executable.
//! * [`Engine::start`] is called once, on the main thread. Every method of
//!   [`Engine`] must be called on that thread; the type cannot leave it.
//! * A method of [`Engine`] does not act at once. It queues what was asked,
//!   and the engine does it during [`Engine::pump`], in the order asked. So a
//!   method can be called from anywhere in the UI code, including while the UI
//!   toolkit is in the middle of an update. The one exception says so: it
//!   only places a window, which must be done in the frame the application
//!   is drawing.
//! * [`Engine::pump`] is called whenever an [`Event::Wake`] arrives, after the
//!   delay it gives. It must be called from the top of the event loop, not
//!   from inside the UI toolkit's update: the engine dispatches window
//!   messages while it works, and those reach the application's own window.
//!
//! * What a page asks the network for can be refused: see [`RequestFilter`].
//!   Where a tab goes can be given a cleaner address: see
//!   [`AddressCleaner`]. These are the two things the engine asks the
//!   application from its own threads.
//! * Parts of the documents pages show can be kept from showing: see
//!   [`Hider`]. The engine asks it on the application's thread, while it
//!   works in [`Engine::pump`].
//!
//! # What sites are not told
//!
//! The engine starts Chromium with less said about the user than Chromium
//! says when left as it comes, and the application has nothing to do for it:
//!
//! * every request says the user does not want to be sold or shared
//!   (`Sec-GPC: 1`, Global Privacy Control), and scripts read the same;
//! * a site that is only a part of another site's page is kept from its
//!   cookies, unless [`Config::block_third_party_cookies`] says otherwise;
//! * WebRTC names no address of the local network;
//! * nothing is looked up, connected to or fetched ahead of the user;
//! * the reports a site may ask the browser to send it in the background,
//!   and the pings of links, are not sent;
//! * what remains of Chromium's advertising APIs is off, and sites that
//!   declare one owner are still kept apart;
//! * Chromium's own traffic to its maker is off: updates of its parts,
//!   sync, measurements.
//!
//! None of this makes one browser look like another: what a page can read
//! of the machine to recognise it (fonts, canvas, screen) is as Chromium
//! gives it.
//!
//! Windows and macOS are supported so far. What differs between them is
//! kept in one module for each, with the same functions: how a page's window
//! is made, placed and destroyed.

#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("the engine supports Windows and macOS so far");

mod app_link;
mod autofill;
mod autofill_forms;
mod backend;
pub use backend::{LOG, trusted_site};
mod background;
mod chrome_ui;
mod clearing;
mod dev_tools;
mod extension_actions;
mod extension_popup;
mod extensions;
mod forms;
mod hiding;
mod keys;
mod languages;
mod layout;
mod links;
pub use links::LeadsOut;
mod local_files;
pub use local_files::{Answer as LocalAnswer, LocalFile};
#[cfg(test)]
mod login_fields;
mod login_forms;
mod logins;
#[cfg(target_os = "macos")]
mod mac;
mod media;
mod menu_keys;
mod notifications;
mod passkeys;
mod playing;
mod privacy;
mod renderer;
mod site_rules;
mod sound;
mod storages;
#[cfg(windows)]
mod win32;

#[cfg(target_os = "macos")]
use mac as platform;
#[cfg(windows)]
use win32 as platform;

use futures::channel::mpsc::UnboundedSender;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{
    fmt,
    marker::PhantomData,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// Names a page. The application chooses the ids and never reuses one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageId(pub u64);

/// Names something fetched with [`Engine::fetch`]. The application chooses
/// the ids and never reuses one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FetchId(pub u64);

/// Names a download. The engine chooses the ids and never reuses one while
/// it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DownloadId(pub u32);

/// Names a call of the developer tools protocol made with
/// [`Engine::call_dev_tools`]. The application chooses the ids and does not
/// reuse one while its call waits for an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DevToolsCall(pub u64);

/// The view of a page, where the application puts it in its window: see
/// [`Engine::page_view`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageView {
    /// In no window: the window that is to show the page puts it in.
    Free(std::ptr::NonNull<std::ffi::c_void>),
    /// Still in the window that showed the page before it moved, which
    /// lets go of it as it draws again: the one it moved to puts it in
    /// after that.
    Held,
}

/// A rectangle in device pixels, relative to the host window's content.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A part of the page area that the application draws over and wants the
/// mouse in: a popup, a floating bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Overlay {
    pub rect: Rect,
    /// The radius of its corners, in device pixels.
    pub radius: i32,
}

/// How far each corner of a rectangle is rounded: the radius of each, in
/// device pixels. None is rounded by default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Corners {
    pub top_left: i32,
    pub top_right: i32,
    pub bottom_right: i32,
    pub bottom_left: i32,
}

/// A key pressed with modifiers. The key is named in lower case: a letter or
/// digit, or a name such as `tab`, `left`, `f5`, `=`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyPress {
    pub key: String,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    /// The Command key of a Mac's keyboard.
    pub cmd: bool,
}

/// A window of the application, in which pages are shown. The application
/// may have several: each page is in the one it was opened in, and each
/// window has its own visible page, its own page above that one, and its
/// own place for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HostWindow(isize);

impl HostWindow {
    /// `None` when the window is not one this engine can put pages in.
    pub fn of(window: &impl HasWindowHandle) -> Option<Self> {
        match window.window_handle().ok()?.as_raw() {
            #[cfg(windows)]
            RawWindowHandle::Win32(handle) => Some(Self(handle.hwnd.get())),
            #[cfg(target_os = "macos")]
            RawWindowHandle::AppKit(handle) => Some(Self(handle.ns_view.as_ptr() as isize)),
            _ => None,
        }
    }
}

/// A notification a page shows. See [`PageEvent::Notified`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notification {
    pub id: NotificationId,
    /// The address of the document that shows it: whose it is.
    pub url: String,
    pub title: String,
    pub body: String,
    /// One with the tag of another of the page takes its place. Empty for
    /// none.
    pub tag: String,
}

/// Which notification of a page it is: its frame, and its number there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct NotificationId {
    pub frame: String,
    pub number: u64,
}

/// What the pages of a site may do, of what Chromium keeps for each site:
/// see [`Engine::set_site_rules`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteRules {
    pub javascript: bool,
    pub popups: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zoom {
    In,
    Out,
    Reset,
}

pub enum Event {
    /// The engine has work to do: call [`Engine::pump`] after `delay`.
    Wake { delay: Duration },
    /// Something happened in a page.
    Page(PageId, PageEvent),
    /// What [`Engine::fetch`] was asked for arrived, or did not.
    Fetched(FetchId, Result<Vec<u8>, FetchError>),
    /// The image [`Engine::image_of_page`] was asked for, or nothing when it
    /// could not be had or read.
    ImageOfPage(FetchId, Option<Bitmap>),
    /// What answered a request sent with [`Engine::request`], whatever its
    /// status, or why nothing did.
    Answered(FetchId, Result<Answer, FetchError>),
    /// A piece of what answers a request sent with [`Engine::stream`], as
    /// it arrives, with the status the server answered with. Its end is
    /// told as [`Event::Answered`], with no body.
    Received(FetchId, u16, Vec<u8>),
    /// This many bytes of what [`Engine::fetch_into`] was asked for are in
    /// its file. Told a few times a second at most, while they arrive.
    Saving(FetchId, u64),
    /// What [`Engine::fetch_into`] was asked for is in its file, whole, with
    /// this many bytes; or it is not, and no file is left.
    Saved(FetchId, Result<u64, FetchError>),
    /// Something happened to a file a page gives to keep.
    Download(DownloadId, DownloadEvent),
    /// The browser was started again on the same profile while it runs.
    /// Nothing new started: this is the one that runs. `arguments` is what
    /// that start was given besides its switches, as another program gives
    /// the address of a link to open.
    Launched { arguments: Vec<String> },
    /// Chrome would have shown `url` in a window of its own: a tab an
    /// extension opened, its settings, or a page of Chrome's. With
    /// `private`, it was in the storage of the private windows.
    Shown { url: String, private: bool },
    /// The extensions the user added, as [`Engine::list_extensions`] asked.
    Extensions(Vec<Extension>),
    /// What the button of the extension of this id shows may have changed,
    /// for a tab or for every tab: its icon, badge, title, whether it is on.
    ExtensionActionChanged(String),
    /// What the buttons of extensions show on a page of a window, as
    /// [`Engine::read_extension_actions`] asked: those that have one there.
    ExtensionActions {
        host: HostWindow,
        actions: Vec<(String, ExtensionAction)>,
    },
    /// Something happened to the popup of an extension over the pages of a
    /// window: see [`Engine::open_extension_popup`].
    Popup(HostWindow, PopupEvent),
    /// The answer to a call made with [`Engine::call_dev_tools`]: its
    /// result, as the JSON object the protocol gives, or what went wrong.
    DevToolsAnswered(DevToolsCall, Result<String, String>),
    /// What [`Engine::clear`] was asked to clear is cleared, as far as the
    /// storages it named are.
    Cleared(ClearingId),
}

/// Whether pages run the extensions the user adds. They do where pages are
/// made in Chrome's style: not on macOS, where CEF makes a page in a view
/// the application gives in Alloy's style only.
pub const EXTENSIONS: bool = cfg!(any(windows, target_os = "macos"));

/// The page that lists the extensions, and adds, removes, turns on and off
/// and sets them up: Chrome's own.
pub const EXTENSIONS_PAGE: &str = "chrome://extensions";

/// The Chrome Web Store, where extensions are added from.
pub const WEB_STORE: &str = "https://chromewebstore.google.com/category/extensions";

/// An extension the user added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Extension {
    /// Chrome's id of it: the host of its pages' addresses.
    pub id: String,
    /// Its name, in the user's language where it has it.
    pub name: String,
    /// The file of its icon, at 32 pixels or the nearest above.
    pub icon: Option<std::path::PathBuf>,
    /// The address of what it shows when its button is pressed.
    pub popup: Option<String>,
    /// The address of its settings.
    pub options: Option<String>,
    /// It is turned on.
    pub enabled: bool,
    /// The user let it run in private windows.
    pub in_private: bool,
    /// In private windows it runs apart, in their storage, as its manifest
    /// asks (`"incognito": "split"`). Otherwise its pages and popup
    /// are in the profile's storage there too, and Chrome refuses them in
    /// the private windows' own.
    pub split_in_private: bool,
    /// It may change how the browser keeps the user's privacy: what it
    /// tells sites and refuses them, or where it connects through.
    pub changes_privacy: bool,
    /// The browser's preferences it set, which stand over the user's and
    /// those the browser keeps for privacy for as long as it is on.
    pub overrides: Vec<String>,
}

/// What the button of an extension shows, on a page or on every page, as
/// Chrome's toolbar draws it. The extension sets it as it goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtensionAction {
    /// What a tooltip on its button says.
    pub title: String,
    /// The few characters of its badge: empty for no badge.
    pub badge: String,
    /// The badge's colour, as ARGB, when the extension set one.
    pub badge_color: Option<u32>,
    /// The colour of the badge's text, as ARGB, when the extension set one.
    pub badge_text_color: Option<u32>,
    /// The extension turned it on there. Off, Chrome draws it faint.
    pub enabled: bool,
    /// Its icon, as PNG, at the scale asked for: none while the manifest's
    /// is being read, which is told as a change once read.
    pub icon: Option<std::sync::Arc<Vec<u8>>>,
}

/// What happens to an extension's popup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupEvent {
    /// Its document takes this much room, in pixels of the window's scale
    /// of 1: the place it is given should be as large.
    Sized { width: u32, height: u32 },
    /// It opened a link elsewhere: a page is to be opened on it.
    Opened(String),
    /// It closed, whoever closed it.
    Closed,
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Event::Wake { delay } => f.debug_struct("Wake").field("delay", delay).finish(),
            Event::Page(page, event) => f.debug_tuple("Page").field(page).field(event).finish(),
            // What was fetched may be megabytes: its length says enough.
            Event::Fetched(id, result) => f
                .debug_tuple("Fetched")
                .field(id)
                .field(&result.as_ref().map(Vec::len))
                .finish(),
            Event::ImageOfPage(id, image) => f
                .debug_tuple("ImageOfPage")
                .field(id)
                .field(&image.as_ref().map(|image| (image.width, image.height)))
                .finish(),
            Event::Answered(id, result) => f
                .debug_tuple("Answered")
                .field(id)
                .field(
                    &result
                        .as_ref()
                        .map(|answer| (answer.status, answer.body.len())),
                )
                .finish(),
            Event::Received(id, status, bytes) => f
                .debug_tuple("Received")
                .field(id)
                .field(status)
                .field(&bytes.len())
                .finish(),
            Event::Saving(id, bytes) => f.debug_tuple("Saving").field(id).field(bytes).finish(),
            Event::Saved(id, result) => f.debug_tuple("Saved").field(id).field(result).finish(),
            Event::Download(id, event) => f.debug_tuple("Download").field(id).field(event).finish(),
            Event::Launched { arguments } => f
                .debug_struct("Launched")
                .field("arguments", arguments)
                .finish(),
            Event::Shown { url, private } => f
                .debug_struct("Shown")
                .field("url", url)
                .field("private", private)
                .finish(),
            Event::Extensions(extensions) => f.debug_tuple("Extensions").field(extensions).finish(),
            Event::ExtensionActionChanged(id) => {
                f.debug_tuple("ExtensionActionChanged").field(id).finish()
            }
            // Their icons are images: the badges say enough.
            Event::ExtensionActions { host, actions } => f
                .debug_struct("ExtensionActions")
                .field("host", host)
                .field(
                    "badges",
                    &actions
                        .iter()
                        .map(|(id, action)| (id, &action.badge))
                        .collect::<Vec<_>>(),
                )
                .finish(),
            Event::Popup(host, event) => f.debug_tuple("Popup").field(host).field(event).finish(),
            // A result may be megabytes, a picture of the page: its length
            // says enough.
            Event::DevToolsAnswered(call, result) => f
                .debug_tuple("DevToolsAnswered")
                .field(call)
                .field(&result.as_ref().map(String::len))
                .finish(),
            Event::Cleared(id) => f.debug_tuple("Cleared").field(id).finish(),
        }
    }
}

/// What happens to a download, in the order it happens: it is asked for
/// once, then received in parts, then it ends.
///
/// A download belongs to the page that asked for it: closing that page
/// before the download has ended stops it, and no end is told.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DownloadEvent {
    /// A page gives a file to keep: a link to something that is not a page,
    /// or one the page says is to be saved. Nothing is received until the
    /// application says where the file goes, with [`Engine::save_download`].
    ///
    /// A download that broke may be taken up again by the engine, which
    /// then asks again, under the same id.
    Asked {
        page: PageId,
        url: String,
        /// The name the file would have, as the page or its address says.
        name: String,
        /// The address of the document the page shows, and goes on showing:
        /// going to a file leaves the page where it was. `None` when it
        /// shows none: the page was opened for this download.
        page_shows: Option<String>,
    },
    /// So much of the file has arrived. Told again once a paused or broken
    /// download goes on.
    Received {
        bytes: u64,
        /// The size of the whole file, when the server said it.
        of: Option<u64>,
        /// How fast it arrives now, in bytes per second.
        per_second: u64,
    },
    /// The download waits, paused with [`Engine::pause_download`], until
    /// [`Engine::resume_download`]. What arrived stays in its file.
    Paused,
    /// The transfer broke before the end: the connection was lost, or the
    /// server stopped answering. What arrived stays in its file, and
    /// [`Engine::resume_download`] goes on from there where the server
    /// allows it, from the start where it does not. The engine may also go
    /// on by itself.
    Interrupted,
    /// The download is over. Nothing more is told of it.
    Ended(DownloadEnd),
}

/// How a download ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DownloadEnd {
    /// The whole file is where it was asked to be.
    Saved,
    /// It was stopped with [`Engine::cancel_download`]. No file is left.
    Cancelled,
    /// It cannot go on: the server refused it, or the file could not be
    /// written. No file is left.
    Failed,
}

/// An image as it is drawn: four bytes for each point, its red, green,
/// blue and opacity, line by line from the top.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A request the application sends for itself with [`Engine::request`]:
/// a method, headers and a body of its own, to an address it checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// The most bytes of the answer taken: more, and it is given up.
    pub limit: usize,
}

/// What answered a [`Request`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    /// By their names, in lower case. Cookies set are not among them: the
    /// request is not anyone's to keep them.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Why something was not fetched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server was not reached, or the transfer did not finish.
    Network,
    /// The server answered with this status instead of the content.
    Status(u16),
    /// The content is larger than the engine fetches this way, or than it
    /// was said it would be.
    TooLarge,
    /// The content came and its file could not be written.
    Unwritten,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FetchError::Network => f.write_str("the server was not reached"),
            FetchError::Status(status) => write!(f, "the server answered {status}"),
            FetchError::TooLarge => f.write_str("the content is too large"),
            FetchError::Unwritten => f.write_str("the file could not be written"),
        }
    }
}

impl std::error::Error for FetchError {}

/// A request a page makes for one of the things it is made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceRequest {
    /// The page that makes the request. `None` when no page does: a site's
    /// worker makes it from the background, where it serves every page of
    /// the site and outlives them.
    pub page: Option<PageId>,
    /// Which fetching of the page the request belongs to. The number changes
    /// each time the page in the tab is fetched: when the user goes
    /// somewhere, and when they reload.
    pub load: u32,
    pub url: String,
    /// The address of the page the request is made for: the one in the tab,
    /// also when the request comes from a frame inside it. For a worker's
    /// request, the address of its site. Empty when the engine does not
    /// know.
    pub page_url: String,
    pub kind: ResourceKind,
}

/// What a page asks for a resource to do with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    /// A page inside the page.
    Frame,
    Stylesheet,
    Script,
    Image,
    Font,
    Media,
    Object,
    /// Data a script asks for.
    Fetch,
    /// A report sent without expecting an answer.
    Ping,
    Other,
}

/// Says whether a page may make a request: `false` refuses it, and the page
/// is told the resource could not be loaded.
///
/// The engine asks before each request a page makes for a resource, on its
/// own threads and for several requests at once, and waits for the answer:
/// it must come quickly. It is never asked about the page itself, which is
/// where the user chose to go, nor about what [`Engine::fetch`] fetches.
///
/// Not every request passes here yet: those of a page's service worker and
/// its WebSocket connections do not.
pub type RequestFilter = Arc<dyn Fn(&ResourceRequest) -> bool + Send + Sync>;

/// A document that takes its place in a page: the page's own, or one in a
/// frame inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    /// The page the document is shown in.
    pub page: PageId,
    pub url: String,
    /// The address of the page the document is shown in: the one in the
    /// tab. It is `url` again unless the document is in a frame.
    pub page_url: String,
}

/// Says what a document is not to display: `None` hides nothing in it.
///
/// The engine asks as each document takes its place, in a page or in a
/// frame, and before the document has shown anything as far as it can: on
/// the application's thread, from inside [`Engine::pump`], and it waits for
/// the answer, which must come quickly. It asks for the documents of the
/// web only, those fetched over HTTP: never for a page of its own, a file,
/// or a document written in an address.
///
/// A document that is already shown keeps what it was given: what the
/// hider would say now is for the documents to come. One the user goes back
/// to may come back as it was left, with all that was hidden in it: the
/// engine asks about it again, and only takes what says what more to hide.
pub type Hider = Arc<dyn Fn(&Document) -> Option<Hiding> + Send + Sync>;

/// Says what the user adds to the looks of a document: CSS the document
/// takes as a stylesheet of its own, after what hides parts of it. `None`
/// adds nothing.
///
/// Asked when and where a [`Hider`] is, and for the same documents. The
/// document takes the CSS as it is, less what it cannot read and whatever
/// would have it fetch another stylesheet. A document already shown keeps
/// what it was given.
pub type Styler = Arc<dyn Fn(&Document) -> Option<String> + Send + Sync>;

/// A script the user adds to a document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageScript {
    /// Where the script comes from, in words its author knows it by: the
    /// page's developer tools show it as the script's source, and its
    /// errors as coming from there.
    pub name: String,
    pub source: Arc<str>,
}

/// Says which scripts the user adds to a document: none, for most.
///
/// Asked for the documents of the web that take their place in a page, and
/// not for those of its frames: a script for a site runs in its pages, and
/// not in a frame of it another site shows. Each script runs once the
/// document is read, in the document's own world, as its own scripts do:
/// it can do what they can. One that fails does not stop the others. A page
/// that changes its document without loading another, as many applications
/// of the web do, does not run them again.
pub type Scripter = Arc<dyn Fn(&Document) -> Vec<PageScript> + Send + Sync>;

/// What a document is not to display.
pub struct Hiding {
    /// CSS rules that stop the document from displaying it, each with
    /// `display: none !important`. The engine adds them to the document as
    /// they are. A rule the engine cannot read is left out, and no other.
    pub stylesheet: String,
    /// What says what more to hide once it is known what the document is
    /// made of, when that is worth knowing.
    pub more: Option<MoreHiding>,
}

impl fmt::Debug for Hiding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hiding")
            .field("stylesheet", &self.stylesheet)
            .field("more", &self.more.is_some())
            .finish()
    }
}

/// Told classes and ids that elements of a document have, in that order,
/// says what more the document is not to display: CSS rules to add to it,
/// as in [`Hiding::stylesheet`], or nothing.
///
/// The engine tells the names a few at a time, as the document comes and
/// changes, each once, and drops this when the document is gone. It tells
/// those of a page's own document only: not yet those of the documents in
/// its frames.
///
/// The names are the page's word, and a page may say anything. The engine
/// sees to it that they are short, without spaces, and no more than a
/// document may tell; what they lead to must be fit for any page to have
/// asked for.
pub type MoreHiding = Box<dyn FnMut(&[String], &[String]) -> String + Send>;
/// Gives the address a tab is to go to in place of the one it was sent to,
/// or `None` to leave it: for taking out of an address what it does not
/// need in order to lead where it leads.
///
/// It is given the address, then the address of the page the link was on,
/// as far as that page lets it be known: empty for an address the user
/// typed, and when the page keeps it to itself.
///
/// The engine asks each time the page in a tab is about to be fetched
/// without anything being sent with it: where a link or the user sends it,
/// and each time a server sends it on. It asks on its own threads and waits
/// for the answer, which must come quickly. Nothing leaves for the first
/// address when another is given, and the page and its history only know
/// the second.
///
/// The address given is asked about in its turn. So it must be one for
/// which the answer is `None`: a cleaner that always finds something to
/// change keeps the page from ever loading.
pub type AddressCleaner = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// Names one time a page asked for permission. The engine chooses the ids
/// and never reuses one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PermissionRequestId(u64);

/// Names one time a page was asked to sign in. The engine chooses the ids
/// and never reuses one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SignInRequestId(u64);

/// Names one time a page put a dialog to the user. The engine chooses the
/// ids and never reuses one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DialogRequestId(u64);

/// What a page puts to the user, and waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// The page says something, and there is only reading it (`alert`).
    Notice,
    /// The page asks something that is answered by yes or no (`confirm`).
    Question,
    /// The page asks for a line of text (`prompt`), and may suggest one.
    Entry { suggested: String },
    /// The page asks not to be left: it says that what was done in it may
    /// be lost. Pages are not let to choose the words of this one, which
    /// are the application's to write.
    Leaving(Leaving),
}

/// How a page that asks not to be left would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// It is sent elsewhere.
    Elsewhere,
    /// It is loaded again.
    Reloading,
    /// It is closed, with [`Engine::close_page_if_agreed`].
    Closing,
}

/// What the user answers to a page's [`Dialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogAnswer {
    /// The user agrees: a notice is read, a question is answered yes, an
    /// entry is given `entered`, the page is left. `entered` is nothing to
    /// any dialog but an entry.
    Accept { entered: String },
    /// The user does not: a question is answered no, an entry is given
    /// nothing, the page is stayed on. A notice is read all the same.
    Dismiss,
}

/// A name and a password, as the user gives them to sign in.
///
/// Neither is ever written out: what this prints of itself, in a log or in
/// a failed test, says only that it is there.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    pub name: String,
    pub password: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials").finish_non_exhaustive()
    }
}

/// Names a frame of a page: the page's own document, or one inside it.
/// The engine chooses the names. A frame that goes to another document may
/// keep its name or not: what is asked of it checks where it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FrameId(String);

/// What a field of a login form asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoginField {
    Username,
    Password,
    /// A field that asks for a one-time code, of the kind an authenticator
    /// app shows: see [`Engine::fill_code`].
    OneTimeCode,
}

/// Where a page is signed in to, as the engine saw it: the frame, and the
/// origin of the document in it, which the engine read from what the
/// browser knows of that frame and never from what the page says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginFrame {
    pub frame: FrameId,
    /// As the web writes origins: `https://example.com`,
    /// `http://localhost:8080`.
    pub origin: String,
}

/// What a field asks of a new password, as its page says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewPasswordAsks {
    /// The name typed in the form by then; empty for none.
    pub username: String,
    /// Its rules, in the format of the `passwordrules` attribute.
    pub rules: String,
    /// Rules in the same format that its `pattern` was found to take.
    pub pattern: String,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
}

/// A passkey that can answer what a page asks for while its login field is
/// used. See [`Engine::read_passkeys`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Passkey {
    /// Names it to [`Engine::use_passkey`], for the request it is told for.
    pub id: String,
    /// The account's name, as the site gave it. May be empty.
    pub user_name: String,
    /// The person's name. Often empty: macOS does not keep it.
    pub display_name: String,
    /// Where it is kept, in Chromium's words and language: "Passkey •
    /// Apple Passwords", "Passkey • Windows Hello". With no dot when it cannot
    /// name the place: "Use device sign-in".
    pub kept_in: String,
}

/// A field of a form, as its page describes it: what the engine tells of
/// the fields of a form the user went into, never what is in them, for the
/// shell to read what each asks for. Every text is cut to 200 characters.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormField {
    /// An `<input>`'s type (`text`, `email`, `tel`...), or `select`, or
    /// `textarea`.
    pub kind: String,
    /// Its `autocomplete` attribute.
    pub autocomplete: String,
    pub name: String,
    pub id: String,
    /// The text of its label, or what `aria-label` says.
    pub label: String,
    pub placeholder: String,
    /// The most characters it takes, when the page says.
    pub max_length: Option<u32>,
}

/// What to fill in one field of a form: see [`Engine::fill_form`].
#[derive(Clone, PartialEq, Eq)]
pub struct FormFill {
    /// The field's place among the fields told with
    /// [`PageEvent::FormFieldEntered`].
    pub index: usize,
    /// What may go in it, the best first: a field of text takes the first,
    /// a list the first of its options that reads as one of them.
    pub values: Vec<String>,
}

impl fmt::Debug for FormFill {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // What goes in it may be a card's number.
        f.debug_struct("FormFill")
            .field("index", &self.index)
            .finish_non_exhaustive()
    }
}

/// What the user pointed at in a page when they asked for its menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pointed {
    /// Where: across and down from the top left corner of the page, in the
    /// units the page's area is given in, before the display's scale.
    pub at: (i32, i32),
    /// Where the link there leads.
    pub link: Option<String>,
    /// The address of the image there.
    pub image: Option<String>,
    /// The text selected there. Never empty, nor only blanks.
    pub selection: Option<String>,
    /// What can be done to the text of the field there, when it is one the
    /// user writes in.
    pub field: Option<Editable>,
    /// The word there that the spelling checker does not know, in a field
    /// the user writes in.
    pub misspelling: Option<Misspelling>,
}

/// A word the spelling checker does not know, as the user wrote it in a
/// field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Misspelling {
    pub word: String,
    /// The words it may have been meant as, the likeliest first. None when
    /// the checker knows of none.
    pub suggestions: Vec<String>,
}

/// What can be done now to the text of a field the user writes in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Editable {
    pub can_cut: bool,
    pub can_copy: bool,
    pub can_paste: bool,
    pub can_select_all: bool,
}

/// A change to the text the user is in, or a use of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
}

/// Something a page may do only when the user allows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Permission {
    Camera,
    Microphone,
    /// Knowing where the user is.
    Location,
    Notifications,
    /// Reading what the user copied, without them pasting it.
    Clipboard,
    /// Recording the screen, or the sound the computer plays.
    ScreenCapture,
    /// Something else, in the words that tell it to the user after "wants
    /// to": `control your MIDI devices`.
    Other(&'static str),
}

/// What a page that asked for permission is answered.
///
/// For some of what pages ask, though not for the camera, the microphone or
/// the screen, Chromium keeps `Allow` and `Refuse` in the profile for who
/// asked. It then answers the same by itself the next times, and the
/// application is not told, until [`Engine::forget_permissions`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PermissionAnswer {
    /// The page may do all it asked for.
    Allow,
    /// The page may not: the user said no.
    Refuse,
    /// The page may not this time, and the user decided nothing: it may ask
    /// again, as often as it likes. The engine keeps no count of it.
    NotNow,
}

/// What plays in a page, as its documents tell: see [`PageEvent::Media`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Media {
    /// A media element of the page plays, unmuted and with some volume.
    /// What the page plays otherwise (Web Audio, an element outside the
    /// document) is not told here: see [`PageEvent::Audible`].
    pub audible: bool,
    /// A media element plays, heard or not.
    pub playing: bool,
    /// A media element was paused partway and can go on: what
    /// [`MediaControl::Play`] plays again.
    pub paused: bool,
    /// A video plays, with a picture.
    pub video: bool,
    /// The page shows a video in picture in picture.
    pub picture: bool,
    /// What the page says it plays, through the Media Session API: the
    /// page's word, which may be anything.
    pub title: Option<String>,
    pub artist: Option<String>,
}

/// What a page's media is asked to do: see [`Engine::control_media`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaControl {
    /// Pauses every media element that plays.
    Pause,
    /// Plays again what [`MediaControl::Pause`] paused, or the element that
    /// last played.
    Play,
}

/// Whether the engine tells when a page begins to sound, whatever plays it:
/// [`PageEvent::Audible`]. Chromium tells pages in Alloy's style only, and
/// pages are in Chrome's style where extensions run.
pub const TELLS_AUDIBLE: bool = !EXTENSIONS;

/// Whether a page plays sound, as the engine finds when asked with
/// [`Engine::listen`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sound {
    /// Something in it plays: a video or a sound unmuted, or an audio
    /// context that runs, which may be silent.
    Playing,
    /// Nothing in it plays.
    Silent,
    /// The engine cannot tell: a part of the page could not be looked in,
    /// or did not answer.
    Unknown,
}

/// How a page stopped working, as far as the engine is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stoppage {
    /// Something went wrong in the page, or in the engine as it ran it.
    Failed,
    /// The page needed more memory than there was for it.
    OutOfMemory,
    /// The page was ended from outside it: by the user in the system's task
    /// manager, by another program, or by the system as its session ends.
    ClosedFromOutside,
}

/// Why a page could not load what it was to load, as far as a person tells
/// the reasons apart. What Chromium calls the error is in the engine's log.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LoadFailure {
    /// The computer has no connection to go by.
    NoConnection,
    /// Nothing is known by the name in the address.
    UnknownName,
    /// What is at the address did not take the connection.
    Refused,
    /// No answer came in time.
    TimedOut,
    /// What answered did not prove that it is the site: its certificate is
    /// not one to trust. The engine does not go on, and asks nobody whether
    /// to.
    Untrusted,
    /// The engine does not go to the address: its port, its kind or the way
    /// it is written is not allowed.
    NotAllowed,
    /// The site could not be reached over HTTPS, and pages are kept to it
    /// (see [`Engine::keep_to_https`]): the page was not loaded over HTTP.
    NotSecure,
    /// Anything else: the connection was cut, the answer could not be read,
    /// the file is not there.
    Other,
}

/// Where a page keeps what sites store with the browser: their cookies,
/// their storage, the cache of what was loaded, and what Chromium itself
/// remembers of a site.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Storage {
    /// With the profile, from one run to the next.
    #[default]
    Profile,
    /// Apart from the profile and in memory only. The private pages open at
    /// one time share it, as the tabs of one visit do; it is gone with the
    /// last of them, unless it is kept (see [`Engine::keep_private_storage`]).
    /// What the engine is set to tell sites, and to refuse them, holds there
    /// as everywhere.
    Private,
    /// Apart from the profile's and from every other storage, on disk with
    /// the profile, from one run to the next: the storage named by this
    /// number, which the application chose. The pages given the same one
    /// share it. What the engine is set to tell sites, and to refuse them,
    /// holds there as everywhere. See [`Engine::forget_storage`] and
    /// [`sweep_storages`].
    Separate(u64),
}

/// Names a clearing asked with [`Engine::clear`]. The application chooses
/// the ids.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ClearingId(pub u64);

/// What sites stored, to delete: see [`Engine::clear`]. The private pages'
/// storage is reached only when asked: it is gone with them anyway.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Clearing {
    /// The profile's storage is cleared (see [`Storage::Profile`]).
    pub profile: bool,
    /// These separate storages are (see [`Storage::Separate`]): those not
    /// made yet in this run are made for it, and a forgotten one is passed
    /// over.
    pub separate: Vec<u64>,
    /// Only the cookies made within this long before now go: all of them
    /// when `None`.
    pub made_within: Option<Duration>,
    /// Cookies and site data go: the cookies as `made_within` and `sites`
    /// say, and the site data of `origins` and of the origins of the
    /// cookies deleted. With neither a time nor sites, that of every origin
    /// the engine finds in the storage goes too. The HTTP sign-ins given to
    /// sites go with them.
    pub cookies: bool,
    /// The cache goes, whole.
    pub cache: bool,
    /// The private pages' storage is too, while there is one.
    pub private: bool,
    /// The origins whose site data goes, as `https://example.com`.
    pub origins: Vec<String>,
    /// Only the cookies of these sites go: hosts without `www.`, as
    /// `example.com`, with what any of their subdomains share with them
    /// and nothing else of the others.
    pub sites: Option<Vec<String>>,
    /// The pages opened, or sent elsewhere, while it is under way load once
    /// it is done: what they store, or read, as they load does not race
    /// with what is cleared. For a clearing as the browser starts.
    pub before_pages: bool,
}

/// Deletes what the separate storages not named in `kept` left in the
/// engine's folder `profile_dir`, as [`Config::profile_dir`] names it: those
/// the application forgot while the engine held their files, and any other
/// no longer wanted. To be called as the browser starts, before a page is
/// opened in a storage not kept; it works on a thread of its own.
pub fn sweep_storages(profile_dir: &std::path::Path, kept: &[u64]) {
    storages::sweep(profile_dir, kept);
}

#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Title(String),
    /// The address of the page changed.
    Url(String),
    Load {
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// The page has a document of its own anew: it went somewhere, or was
    /// loaded again. What the document before said and asked is over. Not
    /// told when the page only set out for somewhere, nor for what Chromium
    /// shows in place of a document that did not come.
    NewDocument,
    /// How much of the page has loaded, from 0 to 1.
    Progress(f32),
    /// The pointer is over a link to this address, or over none any more
    /// when `None`: what Chromium puts in its status bubble.
    LinkHovered(Option<String>),
    /// The site's icon, as a PNG file. Sent when the page names another
    /// icon than the one it had.
    Icon(Vec<u8>),
    /// The colour the page paints behind its content, as red, green and
    /// blue, or `None` when it names none: what the page looks like where it
    /// has drawn nothing yet. Sent when it changes.
    Background(Option<[u8; 3]>),
    /// The zoom of the page in view changed, whatever changed it: 1 is the
    /// page's own size. Not sent when the zoom changes because the page went
    /// to another site, which has a zoom of its own. With a page shown above
    /// the visible one, it is told of that page alone.
    Zoomed(f32),
    /// What a search of the page for a text has found so far: how many
    /// times the text is there, and which of them is the one marked, counted
    /// from 1. Both are 0 when it is nowhere. See [`Engine::find`].
    Found {
        current: u32,
        total: u32,
    },
    /// The user asked for the menu of what they point at in the page, with
    /// the other button of the pointer or, `with_keys`, from the keyboard:
    /// the place is then where they are in the page. The engine shows no
    /// menu of its own: what to offer is the application's.
    MenuAsked {
        pointed: Pointed,
        with_keys: bool,
    },
    /// The page has the keyboard and the application did not give it: the
    /// user pressed in the page while something else had the keys.
    TookKeyboard,
    /// The page takes the whole screen, as a video does when asked to, or
    /// gives it back. The page does not resize anything itself: it fills the
    /// area the application gives it, which is the application's to make as
    /// large as the screen. While a page has the screen, Escape gives it
    /// back and is not a key the page or the application receives.
    FullScreen(bool),
    /// A reserved key was pressed while the page had the keyboard. The page
    /// did not receive it. See [`Engine::reserve_keys`].
    KeyPressed(KeyPress),
    /// The page asked for an address to be opened in a new tab: a link meant
    /// for a new tab or window, or one the user opened that way.
    OpenRequested {
        url: String,
        background: bool,
    },
    /// The user followed a link in the page the way that asks for a window
    /// of its own: with Shift held. The engine makes no window, and the
    /// page stays where it is: where the address is shown is the
    /// application's to decide. A page cannot ask for this by itself: what
    /// its scripts open is told as [`PageEvent::OpenRequested`].
    WindowRequested {
        url: String,
    },
    /// The page followed an app link: an address the engine does not load,
    /// because it is for another program of the system, as `mailto:` is for
    /// the mail program. Nothing is opened, and the page stays where it
    /// is: what becomes of the link is the application's to decide.
    ///
    /// `by_user` says the user followed it, with a press or a key. A page
    /// may also go to one by itself.
    AppLinkFollowed {
        url: String,
        by_user: bool,
    },
    /// The page asks for permission to do something, and waits for
    /// [`Engine::answer_permission`]: nothing is granted meanwhile. A page
    /// may ask for several things at once, and is answered once for all of
    /// them.
    PermissionRequested {
        request: PermissionRequestId,
        /// Who asks, as an origin such as `https://example.org/`. A frame
        /// inside the page may be named and not the page. Empty when the
        /// engine does not know.
        origin: String,
        /// What is asked for: at least one thing, and none of them twice.
        permissions: Vec<Permission>,
    },
    /// A request for permission is over before it was answered, because the
    /// page went elsewhere or took it back: the page got nothing, and an
    /// answer would do nothing now. Not sent for a request the application
    /// answered, nor for those of a page it closes.
    PermissionWithdrawn(PermissionRequestId),
    /// A server will not give the page, or something in it, before the user
    /// says who they are: it answered that they must sign in, as HTTP has
    /// it (`401`, or `407` from a proxy). What was asked for waits for
    /// [`Engine::answer_sign_in`], and the page shows nothing of it
    /// meanwhile.
    ///
    /// A server that does not take what it is given asks again: that is
    /// another request, with another id.
    SignInAsked {
        request: SignInRequestId,
        /// Who asks: the name of the server, or of the proxy, as the address
        /// has it. It may be a part of the page and not the page: an image
        /// or a frame of another site.
        host: String,
        port: u16,
        /// What the server calls what it keeps behind the sign-in. It is
        /// the server's word, and any server may say anything here. Empty
        /// when it says nothing.
        realm: String,
        /// A proxy asks, on the way to the server, and not the server.
        proxy: bool,
        /// What the user gives would travel where others on the way can
        /// read it: the connection to who asks is not encrypted. The engine
        /// is not told how a proxy is reached and says so of every proxy,
        /// as most are reached that way.
        unencrypted: bool,
    },
    /// A request to sign in is over before it was answered, because the
    /// page was sent elsewhere, another document took its place, or it
    /// stopped working: nothing was given to who asked, and an answer would
    /// do nothing now. Not sent for a request the application answered, nor
    /// for those of a page it closes.
    SignInWithdrawn(SignInRequestId),
    /// The page puts a dialog to the user. Its scripts wait for
    /// [`Engine::answer_dialog`], and so does the page: nothing in it moves
    /// meanwhile.
    DialogAsked {
        request: DialogRequestId,
        /// The address of who asks: the page, or a frame inside it.
        origin: String,
        dialog: Dialog,
        /// What the page says or asks, in its own words, which may run over
        /// several lines. Empty for [`Dialog::Leaving`].
        message: String,
    },
    /// The page closed without [`Engine::close_page`]: the application
    /// asked with [`Engine::close_page_if_agreed`] and nothing held it
    /// back, or the page closed itself, as a script may close the page a
    /// script opened. It is gone as one the application closed is: nothing
    /// more is told of it, and what it waited on is over.
    Closed,
    /// A dialog is over before it was answered, because the page went
    /// elsewhere or stopped working: an answer would do nothing now. Not
    /// sent for a dialog the application answered, nor for those of a page
    /// it closes.
    DialogWithdrawn(DialogRequestId),
    /// The page was asked to close with [`Engine::close_page_quietly`] and
    /// stays open: it would have had the user asked whether to leave it.
    /// Nothing was put to the user, and the page is as it was.
    StayedOpen,
    /// The page films or listens, or stopped: `video` while it uses the
    /// camera or records the screen, `audio` while it uses the microphone
    /// or records the sound the computer plays. Told when either changes.
    Capturing {
        video: bool,
        audio: bool,
    },
    /// What [`Engine::listen`] found of the sound the page plays.
    Sound(Sound),
    /// What plays in the page changed, as its documents tell. Sent each
    /// time it changes, and with nothing playing once the page's documents
    /// are gone.
    Media(Media),
    /// A document of the page shows a notification, which Chromium allows
    /// it to show: the application shows it as the system's own. A click on
    /// it is told back with [`Engine::click_notification`]. The
    /// notifications of a service worker are not told: Chromium shows them,
    /// as it shows every one elsewhere than on Windows.
    Notified(Notification),
    /// The document closed a notification it showed.
    NotificationClosed(NotificationId),
    /// Chromium heard the page begin to sound, whatever plays it: a media
    /// element, Web Audio, a call. It does not tell when the sound ends:
    /// [`Engine::listen`] finds out. Told only where [`TELLS_AUDIBLE`].
    Audible,
    /// The page stopped working: what ran it is gone, though the application
    /// did not close the page. Nothing runs in it and nothing is drawn where
    /// it was. Told once each time it happens.
    ///
    /// The page is still the application's, to close as any other: it keeps
    /// its id, its place and where it can go back and forward to. What it
    /// was doing is over:
    ///
    /// * It is not loading, which [`PageEvent::Load`] says too when it was,
    ///   before this or after.
    /// * What it asked permission for and was not answered is refused, with
    ///   nothing kept of it: each request is told as
    ///   [`PageEvent::PermissionWithdrawn`], before this.
    /// * What it was asked to sign in for and was not answered is cancelled:
    ///   each request is told as [`PageEvent::SignInWithdrawn`], before this.
    /// * A dialog it put to the user and that was not answered is over: told
    ///   as [`PageEvent::DialogWithdrawn`], before this.
    /// * If it had the whole screen it gave it back, told as
    ///   [`PageEvent::FullScreen`].
    /// * Nothing more is found in it, and its document is asked nothing
    ///   more about what to hide ([`MoreHiding`] is dropped).
    /// * The downloads it began are not its own work and go on.
    ///
    /// It works again when it loads a document: reloaded, sent to an
    /// address, or back or forward. It then says that it loads, as any page
    /// does, and that [`PageEvent::Load`] is the only word of its return. A
    /// load that brings no document, a download for one, leaves it working
    /// and blank.
    StoppedWorking(Stoppage),
    /// The page was to load a document and it did not come: the load
    /// failed. Told once for each load that fails, of the page itself and
    /// not of a frame in it. A load that was only given up is no failure and
    /// is not told: one that is stopped, that another load replaces, or that
    /// turns out to be for a file to keep.
    ///
    /// What becomes of the page:
    ///
    /// * It is on `url`: that is the place it holds in what it can go back
    ///   and forward through, and what [`Engine::reload`] loads again.
    /// * It has nothing of a site to show, also when the document had begun
    ///   to come. Chromium puts a document of its own about the failure in
    ///   it, which is the application's to keep out of sight. Nothing of
    ///   that document is told: no title, and no address.
    /// * It is not loading, which [`PageEvent::Load`] says too, after this.
    /// * What the document before asked the user and was not answered is
    ///   over, as when another document takes its place: told as
    ///   [`PageEvent::PermissionWithdrawn`] and
    ///   [`PageEvent::SignInWithdrawn`], before this.
    ///
    /// The failure is over when the page says that it loads: reloaded, sent
    /// to an address, or back or forward. A load that then brings no
    /// document without failing, because it is stopped or is for a file to
    /// keep, leaves the page as it was: the same failure is told again,
    /// before the page says that it loads no more.
    LoadFailed {
        /// The address that could not be loaded: where the page was sent,
        /// or where a link or a server sent it on from there.
        url: String,
        failure: LoadFailure,
    },
    /// The user went into a field of a login form, in the page or in a
    /// frame of it, with a press or a key: not a field the page focused by
    /// itself. Told for the documents of the web alone. See
    /// [`Engine::fill_login`] for what may follow.
    LoginFieldEntered {
        at: LoginFrame,
        field: LoginField,
        /// Where the field is: across and down from the top left corner of
        /// the page, in the units [`Pointed::at`] is in.
        bounds: Rect,
    },
    /// The user went into a field for a new password, in a form to sign up
    /// or to change one, with a press or a key, and it is empty: see
    /// [`Engine::fill_strong_password`] for what may follow.
    NewPasswordFieldEntered {
        at: LoginFrame,
        asks: NewPasswordAsks,
        /// Where the field is, as [`PageEvent::LoginFieldEntered`] says.
        bounds: Rect,
    },
    /// The user is in the field [`Engine::fill_strong_password`] filled: they
    /// came back to it, or changed what it holds. The name is the one in
    /// the form, empty when it has none.
    StrongPasswordHeld {
        at: LoginFrame,
        login: Credentials,
        bounds: Rect,
    },
    /// The user gave their name to a site that asks for the password after
    /// it, in another form.
    UsernameGiven {
        at: LoginFrame,
        name: String,
    },
    /// The field told by [`PageEvent::LoginFieldEntered`] is no longer
    /// where it was, or the user left it.
    LoginFieldLeft,
    /// What [`Engine::read_passkeys`] asked of the frame `at`. None when no
    /// request for a passkey waits there, or its passkeys are still being
    /// looked for: told again once they come. An empty list is a request
    /// that waits all the same: a passkey of another device can answer it.
    Passkeys {
        at: LoginFrame,
        passkeys: Option<Vec<Passkey>>,
    },
    /// The user signed in to a page, or to a frame of it, signed up or
    /// changed their password, and the site took it: the form went, or
    /// another document came that does not ask for the same again and is
    /// no error. What was given is in `login`, and in `current` the password
    /// it takes the place of, in a form that changes it; nothing of it is
    /// kept by the engine.
    SignedIn {
        at: LoginFrame,
        login: Credentials,
        current: Option<Credentials>,
    },
    /// The user went into a field of a form that may ask for an address or
    /// a card, in the page or in a frame of it, with a press or a key: the
    /// field at `focused` among `fields`, those of its form. Told for the
    /// documents of the web alone. See [`Engine::fill_form`] for what may
    /// follow.
    FormFieldEntered {
        at: LoginFrame,
        fields: Vec<FormField>,
        focused: usize,
        /// Where the field is, as [`PageEvent::LoginFieldEntered`] says.
        bounds: Rect,
    },
    /// The field told by [`PageEvent::FormFieldEntered`] is no longer
    /// where it was, or the user left it or typed in it.
    FormFieldLeft,
    /// The user sent a form of a page, or of a frame of it: its fields and
    /// what was in each. Nothing of it is kept by the engine.
    FormSent {
        at: LoginFrame,
        fields: Vec<(FormField, String)>,
    },
}

/// Whether pages are told the user prefers light or dark: what a site reads
/// to choose its own colours.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorScheme {
    /// As the system is.
    #[default]
    System,
    Light,
    Dark,
}

/// How pages look where they have not decided for themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PageLook {
    pub scheme: ColorScheme,
    /// The colour the engine fills with where it has no document to draw,
    /// as red, green and blue. A document is not drawn on it: one that
    /// names no background has the web's own, white, or the dark one of a
    /// document that says it is dark. A page is blank in that white until
    /// its first document arrives, which is the application's to cover.
    pub background: [u8; 3],
}

/// Where the engine looks up the names of sites.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NameLookup {
    /// Through the system's name servers, over HTTPS when they are known
    /// to answer over it: Chromium's own default.
    #[default]
    Automatic,
    /// Always over HTTPS, from the server at this URI template (RFC 8484).
    /// A name it cannot be asked for is not looked up another way.
    Encrypted(String),
}

pub struct Config {
    /// Where the engine keeps the user's cookies, cache and site data.
    pub profile_dir: PathBuf,
    /// How pages look to begin with. See [`Engine::set_page_look`].
    pub look: PageLook,
    /// What decides which requests pages may make. Without one, all of them.
    pub request_filter: Option<RequestFilter>,
    /// What says what documents are not to display. Without one, nothing is
    /// hidden in them.
    pub hider: Option<Hider>,
    /// What says what the user adds to the looks of documents. Without
    /// one, nothing.
    pub styler: Option<Styler>,
    /// What says which scripts the user adds to documents. Without one,
    /// none.
    pub scripter: Option<Scripter>,
    /// What may give a cleaner address for a tab to go to. Without one,
    /// every address is left as it is.
    pub address_cleaner: Option<AddressCleaner>,
    /// Whether the engine starts with third-party cookies refused. See
    /// [`Engine::block_third_party_cookies`].
    pub block_third_party_cookies: bool,
    /// Where the engine starts looking up names. See
    /// [`Engine::look_up_names`].
    pub name_lookup: NameLookup,
    /// Whether the engine starts with pages kept to HTTPS. See
    /// [`Engine::keep_to_https`].
    pub keep_to_https: bool,
    /// The languages the user reads and writes. What sites are told holds
    /// until the engine is started again; what spelling is checked in can
    /// be changed with [`Engine::check_spelling_in`].
    pub languages: Languages,
    /// Whether Chromium keeps the key it seals saved passwords and cookies
    /// with in the system's keeper of secrets, as it does for the user's
    /// own profile: their keychain on macOS, their keyring on Linux. Without
    /// it, Chromium keeps a fixed key of its own and never asks the system,
    /// so a build signed by nobody in particular, made for trying, puts up
    /// no prompt for the keychain each time it is built again. Windows asks
    /// nothing of the user either way.
    pub system_secrets: bool,
}

/// The languages the user reads and writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Languages {
    /// What sites are told the user reads, the preferred first, as HTTP
    /// writes languages: `fr-FR`, `fr`, `en`. With none, sites are told
    /// what Chromium tells by itself: English.
    pub told: Vec<String>,
    /// The languages spelling is checked in, written the same way. With
    /// none, no word is marked as misspelled.
    pub spelled: Vec<String>,
}

/// Why the engine did not start.
#[derive(Debug, PartialEq, Eq)]
pub enum StartError {
    /// A browser already runs on this profile. It was given what this one
    /// was started with, as [`Event::Launched`] tells it: there is nothing
    /// left for this process to do, and nothing went wrong.
    AlreadyRunning,
    Failed,
}

impl fmt::Display for StartError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            StartError::AlreadyRunning => "the browser already runs on this profile",
            StartError::Failed => "the web engine could not start",
        })
    }
}

impl std::error::Error for StartError {}

/// When this process is one of the engine's own (a renderer, the GPU
/// process), runs it and returns its exit code: the caller must then exit
/// without doing anything else. Returns `None` in the application's process.
///
/// Runs the engine in Chromium's sandbox, with what Chromium's sandbox
/// launcher gave the process: on Windows, the launcher (`bootstrap.exe`,
/// shipped as the application's program) loads the application as a
/// library and gives it this. To be called before anything else of the
/// engine, in every process. Without it, the helper processes are not
/// sandboxed.
#[cfg(windows)]
pub fn use_sandbox(info: *mut std::ffi::c_void) {
    backend::use_sandbox(info);
}

/// To be called first thing in the application's program: on macOS it is
/// also what loads Chromium, without which nothing of the engine works. The
/// application's program is never a helper there, and when Chromium cannot
/// be loaded this says why and returns the code to exit with.
pub fn run_subprocess() -> Option<i32> {
    #[cfg(target_os = "macos")]
    {
        match mac::load_framework(false) {
            Ok(()) => None,
            Err(error) => {
                eprintln!("{error}");
                Some(1)
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    backend::run_subprocess()
}

/// Runs one of the engine's helper processes, in the program that is
/// nothing else: see `src/bin/navi-helper.rs`.
pub fn run_helper() -> std::process::ExitCode {
    #[cfg(target_os = "macos")]
    if let Err(error) = mac::start_sandbox().and_then(|()| mac::load_framework(true)) {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    match backend::run_subprocess() {
        Some(code) => std::process::ExitCode::from(u8::try_from(code).unwrap_or(1)),
        // Started by hand: it is no process of the engine.
        None => std::process::ExitCode::FAILURE,
    }
}

/// The running engine.
///
/// It must be shut down with [`Engine::shut_down`] before the process exits.
/// Dropping it does so too, which is only right where `shut_down` may be
/// called: prefer the explicit call.
pub struct Engine {
    /// The engine belongs to the thread that started it.
    _main_thread_only: PhantomData<*const ()>,
}

impl Engine {
    /// Starts the engine. It can be started once in the life of a process.
    pub fn start(config: Config, events: UnboundedSender<Event>) -> Result<Self, StartError> {
        backend::start(&config, events)?;
        Ok(Self {
            _main_thread_only: PhantomData,
        })
    }

    /// Lets the engine work: it carries out what was asked of it since the
    /// last call, then runs its own pending tasks. See the crate's
    /// documentation for where this may be called from.
    pub fn pump(&self) {
        backend::pump();
    }

    /// Closes every page and stops the engine. Like [`Engine::pump`], it must
    /// be called from the top of the event loop. Afterwards the other methods
    /// do nothing.
    pub fn shut_down(&self) {
        backend::stop(None);
    }

    /// As [`Engine::shut_down`], once `clearing` is done (see
    /// [`Engine::clear`]), or has taken as long as it may: some seconds.
    /// Tells whether it was done. Nothing is told of it as an event.
    pub fn shut_down_clearing(&self, clearing: Clearing) -> bool {
        backend::stop(Some(clearing))
    }

    /// Deletes what sites stored, in the storages `clearing` names, and
    /// tells [`Event::Cleared`] with `id` once it is done. The pages open
    /// there stay open, with what they hold in memory.
    ///
    /// Site data is reached origin by origin: an origin the application
    /// does not give, and the engine does not find (see
    /// [`Clearing::cookies`]), keeps its site data. The cache has no time
    /// nor site in it here: it is cleared whole, or not at all.
    pub fn clear(&self, id: ClearingId, clearing: Clearing) {
        backend::ask(backend::Op::Clear(id, clearing));
    }

    /// The keys the application keeps for itself. When one is pressed while a
    /// page has the keyboard, the page does not receive it and
    /// [`PageEvent::KeyPressed`] is sent instead.
    pub fn reserve_keys(&self, keys: impl IntoIterator<Item = KeyPress>) {
        backend::ask(backend::Op::ReserveKeys(keys.into_iter().collect()));
    }

    /// The keys the application takes when a page made nothing of them. A
    /// page that has the keyboard receives them first; when it leaves one
    /// unused, [`PageEvent::KeyPressed`] is sent.
    pub fn take_unused_keys(&self, keys: impl IntoIterator<Item = KeyPress>) {
        backend::ask(backend::Op::TakeUnusedKeys(keys.into_iter().collect()));
    }

    /// Changes how pages look where they have not decided for themselves.
    /// The colour scheme changes for the pages already open too; the
    /// background, for the pages opened from now on.
    pub fn set_page_look(&self, look: PageLook) {
        backend::ask(backend::Op::SetLook(look));
    }

    /// Has the documents already shown, of every page and frame, take the
    /// styles the [`Styler`] gives now in place of those it gave as they
    /// loaded: the user changed them.
    pub fn restyle_pages(&self) {
        backend::ask(backend::Op::Restyle);
    }

    /// Creates a page in `host` and loads `url` in it. The page stays hidden
    /// until it is shown. `storage` says where it keeps what sites store.
    pub fn open_page(&self, page: PageId, host: HostWindow, url: &str, storage: Storage) {
        platform::page_opening(page);
        backend::ask(backend::Op::Open {
            page,
            host,
            url: url.to_string(),
            storage,
            unseen: false,
        });
    }

    /// Has the extensions the user added told, as [`Event::Extensions`].
    pub fn list_extensions(&self) {
        backend::ask(backend::Op::ListExtensions);
    }

    /// Has what the buttons of the extensions `ids` show on `page` told for
    /// `host`, as [`Event::ExtensionActions`], their icons at `scale`; for
    /// every tab with no page. From the first list of the extensions on,
    /// the engine tells when it may have changed, as
    /// [`Event::ExtensionActionChanged`].
    pub fn read_extension_actions(
        &self,
        host: HostWindow,
        page: Option<PageId>,
        ids: Vec<String>,
        scale: f32,
    ) {
        backend::ask(backend::Op::ReadExtensionActions {
            host,
            page,
            ids,
            scale,
        });
    }

    /// Opens `url`, the popup of an extension, over the pages of `host`,
    /// with the storage of the pages it is about. It is seen once it is
    /// given a place, with [`Engine::set_extension_popup_area`]; it tells
    /// how large its document is with [`PopupEvent::Sized`]. A window has
    /// one popup at most: the one before is closed.
    ///
    /// What the extension asks of its window, as which tab is active, is
    /// answered with the page the user was last on.
    pub fn open_extension_popup(&self, host: HostWindow, url: &str, storage: Storage) {
        backend::ask(backend::Op::OpenPopup {
            host,
            url: url.to_string(),
            storage,
        });
    }

    /// Where the popup of `host` goes in that window, and how far its
    /// corners are rounded; with `None` it is not seen. Like
    /// [`Engine::set_page_area`], it acts at once.
    pub fn set_extension_popup_area(&self, host: HostWindow, area: Option<(Rect, Corners)>) {
        extension_popup::set_area(host, area);
    }

    /// Closes the popup of `host`. [`PopupEvent::Closed`] says when it is.
    pub fn close_extension_popup(&self, host: HostWindow) {
        backend::ask(backend::Op::ClosePopup(host));
    }

    /// As [`Engine::open_page`], for a page of the application's own that
    /// works out of sight, such as one that runs a program for it: it is
    /// never to be shown, and never takes the keyboard.
    pub fn open_unseen_page(&self, page: PageId, host: HostWindow, url: &str, storage: Storage) {
        platform::page_opening(page);
        backend::ask(backend::Op::Open {
            page,
            host,
            url: url.to_string(),
            storage,
            unseen: true,
        });
    }

    /// Has `page` load what it asks of `origin` from what `answer` gives
    /// for each path, and not from the network: for a page of the
    /// browser's own, whose files are on the machine. No other page is
    /// answered for that origin. It holds until the page is closed; called
    /// before [`Engine::open_page`], it holds from its first request.
    pub fn serve_locally(&self, page: PageId, origin: &str, answer: LocalAnswer) {
        local_files::serve(page, origin, answer);
    }

    /// Destroys a page.
    /// The view a page is drawn in, where the application is the one to
    /// put it in its window: on macOS, where it is an `NSView`. It is there
    /// from [`Engine::open_page`] until the page has closed, and a page
    /// opened again under the same name has another. `None` where the engine
    /// places its pages in the host window by itself.
    pub fn page_view(&self, page: PageId) -> Option<PageView> {
        platform::page_view(page)
    }

    pub fn close_page(&self, page: PageId) {
        local_files::forget(page);
        forms::forget(page);
        backend::ask(backend::Op::Close(page));
    }

    /// Whether a page can go from one window of the application to another
    /// with all it holds: see [`Engine::move_page`].
    pub fn pages_move(&self) -> bool {
        platform::PAGES_MOVE
    }

    /// Moves a page the engine has made already to another window of the
    /// application, where [`Engine::pages_move`] says pages can: it keeps
    /// its document, its history and what was typed in it, and is hidden
    /// until that window shows it. No other window shows it any longer.
    pub fn move_page(&self, page: PageId, host: HostWindow) {
        backend::ask(backend::Op::Move(page, host));
    }

    /// Closes a page unless the user would rather stay on it. A page that
    /// says that what was done in it may be lost has the user asked first,
    /// told as [`PageEvent::DialogAsked`] with [`Leaving::Closing`]: if
    /// they stay, nothing has happened. If they do not, and for a page with
    /// nothing to say, the page closes, told as [`PageEvent::Closed`]. A
    /// page that does not answer is closed all the same, after a moment.
    pub fn close_page_if_agreed(&self, page: PageId) {
        backend::ask(backend::Op::CloseIfAgreed(page));
    }

    /// Closes a page unless the user would be asked whether to leave it, as
    /// [`Engine::close_page_if_agreed`] has them asked: for closing a page
    /// the user did not ask to close. Such a page is left as it was, nothing
    /// is put to the user, and it says so with [`PageEvent::StayedOpen`].
    /// Any other closes, told as [`PageEvent::Closed`].
    ///
    /// Leaving a page has its scripts hear that it is left, as when the
    /// user closes it: they may save what they hold, and the one that would
    /// have the user asked has itself kept open by that.
    pub fn close_page_quietly(&self, page: PageId) {
        backend::ask(backend::Op::CloseQuietly(page));
    }

    /// Finds out whether a page plays sound now, told as
    /// [`PageEvent::Sound`] once the page has answered. Chromium does not
    /// say what it plays: the page is looked in, with what that can reach
    /// and what it cannot (see the `sound` module). A page that does not
    /// answer is not told of: whoever asks does not wait on it for ever.
    pub fn listen(&self, page: PageId) {
        backend::ask(backend::Op::Listen(page));
    }

    /// Mutes the sound of a page, or lets it be heard again. The page
    /// plays on, and is not told: it is the sound it makes that is not
    /// heard. A page stays muted as it goes from document to document, and
    /// as long as it is open.
    pub fn mute_page(&self, page: PageId, muted: bool) {
        backend::ask(backend::Op::Mute(page, muted));
    }

    /// Has the media of a page play or pause, in the frames that told of
    /// media of that kind: see [`PageEvent::Media`].
    pub fn control_media(&self, page: PageId, control: MediaControl) {
        backend::ask(backend::Op::ControlMedia(page, control));
    }

    /// The user clicked the notification `notification` of `page`: the
    /// document that showed it hears the click, if it is still there.
    pub fn click_notification(&self, page: PageId, notification: NotificationId) {
        backend::ask(backend::Op::ClickNotification(page, notification));
    }

    /// Shows the video that plays in a page in picture in picture, in a
    /// window of its own over the others, or brings it back from there when
    /// the page shows one. As if the user had asked the page, which
    /// browsers require: the video is the largest that plays in the page's
    /// document or in the frames of its site; a video in a frame of another
    /// site is out of reach.
    pub fn picture_in_picture(&self, page: PageId) {
        backend::ask(backend::Op::PictureInPicture(page, true));
    }

    /// Brings a page's video back from picture in picture, if it is there.
    pub fn leave_picture_in_picture(&self, page: PageId) {
        backend::ask(backend::Op::PictureInPicture(page, false));
    }

    /// Keeps what private pages store while `kept`, though no private page
    /// is open: for private tabs that sleep, and find it again as they wake.
    /// Once not kept, it is gone with the last private page, or at once
    /// when there is none.
    pub fn keep_private_storage(&self, kept: bool) {
        backend::ask(backend::Op::KeepPrivateStorage(kept));
    }

    /// Deletes the separate storage `id` (see [`Storage::Separate`]) with
    /// all that sites stored there: its cookies at once, the rest once the
    /// pages still in it have closed, or, for what Chromium holds until it
    /// quits, at the next start (see [`sweep_storages`]). No page is opened
    /// in it again: one asked for is not opened, and told as closed.
    pub fn forget_storage(&self, id: u64) {
        backend::ask(backend::Op::ForgetStorage(id));
    }

    /// Makes `pages` the visible ones of `host`, side by side: each is at
    /// its place of the page area, counted from the left, and goes in the
    /// area of that place (see [`Engine::set_page_area`]). `None` is a
    /// place where the application shows something of its own. One page
    /// alone is at the first place. The other pages of that window are
    /// hidden and stop drawing, but for the one shown above them: see
    /// [`Engine::show_page_above`].
    pub fn show_pages(&self, host: HostWindow, pages: Vec<Option<PageId>>) {
        backend::ask(backend::Op::Show(host, pages));
    }

    /// Hides the visible pages of `host`: for when the application shows
    /// something of its own where they were. A page shown above them is not
    /// hidden with them: see [`Engine::hide_page_above`].
    pub fn hide_pages(&self, host: HostWindow) {
        backend::ask(backend::Op::HideAll(host));
    }

    /// Shows `page` above the visible ones of its window, which stay in view
    /// under it. One page at a time is shown this way in a window: it takes
    /// the place of the one that was.
    ///
    /// The page is seen once it is told where it goes, with
    /// [`Engine::set_area_above`]. From this call on, and until
    /// [`Engine::hide_page_above`], the mouse over the visible pages goes
    /// to the host window, as for inert pages: a page under another, or
    /// beside it, is looked at, and what a press on it means is the
    /// application's to say. The keyboard goes where the application gives
    /// it, as ever.
    pub fn show_page_above(&self, page: PageId) {
        backend::ask(backend::Op::ShowAbove(page));
    }

    /// No page is shown above the visible one of `host` any more. The page
    /// that was is hidden, unless it is made the visible one.
    pub fn hide_page_above(&self, host: HostWindow) {
        backend::ask(backend::Op::HideAbove(host));
    }

    /// Where the place of the page area of `host` at `place`, counted from
    /// the left, is in that window: the visible page at that place goes
    /// there, whichever it is. With `None` the page there has no place and
    /// is not seen until it is given one.
    ///
    /// Unlike the other methods, this one acts at once: the application calls
    /// it while it draws a frame, and the page must be in its new place when
    /// that frame is shown, or the two are seen apart for a moment.
    pub fn set_page_area(&self, host: HostWindow, place: usize, area: Option<Rect>) {
        backend::set_area(host, place, area);
    }

    /// How far the corners of the visible pages of `host` are rounded,
    /// whichever they are: the engine draws nothing outside that shape, and
    /// what is under it shows there. They are square until the application
    /// says otherwise.
    ///
    /// The engine does not smooth the rounded edge: the application draws
    /// its own corners over it. Like [`Engine::set_page_area`], it acts at
    /// once.
    pub fn set_page_corners(&self, host: HostWindow, corners: Corners) {
        backend::set_corners(host, corners);
    }

    /// Where the page shown above the visible one of `host` goes in that
    /// window, and how far its corners are rounded: the engine draws nothing
    /// outside that shape, and what is under it shows there. With `None`
    /// that page has no place and is not seen, whichever it is, until it is
    /// given one.
    ///
    /// The engine does not smooth the rounded edge: the application draws
    /// its own line over it.
    ///
    /// Like [`Engine::set_page_area`], it acts at once.
    pub fn set_area_above(&self, host: HostWindow, area: Option<(Rect, Corners)>) {
        backend::set_area_above(host, area);
    }

    /// The parts of the page area of `host` that the application draws over
    /// and wants the mouse in. Replaces the previous ones of that window.
    /// They are left to the application in each page they are over.
    pub fn set_overlays(&self, host: HostWindow, overlays: Vec<Overlay>) {
        backend::ask(backend::Op::SetOverlays(host, overlays));
    }

    /// While the pages of `host` are inert, the mouse over them goes to that
    /// window: for when the application shows something modal over the
    /// page. It holds for the page shown above another too.
    pub fn set_pages_inert(&self, host: HostWindow, inert: bool) {
        backend::ask(backend::Op::SetInert(host, inert));
    }

    /// Gives the keyboard to a page.
    pub fn focus_page(&self, page: PageId) {
        backend::ask(backend::Op::FocusPage(page));
    }

    /// Gives the keyboard to the host window, taking it from any page.
    pub fn focus_host(&self, host: HostWindow) {
        backend::ask(backend::Op::FocusHost(host));
    }

    /// Has the next load of `url` in `page` send this form, as a page of the
    /// site would: to be called before the page is sent there, or opened
    /// there. The form is sent once, and not at all when the page goes
    /// elsewhere first.
    pub fn send_form(&self, page: PageId, url: &str, content_type: &str, body: Vec<u8>) {
        let form = forms::Form {
            content_type: content_type.to_string(),
            body,
        };
        forms::hold(page, url, form);
    }

    /// Reads the image at `url` as `page` has it, with what the site knows
    /// of the user, and from what the page has loaded already where it can:
    /// told as [`Event::ImageOfPage`]. An address only the page knows, as a
    /// `data:` or `blob:` one, is read too.
    pub fn image_of_page(&self, id: FetchId, page: PageId, url: &str) {
        backend::ask(backend::Op::ImageOfPage {
            id,
            page,
            url: url.to_string(),
        });
    }

    pub fn navigate(&self, page: PageId, url: &str) {
        forms::sent_to(page, url);
        backend::ask(backend::Op::Navigate(page, url.to_string()));
    }

    /// Has the links the user follows in `page` to an address `leads_out`
    /// says leads out of it be told as [`PageEvent::OpenRequested`], and not
    /// followed; with `None`, every link is followed again. It holds for
    /// the page under this name, opened or not yet: an installed app's
    /// window hands the links to other sites to the browser.
    pub fn hand_out_links(&self, page: PageId, leads_out: Option<LeadsOut>) {
        links::hand_out(page, leads_out);
    }

    pub fn go_back(&self, page: PageId) {
        backend::ask(backend::Op::GoBack(page));
    }

    pub fn go_forward(&self, page: PageId) {
        backend::ask(backend::Op::GoForward(page));
    }

    /// Stops a page that is loading: it stays as far as it got.
    pub fn stop(&self, page: PageId) {
        backend::ask(backend::Op::Stop(page));
    }

    /// Has a page that took the whole screen give it back: it says so with
    /// [`PageEvent::FullScreen`]. Nothing happens for a page that has not
    /// taken it.
    pub fn leave_full_screen(&self, page: PageId) {
        backend::ask(backend::Op::LeaveFullScreen(page));
    }

    /// Reloads a page; `fresh` fetches everything again instead of using the cache.
    ///
    /// This is what brings back a page that stopped working (see
    /// [`PageEvent::StoppedWorking`]). One that stopped before it showed any
    /// document has none to load again: it is sent where it was last sent.
    ///
    /// It is also how a load that failed is tried again (see
    /// [`PageEvent::LoadFailed`]): the address that failed is loaded.
    pub fn reload(&self, page: PageId, fresh: bool) {
        backend::ask(backend::Op::Reload { page, fresh });
    }

    /// Has the page load again `url`, whose site's certificate is not
    /// trusted, all the same: the user chose to go on. The site is trusted
    /// anyway, at that port, until the browser quits.
    pub fn trust_anyway(&self, page: PageId, url: &str) {
        backend::ask(backend::Op::TrustAnyway {
            page,
            url: url.to_string(),
        });
    }

    pub fn zoom(&self, page: PageId, zoom: Zoom) {
        backend::ask(backend::Op::Zoom(page, zoom));
    }

    /// Looks for `text` in a page: marks every place it is, and brings the
    /// first one into view as the place it is at. Asked for the same text
    /// again, it goes on to the place after that one, or to the one before
    /// when not `forward`. What is found is reported as
    /// [`PageEvent::Found`]. Letter case is not told apart.
    pub fn find(&self, page: PageId, text: &str, forward: bool) {
        backend::ask(backend::Op::Find {
            page,
            text: text.to_string(),
            forward,
        });
    }

    /// Ends the search of a page: nothing stays marked in it.
    pub fn stop_finding(&self, page: PageId) {
        backend::ask(backend::Op::StopFinding(page));
    }

    /// Answers a page that asked for permission in
    /// [`PageEvent::PermissionRequested`]. A request is answered once, for
    /// all it asked for. One that is never answered ends as refused, with
    /// nothing kept of it: when its page goes elsewhere or is closed, and
    /// when the engine shuts down. Answering a request that is over does
    /// nothing.
    pub fn answer_permission(&self, request: PermissionRequestId, answer: PermissionAnswer) {
        backend::ask(backend::Op::AnswerPermission(request, answer));
    }

    /// Answers who asked the user to sign in, in [`PageEvent::SignInAsked`]:
    /// with a name and a password, which are sent to them, or with `None`,
    /// which gives them nothing. The page then shows what the server
    /// answers: what was asked for, its refusal, or the same question again
    /// when it does not take what it was given.
    ///
    /// The engine keeps what was given for as long as it runs and gives it
    /// again by itself to the same server, which is how HTTP has a user
    /// stay signed in. It writes none of it to the profile.
    ///
    /// A request is answered once. One that is never answered ends as if
    /// answered with `None`: when its page is sent elsewhere, stops working
    /// or is closed, and when the engine shuts down. Answering a request
    /// that is over does nothing.
    pub fn answer_sign_in(&self, request: SignInRequestId, credentials: Option<Credentials>) {
        backend::ask(backend::Op::AnswerSignIn(request, credentials));
    }

    /// Answers a dialog a page put to the user, in
    /// [`PageEvent::DialogAsked`]. The page's scripts go on from there.
    ///
    /// A dialog is answered once. One that is never answered ends as if
    /// dismissed: when its page goes elsewhere, stops working or is closed,
    /// and when the engine shuts down. Answering a dialog that is over does
    /// nothing.
    pub fn answer_dialog(&self, request: DialogRequestId, answer: DialogAnswer) {
        backend::ask(backend::Op::AnswerDialog(request, answer));
    }

    /// Forgets what the engine remembers about permissions for `origins`,
    /// each written as [`PageEvent::PermissionRequested`] names who asks:
    /// `https://example.org/`. That is the answers Chromium kept by itself
    /// (see [`PermissionAnswer`]). From then on a page of one of these
    /// origins that asks has the application asked again.
    ///
    /// Not everything is within reach: what one site was allowed inside
    /// another (its cookies there), the kinds of link it opens and the
    /// files it was given stay as they are. An origin that is no address
    /// is passed over.
    pub fn forget_permissions(&self, origins: impl IntoIterator<Item = String>) {
        backend::ask(backend::Op::ForgetPermissions(
            origins.into_iter().collect(),
        ));
    }

    /// Sets whether the pages of `origins`, written as who asks for a
    /// permission is (`https://example.org/`), run JavaScript and open the
    /// pop-ups they ask for by themselves. Chromium keeps it in the
    /// profile, for every request context the pages use; a page already
    /// loaded follows it once loaded again. The defaults are JavaScript on
    /// and pop-ups blocked.
    pub fn set_site_rules(&self, origins: impl IntoIterator<Item = String>, rules: SiteRules) {
        backend::ask(backend::Op::SetSiteRules(
            origins.into_iter().collect(),
            rules,
        ));
    }

    /// Has nothing play by itself in the pages of these sites, named as
    /// the application names them (a host without `www.`, with its port),
    /// in place of those named before: their media wait for the user to
    /// interact with the frame they are in. Elsewhere Chromium's own rule
    /// holds, by which what plays by itself starts muted. A document
    /// already loaded follows it once loaded again.
    pub fn block_autoplay_on(&self, sites: Vec<String>) {
        backend::ask(backend::Op::BlockAutoplayOn(sites));
    }

    /// The zoom of `page` now, as a factor of its own size: 1 for none.
    /// Chromium keeps a zoom for each host, in the profile. `None` while
    /// the page is not open.
    pub fn zoom_of(&self, page: PageId) -> Option<f32> {
        backend::zoom_now(page)
    }

    /// Refuses third-party cookies, or gives them back: those of a site
    /// that is only a part of another site's page, as a frame, an image or
    /// a script in it. Refused, such a site cannot tell that it is the same
    /// user it saw in the pages of other sites; some sites need them, to
    /// keep the user signed in to what they embed. It holds for the pages
    /// already open too, from their next request.
    ///
    /// A site keeps the cookies it marked as kept apart for each site it is
    /// part of, and a page may still ask the user to let it have its own.
    pub fn block_third_party_cookies(&self, block: bool) {
        backend::ask(backend::Op::BlockThirdPartyCookies(block));
    }

    /// Has names looked up as `lookup` says, from the next one looked up,
    /// for the pages already open too. Chromium keeps it with what it
    /// keeps for every profile.
    /// Keeps pages from loading over HTTP, or no longer, from the next page
    /// asked for. A site of the internet that cannot be reached over HTTPS
    /// then fails with [`LoadFailure::NotSecure`], until the user goes on
    /// to it with [`Engine::go_without_https`]. Sites of the local network
    /// load over HTTP all the same: their devices seldom have HTTPS.
    pub fn keep_to_https(&self, keep: bool) {
        privacy::keep_to_https(keep);
    }

    /// Has the page load again `url`, which could not be reached over
    /// HTTPS, over HTTP: the user chose to go on. Its site loads over HTTP
    /// until the browser quits.
    pub fn go_without_https(&self, page: PageId, url: &str) {
        backend::ask(backend::Op::GoWithoutHttps {
            page,
            url: url.to_string(),
        });
    }

    pub fn look_up_names(&self, lookup: NameLookup) {
        backend::ask(backend::Op::LookUpNames(lookup));
    }

    /// Has spelling checked in these languages, written as
    /// [`Languages::spelled`] are, from the next word typed, in the pages
    /// already open too.
    pub fn check_spelling_in(&self, languages: Vec<String>) {
        backend::ask(backend::Op::CheckSpellingIn(languages));
    }

    /// Fetches what is at `url` and reports it as [`Event::Fetched`]. The
    /// request is the browser's own and not a page's: it carries none of the
    /// user's cookies, does not pass the [`RequestFilter`], and is neither
    /// answered from the cache the pages use nor kept in it. It goes through
    /// the engine's network stack, so through the proxy the user's system is
    /// set to.
    pub fn fetch(&self, id: FetchId, url: &str) {
        backend::ask(backend::Op::Fetch {
            id,
            url: url.to_string(),
            into: None,
            user_agent: None,
        });
    }

    /// Sends `request` and reports what answered as [`Event::Answered`],
    /// whatever its status. As with [`Engine::fetch`], the request is the
    /// browser's own: it carries none of the user's cookies or stored
    /// credentials and keeps none it is given, does not pass the
    /// [`RequestFilter`], leaves nothing in the cache the pages use, and
    /// follows no redirect: a redirect is the answer.
    pub fn request(&self, id: FetchId, request: Request) {
        backend::ask(backend::Op::Request { id, request });
    }

    /// As [`Engine::request`], for an answer that comes in pieces over
    /// time, as a stream of server-sent events does: each piece is told as
    /// [`Event::Received`] when it arrives, and is not kept. The end is
    /// told as [`Event::Answered`], with no body. `limit` counts every
    /// piece: past it, the request is given up.
    pub fn stream(&self, id: FetchId, request: Request) {
        backend::ask(backend::Op::Stream { id, request });
    }

    /// Gives up the fetch or the request `id`, if it is still under way:
    /// its end is told as a failure of the network.
    pub fn cancel_fetch(&self, id: FetchId) {
        backend::ask(backend::Op::CancelFetch(id));
    }

    /// As [`Engine::fetch`], for what is too large to hold in memory: the
    /// content is written to `file` as it arrives, in place of whatever was
    /// there. [`Event::Saving`] tells how far it is and [`Event::Saved`] how
    /// it ended. `limit` is the most bytes taken: content that goes past it
    /// is given up, as is content the server did not send whole, and then
    /// no file is left.
    pub fn fetch_into(&self, id: FetchId, url: &str, file: &Path, limit: u64) {
        backend::ask(backend::Op::Fetch {
            id,
            url: url.to_string(),
            into: Some((file.to_path_buf(), limit)),
            user_agent: None,
        });
    }

    /// As [`Engine::fetch_into`], naming `user_agent` instead of the
    /// engine's: for a server that refuses Chromium's, as Mozilla's
    /// attachments of Firefox's settings do.
    pub fn fetch_into_as(&self, id: FetchId, url: &str, user_agent: &str, file: &Path, limit: u64) {
        backend::ask(backend::Op::Fetch {
            id,
            url: url.to_string(),
            into: Some((file.to_path_buf(), limit)),
            user_agent: Some(user_agent.to_string()),
        });
    }

    /// Answers [`DownloadEvent::Asked`]: the file is received and written at
    /// `path`, replacing what is there. The directory is made if it is
    /// missing.
    pub fn save_download(&self, id: DownloadId, path: impl Into<PathBuf>) {
        backend::ask(backend::Op::SaveDownload(id, path.into()));
    }

    /// Stops a download that has not ended, and removes what was received
    /// of it. It ends as [`DownloadEnd::Cancelled`].
    pub fn cancel_download(&self, id: DownloadId) {
        backend::ask(backend::Op::CancelDownload(id));
    }

    /// Pauses a download being received: it is told as
    /// [`DownloadEvent::Paused`], and keeps what arrived.
    pub fn pause_download(&self, id: DownloadId) {
        backend::ask(backend::Op::PauseDownload(id));
    }

    /// Has a paused or broken download go on, from where it stopped when
    /// the server allows it. It is told as received again.
    pub fn resume_download(&self, id: DownloadId) {
        backend::ask(backend::Op::ResumeDownload(id));
    }

    /// Fetches the rest of a file the browser had begun to download in an
    /// earlier run: `file` holds its first `from` bytes, and the server is
    /// asked for what comes after them. A server that sends the whole file
    /// instead has it written from the start.
    ///
    /// The request carries the user's cookies, as the page's download did,
    /// and goes through the engine's network stack; it does not pass the
    /// [`RequestFilter`]. [`Event::Saving`] tells how many bytes the file
    /// holds as they arrive, and [`Event::Saved`] how it ended. Whatever
    /// the end, nothing is removed: what arrived stays in `file`, to go on
    /// from later. [`Engine::cancel_fetch`] stops it.
    pub fn continue_download(&self, id: FetchId, url: &str, file: &Path, from: u64) {
        backend::ask(backend::Op::ContinueDownload {
            id,
            url: url.to_string(),
            file: file.to_path_buf(),
            from,
        });
    }

    /// Has the system's own dialog offer to print a page.
    pub fn print(&self, page: PageId) {
        backend::ask(backend::Op::Print(page));
    }

    /// Opens the developer tools of a page, in a window of their own.
    pub fn open_dev_tools(&self, page: PageId) {
        backend::ask(backend::Op::OpenDevTools(page, None));
    }

    /// Opens the developer tools of a page on what is at `at` in it, as
    /// [`Pointed::at`] says where.
    pub fn inspect(&self, page: PageId, at: (i32, i32)) {
        backend::ask(backend::Op::OpenDevTools(page, Some(at)));
    }

    /// Edits the text the user is in, in a page: in the field that has the
    /// page's keys, or what is selected in the page.
    pub fn edit(&self, page: PageId, edit: Edit) {
        backend::ask(backend::Op::Edit(page, edit));
    }

    /// Writes `word` in place of the misspelled word the page's menu was
    /// last asked on: see [`Pointed::misspelling`]. Nothing happens when
    /// the menu was asked elsewhere since.
    pub fn correct_spelling(&self, page: PageId, word: &str) {
        backend::ask(backend::Op::CorrectSpelling(page, word.to_string()));
    }

    /// Has the spelling checker know `word` from now on, in every page: it
    /// is kept in the profile.
    pub fn learn_word(&self, page: PageId, word: &str) {
        backend::ask(backend::Op::LearnWord(page, word.to_string()));
    }

    /// Has a page fetch `url` as a file to keep: a download as any other,
    /// told with [`Event::Download`].
    pub fn download(&self, page: PageId, url: &str) {
        backend::ask(backend::Op::Download(page, url.to_string()));
    }

    /// Fills the login form the user was last in, in the frame `at`
    /// names, with `login`: its name field and its password field, as if
    /// typed, so that the page's scripts hear it. Nothing is filled when
    /// the document of that frame is no longer of `at`'s origin, which is
    /// checked by the browser and again in the frame, nor in a frame of
    /// another page.
    ///
    /// To be asked only for what the user chose: the engine fills nothing
    /// by itself.
    pub fn fill_login(&self, page: PageId, at: &LoginFrame, login: Credentials) {
        backend::ask(backend::Op::FillLogin(page, at.clone(), login));
    }

    /// Whether passkeys can be listed under a login field, as this CEF tells
    /// them. Without it, Chromium's own popup lists them.
    pub fn lists_passkeys() -> bool {
        passkeys::available()
    }

    /// Has the passkeys the document in the frame `at` asks for, for the
    /// user to choose one under its login field, told as
    /// [`PageEvent::Passkeys`]. From the first time on, Chromium's own popup
    /// lists none.
    pub fn read_passkeys(&self, page: PageId, at: &LoginFrame) {
        backend::ask(backend::Op::ReadPasskeys(page, at.clone()));
    }

    /// Signs in to the frame `at` with the passkey `id`, one that was told
    /// for it: the system then asks the user for their finger or their code.
    /// Nothing is done when the page no longer waits for it. To be asked only
    /// for what the user chose.
    pub fn use_passkey(&self, page: PageId, at: &LoginFrame, id: String) {
        backend::ask(backend::Op::UsePasskey(page, at.clone(), Some(id)));
    }

    /// Signs in to the frame `at` with a passkey of a phone or a security
    /// key: Chromium's dialog opens over the page, with a code to scan.
    pub fn use_passkey_elsewhere(&self, page: PageId, at: &LoginFrame) {
        backend::ask(backend::Op::UsePasskey(page, at.clone(), None));
    }

    /// Writes `code` in the field of one-time codes the user was last in,
    /// in the frame `at` names, as if typed; in the boxes of one digit
    /// each that follow it, one digit a box, when the field takes one
    /// character. Checked as [`Engine::fill_login`] is, and to be asked
    /// only for what the user chose.
    pub fn fill_code(&self, page: PageId, at: &LoginFrame, code: String) {
        backend::ask(backend::Op::FillCode(page, at.clone(), code));
    }

    /// Writes `password` in the field for a new password the user was last
    /// in, in the frame `at` names, and in the one that asks for it again,
    /// as if typed. Checked as [`Engine::fill_login`] is.
    pub fn fill_strong_password(&self, page: PageId, at: &LoginFrame, password: String) {
        let login = Credentials {
            name: String::new(),
            password,
        };
        backend::ask(backend::Op::FillStrongPassword(page, at.clone(), login));
    }

    /// Fills the form the user was last in, in the frame `at` names, with
    /// `fills`: each field named by its place among those told with
    /// [`PageEvent::FormFieldEntered`], as if typed, so that the page's
    /// scripts hear it. A field the user filled already is left as it is,
    /// but the one they are in. Nothing is filled when the document of that
    /// frame is no longer of `at`'s origin, which is checked by the browser
    /// and again in the frame.
    ///
    /// To be asked only for what the user chose: the engine fills nothing
    /// by itself.
    pub fn fill_form(&self, page: PageId, at: &LoginFrame, fills: Vec<FormFill>) {
        backend::ask(backend::Op::FillForm(page, at.clone(), fills));
    }

    /// Calls `method` of the developer tools protocol in a page, with
    /// `params`, a JSON object, and tells its answer as
    /// [`Event::DevToolsAnswered`]: what the browser does in a page on the
    /// user's behalf, as reading it or pressing in it, through the
    /// protocol's own means (`Runtime`, `DOM`, `Input`, `Page`...).
    ///
    /// A page whose browser is not made yet, or that is gone, has the call
    /// answered with an error at once. A page that closes before it
    /// answers never answers: whoever waits gives up after a while. The
    /// parameters are not logged: they may hold what the user types.
    pub fn call_dev_tools(&self, page: PageId, call: DevToolsCall, method: &str, params: &str) {
        backend::ask(backend::Op::CallDevTools {
            page,
            call,
            method: method.to_string(),
            params: dev_tools::Params(params.to_string()),
        });
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        backend::stop(None);
    }
}
