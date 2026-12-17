//! Keeping ads, trackers and annoyances out of pages.
//!
//! Two sides take part, and each has its half here:
//!
//! * The engine asks, on its own threads and before each request a page
//!   makes, whether the request may leave. It also asks, as each document
//!   takes its place, what the document is not to display. The [`Guard`]
//!   answers both, as the user's settings have it for the page, and counts
//!   what it refuses. It is all the engine knows of blocking.
//! * [`Blocking`] keeps the guard supplied. It reads the filter lists kept in
//!   the profile when the browser starts, fetches through the engine those
//!   that are due, and makes a blocker of them away from the main thread. It
//!   also keeps the count of what was refused in the profile.
//!
//! Until a blocker is ready, which on the very first start means until the
//! lists have arrived, nothing is refused and nothing is hidden.

use crate::system;
use blocker::{Blocker, Categories, FilterList, Ledger, Library, Refusal, Selection, Tally};
use browser_core::Settings;
use engine::{
    Document, Engine, FetchError, FetchId, Hider, Hiding, MoreHiding, PageId, RequestFilter,
    ResourceKind, ResourceRequest,
};
use gpui::{Context, Task};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

/// How often a running browser looks whether lists are due. They are fetched
/// far less often: when the library says so.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// How often the count of refusals is looked at, for what shows it.
const COUNT_EVERY: Duration = Duration::from_secs(1);

/// How long refusals may wait before their count is written to the profile.
const SAVE_COUNT_EVERY: Duration = Duration::from_secs(60);

const LEDGER: &str = "ledger.json";

/// What the engine asks before a page makes a request, and as a document
/// takes its place in one.
pub struct Guard {
    settings: RwLock<Arc<Settings>>,
    blocker: RwLock<Option<Arc<Blocker>>>,
    record: Mutex<Record>,
    /// How many requests were refused since the browser started.
    refused: AtomicU64,
}

/// What was refused.
#[derive(Default)]
struct Record {
    ledger: Ledger,
    /// The ledger changed since it was last taken to be saved.
    unsaved: bool,
    /// What was refused to the page each tab is on.
    pages: HashMap<PageId, OnPage>,
    /// The pages of private tabs: what they are refused is counted for
    /// them while they last, and not in the ledger, which is kept and names
    /// who was refused.
    private: HashSet<PageId>,
}

/// What was refused to one page, since it was last fetched.
#[derive(Default)]
struct OnPage {
    /// The page, by its address without the fragment and by which fetching
    /// of its tab it is. Going elsewhere changes the first; reloading, the
    /// second.
    url: String,
    load: u32,
    tally: Tally,
}

impl Guard {
    /// A guard that does as `settings` say, and counts on from `ledger`. It
    /// refuses nothing until it is given a blocker.
    pub fn new(settings: &Settings, ledger: Ledger) -> Arc<Self> {
        Arc::new(Self {
            settings: RwLock::new(Arc::new(settings.clone())),
            blocker: RwLock::new(None),
            record: Mutex::new(Record {
                ledger,
                ..Record::default()
            }),
            refused: AtomicU64::new(0),
        })
    }

    /// The count of refusals kept in `directory`, which a guard counts on
    /// from.
    pub fn ledger_in(directory: &Path) -> Ledger {
        Ledger::open(&directory.join(LEDGER))
    }

    /// The guard as the engine asks it.
    pub fn filter(self: &Arc<Self>) -> RequestFilter {
        let guard = self.clone();
        Arc::new(move |request| guard.allows(request))
    }

    /// The guard as the engine asks it what a document is not to display.
    pub fn hider(self: &Arc<Self>) -> Hider {
        let guard = self.clone();
        Arc::new(move |document| guard.hides(document))
    }

    /// How many requests were refused since the browser started.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }

    /// What was refused to the page at `url` in the tab of `page`, since it
    /// was last fetched.
    pub fn on_page(&self, page: PageId, url: &str) -> Tally {
        self.record
            .lock()
            .ok()
            .and_then(|record| {
                let on_page = record.pages.get(&page)?;
                (on_page.url == without_fragment(url)).then(|| on_page.tally.clone())
            })
            .unwrap_or_default()
    }

