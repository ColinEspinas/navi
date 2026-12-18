//! Getting what translating needs: the engine and the models of the pairs
//! of languages, downloaded from Mozilla the first time the user translates
//! between them, and kept in the profile from then on.
//!
//! The listings say which files there are and their hashes (see
//! [`browser_core::translation::listing`]); each file is downloaded through
//! the engine's network stack, as the browser's own request, then checked
//! and put in place away from the thread that draws (see
//! [`browser_core::translation::store`]). Nothing is downloaded until a
//! window asks for a pair to be ready, and nothing about the page goes with
//! the requests: they are the same for every user who translates from that
//! language.

use browser_core::translation::{
    Pair,
    listing::{self, EngineRecord, FileType, ModelFiles, ModelRecord},
    store::{KeptModel, Store},
};
use engine::{Engine, FetchError, FetchId};
use futures::channel::oneshot;
use gpui::{Context, Task};
use std::{collections::VecDeque, path::PathBuf, rc::Rc};

/// Where the answer goes once a route is ready, or could not be made so.
type Ready = oneshot::Sender<Result<(), String>>;
/// The user agent the files are asked for as.
const USER_AGENT: &str = "Mozilla/5.0";
/// The numbers of the fetches made here, apart from those of the others.
const FIRST_FETCH: u64 = (1 << 62) + (1 << 43);
const LAST_FETCH: u64 = FIRST_FETCH + (1 << 40);

/// Why a pair cannot be made ready, in words for the user.
const UNREACHABLE: &str = "Couldn't download the translation model. Check your connection.";

/// One thing to download, and what is done with it.
#[derive(Clone, Debug)]
enum Step {
    Engine(EngineRecord),
    File(ModelFiles, FileType),
    /// The files of a model are all there: it is kept whole.
    Finish(ModelFiles),
}

impl Step {
    fn size(&self) -> u64 {
        match self {
            Step::Engine(record) => record.attachment.size,
            Step::File(files, kind) => {
                record_of(files, *kind).map_or(0, |file| file.attachment.size)
            }
            Step::Finish(_) => 0,
        }
    }
}

fn record_of(files: &ModelFiles, kind: FileType) -> Option<&ModelRecord> {
    files.files.iter().find(|file| file.file_type == kind)
}

/// The listings, once fetched for this run.
#[derive(Default)]
struct Listings {
    models: Option<Vec<ModelRecord>>,
    engines: Option<Vec<EngineRecord>>,
    /// The fetches under way for them.
    asked: Vec<FetchId>,
}

/// Getting the pairs of one way between two languages ready.
struct Preparing {
    route: Vec<Pair>,
    steps: VecDeque<Step>,
    /// Whether the steps were planned, once the listings came.
    planned: bool,
    /// How many bytes there are to download in all, and how many are.
    total: u64,
    done: u64,
    /// The file downloading now, and how far it is.
    current: Option<(FetchId, Step, u64)>,
    waiting: Vec<Ready>,
    _installing: Option<Task<()>>,
}

/// What translating needs, kept in the profile and downloaded when a
/// window asks for it. One for the whole browser.
pub struct Translations {
    engine: Rc<Engine>,
    store: Store,
    listings: Listings,
    /// The way being made ready, and those waiting for their turn.
    preparing: Option<Preparing>,
    queued: VecDeque<(Vec<Pair>, Ready)>,
    /// The models kept, as last read from the profile.
    kept: Vec<KeptModel>,
    last_fetch: u64,
}

impl Translations {
    pub fn new(engine: Rc<Engine>, directory: PathBuf) -> Self {
        let store = Store::new(directory);
        let kept = store.models();
        Self {
            engine,
            store,
            listings: Listings::default(),
            preparing: None,
            queued: VecDeque::new(),
            kept,
            last_fetch: FIRST_FETCH,
        }
    }

    /// Whether `fetch` was made here.
    pub fn asked(fetch: FetchId) -> bool {
        (FIRST_FETCH..LAST_FETCH).contains(&fetch.0)
    }

