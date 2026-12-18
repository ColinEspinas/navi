//! Clearing what sites stored: see [`crate::Engine::clear`].
//!
//! Each storage asked for is cleared apart, in its own request context
//! (the profile's is CEF's global one): a separate storage not in use is
//! made for it, as forgetting permissions does. In each:
//!
//! * the cookies are visited, and those made since the start of the span,
//!   or of the sites asked for, are deleted as they are visited; the store
//!   is then written to disk, so that they do not come back after a crash;
//! * the site data (local and session storage, IndexedDB, Cache Storage,
//!   service workers, file systems, shared storage, storage buckets) of
//!   each origin given, of the origins of the cookies deleted and, for the
//!   whole of the time, of the origins the storage's IndexedDB folder names
//!   and of the pages open in it, is deleted through the developer tools
//!   protocol (`Storage.clearDataForOrigin`). The protocol is reached
//!   through a page: a hidden one is opened in the storage for it, on
//!   nothing, and closed once every origin is answered for;
//! * the HTTP sign-ins given to the sites, and the certificate exceptions,
//!   are forgotten with the cookies;
//! * the cache is cleared whole: CEF clears none of it by time or site.
//!
//! When every storage is done, the connections still open are closed, so
//! that none goes on with what was deleted, and the application is told.
//!
//! CEF answers each of these on the main thread, but for the visitor of
//! cookies, which is let go wherever CEF lets go of it: its end is queued
//! and taken in at the next [`pump`].

