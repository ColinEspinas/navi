//! Live folders, as the shell has the user make them and use them, and
//! keeps them filled.
//!
//! "New live folder" opens a card that asks for an address: a feed's, or a
//! site's, whose page is read for the feeds it names (see
//! [`browser_core::feeds`]). The address is checked before the folder is
//! made: what it gives must be a feed. The card that edits a folder asks
//! the same, with its name, how often it is fetched and how many items it
//! lists.
//!
//! The normal window in front looks after the live folders, which every
//! normal window shares: a few seconds after it opens, and every minute
//! since, it fetches the feeds that are due, one after another, those the
//! user asked to refresh first. The others have what it fetched as it
//! publishes it. A private window's session has none, nor has a mini
//! window's.
//!
//! Opening an item opens a tab of the space shown on its address, as a link
//! would, and marks it read. The items show the icon of their site: the one
//! its pages gave, or else one fetched once a run: the site's
//! `/favicon.ico`, or the icon its feed names, or the one its home page
//! names in its head. One fetched is kept in the profile as a page's is.

use super::{About, Menu, Shell};
use crate::{
    context_menu::{Action, Item},
    feed_fetch::{self, Asking},
    sidebar_keys::{self, Spot},
    sidebar_live::{LiveAction, LiveAsk, LiveFace, LiveItemFace},
};
use browser_core::{
    Command, Keymap, Placement, address,
    feeds::{self, FeedError},
    session::live_folders::{
        COUNTS, LiveFolder, LiveFolderChange, LiveFolderId, RefreshEvery, Refreshed,
    },
};
use engine::Engine;
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Dialog, Field, IconName, InputGroup,
    SegmentedControl, Shape, Spinner, TextField, tokens,
};
use futures::{
    FutureExt as _, StreamExt as _,
    channel::mpsc::{self, UnboundedReceiver, UnboundedSender},
};
use gpui::{
    App, AppContext as _, AsyncApp, BackgroundExecutor, Context, Entity, Focusable as _, Image,
    ImageFormat, IntoElement, ParentElement as _, SharedString, Styled as _, WeakEntity, Window,
    div, prelude::FluentBuilder as _, px,
};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

/// How long after the window opens the feeds that are due are fetched.
const FIRST_LOOK: Duration = Duration::from_secs(5);
/// How often the window looks for feeds that are due.
const LOOK_EVERY: Duration = Duration::from_secs(60);
/// How long a site's icon kept in the profile is waited for, before it is
/// fetched.
const ICON_ON_DISK_WAIT: Duration = Duration::from_secs(2);
/// The pause between two fetches: the feeds are fetched one at a time.
const BETWEEN: Duration = Duration::from_secs(1);
/// How many feeds a site's page names are tried, in their order.
const FEEDS_TRIED: usize = 3;

/// What the window keeps for its live folders.
pub(super) struct LiveFolders {
    card: Card,
    /// Has the window look for feeds to fetch now.
    wake: UnboundedSender<()>,
    /// The folder whose feed is being fetched.
    refreshing: Option<LiveFolderId>,
    /// The folders the user asked to refresh, the first asked first.
    asked: Vec<LiveFolderId>,
    /// The icons fetched for sites no page gave one for, by site.
    icons: HashMap<String, Arc<Image>>,
    /// The sites whose icon was asked for this run.
    icons_asked: HashSet<String>,
}

/// The card that makes a live folder, or changes one.
struct Card {
    open: bool,
    /// The folder changed, or none for a new one.
    editing: Option<LiveFolderId>,
    address: Entity<TextField>,
    name: Entity<TextField>,
    every: RefreshEvery,
    count: usize,
    /// The address is being checked.
    checking: bool,
    /// Why the address is not a feed's.
    problem: Option<SharedString>,
    /// Counts the checks: the answer to one that is no longer awaited is
    /// dropped.
    check: u64,
}