    fn next_fetch(&mut self) -> FetchId {
        self.last_fetch += 1;
        FetchId(self.last_fetch)
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    /// The models kept, in the order of their pairs.
    pub fn kept(&self) -> &[KeptModel] {
        &self.kept
    }

    /// Whether everything `route` goes through is kept: translating along
    /// it needs nothing from the network.
    pub fn is_ready(&self, route: &[Pair]) -> bool {
        self.store.engine().is_some() && route.iter().all(|pair| self.store.model(pair).is_some())
    }

    /// How far getting `route` ready is, from 0 to 1, while it downloads.
    pub fn progress(&self, route: &[Pair]) -> Option<f32> {
        let preparing = self
            .preparing
            .as_ref()
            .filter(|preparing| preparing.route == route)?;
        let current = preparing
            .current
            .as_ref()
            .map_or(0, |(_, _, received)| *received);
        Some(if preparing.total == 0 {
            0.
        } else {
            ((preparing.done + current) as f32 / preparing.total as f32).min(1.)
        })
    }

    /// Gets `route` ready, downloading what is missing: the answer comes
    /// once it is, or with what went wrong.
    pub fn prepare(
        &mut self,
        route: Vec<Pair>,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<Result<(), String>> {
        let (give, take) = oneshot::channel();
        if self.is_ready(&route) {
            let _ = give.send(Ok(()));
            return take;
        }
        match &mut self.preparing {
            Some(preparing) if preparing.route == route => preparing.waiting.push(give),
            Some(_) => self.queued.push_back((route, give)),
            None => {
                self.preparing = Some(Preparing {
                    route,
                    steps: VecDeque::new(),
                    planned: false,
                    total: 0,
                    done: 0,
                    current: None,
                    waiting: vec![give],
                    _installing: None,
                });
                self.go_on(cx);
            }
        }
        take
    }

    /// Deletes the model of `pair`, and the engine with the last one.
    pub fn delete(&mut self, pair: &Pair, cx: &mut Context<Self>) {
        if let Err(error) = self.store.delete(pair) {
            log::warn!("the model {} could not be deleted: {error}", pair.key());
        }
        self.kept = self.store.models();
        cx.notify();
    }

    /// Takes the next step of the way being made ready: the listings first,
    /// then each file, then the next way waiting.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        let Some(preparing) = &self.preparing else {
            return self.next_queued(cx);
        };
        if preparing.current.is_some() || preparing._installing.is_some() {
            return;
        }
        let (Some(models), Some(engines)) = (&self.listings.models, &self.listings.engines) else {
            if self.listings.asked.is_empty() {
                let (models, engines) = (self.next_fetch(), self.next_fetch());
                log::info!("fetching the listings of the translation models");
                self.engine.fetch(models, listing::MODELS);
                self.engine.fetch(engines, listing::ENGINES);
                self.listings.asked = vec![models, engines];
            }
            return;
        };
        let Some(preparing) = &mut self.preparing else {
            return;
        };
        if !preparing.planned {
            preparing.planned = true;
            match plan(&self.store, models, engines, &preparing.route) {
                Ok(steps) => {
                    preparing.total = steps.iter().map(Step::size).sum();
                    preparing.steps = steps;
                }
                Err(reason) => return self.end(Err(reason), cx),
            }
        }
        let Some(step) = preparing.steps.pop_front() else {
            return self.end(Ok(()), cx);
        };
        match &step {
            Step::Finish(files) => {
                let result = self.store.finish_model(files);
                self.kept = self.store.models();
                if let Err(error) = result {
                    log::warn!("the model {} could not be kept: {error}", files.pair.key());
                    return self.end(Err(UNREACHABLE.to_string()), cx);
                }
                cx.notify();
                self.go_on(cx)
            }
            Step::Engine(record) => {
                let url = record.attachment.url();
                let size = record.attachment.size;
                self.download(step.clone(), &url, size, cx);
            }
            Step::File(files, kind) => {
                let Some(record) = record_of(files, *kind) else {
                    return self.end(Err(UNREACHABLE.to_string()), cx);
                };
                let (url, size) = (record.attachment.url(), record.attachment.size);
                self.download(step.clone(), &url, size, cx);
            }
        }
    }

    fn download(&mut self, step: Step, url: &str, size: u64, cx: &mut Context<Self>) {
        let fetch = self.next_fetch();
        let folder = self.store.downloads();
        if let Err(error) = std::fs::create_dir_all(&folder) {
            log::warn!("no folder for the translation models: {error}");
            return self.end(Err(UNREACHABLE.to_string()), cx);
        }
        let file = folder.join(format!("{}.part", fetch.0));
        log::info!("downloading {url} for translations");
        // Mozilla's attachments refuse Chromium's user agent; this one tells
        // nothing of the browser or the system.
        self.engine
            .fetch_into_as(fetch, url, USER_AGENT, &file, size);
        if let Some(preparing) = &mut self.preparing {
            preparing.current = Some((fetch, step, 0));
        }
        cx.notify();
    }