use crate::{Clearing, ClearingId, Event, Storage};
use cef::*;
use std::{
    cell::RefCell,
    collections::{BTreeSet, HashMap},
    os::raw::c_int,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// What the developer tools protocol is asked to delete of an origin when
/// its cookies are left to the visitor: everything else it stored.
const SITE_DATA: &str = "file_systems,indexeddb,local_storage,websql,service_workers,\
    cache_storage,shared_storage,storage_buckets,interest_groups,shader_cache";

/// Everything an origin stored, its cookies with it: for the whole of the
/// time, when every cookie goes anyway.
const ALL_SITE_DATA: &str = "all";

/// How long the hidden page of a storage waits for its answers before it
/// closes all the same.
const ANSWERS_WAIT: Duration = Duration::from_secs(20);

/// A clearing under way.
struct Job {
    /// Whom to tell: none for one made as the engine stops.
    id: Option<ClearingId>,
    /// The steps not done yet, in all its storages.
    waiting: usize,
    /// The storages it clears, to close their connections at the end.
    contexts: Vec<RequestContext>,
}

/// One storage of a clearing.
struct Part {
    job: u64,
    context: RequestContext,
    /// The separate storage it is, if one.
    separate: Option<u64>,
    /// The origins whose site data goes.
    origins: BTreeSet<String>,
    /// The kinds of data the protocol deletes of each.
    kinds: &'static str,
    /// The hidden page, once it is made, and the observer of its answers.
    page: Option<(Browser, Option<Registration>)>,
    /// The answers it waits for.
    unanswered: usize,
    /// Since when it waits for them.
    asked_at: Option<Instant>,
}

#[derive(Default)]
struct Clearings {
    last: u64,
    jobs: HashMap<u64, Job>,
    parts: HashMap<u64, Part>,
    /// The clearing the pages wait for to load, if one.
    holding: Option<u64>,
}

thread_local! {
    static CLEARINGS: RefCell<Clearings> = RefCell::new(Clearings::default());
}

/// Reads or changes the clearings. `f` must not call into CEF.
fn clearings<R>(f: impl FnOnce(&mut Clearings) -> R) -> R {
    CLEARINGS.with_borrow_mut(f)
}

/// The visits of cookies that ended, with the domains of those deleted.
static VISITED: Mutex<Vec<(u64, Vec<String>)>> = Mutex::new(Vec::new());

/// Starts `clearing`, which `id` names to the application. Gives the
/// number it goes by in here, to wait on it with [`is_under_way`].
pub(crate) fn start(id: Option<ClearingId>, clearing: Clearing) -> u64 {
    let job = clearings(|clearings| {
        clearings.last += 1;
        clearings.jobs.insert(
            clearings.last,
            Job {
                id,
                waiting: 0,
                contexts: Vec::new(),
            },
        );
        if clearing.before_pages {
            clearings.holding = Some(clearings.last);
        }
        clearings.last
    });
    let mut storages: Vec<(Storage, RequestContext)> = Vec::new();
    if clearing.profile
        && let Some(context) = request_context_get_global_context()
    {
        storages.push((Storage::Profile, context));
    }
    for id in &clearing.separate {
        // Made for it when no page made it yet in this run. One forgotten
        // has nothing left to clear.
        match crate::storages::context(*id) {
            Some(context) => storages.push((Storage::Separate(*id), context)),
            None => log::debug!("the storage {id:016x} is not there to clear"),
        }
    }
    // Only while there is one: one made for it would hold nothing.
    if clearing.private
        && let Some(context) = crate::backend::private_context_if_any()
    {
        storages.push((Storage::Private, context));
    }
    let threshold = clearing.made_within.map(|within| {
        let within = i64::try_from(within.as_micros()).unwrap_or(i64::MAX);
        basetime_now().val.saturating_sub(within)
    });
    let whole = clearing.made_within.is_none() && clearing.sites.is_none();
    for (storage, context) in storages {
        let separate = match storage {
            Storage::Separate(id) => Some(id),
            _ => None,
        };
        let part = clearings(|clearings| {
            clearings.last += 1;
            let part = clearings.last;
            if let Some(job) = clearings.jobs.get_mut(&job) {
                job.contexts.push(context.clone());
            }
            clearings.parts.insert(
                part,
                Part {
                    job,
                    context: context.clone(),
                    separate,
                    origins: clearing.origins.iter().cloned().collect(),
                    kinds: if clearing.made_within.is_none() {
                        ALL_SITE_DATA
                    } else {
                        SITE_DATA
                    },
                    page: None,
                    unanswered: 0,
                    asked_at: None,
                },
            );
            part
        });
        if clearing.cookies {
            if whole {
                let mut more: Vec<String> = crate::backend::origins_open_in(storage);
                more.extend(indexed_db_origins(&cache_path(&context)));
                clearings(|clearings| {
                    if let Some(part) = clearings.parts.get_mut(&part) {
                        part.origins.extend(more);
                    }
                });
            }
            visit_cookies(job, part, &context, threshold, clearing.sites.clone());
            if whole {
                wait(job, 1);
                context.clear_certificate_exceptions(Some(&mut StepDone::new(job)));
            }
            wait(job, 1);
            context.clear_http_auth_credentials(Some(&mut StepDone::new(job)));
        }
        if clearing.cache {
            wait(job, 1);
            // CEF 158 calls the callback whether given one or not: without
            // one, it calls through nothing and the browser crashes.
            context.clear_http_cache(Some(&mut StepDone::new(job)));
        }
    }
    // Nothing was asked, or nothing could be: done at once.
    step_done(job, 0);
    job
}

/// Whether the pages wait to load: a clearing asked to come before them
/// is under way. What a page would store, or read, as it loads, would race
/// with what is cleared: a site that opened its IndexedDB was seen to keep
/// it. A page made meanwhile is made on no address and given its own once
/// the clearing is done.
pub(crate) fn holds_pages() -> bool {
    clearings(|clearings| clearings.holding.is_some())
}

/// Whether the clearing numbered `job` is still under way.
pub(crate) fn is_under_way(job: u64) -> bool {
    clearings(|clearings| clearings.jobs.contains_key(&job))
}

/// Takes in what happened since the last time: the visits of cookies that
/// ended, and the hidden pages that waited too long for their answers.
pub(crate) fn pump() {
    let visited = std::mem::take(&mut *VISITED.lock().unwrap_or_else(|poison| poison.into_inner()));
    for (part, domains) in visited {
        cookies_visited(part, domains);
    }
    let now = Instant::now();
    let late: Vec<Browser> = clearings(|clearings| {
        clearings
            .parts
            .values_mut()
            .filter(|part| part.asked_at.is_some_and(|at| now - at > ANSWERS_WAIT))
            .filter_map(|part| {
                part.asked_at = None;
                part.page.as_ref().map(|(browser, _)| browser.clone())
            })
            .collect()
    });
    for browser in late {
        log::warn!("a storage did not answer in time: its hidden page closes");
        close(&browser);
    }
}

/// Counts `steps` more for `job` to wait on.
fn wait(job: u64, steps: usize) {
    clearings(|clearings| {
        if let Some(job) = clearings.jobs.get_mut(&job) {
            job.waiting += steps;
        }
    });
}

/// `steps` of `job` are done: when none is left, the connections of its
/// storages close and the application is told.
fn step_done(job: u64, steps: usize) {
    let finished = clearings(|clearings| {
        let entry = clearings.jobs.get_mut(&job)?;
        entry.waiting = entry.waiting.saturating_sub(steps);
        if entry.waiting > 0 {
            return None;
        }
        clearings.parts.retain(|_, part| part.job != job);
        let released = clearings.holding.take_if(|holding| *holding == job);
        clearings
            .jobs
            .remove(&job)
            .map(|finished| (finished, released.is_some()))
    });
    let Some((finished, released)) = finished else {
        return;
    };
    if released {
        crate::backend::release_held_pages();
    }
    for context in &finished.contexts {
        context.close_all_connections(Some(&mut Nothing::new()));
    }
    log::info!(
        "browsing data cleared in {} storages",
        finished.contexts.len()
    );
    if let Some(id) = finished.id {
        crate::backend::tell(Event::Cleared(id));
    }
}

/// Visits the cookies of the storage of `part`, deleting those that go.
fn visit_cookies(
    job: u64,
    part: u64,
    context: &RequestContext,
    threshold: Option<i64>,
    sites: Option<Vec<String>>,
) {
    wait(job, 1);
    let Some(cookies) = context.cookie_manager(Some(&mut Nothing::new())) else {
        log::warn!("a storage has no cookies to reach");
        return cookies_visited(part, Vec::new());
    };
    let found = Arc::new(Mutex::new(Vec::new()));
    let mut visitor = CookiesGoing::new(
        threshold,
        Arc::new(sites),
        found.clone(),
        Arc::new(VisitEnd { part, found }),
    );
    // With no cookie, CEF lets go of the visitor without a visit: its end
    // is told either way.
    if cookies.visit_all_cookies(Some(&mut visitor)) == 0 {
        log::warn!("the cookies of a storage could not be visited");
    }
}

/// The visit of the cookies of `part` ended, `domains` those deleted: the
/// store is written, and the site data of their origins goes with that of
/// the others.
fn cookies_visited(part: u64, domains: Vec<String>) {
    let found = clearings(|clearings| {
        let entry = clearings.parts.get_mut(&part)?;
        for domain in &domains {
            entry.origins.extend(origins_of_domain(domain));
        }
        Some((
            entry.job,
            entry.context.clone(),
            entry.origins.iter().cloned().collect::<Vec<_>>(),
            entry.kinds,
            entry.separate,
        ))
    });
    let Some((job, context, origins, kinds, separate)) = found else {
        return;
    };
    log::debug!(
        "{} cookies deleted; the site data of {} origins goes",
        domains.len(),
        origins.len()
    );
    if let Some(cookies) = context.cookie_manager(Some(&mut Nothing::new())) {
        wait(job, 1);
        if cookies.flush_store(Some(&mut StepDone::new(job))) == 0 {
            step_done(job, 1);
        }
    }
    if !origins.is_empty() {
        wait(job, 1);
        open_hidden_page(part, &context, separate, origins.len(), kinds);
    }
    // The visit itself.
    step_done(job, 1);
}

/// Opens the hidden page through which the site data of `part` is
/// deleted. Its step is done once it has closed.
fn open_hidden_page(
    part: u64,
    context: &RequestContext,
    separate: Option<u64>,
    origins: usize,
    kinds: &'static str,
) {
    clearings(|clearings| {
        if let Some(part) = clearings.parts.get_mut(&part) {
            part.unanswered = origins;
            part.kinds = kinds;
        }
    });
    let window = crate::platform::hidden_window();
    let mut client = HiddenPage::new(part, separate);
    let mut context = context.clone();
    let made = browser_host_create_browser(
        Some(&window),
        Some(&mut client),
        Some(&CefString::from("about:blank")),
        Some(&BrowserSettings::default()),
        None,
        Some(&mut context),
    );
    if made == 0 {
        log::warn!("no page could be opened to clear a storage's site data");
        page_closed(part);
    }
}

/// The hidden page of `part` is made: each origin is asked for.
fn page_made(part: u64, browser: &Browser) {
    let Some(host) = browser.host() else { return };
    let registration = host.add_dev_tools_message_observer(Some(&mut Answers::new(part)));
    let asked = clearings(|clearings| {
        let entry = clearings.parts.get_mut(&part)?;
        entry.page = Some((browser.clone(), registration));
        entry.asked_at = Some(Instant::now());
        Some((
            entry.origins.iter().cloned().collect::<Vec<_>>(),
            entry.kinds,
        ))
    });
    let Some((origins, kinds)) = asked else {
        return close(browser);
    };
    log::debug!("a hidden page asks {} origins to clear", origins.len());
    let mut sent = 0;
    for (number, origin) in origins.iter().enumerate() {
        let message = crate::site_rules::clear_request(number + 1, origin, kinds);
        if host.send_dev_tools_message(Some(message.as_bytes())) != 0 {
            sent += 1;
        }
    }
    let done = clearings(|clearings| {
        let entry = clearings.parts.get_mut(&part)?;
        // What could not be sent is not waited for.
        entry.unanswered = entry.unanswered.saturating_sub(origins.len() - sent);
        Some(entry.unanswered == 0)
    });
    if done != Some(false) {
        close(browser);
    }
}

/// An origin of `part` is answered for: once all are, its page closes.
fn answered(part: u64, success: bool, result: Option<&[u8]>) {
    if !success {
        let said = result.map(String::from_utf8_lossy).unwrap_or_default();
        log::warn!("a storage did not clear an origin's site data: {said}");
    }
    let browser = clearings(|clearings| {
        let entry = clearings.parts.get_mut(&part)?;
        entry.unanswered = entry.unanswered.saturating_sub(1);
        log::debug!("an origin is cleared, {} to go", entry.unanswered);
        if entry.unanswered > 0 {
            return None;
        }
        entry.asked_at = None;
        entry.page.as_ref().map(|(browser, _)| browser.clone())
    });
    if let Some(browser) = browser {
        close(&browser);
    }
}

fn close(browser: &Browser) {
    if let Some(host) = browser.host() {
        host.close_browser(1);
    }
}

/// The hidden page of `part` closed, or could not be made.
fn page_closed(part: u64) {
    log::debug!("a hidden page closed");
    let job = clearings(|clearings| {
        let entry = clearings.parts.get_mut(&part)?;
        // The observer goes with the page.
        entry.page = None;
        Some(entry.job)
    });
    if let Some(job) = job {
        step_done(job, 1);
    }
}

/// The path of the folder `context` keeps what sites store in.
fn cache_path(context: &RequestContext) -> String {
    CefString::from(&context.cache_path()).to_string()
}

/// The origins named by the folders of a storage's IndexedDB, as Chromium
/// names them: `https_example.com_0.indexeddb.leveldb`, the last number
/// being the port, 0 for the scheme's own.
fn indexed_db_origins(storage: &str) -> Vec<String> {
    if storage.is_empty() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(Path::new(storage).join("IndexedDB")) else {
        return Vec::new();
    };
    let names: BTreeSet<String> = entries
        .flatten()
        .filter_map(|entry| origin_of_indexed_db_folder(&entry.file_name().to_string_lossy()))
        .collect();
    names.into_iter().collect()
}

/// The origin an IndexedDB folder of Chromium's is for: see
/// [`indexed_db_origins`].
fn origin_of_indexed_db_folder(name: &str) -> Option<String> {
    let name = name
        .strip_suffix(".indexeddb.leveldb")
        .or_else(|| name.strip_suffix(".indexeddb.blob"))?;
    let (scheme, rest) = name.split_once('_')?;
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let (host, port) = rest.rsplit_once('_')?;
    let port: u16 = port.parse().ok()?;
    if host.is_empty() {
        return None;
    }
    Some(match port {
        0 => format!("{scheme}://{host}"),
        port => format!("{scheme}://{host}:{port}"),
    })
}

/// The origins a cookie of `domain` may come with: the host over HTTPS and
/// HTTP, and with `www.` too when a cookie of the domain reaches it.
fn origins_of_domain(domain: &str) -> Vec<String> {
    let host = domain.trim_start_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return Vec::new();
    }
    let mut origins = vec![format!("https://{host}"), format!("http://{host}")];
    if domain.starts_with('.') && !host.starts_with("www.") {
        origins.push(format!("https://www.{host}"));
        origins.push(format!("http://www.{host}"));
    }
    origins
}