impl LiveFolders {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Shell>) -> Self {
        let (wake, woken) = mpsc::unbounded();
        cx.spawn(async move |shell, cx| keep_filled(shell, woken, cx).await)
            .detach();
        let address = cx.new(|cx| TextField::new(window, cx).placeholder("example.com"));
        let name = cx.new(|cx| TextField::new(window, cx));
        Self {
            card: Card {
                open: false,
                editing: None,
                address,
                name,
                every: RefreshEvery::default(),
                count: browser_core::session::live_folders::SHOWN,
                checking: false,
                problem: None,
                check: 0,
            },
            wake,
            refreshing: None,
            asked: Vec::new(),
            icons: HashMap::new(),
            icons_asked: HashSet::new(),
        }
    }

    /// Whether the card is up: it has the keys, and the pages have no
    /// pointer.
    pub(super) fn is_open(&self) -> bool {
        self.card.open
    }

    /// The card takes the keys itself as it opens; given them again, its
    /// fields keep them.
    pub(super) fn take_keys(&self, window: &mut Window, cx: &mut App) {
        if !self.card.open {
            return;
        }
        let address = self.card.address.focus_handle(cx);
        let name = self.card.name.focus_handle(cx);
        if !address.is_focused(window) && !name.is_focused(window) {
            let first = match self.card.editing {
                Some(_) => name,
                None => address,
            };
            window.focus(&first, cx);
        }
    }
}

/// A feed to fetch now, and what to ask its server.
struct Due {
    id: LiveFolderId,
    engine: std::rc::Rc<Engine>,
    url: String,
    asking: Asking,
}

/// Fetches the feeds of the window's live folders as they fall due, until
/// the window is gone.
async fn keep_filled(
    shell: WeakEntity<Shell>,
    mut woken: UnboundedReceiver<()>,
    cx: &mut AsyncApp,
) {
    let executor = cx.background_executor().clone();
    executor.timer(FIRST_LOOK).await;
    if shell
        .update(cx, |shell, cx| shell.ask_live_icons(cx))
        .is_err()
    {
        return;
    }
    loop {
        let Ok(next) = shell.update(cx, |shell, cx| shell.next_live_fetch(cx)) else {
            return;
        };
        match next {
            Some(Due {
                id,
                engine,
                url,
                asking,
            }) => {
                let refreshed = fetch_feed(&engine, &executor, &url, &asking).await;
                let fetched = shell.update(cx, |shell, cx| shell.live_fetched(id, refreshed, cx));
                if fetched.is_err() {
                    return;
                }
                executor.timer(BETWEEN).await;
            }
            None => {
                let late = executor.timer(LOOK_EVERY).fuse();
                futures::pin_mut!(late);
                futures::select! {
                    woke = woken.next() => if woke.is_none() { return },
                    _ = late => {}
                }
            }
        }
    }
}

/// What a fetch of a feed at `url` came to.
async fn fetch_feed(
    engine: &Engine,
    executor: &BackgroundExecutor,
    url: &str,
    asking: &Asking,
) -> Refreshed {
    match feed_fetch::get(engine, executor, url, asking).await {
        Err(why) => Refreshed::Failed(why),
        Ok(answer) if answer.is_unchanged() => Refreshed::Unchanged,
        Ok(answer) => match feeds::parse(&answer.body, &answer.url) {
            Ok(feed) => fetched(feed, &answer),
            Err(error) => Refreshed::Failed(feed_problem(&error)),
        },
    }
}

fn fetched(feed: feeds::Feed, answer: &feed_fetch::Fetched) -> Refreshed {
    Refreshed::Fetched {
        feed,
        etag: answer.header("etag").map(str::to_string),
        modified: answer.header("last-modified").map(str::to_string),
    }
}

fn feed_problem(error: &FeedError) -> String {
    match error {
        FeedError::NotAFeed => "Not a feed".to_string(),
        FeedError::Malformed(_) => "The feed is broken".to_string(),
    }
}