    /// Takes in a listing.
    pub fn fetched(
        &mut self,
        fetch: FetchId,
        result: Result<Vec<u8>, FetchError>,
        cx: &mut Context<Self>,
    ) {
        let Some(at) = self.listings.asked.iter().position(|asked| *asked == fetch) else {
            return;
        };
        let models = at == 0;
        let parsed = result
            .map_err(|error| format!("{error:?}"))
            .and_then(|bytes| {
                if models {
                    listing::parse_models(&bytes).map(|records| {
                        self.listings.models = Some(records);
                    })
                } else {
                    listing::parse_engines(&bytes).map(|records| {
                        self.listings.engines = Some(records);
                    })
                }
            });
        if let Err(error) = parsed {
            log::info!("a listing of the translation models did not come: {error}");
            self.listings = Listings::default();
            return self.end(Err(UNREACHABLE.to_string()), cx);
        }
        if self.listings.models.is_some() && self.listings.engines.is_some() {
            self.listings.asked.clear();
            self.go_on(cx);
        }
    }

    /// Takes in how far the file downloading is.
    pub fn saving(&mut self, fetch: FetchId, saved: u64, cx: &mut Context<Self>) {
        if let Some(preparing) = &mut self.preparing
            && let Some((current, _, received)) = &mut preparing.current
            && *current == fetch
        {
            *received = saved;
            cx.notify();
        }
    }

    /// Takes in a file downloaded, whole or not, and puts it in place away
    /// from the thread that draws.
    pub fn saved(
        &mut self,
        fetch: FetchId,
        result: Result<u64, FetchError>,
        cx: &mut Context<Self>,
    ) {
        let Some(preparing) = &mut self.preparing else {
            return;
        };
        let Some((_, step, _)) = preparing.current.take_if(|(current, ..)| *current == fetch)
        else {
            return;
        };
        let file = self.store.downloads().join(format!("{}.part", fetch.0));
        if let Err(error) = result {
            log::info!("a file of the translation models did not come: {error:?}");
            let _ = std::fs::remove_file(&file);
            return self.end(Err(UNREACHABLE.to_string()), cx);
        }
        let size = step.size();
        let store = self.store.clone();
        let installed = cx.background_executor().spawn(async move {
            match &step {
                Step::Engine(record) => store.install_engine(&file, record),
                Step::File(files, kind) => store.install_model_file(&file, files, *kind),
                Step::Finish(_) => Ok(()),
            }
        });
        preparing._installing = Some(cx.spawn(async move |translations, cx| {
            let result = installed.await;
            let _ = translations.update(cx, |translations, cx| {
                let Some(preparing) = &mut translations.preparing else {
                    return;
                };
                preparing._installing = None;
                match result {
                    Ok(()) => {
                        preparing.done += size;
                        translations.go_on(cx);
                    }
                    Err(error) => {
                        log::warn!("a file of the translation models was refused: {error}");
                        translations.end(
                            Err("The translation model downloaded wasn't the one listed."
                                .to_string()),
                            cx,
                        );
                    }
                }
            });
        }));
        cx.notify();
    }

    /// Ends the way being made ready, telling those who waited, and starts
    /// on the next.
    fn end(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        if let Some(preparing) = self.preparing.take() {
            for waiting in preparing.waiting {
                let _ = waiting.send(result.clone());
            }
        }
        cx.notify();
        self.next_queued(cx);
    }

    fn next_queued(&mut self, cx: &mut Context<Self>) {
        while let Some((route, give)) = self.queued.pop_front() {
            if self.is_ready(&route) {
                let _ = give.send(Ok(()));
                continue;
            }
            self.preparing = Some(Preparing {
                route,
                steps: VecDeque::new(),
                planned: false,
                total: 0,
                done: 0,
                current: None,
                waiting: vec![give],
                _installing: None,
            });
            return self.go_on(cx);
        }
    }
}

/// What is to be downloaded for `route`: the engine unless it is kept, then
/// each file of each model not kept, each model followed by its finishing.
fn plan(
    store: &Store,
    models: &[ModelRecord],
    engines: &[EngineRecord],
    route: &[Pair],
) -> Result<VecDeque<Step>, String> {
    let mut steps = VecDeque::new();
    if store.engine().is_none() {
        let engine = listing::engine_for(engines)
            .ok_or("No translation engine is available for this version.")?;
        steps.push_back(Step::Engine(engine));
    }
    for pair in route {
        if store.model(pair).is_some() {
            continue;
        }
        let files = listing::model_for(models, pair)
            .ok_or_else(|| format!("No model for {} yet.", pair.named()))?;
        for file in &files.files {
            if !store.has_model_file(&files, file.file_type) {
                steps.push_back(Step::File(files.clone(), file.file_type));
            }
        }
        steps.push_back(Step::Finish(files));
    }
    Ok(steps)
}