/// Whether a cookie of `domain` is of one of `sites`, as the browser names
/// them: a host without `www.`, perhaps with a port, which cookies do not
/// have.
fn is_of_sites(domain: &str, sites: &[String]) -> bool {
    let host = domain.trim_start_matches('.');
    let host = host.strip_prefix("www.").unwrap_or(host);
    sites
        .iter()
        .any(|site| host_of_site(site).eq_ignore_ascii_case(host))
}

/// The host of a site, without its port.
fn host_of_site(site: &str) -> &str {
    if site.starts_with('[') {
        return site.split_inclusive(']').next().unwrap_or(site);
    }
    site.split(':').next().unwrap_or(site)
}

/// Whether a cookie of `domain`, made at `made` (in CEF's base time), goes:
/// made since `threshold`, and of one of `sites` when there are some.
fn goes(domain: &str, made: i64, threshold: Option<i64>, sites: Option<&[String]>) -> bool {
    threshold.is_none_or(|threshold| made >= threshold)
        && sites.is_none_or(|sites| is_of_sites(domain, sites))
}

/// Tells that the visit of the cookies of a part ended, with the domains
/// of those deleted, as CEF lets go of the visitor.
struct VisitEnd {
    part: u64,
    found: Arc<Mutex<Vec<String>>>,
}