/// The address the user typed, as a web address. One typed without its
/// scheme is taken as HTTPS, as the command bar takes it, but for this
/// machine and a bare IP address, which are taken as HTTP.
fn typed_address(typed: &str) -> Result<String, &'static str> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Err("Type an address");
    }
    let parsed = match typed.contains("://") {
        true => url::Url::parse(typed),
        false => url::Url::parse(&format!("https://{typed}")).map(|mut url| {
            let local = match url.host() {
                Some(url::Host::Domain(name)) => {
                    name.eq_ignore_ascii_case("localhost") || name.ends_with(".localhost")
                }
                Some(url::Host::Ipv4(_) | url::Host::Ipv6(_)) => true,
                None => false,
            };
            if local {
                let _ = url.set_scheme("http");
            }
            url
        }),
    };
    match parsed {
        Ok(url) if matches!(url.scheme(), "http" | "https") && url.host().is_some() => {
            Ok(url.to_string())
        }
        _ => Err("Not a web address"),
    }
}

/// Finds the feed `address` is, or the one the page at `address` names:
/// its address, and the feed as it was fetched.
async fn find_feed(
    engine: &Engine,
    executor: &BackgroundExecutor,
    address: &str,
) -> Result<(String, Refreshed), String> {
    let first = feed_fetch::get(engine, executor, address, &Asking::default()).await?;
    match feeds::parse(&first.body, &first.url) {
        Ok(feed) => return Ok((first.url.clone(), fetched(feed, &first))),
        Err(error @ FeedError::Malformed(_)) => return Err(feed_problem(&error)),
        Err(FeedError::NotAFeed) => {}
    }
    let named = feeds::feeds_in(&first.body, &first.url);
    let mut problem = "No feed found at this address".to_string();
    for url in named.into_iter().take(FEEDS_TRIED) {
        match feed_fetch::get(engine, executor, &url, &Asking::default()).await {
            Ok(answer) => match feeds::parse(&answer.body, &answer.url) {
                Ok(feed) => return Ok((answer.url.clone(), fetched(feed, &answer))),
                Err(error) => problem = feed_problem(&error),
            },
            Err(why) => problem = why,
        }
    }
    Err(problem)
}

/// What the picture `bytes` is, when it is one the toolkit draws.
fn picture_format(bytes: &[u8]) -> Option<ImageFormat> {
    let start = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).to_ascii_lowercase();
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0, 0, 1, 0, ..] => Some(ImageFormat::Ico),
        [b'G', b'I', b'F', ..] => Some(ImageFormat::Gif),
        [0xff, 0xd8, ..] => Some(ImageFormat::Jpeg),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        _ if start.trim_start().starts_with("<svg") || start.contains("<svg") => {
            Some(ImageFormat::Svg)
        }
        _ => None,
    }
}

/// Fetches an icon for the site at `origin`: its `/favicon.ico`, or else
/// `named`, the one its feed names, or else the one its home page names in
/// its head. The picture found, and what it is.
async fn fetch_icon(
    engine: &Engine,
    executor: &BackgroundExecutor,
    origin: &str,
    named: Option<String>,
) -> Option<(ImageFormat, Vec<u8>)> {
    let picture = async |url: &str| {
        let asking = Asking {
            icon: true,
            ..Asking::default()
        };
        let answer = feed_fetch::get(engine, executor, url, &asking).await.ok()?;
        picture_format(&answer.body).map(|format| (format, answer.body))
    };
    if let Some(found) = picture(&format!("{origin}/favicon.ico")).await {
        return Some(found);
    }
    if let Some(named) = named
        && let Some(found) = picture(&named).await
    {
        return Some(found);
    }
    let home = feed_fetch::get(engine, executor, &format!("{origin}/"), &Asking::default())
        .await
        .ok()?;
    let named = feeds::icon_in(&home.body, &home.url)?;
    picture(&named).await
}