    /// Everything refused since counting began.
    pub fn ledger(&self) -> Ledger {
        self.record
            .lock()
            .map_or_else(|_| Ledger::default(), |record| record.ledger.clone())
    }

    /// Forgets what was refused to a page whose tab is gone.
    pub fn forget_page(&self, page: PageId) {
        if let Ok(mut record) = self.record.lock() {
            record.pages.remove(&page);
        }
    }

    /// Says which pages are those of private tabs: all of them, each time.
    /// To be said before such a page asks for anything.
    pub fn keep_private(&self, pages: HashSet<PageId>) {
        if let Ok(mut record) = self.record.lock() {
            record.private = pages;
        }
    }

    /// Starts counting over.
    pub fn forget_counts(&self) {
        if let Ok(mut record) = self.record.lock() {
            record.ledger = Ledger::default();
            record.unsaved = true;
        }
    }

    fn allows(&self, request: &ResourceRequest) -> bool {
        let Some(settings) = self.settings() else {
            return true;
        };
        if !settings.blocking {
            return true;
        }
        self.see(request);
        let Some((wanted, blocker)) = self.at_work_on(&settings, &request.page_url) else {
            return true;
        };
        let refusal = blocker.blocks(
            &blocker::Request {
                url: &request.url,
                page_url: &request.page_url,
                kind: kind_of(request.kind),
            },
            wanted,
        );
        match refusal {
            Some(refusal) => {
                self.count(request, &refusal);
                false
            }
            None => true,
        }
    }

    /// What the lists say to hide in a document, where the blocker is at
    /// work for the page the document is shown in.
    fn hides(&self, document: &Document) -> Option<Hiding> {
        let settings = self.settings()?;
        let (wanted, blocker) = self.at_work_on(&settings, &document.page_url)?;
        // The user's choices are those for the page in the tab; the rules,
        // those for the document's own address, which in a frame is often
        // another site's.
        let mut hidden = blocker.hides(&document.url, wanted);
        let stylesheet = hidden.stylesheet();
        let more = hidden.wants_names().then(|| -> MoreHiding {
            Box::new(move |classes, ids| blocker.hides_named(&mut hidden, classes, ids))
        });
        (!stylesheet.is_empty() || more.is_some()).then_some(Hiding { stylesheet, more })
    }

    /// The settings followed now. `None` when their lock is poisoned, which
    /// it is only if a thread panicked while it changed them. Then nothing
    /// is refused nor hidden: better an ad than no page.
    fn settings(&self) -> Option<Arc<Settings>> {
        self.settings.read().ok().map(|settings| settings.clone())
    }

    /// What the blocker keeps out of the page at `page_url`, and the
    /// blocker that says what that is. `None` where it is not at work:
    /// blocking is off, the site is exempt or has everything let through,
    /// or there is no blocker yet.
    fn at_work_on(
        &self,
        settings: &Settings,
        page_url: &str,
    ) -> Option<(Categories, Arc<Blocker>)> {
        let wanted = settings.blocked_on(page_url);
        if wanted.is_empty() {
            return None;
        }
        let blocker = self.blocker.read().ok()?.clone()?;
        Some((wanted, blocker))
    }

    /// Starts the count of a page over when the request is the first seen of
    /// a page, or of a new fetching of it.
    fn see(&self, request: &ResourceRequest) {
        let Ok(mut record) = self.record.lock() else {
            return;
        };
        // A worker's request is counted for no page: it has none.
        let Some(page) = request.page else {
            return;
        };
        let url = without_fragment(&request.page_url);
        let on_page = record.pages.entry(page).or_default();
        if on_page.load != request.load || on_page.url != url {
            *on_page = OnPage {
                url: url.to_string(),
                load: request.load,
                tally: Tally::default(),
            };
        }
    }

    fn count(&self, request: &ResourceRequest, refusal: &Refusal) {
        self.refused.fetch_add(1, Ordering::Relaxed);
        let Ok(mut record) = self.record.lock() else {
            return;
        };
        let private = request
            .page
            .is_some_and(|page| record.private.contains(&page));
        if !private {
            record.ledger.record(refusal, system::today());
            record.unsaved = true;
        }
        if let Some(on_page) = request.page.and_then(|page| record.pages.get_mut(&page)) {
            on_page.tally.record(refusal);
        }
    }