impl Drop for VisitEnd {
    fn drop(&mut self) {
        let found = std::mem::take(
            &mut *self
                .found
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()),
        );
        VISITED
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .push((self.part, found));
        crate::backend::wake();
    }
}

wrap_cookie_visitor! {
    struct CookiesGoing {
        threshold: Option<i64>,
        sites: Arc<Option<Vec<String>>>,
        found: Arc<Mutex<Vec<String>>>,
        end: Arc<VisitEnd>,
    }

    impl CookieVisitor {
        fn visit(
            &self,
            cookie: Option<&Cookie>,
            _count: c_int,
            _total: c_int,
            delete_cookie: Option<&mut c_int>,
        ) -> c_int {
            let _ = &self.end;
            if let (Some(cookie), Some(delete)) = (cookie, delete_cookie) {
                let domain = cookie.domain.to_string();
                if goes(&domain, cookie.creation.val, self.threshold, self.sites.as_deref()) {
                    *delete = 1;
                    self.found
                        .lock()
                        .unwrap_or_else(|poison| poison.into_inner())
                        .push(domain);
                }
            }
            // On to the next.
            1
        }
    }
}

// A step of a clearing is done.
wrap_completion_callback! {
    struct StepDone {
        job: u64,
    }

    impl CompletionCallback {
        fn on_complete(&self) {
            step_done(self.job, 1);
        }
    }
}