/// `bytes`, a picture of `format`, as a PNG, for the profile to keep it:
/// `None` for a drawing, which it does not keep, and for what cannot be
/// read.
fn as_png(format: ImageFormat, bytes: &[u8]) -> Option<Vec<u8>> {
    let format = match format {
        ImageFormat::Png => return Some(bytes.to_vec()),
        ImageFormat::Ico => image::ImageFormat::Ico,
        ImageFormat::Jpeg => image::ImageFormat::Jpeg,
        ImageFormat::Gif => image::ImageFormat::Gif,
        ImageFormat::Webp => image::ImageFormat::WebP,
        _ => return None,
    };
    let picture = image::load_from_memory_with_format(bytes, format).ok()?;
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// The site's own address: where its `/favicon.ico` is.
fn origin_of(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let origin = url.origin();
    origin.is_tuple().then(|| origin.ascii_serialization())
}

impl Shell {
    /// Opens the card that makes a live folder in the space shown. A
    /// private window has none.
    pub(super) fn new_live_folder(&mut self, cx: &mut Context<Self>) {
        self.bar = None;
        if self.session.is_private() {
            return;
        }
        let card = &mut self.folders.live.card;
        card.open = true;
        card.editing = None;
        card.checking = false;
        card.problem = None;
        card.every = RefreshEvery::default();
        card.count = browser_core::session::live_folders::SHOWN;
        card.address.update(cx, |field, cx| field.set_text("", cx));
    }

    /// Opens the card that changes the live folder `id`.
    pub(super) fn edit_live_folder(&mut self, id: LiveFolderId, cx: &mut Context<Self>) {
        let Some(folder) = self.session.live_folder(id) else {
            return;
        };
        let (name, feed, every, count) = (
            folder.name().to_string(),
            folder.feed().to_string(),
            folder.every(),
            folder.count(),
        );
        let card = &mut self.folders.live.card;
        card.open = true;
        card.editing = Some(id);
        card.checking = false;
        card.problem = None;
        card.every = every;
        card.count = count;
        card.name.update(cx, |field, cx| {
            field.set_text(name, cx);
            field.select_all(cx);
        });
        card.address
            .update(cx, |field, cx| field.set_text(feed, cx));
    }

    /// Puts the card away, and forgets the check under way.
    fn close_live_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = &mut self.folders.live.card;
        card.open = false;
        card.checking = false;
        card.check += 1;
        self.settle(window, cx);
    }

    /// Makes the folder the card asks for, or changes the one it edits.
    /// An address other than the folder's is checked first: the card waits
    /// for it, and says why it is no feed's.
    fn submit_live_card(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let card = &self.folders.live.card;
        if !card.open || card.checking {
            return;
        }
        let typed = card.address.read(cx).text().to_string();
        let address = match typed_address(&typed) {
            Ok(address) => address,
            Err(problem) => {
                self.folders.live.card.problem = Some(problem.into());
                cx.notify();
                return;
            }
        };
        let change = LiveFolderChange {
            name: card.name.read(cx).text().to_string(),
            feed: address.clone(),
            every: card.every,
            count: card.count,
        };
        // The same feed needs no check.
        if let Some(id) = card.editing
            && self
                .session
                .live_folder(id)
                .is_some_and(|folder| folder.feed() == address || folder.feed() == typed.trim())
        {
            let feed = self
                .session
                .live_folder(id)
                .map(|folder| folder.feed().to_string());
            self.session.change_live_folder(
                id,
                LiveFolderChange {
                    feed: feed.unwrap_or(address),
                    ..change
                },
            );
            self.live_changed(cx);
            return self.close_live_card(window, cx);
        }
        let card = &mut self.folders.live.card;
        card.checking = true;
        card.problem = None;
        card.check += 1;
        let (check, editing) = (card.check, card.editing);
        let engine = self.engine.clone();
        cx.notify();
        cx.spawn_in(window, async move |shell, cx| {
            let executor = cx.background_executor().clone();
            let found = find_feed(&engine, &executor, &address).await;
            let _ = shell.update_in(cx, |shell, window, cx| {
                let card = &mut shell.folders.live.card;
                if !card.open || card.check != check {
                    return;
                }
                card.checking = false;
                match found {
                    Err(problem) => {
                        card.problem = Some(problem.into());
                        cx.notify();
                    }
                    Ok((feed, refreshed)) => {
                        let now = crate::system::now();
                        match editing {
                            Some(id) => {
                                shell.session.change_live_folder(
                                    id,
                                    LiveFolderChange {
                                        feed,
                                        ..change.clone()
                                    },
                                );
                                shell.session.live_refreshed(id, refreshed, now);
                            }
                            None => {
                                shell.session.add_live_folder(&feed, refreshed, now);
                            }
                        }
                        shell.live_changed(cx);
                        shell.close_live_card(window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The live folders changed: they are drawn again, saved a little
    /// later, and the icons of their sites asked for.
    fn live_changed(&mut self, cx: &mut Context<Self>) {
        self.ask_live_icons(cx);
        self.schedule_save(cx);
        cx.notify();
    }

    /// Asks for the icons of the sites of the live folders that no page
    /// gave one for.
    fn ask_live_icons(&mut self, cx: &mut Context<Self>) {
        let sites: Vec<(String, Option<String>)> = self
            .session
            .spaces()
            .iter()
            .flat_map(|space| space.live_folders())
            .map(|folder| (folder.site().to_string(), folder.icon().map(str::to_string)))
            .collect();
        for (site, named) in sites {
            self.ask_live_icon(&site, named, cx);
        }
    }

    /// The next feed to fetch, and what to ask its server: those the user
    /// asked for first, then those due. Marks it as being fetched.
    fn next_live_fetch(&mut self, cx: &mut Context<Self>) -> Option<Due> {
        // The feeds that fall due are fetched by the window in front: the
        // others have what it fetched as it publishes it.
        let fetches_due =
            !self.shares() || self.browser.read(cx).front_window() == Some(self.handle);
        let live = &mut self.folders.live;
        live.refreshing = None;
        let session = &self.session;
        live.asked.retain(|id| session.live_folder(*id).is_some());
        let id = match live.asked.first().copied() {
            Some(id) => {
                live.asked.remove(0);
                id
            }
            None if fetches_due => *session.live_folders_due(crate::system::now()).first()?,
            None => return None,
        };
        let folder = session.live_folder(id)?;
        // A refresh the user asked for asks whether the feed changed too:
        // a server that says it did not is believed.
        let (etag, modified) = folder.validators();
        let asking = Asking {
            etag: etag.map(str::to_string),
            modified: modified.map(str::to_string),
            icon: false,
            largest: None,
        };
        let url = folder.feed().to_string();
        live.refreshing = Some(id);
        cx.notify();
        Some(Due {
            id,
            engine: self.engine.clone(),
            url,
            asking,
        })
    }

    /// Takes in what a fetch of the feed of `id` came to.
    fn live_fetched(&mut self, id: LiveFolderId, refreshed: Refreshed, cx: &mut Context<Self>) {
        if let Refreshed::Failed(why) = &refreshed {
            log::info!("a live folder's feed could not be read: {why}");
        }
        self.folders.live.refreshing = None;
        self.session
            .live_refreshed(id, refreshed, crate::system::now());
        self.live_changed(cx);
    }

    /// Has the feed of `id` fetched now, after any being fetched.
    fn refresh_live_folder(&mut self, id: LiveFolderId) {
        let live = &mut self.folders.live;
        if live.refreshing != Some(id) && !live.asked.contains(&id) {
            live.asked.push(id);
        }
        let _ = live.wake.unbounded_send(());
    }

    /// Asks for the icon of `site` when no page gave one, in this run or
    /// before (the profile keeps those), once a run: its `/favicon.ico`,
    /// or else `named`, the one its feed names, or else the one its home
    /// page names. A picture the profile can keep is kept there, as a page's
    /// icon is.
    fn ask_live_icon(&mut self, site: &str, named: Option<String>, cx: &mut Context<Self>) {
        let host = address::site_of(site).to_string();
        let known = self.browser.read(cx).icons().get(&host).is_some()
            || self.folders.live.icons.contains_key(&host);
        if known || !self.folders.live.icons_asked.insert(host.clone()) {
            return;
        }
        let Some(origin) = origin_of(site) else {
            return;
        };
        let engine = self.engine.clone();
        cx.spawn(async move |shell, cx| {
            let executor = cx.background_executor().clone();
            // One kept in the profile is read from disk on being asked for,
            // above, and is there in a moment.
            executor.timer(ICON_ON_DISK_WAIT).await;
            let kept = shell
                .update(cx, |shell, cx| {
                    shell.browser.read(cx).icons().get(&host).is_some()
                })
                .unwrap_or(true);
            if kept {
                return;
            }
            let Some((format, bytes)) = fetch_icon(&engine, &executor, &origin, named).await else {
                log::debug!("no icon found for {origin}");
                return;
            };
            let png = as_png(format, &bytes);
            let icon = Arc::new(Image::from_bytes(format, bytes));
            let _ = shell.update(cx, |shell, cx| {
                shell.folders.live.icons.insert(host, icon);
                if let Some(png) = png {
                    let private = shell.session.is_private();
                    let open: HashSet<&str> = shell
                        .session
                        .all_tabs()
                        .map(|tab| address::site_of(tab.url()))
                        .collect();
                    shell.browser.update(cx, |browser, cx| {
                        browser.remember_icon(&origin, png, private, open, cx);
                    });
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The icon of the site of `url`: the one its pages gave, or the one
    /// fetched for it.
    fn live_icon(&self, url: &str, cx: &App) -> Option<Arc<Image>> {
        let site = address::site_of(url);
        self.browser
            .read(cx)
            .icons()
            .get(site)
            .or_else(|| self.folders.live.icons.get(site))
            .cloned()
    }

    /// The live folders of the space shown, for the sidebar. A private
    /// window shows none.
    pub(super) fn live_faces(&self, cx: &App) -> Vec<LiveFace> {
        if self.session.is_private() {
            return Vec::new();
        }
        let under_menu = self.menu.is_some();
        self.session
            .live_folders()
            .iter()
            .map(|folder| {
                let site_icon = self.live_icon(folder.site(), cx);
                LiveFace {
                    id: folder.id(),
                    name: folder.name().to_string().into(),
                    open: folder.is_open(),
                    unread: folder.unread(),
                    failure: folder.failure().map(|why| why.to_string().into()),
                    refreshing: self.folders.live.refreshing == Some(folder.id()),
                    under_menu,
                    keyed: false,
                    items: folder
                        .items()
                        .iter()
                        .map(|item| LiveItemFace {
                            id: item.id.clone(),
                            title: item.title.clone().into(),
                            icon: self.live_icon(&item.url, cx).or_else(|| site_icon.clone()),
                            unread: !item.read,
                            keyed: false,
                        })
                        .collect(),
                }
            })
            .collect()
    }

    /// Does what the user asked of the live folders.
    pub(super) fn on_live(&mut self, asked: LiveAsk, window: &mut Window, cx: &mut Context<Self>) {
        match asked {
            LiveAsk::Toggle(id) => {
                let open = self
                    .session
                    .live_folder(id)
                    .is_some_and(LiveFolder::is_open);
                self.session.open_live_folder(id, !open);
                self.schedule_save(cx);
            }
            LiveAsk::Menu(id, at) => {
                let unread = self.session.live_folder(id).map_or(0, LiveFolder::unread);
                // Asked for with the keys on the folder's row, which they
                // stay on.
                let on_row = self.keyed_row(window) == Some(&Spot::LiveFolder(id));
                self.menu = Some(Menu {
                    about: About::LiveFolder(id),
                    at,
                    groups: live_folder_menu(unread, self.keymap(cx), on_row),
                    highlighted: None,
                    sub: None,
                });
            }
            LiveAsk::Open { folder, item, go } => {
                let url = self
                    .session
                    .live_folder(folder)
                    .and_then(|folder| folder.items().iter().find(|listed| listed.id == item))
                    .map(|item| item.url.clone());
                if let Some(url) = url {
                    self.session.open(url, Placement::End, go);
                    self.session.mark_live_item(folder, &item, true);
                    self.bar = None;
                    self.schedule_save(cx);
                }
            }
        }
        self.settle(window, cx);
    }

    /// Takes an action of the menu of the live folder `id`.
    pub(super) fn take_on_live_folder(
        &mut self,
        id: LiveFolderId,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::Live(LiveAction::MarkRead) => {
                self.session.mark_live_folder_read(id);
                self.schedule_save(cx);
            }
            Action::Live(LiveAction::Refresh) => self.refresh_live_folder(id),
            Action::Live(LiveAction::Edit) => self.edit_live_folder(id, cx),
            Action::Live(LiveAction::Delete) => {
                self.session.delete_live_folder(id);
                self.folders.live.asked.retain(|asked| *asked != id);
                self.schedule_save(cx);
            }
            Action::Run(command) => return self.run(command, window, cx),
            _ => {}
        }
        self.settle(window, cx);
    }

    /// The card that makes a live folder or changes one, drawn over
    /// everything while it is up and while it fades.
    pub(super) fn live_folder_card(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let colors = cx.theme().colors();
        let card = &self.folders.live.card;
        let shell = cx.weak_entity();
        let with_shell = move |act: fn(&mut Shell, &mut Window, &mut Context<Shell>)| {
            let shell = shell.clone();
            move |window: &mut Window, cx: &mut App| {
                shell.update(cx, |shell, cx| act(shell, window, cx)).ok();
            }
        };
        let close = with_shell(Shell::close_live_card);
        let submit = with_shell(Shell::submit_live_card);
        let editing = card.editing.is_some();
        let address_focus = card.address.read(cx).focus_handle(cx);
        let name_focus = card.name.read(cx).focus_handle(cx);
        let address = Field::new(
            "live-folder-address-label",
            "Address",
            InputGroup::new("live-folder-address", card.address.clone())
                .start(IconName::Link)
                .when(card.checking, |group| {
                    group.end(
                        div()
                            .px(px(6.))
                            .child(Spinner::new("live-folder-checking").size(px(14.))),
                    )
                }),
        )
        .focus(&address_focus);
        let address = match editing {
            true => address,
            false => address.helper("A feed, or a site that has one"),
        };
        // Why the address is no feed's, in place of the help.
        let problem = card.problem.clone().map(|problem| {
            div()
                .text_size(px(tokens::TEXT_SM))
                .text_color(colors.red)
                .child(problem)
        });
        let choose = |pick: fn(&mut Card, usize)| {
            let shell = cx.weak_entity();
            move |at: usize, _: &mut Window, cx: &mut App| {
                shell
                    .update(cx, |shell, cx| {
                        pick(&mut shell.folders.live.card, at);
                        cx.notify();
                    })
                    .ok();
            }
        };
        let every = SegmentedControl::new(
            "live-folder-every",
            RefreshEvery::ALL
                .iter()
                .position(|every| *every == card.every)
                .unwrap_or(1),
        )
        .shape(Shape::Rounded)
        .fill()
        .on_change(choose(|card, at| {
            card.every = RefreshEvery::ALL.get(at).copied().unwrap_or_default();
        }));
        let every = RefreshEvery::ALL
            .iter()
            .fold(every, |control, every| control.option(every.label()));
        let count = SegmentedControl::new(
            "live-folder-count",
            COUNTS
                .iter()
                .position(|count| *count == card.count)
                .unwrap_or(1),
        )
        .shape(Shape::Rounded)
        .fill()
        .on_change(choose(|card, at| {
            card.count = COUNTS.get(at).copied().unwrap_or(card.count);
        }));
        let count = COUNTS
            .iter()
            .fold(count, |control, count| control.option(count.to_string()));
        let body = div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_4))
            .when(editing, |body| {
                body.child(
                    Field::new(
                        "live-folder-name-label",
                        "Name",
                        InputGroup::new("live-folder-name", card.name.clone()),
                    )
                    .focus(&name_focus),
                )
            })
            .child(address)
            .children(problem)
            .when(editing, |body| {
                body.child(Field::new(
                    "live-folder-every-label",
                    "Refresh every",
                    every,
                ))
                .child(Field::new(
                    "live-folder-count-label",
                    "Items shown",
                    count,
                ))
            });
        let ready = !card.checking;
        let (title, action) = match editing {
            true => ("Edit live folder", "Save"),
            false => ("New live folder", "Add"),
        };
        Dialog::new("live-folder", card.open)
            .title(title)
            .when(!editing, |dialog| {
                dialog.description("Lists the newest posts of a site, and fills itself.")
            })
            .first_focus(if editing { &name_focus } else { &address_focus })
            .on_dismiss(close.clone())
            .on_submit(submit.clone())
            .child(body)
            .action(
                Button::new("live-folder-cancel")
                    .label("Cancel")
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .on_click(move |_, window, cx| close(window, cx)),
            )
            .action(
                Button::new("live-folder-submit")
                    .label(action)
                    .variant(ButtonVariant::Primary)
                    .size(ButtonSize::Sm)
                    .shape(Shape::Rounded)
                    .disabled(!ready)
                    .on_click(move |_, window, cx| submit(window, cx)),
            )
    }
}

/// What can be done with a live folder, from its menu. Its feed is edited
/// with the key that renames a row, on its row, when the menu was asked for
/// `on_row`, the keys there.
fn live_folder_menu(unread: usize, keymap: &Keymap, on_row: bool) -> Vec<Vec<Item>> {
    let edit = on_row.then(|| sidebar_keys::row_chord(sidebar_keys::RENAME));
    vec![
        vec![
            Item::new("Mark all as read", Action::Live(LiveAction::MarkRead)).enabled(unread > 0),
            Item::new("Refresh", Action::Live(LiveAction::Refresh)),
            Item::new("Edit feed", Action::Live(LiveAction::Edit)).keys(edit),
        ],
        vec![
            Item::new(
                Command::NewLiveFolder.label(),
                Action::Run(Command::NewLiveFolder),
            )
            .shortcut(keymap, Command::NewLiveFolder),
        ],
        vec![Item::new("Delete", Action::Live(LiveAction::Delete))],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use browser_core::Chord;

    #[test]
    fn a_live_folder_s_menu_shows_its_keys_where_they_act_on_it() {
        let mut keymap = Keymap::standard();
        let keys = |groups: &[Vec<Item>]| -> Vec<Option<Chord>> {
            groups
                .iter()
                .flatten()
                .map(|item| item.keys.clone())
                .collect()
        };
        assert!(
            keys(&live_folder_menu(1, &keymap, false))
                .iter()
                .all(Option::is_none)
        );
        // F2 edits the feed on the folder's row, while the keys are there.
        assert_eq!(
            keys(&live_folder_menu(1, &keymap, true))[2],
            Some(Chord::new("f2", false, false, false))
        );
        let live: Chord = "alt-shift-f7".parse().expect("a chord");
        keymap.rebind(live.clone(), Some(Command::NewLiveFolder));
        assert_eq!(keys(&live_folder_menu(1, &keymap, false))[3], Some(live));
    }

    #[test]
    fn a_typed_address_is_taken_as_a_web_address() {
        assert_eq!(
            typed_address("blog.example/feed").as_deref(),
            Ok("https://blog.example/feed")
        );
        assert_eq!(
            typed_address("  http://blog.example ").as_deref(),
            Ok("http://blog.example/")
        );
        assert_eq!(
            typed_address("localhost:8080/feed").as_deref(),
            Ok("http://localhost:8080/feed")
        );
        assert_eq!(
            typed_address("192.168.1.2/rss").as_deref(),
            Ok("http://192.168.1.2/rss")
        );
        assert_eq!(typed_address(""), Err("Type an address"));
        assert_eq!(
            typed_address("ftp://files.example/"),
            Err("Not a web address")
        );
        assert_eq!(
            typed_address("file:///C:/feed.xml"),
            Err("Not a web address")
        );
    }

    #[test]
    fn pictures_are_told_by_their_first_bytes() {
        assert_eq!(picture_format(b"\x89PNG\r\n"), Some(ImageFormat::Png));
        assert_eq!(picture_format(&[0, 0, 1, 0, 1]), Some(ImageFormat::Ico));
        assert_eq!(
            picture_format(b"<?xml version=\"1.0\"?><svg xmlns=\"\"></svg>"),
            Some(ImageFormat::Svg)
        );
        assert_eq!(picture_format(b"<html>not found</html>"), None);
        assert_eq!(picture_format(b""), None);
    }

    #[test]
    fn a_site_s_origin_is_where_its_icon_is() {
        assert_eq!(
            origin_of("https://blog.example/posts/1?x").as_deref(),
            Some("https://blog.example")
        );
        assert_eq!(
            origin_of("http://localhost:8080/feed").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(origin_of("about:blank"), None);
    }
}
