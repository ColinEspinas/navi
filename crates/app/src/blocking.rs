//! Keeping ads and trackers out of pages.
//!
//! Two sides take part, and each has its half here:
//!
//! * The engine asks, on its own threads and before each request a page
//!   makes, whether the request may leave. The [`Guard`] answers. It is all
//!   the engine knows of blocking.
//! * [`Blocking`] keeps the guard supplied. It reads the filter lists kept in
//!   the profile when the browser starts, fetches through the engine those
//!   that are due, and makes a blocker of them away from the main thread.
//!
//! Until a blocker is ready, which on the very first start means until the
//! lists have arrived, nothing is refused.

use crate::system;
use blocker::{Blocker, FilterList, Library};
use browser_core::{Settings, address};
use engine::{Engine, FetchError, FetchId, RequestFilter, ResourceKind, ResourceRequest};
use gpui::{Context, Task};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    rc::Rc,
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Duration,
};

/// How often a running browser looks whether lists are due. They are fetched
/// far less often: when the library says so.
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// What the engine asks before a page makes a request.
pub struct Guard {
    on: AtomicBool,
    blocker: RwLock<Option<Arc<Blocker>>>,
    /// The sites left alone, as [`address::site_of`] names them.
    exempt: RwLock<HashSet<String>>,
    refused: AtomicU64,
}

impl Guard {
    /// A guard that does as `settings` say. It refuses nothing until it is
    /// given a blocker.
    pub fn new(settings: &Settings) -> Arc<Self> {
        let guard = Self {
            on: AtomicBool::new(false),
            blocker: RwLock::new(None),
            exempt: RwLock::new(HashSet::new()),
            refused: AtomicU64::new(0),
        };
        guard.follow(settings);
        Arc::new(guard)
    }

    /// The guard as the engine asks it.
    pub fn filter(self: &Arc<Self>) -> RequestFilter {
        let guard = self.clone();
        Arc::new(move |request| guard.allows(request))
    }

    /// How many requests were refused since the browser started.
    pub fn refused(&self) -> u64 {
        self.refused.load(Ordering::Relaxed)
    }

    fn allows(&self, request: &ResourceRequest) -> bool {
        if !self.on.load(Ordering::Relaxed) {
            return true;
        }
        // A lock is poisoned only if a thread panicked while it changed what
        // is behind it. Then nothing is refused: better an ad than no page.
        let Some(blocker) = self.blocker.read().ok().and_then(|blocker| blocker.clone()) else {
            return true;
        };
        let exempt = self.exempt.read().map_or(true, |exempt| {
            exempt.contains(address::site_of(&request.page_url))
        });
        if exempt {
            return true;
        }
        let blocked = blocker.blocks(&blocker::Request {
            url: &request.url,
            page_url: &request.page_url,
            kind: kind_of(request.kind),
        });
        if blocked {
            self.refused.fetch_add(1, Ordering::Relaxed);
        }
        !blocked
    }

    fn follow(&self, settings: &Settings) {
        self.on.store(settings.blocking, Ordering::Relaxed);
        if let Ok(mut exempt) = self.exempt.write() {
            *exempt = settings.exempt_sites().map(str::to_string).collect();
        }
    }

    fn is_on(&self) -> bool {
        self.on.load(Ordering::Relaxed)
    }

    fn give(&self, blocker: Arc<Blocker>) {
        if let Ok(mut current) = self.blocker.write() {
            *current = Some(blocker);
        }
    }

    fn has_blocker(&self) -> bool {
        self.blocker.read().is_ok_and(|blocker| blocker.is_some())
    }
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
    engine: Rc<Engine>,
    /// The lists on their way, by the fetch that brings each.
    fetching: HashMap<FetchId, &'static FilterList>,
    last_fetch: u64,
    /// A list arrived since the last blocker was made.
    lists_changed: bool,
    /// A blocker is being made.
    making: Option<Task<()>>,
}

impl Blocking {
    /// Starts supplying `guard` from the lists kept in `directory`.
    pub fn new(
        guard: Arc<Guard>,
        directory: PathBuf,
        engine: Rc<Engine>,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut blocking = Self {
            guard,
            library: Library::open(directory),
            engine,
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
        blocking
    }

    pub fn status(&self) -> Status {
        if !self.guard.is_on() {
            Status::Off
        } else if self.guard.has_blocker() {
            Status::Following {
                fetched: self.library.fetched(),
            }
        } else if self.making.is_some() || !self.fetching.is_empty() {
            Status::Preparing
        } else {
            Status::Unavailable
        }
    }

    /// How many requests were refused since the browser started.
    pub fn refused(&self) -> u64 {
        self.guard.refused()
    }

    /// Does as `settings` say from now on.
    pub fn follow(&mut self, settings: &Settings, cx: &mut Context<Self>) {
        self.guard.follow(settings);
        // Turned on after a start without it: the lists were not fetched.
        self.fetch_due_lists(cx);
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
        for list in self.library.due(system::now()) {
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

    /// Makes a blocker of the lists in the library and gives it to the
    /// guard. One is made at a time: lists that arrive meanwhile are for the
    /// next.
    fn make_blocker(&mut self, cx: &mut Context<Self>) {
        if self.making.is_some() {
            return;
        }
        self.lists_changed = false;
        let library = self.library.clone();
        let made = cx
            .background_executor()
            .spawn(async move { library.blocker().map(Arc::new) });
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

    const RULES: &str = "[Adblock Plus 2.0]\n||ads.example^\n";

    fn guard(settings: &Settings) -> Arc<Guard> {
        let guard = Guard::new(settings);
        guard.give(Arc::new(Blocker::following([RULES.to_string()])));
        guard
    }

    fn ad_on(page_url: &str) -> ResourceRequest {
        ResourceRequest {
            url: "https://ads.example/show.js".to_string(),
            page_url: page_url.to_string(),
            kind: ResourceKind::Script,
        }
    }

    #[test]
    fn what_the_lists_name_is_refused_and_counted() {
        let guard = guard(&Settings::default());
        let filter = guard.filter();
        assert!(!filter(&ad_on("https://news.example/")));
        assert!(!filter(&ad_on("https://news.example/")));
        assert!(filter(&ResourceRequest {
            url: "https://news.example/app.js".to_string(),
            ..ad_on("https://news.example/")
        }));
        assert_eq!(guard.refused(), 2);
    }

    #[test]
    fn nothing_is_refused_before_there_is_a_blocker() {
        let guard = Guard::new(&Settings::default());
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
}