// Nothing to do once it is done: given where CEF calls through what it is
// given, whether given something or not.
wrap_completion_callback! {
    struct Nothing;

    impl CompletionCallback {
        fn on_complete(&self) {}
    }
}

// The hidden page of a storage being cleared.
wrap_client! {
    struct HiddenPage {
        part: u64,
        separate: Option<u64>,
    }

    impl Client {
        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(HiddenPageLife::new(self.part, self.separate))
        }
    }
}

wrap_life_span_handler! {
    struct HiddenPageLife {
        part: u64,
        separate: Option<u64>,
    }

    impl LifeSpanHandler {
        fn on_after_created(&self, browser: Option<&mut Browser>) {
            let Some(browser) = browser.cloned() else { return };
            crate::backend::hidden_page_opened(&browser, self.separate);
            page_made(self.part, &browser);
        }

        /// Its window is destroyed from the engine's pump, as a page's is:
        /// left to CEF, closing waits on window messages, which no one
        /// dispatches while the browser quits.
        fn do_close(&self, browser: Option<&mut Browser>) -> c_int {
            if let Some(host) = browser.and_then(|browser| browser.host()) {
                crate::backend::doom_window_of(&host);
            }
            1
        }

        fn on_before_close(&self, browser: Option<&mut Browser>) {
            if let Some(browser) = browser {
                crate::backend::hidden_page_closed(browser);
            }
            page_closed(self.part);
        }
    }
}