    fn follow(&self, settings: &Settings) {
        if let Ok(mut current) = self.settings.write() {
            *current = Arc::new(settings.clone());
        }
    }

    fn is_on(&self) -> bool {
        self.settings.read().is_ok_and(|settings| settings.blocking)
    }

    fn give(&self, blocker: Arc<Blocker>) {
        if let Ok(mut current) = self.blocker.write() {
            *current = Some(blocker);
        }
    }

    fn has_blocker(&self) -> bool {
        self.blocker.read().is_ok_and(|blocker| blocker.is_some())
    }

    /// The ledger, when it changed since it was last taken.
    fn take_unsaved(&self) -> Option<Ledger> {
        let mut record = self.record.lock().ok()?;
        std::mem::take(&mut record.unsaved).then(|| record.ledger.clone())
    }
}

/// An address without what follows `#`, which names a place in the page and
/// not another page.
fn without_fragment(url: &str) -> &str {
    url.split_once('#').map_or(url, |(page, _)| page)
}

fn kind_of(kind: ResourceKind) -> blocker::Kind {
    match kind {
        ResourceKind::Frame => blocker::Kind::Frame,
        ResourceKind::Stylesheet => blocker::Kind::Stylesheet,
        ResourceKind::Script => blocker::Kind::Script,
        ResourceKind::Image => blocker::Kind::Image,
        ResourceKind::Font => blocker::Kind::Font,
        ResourceKind::Media => blocker::Kind::Media,
        ResourceKind::Object => blocker::Kind::Object,
        ResourceKind::Fetch => blocker::Kind::Fetch,
        ResourceKind::Ping => blocker::Kind::Ping,
        ResourceKind::Other => blocker::Kind::Other,
    }
}

/// The lists the user's choices have the blocker follow.
fn selection_of(settings: &Settings) -> Selection {
    Selection {
        categories: settings.blocked(),
        region: settings.blocking_region,
    }
}

/// Where blocking stands, for the user to be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The user turned it off.
    Off,
    /// No blocker yet: the lists are being read or fetched.
    Preparing,
    /// Requests are checked against lists fetched at this time, in seconds
    /// since the Unix epoch.
    Following { fetched: Option<u64> },
    /// There are no lists and they could not be fetched.
    Unavailable,
}

pub struct Blocking {
    guard: Arc<Guard>,
    library: Library,
    directory: PathBuf,
    engine: Rc<Engine>,
    /// The lists followed, as the settings last had it.
    selection: Selection,
    /// The lists on their way, by the fetch that brings each.
    fetching: HashMap<FetchId, &'static FilterList>,
    /// The number of the last fetch made here. They are counted from one:
    /// whatever else fetches numbers its own apart from these.
    last_fetch: u64,
    /// The lists to make a blocker of changed since the last one was made.
    lists_changed: bool,
    /// A blocker is being made.
    making: Option<Task<()>>,
}

impl Blocking {
    /// Starts supplying `guard` from the lists kept in `directory`, as
    /// `settings` choose them.
    pub fn new(
        guard: Arc<Guard>,
        settings: &Settings,
        directory: PathBuf,
        engine: Rc<Engine>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut blocking = Self {
            guard,
            library: Library::open(&directory),
            directory,
            engine,
            selection: selection_of(settings),
            fetching: HashMap::new(),
            last_fetch: 0,
            lists_changed: false,
            making: None,
        };
        blocking.make_blocker(cx);
        cx.spawn(async move |blocking, cx| {
            loop {
                let checked = blocking.update(cx, |blocking, cx| blocking.fetch_due_lists(cx));
                if checked.is_err() {
                    // The browser is closing.
                    break;
                }
                cx.background_executor().timer(CHECK_EVERY).await;
            }
        })
        .detach();
        cx.spawn(async move |blocking, cx| {
            let mut told = 0;
            let mut since_saved = Duration::ZERO;
            loop {
                cx.background_executor().timer(COUNT_EVERY).await;
                since_saved += COUNT_EVERY;
                let save = since_saved >= SAVE_COUNT_EVERY;
                if save {
                    since_saved = Duration::ZERO;
                }
                let watched = blocking.update(cx, |blocking, cx| {
                    // What shows the count is drawn again when it moved.
                    let refused = blocking.guard.refused();
                    if std::mem::replace(&mut told, refused) != refused {
                        cx.notify();
                    }
                    if save {
                        blocking.save();
                    }
                });
                if watched.is_err() {
                    break;
                }
            }
        })
        .detach();
        blocking
    }