// The answers of the hidden page of a part.
wrap_dev_tools_message_observer! {
    struct Answers {
        part: u64,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            _message_id: c_int,
            success: c_int,
            result: Option<&[u8]>,
        ) {
            answered(self.part, success != 0, result);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cookie_made_in_the_span_goes() {
        assert!(goes("example.com", 100, Some(100), None));
        assert!(goes("example.com", 150, Some(100), None));
        assert!(!goes("example.com", 99, Some(100), None));
        assert!(goes("example.com", 0, None, None));
    }

    #[test]
    fn a_site_takes_its_cookies_and_those_of_its_domain() {
        let sites = ["example.com".to_string()];
        for domain in [
            "example.com",
            ".example.com",
            "www.example.com",
            ".www.example.com",
        ] {
            assert!(goes(domain, 0, None, Some(&sites)), "{domain}");
        }
        for domain in ["mail.example.com", "example.org", "notexample.com"] {
            assert!(!goes(domain, 0, None, Some(&sites)), "{domain}");
        }
        // A cookie has no port: a site with one is its host.
        let local = ["localhost:8080".to_string()];
        assert!(goes("localhost", 0, None, Some(&local)));
        assert!(!is_of_sites("localhost", &[]));
        assert_eq!(host_of_site("[::1]:8080"), "[::1]");
        // Both the site and the span.
        assert!(!goes(".example.com", 5, Some(10), Some(&sites)));
    }

    #[test]
    fn the_origins_of_a_cookie_are_its_host_s() {
        assert_eq!(
            origins_of_domain("localhost"),
            ["https://localhost", "http://localhost"]
        );
        assert_eq!(
            origins_of_domain(".Example.com"),
            [
                "https://example.com",
                "http://example.com",
                "https://www.example.com",
                "http://www.example.com"
            ]
        );
        assert_eq!(
            origins_of_domain(".www.example.com"),
            ["https://www.example.com", "http://www.example.com"]
        );
        assert!(origins_of_domain(".").is_empty());
    }

    #[test]
    fn an_indexed_db_folder_names_its_origin() {
        assert_eq!(
            origin_of_indexed_db_folder("https_example.com_0.indexeddb.leveldb").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of_indexed_db_folder("http_localhost_8080.indexeddb.blob").as_deref(),
            Some("http://localhost:8080")
        );
        assert_eq!(
            origin_of_indexed_db_folder("https_my_site.example_0.indexeddb.leveldb").as_deref(),
            Some("https://my_site.example")
        );
        for other in [
            "chrome-extension_abc_0.indexeddb.leveldb",
            "https_example.com_0.leveldb",
            "https__0.indexeddb.leveldb",
            "https_example.com_x.indexeddb.leveldb",
        ] {
            assert_eq!(origin_of_indexed_db_folder(other), None, "{other}");
        }
    }

    #[test]
    fn the_origins_of_a_storage_are_read_from_its_folders() {
        let storage = tempfile::tempdir().expect("a folder for the test");
        let indexed_db = storage.path().join("IndexedDB");
        for name in [
            "https_a.example_0.indexeddb.leveldb",
            "https_a.example_0.indexeddb.blob",
            "http_localhost_8080.indexeddb.leveldb",
        ] {
            std::fs::create_dir_all(indexed_db.join(name)).expect("a folder");
        }
        let storage = storage.path().to_string_lossy().into_owned();
        assert_eq!(
            indexed_db_origins(&storage),
            ["http://localhost:8080", "https://a.example"]
        );
        assert!(indexed_db_origins("").is_empty());
    }
}