    pub fn status(&self) -> Status {
        if !self.guard.is_on() {
            Status::Off
        } else if self.guard.has_blocker() {
            Status::Following {
                fetched: self.library.fetched(self.selection),
            }
        } else if self.making.is_some() || !self.fetching.is_empty() {
            Status::Preparing
        } else {
            Status::Unavailable
        }
    }

    /// The lists followed.
    pub fn lists(&self) -> impl Iterator<Item = &'static FilterList> + use<> {
        self.selection.lists()
    }

    /// What was refused to the page at `url` in the tab of `page`, since it
    /// was last fetched.
    pub fn on_page(&self, page: PageId, url: &str) -> Tally {
        self.guard.on_page(page, url)
    }

    /// Everything refused since counting began.
    pub fn ledger(&self) -> Ledger {
        self.guard.ledger()
    }

    /// Says which pages are those of private tabs: see
    /// [`Guard::keep_private`].
    pub fn keep_private(&self, pages: HashSet<PageId>) {
        self.guard.keep_private(pages);
    }

    /// Forgets what was refused to a page whose tab is gone.
    pub fn forget_page(&self, page: PageId) {
        self.guard.forget_page(page);
    }

    /// Starts counting over, in the profile too.
    pub fn forget_counts(&mut self, cx: &mut Context<Self>) {
        self.guard.forget_counts();
        self.save();
        cx.notify();
    }

    /// Writes the count of refusals to the profile, when it changed.
    pub fn save(&self) {
        let Some(ledger) = self.guard.take_unsaved() else {
            return;
        };
        if let Err(error) = ledger.save(&self.directory.join(LEDGER)) {
            log::error!("the count of refused requests could not be saved: {error:#}");
        }
    }

    /// Does as `settings` say from now on.
    pub fn follow(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.guard.follow(settings);
        let selection = selection_of(settings);
        let chosen_anew = std::mem::replace(&mut self.selection, selection) != selection;
        // Lists chosen just now, or turned on after a start without them,
        // were not fetched.
        self.fetch_due_lists(cx);
        if chosen_anew {
            // Of the lists that are here already. Those on their way make
            // another when they arrive.
            self.lists_changed = true;
            self.make_blocker(cx);
        }
        cx.notify();
    }

    /// Takes what the engine fetched, when it is one of the lists asked for.
    pub fn fetched(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = self.fetching.remove(&fetch) else {
            return;
        };
        let kept = result.map_err(anyhow::Error::from).and_then(|bytes| {
            let text = String::from_utf8(bytes)?;
            self.library.keep(list, &text, system::now())
        });
        match kept {
            Ok(()) => {
                log::info!("{} was fetched", list.name);
                self.lists_changed = true;
            }
            // The list kept from before, if any, goes on being followed.
            Err(error) => log::warn!("{} was not fetched: {error:#}", list.name),
        }
        if self.fetching.is_empty() && self.lists_changed {
            self.make_blocker(cx);
        }
        cx.notify();
    }

    /// Asks the engine for the lists that are due, unless blocking is off:
    /// then the network is left alone.
    fn fetch_due_lists(&mut self, cx: &mut Context<Self>) {
        if !self.guard.is_on() {
            return;
        }
        for list in self.library.due(self.selection, system::now()) {
            if self
                .fetching
                .values()
                .any(|fetching| fetching.id == list.id)
            {
                continue;
            }
            self.last_fetch += 1;
            let fetch = FetchId(self.last_fetch);
            log::info!("fetching {} from {}", list.name, list.url);
            self.engine.fetch(fetch, list.url);
            self.fetching.insert(fetch, list);
        }
        cx.notify();
    }

    /// Makes a blocker of the lists followed that are in the library, and
    /// gives it to the guard. One is made at a time: what changes meanwhile
    /// is for the next.
    fn make_blocker(&mut self, cx: &mut Context<Self>) {
        if self.making.is_some() {
            return;
        }
        self.lists_changed = false;
        let library = self.library.clone();
        let selection = self.selection;
        let made = cx
            .background_executor()
            .spawn(async move { library.blocker(selection).map(Arc::new) });
        self.making = Some(cx.spawn(async move |blocking, cx| {
            let blocker = made.await;
            // Fails only when the browser is closing.
            let _ = blocking.update(cx, |blocking, cx| {
                blocking.making = None;
                if let Some(blocker) = blocker {
                    blocking.guard.give(blocker);
                }
                if blocking.lists_changed && blocking.fetching.is_empty() {
                    blocking.make_blocker(cx);
                }
                cx.notify();
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blocker::Category;

    const ADS: &str = "[Adblock Plus 2.0]\n||ads.example^\n";
    const TRACKERS: &str = "[Adblock Plus 2.0]\n||stats.example^\n";

    fn guard(settings: &Settings) -> Arc<Guard> {
        let guard = Guard::new(settings, Ledger::default());
        guard.give(Arc::new(Blocker::following([
            (Category::Ads, ADS.to_string()),
            (Category::Trackers, TRACKERS.to_string()),
        ])));
        guard
    }

    fn request(url: &str, page_url: &str) -> ResourceRequest {
        ResourceRequest {
            page: Some(PageId(1)),
            load: 1,
            url: url.to_string(),
            page_url: page_url.to_string(),
            kind: ResourceKind::Script,
        }
    }

    fn ad_on(page_url: &str) -> ResourceRequest {
        request("https://ads.example/show.js", page_url)
    }

    fn statistics_on(page_url: &str) -> ResourceRequest {
        request("https://eu.stats.example/collect", page_url)
    }

    const HIDING_ADS: &str = "\
[Adblock Plus 2.0]
news.example##.sponsored
frames.example##.frame-advert
##.advert
";
    const HIDING_ANNOYANCES: &str = "[Adblock Plus 2.0]\nnews.example##.cookie-notice\n";

    /// A guard whose lists name parts of pages to hide.
    fn hiding_guard(settings: &Settings) -> Arc<Guard> {
        let guard = Guard::new(settings, Ledger::default());
        guard.give(Arc::new(Blocker::following([
            (Category::Ads, HIDING_ADS.to_string()),
            (Category::Annoyances, HIDING_ANNOYANCES.to_string()),
        ])));
        guard
    }

    /// Settings that have the annoyances kept out too.
    fn with_annoyances() -> Settings {
        let mut settings = Settings::default();
        settings.set_blocked(Category::Annoyances, true);
        settings
    }

    /// The page's own document at `url`.
    fn document(url: &str) -> Document {
        frame(url, url)
    }

    /// A document at `url` in a frame of the page at `page_url`.
    fn frame(url: &str, page_url: &str) -> Document {
        Document {
            page: PageId(1),
            url: url.to_string(),
            page_url: page_url.to_string(),
        }
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(ToString::to_string).collect()
    }

    #[test]
    fn a_worker_is_refused_what_its_site_s_pages_are() {
        let guard = guard(&Settings::default());
        let filter = guard.filter();
        let page = "https://news.example/";
        assert!(filter(&request("https://news.example/app.js", page)));
        let from_worker = |url: &str| ResourceRequest {
            page: None,
            load: 0,
            ..request(url, page)
        };
        assert!(!filter(&from_worker("https://ads.example/show.js")));
        assert!(filter(&from_worker("https://news.example/data.json")));
        // Counted among all that was refused, and for no page.
        assert_eq!(guard.refused(), 1);
        assert_eq!(guard.on_page(PageId(1), page).counts().total(), 0);

        // Where the user lets everything through, its worker is too.
        let mut settings = Settings::default();
        settings.set_exempt(page, true);
        guard.follow(&settings);
        assert!(filter(&from_worker("https://ads.example/show.js")));
    }

    #[test]
    fn what_the_lists_name_is_refused_and_counted() {
        let guard = guard(&Settings::default());
        let filter = guard.filter();
        assert!(!filter(&ad_on("https://news.example/")));
        assert!(!filter(&ad_on("https://news.example/")));
        assert!(!filter(&statistics_on("https://news.example/")));
        assert!(filter(&request(
            "https://news.example/app.js",
            "https://news.example/"
        )));
        assert_eq!(guard.refused(), 3);

        let counts = guard.ledger().all().counts();
        assert_eq!(counts.of(Category::Ads), 2);
        assert_eq!(counts.of(Category::Trackers), 1);
        assert_eq!(
            guard.ledger().all().top_hosts(2),
            [("ads.example", 2), ("stats.example", 1)]
        );
    }

    #[test]
    fn nothing_is_refused_before_there_is_a_blocker() {
        let guard = Guard::new(&Settings::default(), Ledger::default());
        assert!(guard.allows(&ad_on("https://news.example/")));
        assert_eq!(guard.refused(), 0);
    }

    #[test]
    fn nothing_is_refused_when_the_user_turned_blocking_off() {
        let mut settings = Settings::default();
        let guard = guard(&settings);
        settings.blocking = false;
        guard.follow(&settings);
        assert!(guard.allows(&ad_on("https://news.example/")));
    }

    #[test]
    fn an_exempt_site_is_left_alone_and_the_others_are_not() {
        let mut settings = Settings::default();
        settings.set_exempt("https://www.news.example/front", true);
        let guard = guard(&settings);
        assert!(guard.allows(&ad_on("https://news.example/article")));
        assert!(!guard.allows(&ad_on("https://other.example/")));

        settings.set_exempt("https://news.example/", false);
        guard.follow(&settings);
        assert!(!guard.allows(&ad_on("https://news.example/article")));
    }

    #[test]
    fn a_category_is_let_through_where_the_user_said_and_everywhere_when_off() {
        let mut settings = Settings::default();
        settings.set_let_through("https://news.example/", Category::Trackers, true);
        let guard = guard(&settings);
        assert!(guard.allows(&statistics_on("https://news.example/")));
        assert!(!guard.allows(&ad_on("https://news.example/")));
        assert!(!guard.allows(&statistics_on("https://other.example/")));

        settings.set_blocked(Category::Ads, false);
        guard.follow(&settings);
        assert!(guard.allows(&ad_on("https://other.example/")));
    }

    #[test]
    fn what_the_lists_name_in_a_page_is_hidden_in_its_document() {
        let guard = hiding_guard(&with_annoyances());
        let hider = guard.hider();
        let hiding = hider(&document("https://news.example/today")).expect("something to hide");
        assert_eq!(
            hiding.stylesheet,
            "\
.cookie-notice { display: none !important; }
.sponsored { display: none !important; }
"
        );
        // Elsewhere only the rules for all sites apply, and those wait for
        // the names the document has.
        let elsewhere = hider(&document("https://other.example/")).expect("names to hear of");
        assert_eq!(elsewhere.stylesheet, "");
        assert!(elsewhere.more.is_some());
    }

    #[test]
    fn the_names_a_document_has_lead_to_more_rules_once() {
        let guard = hiding_guard(&Settings::default());
        let hiding = guard
            .hides(&document("https://news.example/today"))
            .expect("something to hide");
        let mut more = hiding.more.expect("names to hear of");
        assert_eq!(
            more(&names(&["article", "advert"]), &names(&["main"])),
            ".advert { display: none !important; }\n"
        );
        assert_eq!(more(&names(&["advert", "sponsored"]), &[]), "");
    }

    #[test]
    fn nothing_is_hidden_before_there_is_a_blocker() {
        let guard = Guard::new(&Settings::default(), Ledger::default());
        assert!(guard.hides(&document("https://news.example/")).is_none());
    }

    #[test]
    fn nothing_is_hidden_when_the_user_turned_blocking_off() {
        let mut settings = Settings::default();
        let guard = hiding_guard(&settings);
        assert!(guard.hides(&document("https://news.example/")).is_some());
        settings.blocking = false;
        guard.follow(&settings);
        assert!(guard.hides(&document("https://news.example/")).is_none());
    }

    #[test]
    fn nothing_is_hidden_on_an_exempt_site_nor_in_its_frames() {
        let mut settings = Settings::default();
        settings.set_exempt("https://www.news.example/front", true);
        let guard = hiding_guard(&settings);
        assert!(
            guard
                .hides(&document("https://news.example/today"))
                .is_none()
        );
        assert!(
            guard
                .hides(&frame(
                    "https://frames.example/box",
                    "https://news.example/"
                ))
                .is_none()
        );
        assert!(guard.hides(&document("https://other.example/")).is_some());
        // The same frame in a page of another site.
        assert!(
            guard
                .hides(&frame("https://news.example/box", "https://other.example/"))
                .is_some()
        );
    }

    #[test]
    fn a_category_let_through_on_a_site_hides_nothing_there() {
        let mut settings = with_annoyances();
        settings.set_let_through("https://news.example/", Category::Ads, true);
        let guard = hiding_guard(&settings);
        let hiding = guard
            .hides(&document("https://news.example/today"))
            .expect("the annoyances are still hidden");
        assert_eq!(
            hiding.stylesheet,
            ".cookie-notice { display: none !important; }\n"
        );
        // The ads' rules for all sites are not followed there either.
        let mut more = hiding.more.expect("names to hear of");
        assert_eq!(more(&names(&["advert"]), &[]), "");

        settings.set_let_through("https://news.example/", Category::Annoyances, true);
        settings.set_let_through("https://news.example/", Category::Trackers, true);
        guard.follow(&settings);
        assert!(
            guard
                .hides(&document("https://news.example/today"))
                .is_none()
        );
    }

    #[test]
    fn a_frame_is_hidden_in_by_its_own_address() {
        let guard = hiding_guard(&Settings::default());
        let hiding = guard
            .hides(&frame(
                "https://frames.example/box",
                "https://news.example/today",
            ))
            .expect("something to hide");
        assert_eq!(
            hiding.stylesheet,
            ".frame-advert { display: none !important; }\n"
        );
    }

    #[test]
    fn nothing_is_hidden_in_a_document_without_an_address_to_go_by() {
        let guard = hiding_guard(&Settings::default());
        assert!(
            guard
                .hides(&frame("about:blank", "https://news.example/"))
                .is_none()
        );
    }

    #[test]
    fn a_page_is_told_what_was_refused_to_it_since_it_was_fetched() {
        let guard = guard(&Settings::default());
        let page = "https://news.example/article";
        assert!(!guard.allows(&ad_on(page)));
        assert!(!guard.allows(&statistics_on("https://news.example/article#comments")));
        assert_eq!(guard.on_page(PageId(1), page).counts().total(), 2);
        // Another tab, and another page in this one, were refused nothing.
        assert_eq!(guard.on_page(PageId(2), page).counts().total(), 0);
        assert_eq!(
            guard
                .on_page(PageId(1), "https://news.example/")
                .counts()
                .total(),
            0
        );

        // Reloaded: counted from nothing, also before anything is refused.
        let reloaded = ResourceRequest {
            load: 2,
            ..request("https://news.example/app.js", page)
        };
        assert!(guard.allows(&reloaded));
        assert_eq!(guard.on_page(PageId(1), page).counts().total(), 0);

        guard.forget_page(PageId(1));
        assert_eq!(guard.on_page(PageId(1), page).counts().total(), 0);
        // What the pages were refused stays counted for all.
        assert_eq!(guard.ledger().all().counts().total(), 2);
    }

    #[test]
    fn what_a_private_page_is_refused_is_counted_for_it_and_not_kept() {
        let guard = guard(&Settings::default());
        let page = "https://news.example/article";
        guard.keep_private(HashSet::from([PageId(1)]));
        assert!(guard.allows(&request(page, page)));
        assert!(!guard.allows(&ad_on(page)));
        // The page's own count is there for its panel.
        assert_eq!(guard.on_page(PageId(1), page).counts().total(), 1);
        // The ledger, which is saved and names who was refused, has none
        // of it.
        assert_eq!(guard.ledger().all().counts().total(), 0);
        assert!(guard.take_unsaved().is_none());
        // Once the tab is no longer private's, its page counts as any.
        guard.keep_private(HashSet::new());
        assert!(!guard.allows(&ad_on(page)));
        assert_eq!(guard.ledger().all().counts().total(), 1);
    }

    #[test]
    fn the_count_is_taken_to_be_saved_once_for_each_change() {
        let guard = guard(&Settings::default());
        assert!(guard.take_unsaved().is_none());
        assert!(!guard.allows(&ad_on("https://news.example/")));
        assert!(guard.take_unsaved().is_some());
        assert!(guard.take_unsaved().is_none());

        guard.forget_counts();
        assert_eq!(guard.take_unsaved(), Some(Ledger::default()));
    }
}
