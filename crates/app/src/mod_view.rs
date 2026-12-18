//! The views mods add to the sidebar and to the new tab page, as a window
//! runs and draws them.
//!
//! One [`ModViews`] runs the views of one place of the window (see
//! [`ViewPlace`]): a slot of the sidebar, its toolbar, the new tab page. A
//! view a block of the window's layout names is run by one of its own,
//! there, and not also in its slot; so is one opened over the window, as a
//! popover or a dialog, and one shown as the page of a tab.
//!
//! Each window runs the views of each mod that is on, each in a runtime of
//! its own (see the `mod-views` crate): those of the sidebar under its list
//! of tabs, those of the new tab page under its sites. A view reads the
//! tabs of its window. The views of one mod share its store, kept in
//! the profile; one that changes it has the others drawn again.
//!
//! A view is drawn again when its script asks, when the tabs or the spaces
//! it read as it was last drawn change, after the user acted on one of its
//! parts, and after its timers run. One timer of the window waits for the
//! next of theirs, while any has one.
//! What a view asks for (a command, an address) is done by the window once
//! the view has returned: see [`ModViewsEvent`].
//!
//! A view's requests are sent by the engine, as the browser's own: to the
//! hosts its mod declares, over https, with none of the profile's cookies
//! or credentials, and never through a page. Each is answered on a later
//! turn, or given up after [`REQUEST_TIME`]; the answer is at most
//! [`LARGEST_ANSWER`] long.
//!
//! A view that stops (it threw, ran too long, took too much memory) shows
//! a row that says so, and its mod says why in the settings and in its
//! folder, until the mod is changed and the view starts again.
//!
//! Each part of a view is one of fndn's components; the items are the
//! sidebar's own rows. A field's text is the window's: its view is told
//! what is typed, and what it gives back as the field's value replaces it
//! only when the view changes it. A long list draws the rows in view, and
//! has its view draw others as it scrolls to them.

use crate::{
    browser::{Browser, BrowserEvent},
    profile_mods::ModStores,
    sidebar::{self, Fold, GLYPH, ROW_GAP, ROW_INSET, ROW_RADIUS},
};
use browser_core::{
    Invocation, Session,
    mod_network::Network,
    mods::{ModView, ViewPlace, ViewSource},
};
use engine::{Answer, FetchError, FetchId};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Count, CountSize, CountVariant,
    EmptyState, EmptyStateSize, GlideList, Icon, IconName, InputGroup, Kbd, Menu, MenuItem,
    Progress, ProgressRing, ProgressSize, RingSize, ScrollArea, Select, Shape, Switch, SwitchSize,
    Tag, TagTone, TagVariant, TextField, TextFieldEvent, Tooltip, tabular_figures, tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, ElementId, Entity, EventEmitter, FontWeight,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window, canvas,
    div, prelude::FluentBuilder as _, px, uniform_list,
};
use mod_views::{
    Detail, Event, Gap, Handler, Host, Justify, Node, Problem, RingTone, TextSize, Tone, View,
    Weight,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

/// The longest a view's request is waited for: it is given up then.
pub const REQUEST_TIME: Duration = Duration::from_secs(20);
/// The most bytes of an answer a view is given: a larger one is refused.
pub const LARGEST_ANSWER: usize = 1024 * 1024;

/// The numbers of the views' requests start here: the engine's other
/// fetches, the updater's and the suggestions', have theirs below it or
/// above.
const FIRST_REQUEST: u64 = (1 << 62) + (1 << 41);

/// The requests of the views of every window, under way, by their numbers.
#[derive(Default)]
struct Requests {
    sent: u64,
    waiting: HashMap<FetchId, Waiting>,
}

impl gpui::Global for Requests {}

/// Who waits for the answer to a request.
struct Waiting {
    views: WeakEntity<ModViews>,
    /// The id of the mod whose view sent it.
    id: String,
    /// The view, as it was started: one started again does not hear the
    /// answers of the one before.
    source: Arc<ViewSource>,
    /// The request's number among the view's.
    request: u32,
}

/// The engine answered a request of a view, or said why it could not: the
/// view that sent it hears of it, unless it was given up.
pub fn answered(fetch: FetchId, result: Result<Answer, FetchError>, cx: &mut App) {
    if !cx.has_global::<Requests>() {
        return;
    }
    let Some(waiting) = cx.global_mut::<Requests>().waiting.remove(&fetch) else {
        return;
    };
    let answer = result
        .map(|answer| mod_views::Response {
            status: answer.status,
            headers: answer.headers.into_iter().collect(),
            body: String::from_utf8_lossy(&answer.body).into_owned(),
        })
        .map_err(|error| match error {
            FetchError::TooLarge => {
                format!(
                    "the answer is larger than {} MiB",
                    LARGEST_ANSWER / 1024 / 1024
                )
            }
            other => other.to_string(),
        });
    let _ = waiting.views.update(cx, |views, cx| {
        views.fetched(&waiting.id, &waiting.source, waiting.request, answer, cx)
    });
}

/// The views of mods in one place of one window: its sidebar, or its new
/// tab page.
pub struct ModViews {
    browser: Entity<Browser>,
    place: ViewPlace,
    /// The one view these are, by mod and view, rather than every view of
    /// the place.
    only: Option<(String, String)>,
    /// The window is private: what its views keep stays in it.
    private: bool,
    /// The tabs and the spaces of the window, as its views read them.
    window: Rc<RefCell<Seen>>,
    /// The views, in the order of their mods.
    views: Vec<Running>,
    /// When the next timer of a view is due, and the task that waits for
    /// it.
    ticking: Option<(Instant, Task<()>)>,
    /// Whether any view showed something when they were last drawn.
    shows: bool,
    /// The fields of the views, by the id of their mod and their key.
    fields: HashMap<(String, String), Field>,
    /// Where the parts the user can click were drawn in the window, by
    /// their ids: what a popover a click opens stands by.
    drawn: Drawn,
}

/// Where the parts the user can click were last drawn, by their ids.
type Drawn = Rc<RefCell<HashMap<ElementId, Bounds<Pixels>>>>;

/// A field of a view: the window holds what is typed in it.
struct Field {
    text: Entity<TextField>,
    /// The value the view last gave it.
    given: String,
    /// What the view runs as the text changes, and as it is submitted.
    on_input: Option<Handler>,
    on_submit: Option<Handler>,
    _changed: Subscription,
}

/// What a view asks of its window, done once it has returned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModViewsEvent {
    /// Run this command, as a key would.
    Run(Invocation),
    /// Open this address in a tab of its own.
    Open(String),
    /// Show the mods in the settings, where the user reads why a view
    /// stopped.
    ShowMods,
    /// The views began to show something, or stopped showing anything:
    /// their place makes their room, or takes it back.
    Shown,
    /// Tell the user `text` for a moment, as the window tells its notices,
    /// with a button for `action`: pressed, the view of the mod `id` hears
    /// of it through [`ModViews::toast_action`].
    Toast {
        id: String,
        text: String,
        action: Option<String>,
    },
    /// Open the view `view` of the mod `id` over the window. A popover
    /// stands by the part `from` names, a part of these views, when a
    /// click on it opened it.
    Overlay {
        id: String,
        view: String,
        from: Option<ElementId>,
    },
    /// Close the view open over the window.
    CloseOverlay,
}

impl EventEmitter<ModViewsEvent> for ModViews {}

/// The tabs and the spaces of a window, as a view reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    tabs: Vec<mod_views::Tab>,
    spaces: Vec<mod_views::Space>,
    /// The values of the options of the window's layout, as JSON.
    options: String,
}

impl Seen {
    /// The window with these `options` of its layout.
    pub fn laid_out(mut self, options: &browser_core::layouts::OptionValues) -> Self {
        self.options = serde_json::to_string(options).unwrap_or_else(|_| "{}".to_string());
        self
    }
}

/// The tabs and the spaces of the window whose session is `session`.
pub fn seen(session: &Session) -> Seen {
    let active = session.active_id();
    let shown = session.shown_space_id();
    Seen {
        tabs: session
            .spaces()
            .iter()
            .flat_map(|space| {
                space.tabs().iter().map(move |tab| mod_views::Tab {
                    id: tab.id().as_u64(),
                    title: tab.title().to_string(),
                    address: tab.url().to_string(),
                    pinned: tab.is_pinned(),
                    active: Some(tab.id()) == active,
                    asleep: !tab.is_awake(),
                    space: space.id().as_u64(),
                })
            })
            .collect(),
        spaces: session
            .spaces()
            .iter()
            .map(|space| mod_views::Space {
                id: space.id().as_u64(),
                name: space.name().to_string(),
                shown: space.id() == shown,
            })
            .collect(),
        options: "{}".to_string(),
    }
}

/// The view of one mod, as the window runs it.
struct Running {
    /// The id of the mod.
    id: String,
    /// What the mod calls itself.
    name: SharedString,
    /// What the view was started from: it starts again when that changes.
    source: Arc<ViewSource>,
    /// The view, or why it did not start.
    view: Result<View, Problem>,
    /// What the view showed when it was last drawn.
    tree: Option<Node>,
    /// The view has not been drawn since it started.
    fresh: bool,
    /// Why it stopped was told: its mod says so.
    reported: bool,
    /// What the view asked of the window while it ran.
    asked: Rc<RefCell<Asked>>,
    /// What each of the mod's options is now, as JSON, as the view reads
    /// them: a change draws the view again, and does not start it again.
    options: Rc<RefCell<String>>,
}

impl Running {
    /// Why the view stopped, once it has.
    fn problem(&self) -> Option<&Problem> {
        match &self.view {
            Ok(view) => view.problem(),
            Err(problem) => Some(problem),
        }
    }
}

/// What a view asked of its window while it ran.
#[derive(Default)]
struct Asked {
    requests: Vec<ModViewsEvent>,
    /// The requests it sent, by their numbers among its own.
    fetches: Vec<(u32, mod_views::Request)>,
    /// It changed its store.
    wrote: bool,
}

impl ModViews {
    /// The views the mods that are on add to `place`, in a window whose
    /// tabs and spaces are `seen`.
    pub fn new(
        browser: Entity<Browser>,
        place: ViewPlace,
        private: bool,
        seen: Seen,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::showing(browser, place, None, private, seen, cx)
    }

    /// The view `view` of the mod `id` alone, whose place is `place`.
    pub fn one(
        browser: Entity<Browser>,
        (id, view): (String, String),
        place: ViewPlace,
        private: bool,
        seen: Seen,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::showing(browser, place, Some((id, view)), private, seen, cx)
    }

    fn showing(
        browser: Entity<Browser>,
        place: ViewPlace,
        only: Option<(String, String)>,
        private: bool,
        seen: Seen,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.subscribe(&browser, |views, _, event, cx| match event {
            BrowserEvent::ModsChanged | BrowserEvent::LayoutChanged => views.follow(cx),
            BrowserEvent::ModStoreWritten { id, by } if *by != cx.entity_id() => {
                views.store_changed(id, cx)
            }
            _ => {}
        })
        .detach();
        let mut views = Self {
            browser,
            place,
            only,
            private,
            window: Rc::new(RefCell::new(seen)),
            views: Vec::new(),
            ticking: None,
            shows: false,
            fields: HashMap::new(),
            drawn: Rc::default(),
        };
        views.follow(cx);
        views
    }

    /// Where the part `id` of the views was last drawn, in the window.
    pub fn drawn(&self, id: &ElementId) -> Option<Bounds<Pixels>> {
        self.drawn.borrow().get(id).copied()
    }

    /// Whether any view shows something: their place has room for them.
    pub fn shows_anything(&self) -> bool {
        self.shows
    }

    /// The tabs or the spaces of the window may have changed: the views
    /// that read them are drawn again when they did.
    pub fn window_is(&mut self, seen: Seen, cx: &mut Context<Self>) {
        if *self.window.borrow() == seen {
            return;
        }
        *self.window.borrow_mut() = seen;
        for running in &mut self.views {
            if let Ok(view) = &mut running.view {
                view.window_changed();
            }
        }
        self.draw_again(cx);
    }

    /// Runs the views of the mods as they are now: one that came or whose
    /// files changed starts, and one that went stops.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let browser = self.browser.read(cx);
        let mods = browser.mods().mods();
        let wanted: Vec<ModView> = match &self.only {
            Some((id, view)) => mods.view(id, view).into_iter().collect(),
            None => {
                // A view a block of the layout names is there, not here.
                let named = browser.layout().named_views();
                mods.views(self.place)
                    .into_iter()
                    .filter(|one| !named.contains(&(one.id.clone(), one.view_id.clone())))
                    .collect()
            }
        };
        let mut before = std::mem::take(&mut self.views);
        let mut views = Vec::with_capacity(wanted.len());
        for one in wanted {
            let kept = before
                .iter()
                .position(|running| running.id == one.id && *running.source == *one.view);
            views.push(match kept {
                Some(at) => {
                    let mut running = before.swap_remove(at);
                    running.name = one.name.into();
                    if *running.options.borrow() != one.options {
                        *running.options.borrow_mut() = one.options;
                        if let Ok(view) = &mut running.view {
                            view.refresh();
                        }
                    }
                    running
                }
                None => self.start(one, cx),
            });
        }
        self.views = views;
        // What a view that went said of itself goes with it.
        for gone in before {
            if gone.problem().is_some() && !self.views.iter().any(|one| one.id == gone.id) {
                self.browser.update(cx, |browser, cx| {
                    browser.mod_view_stopped(&gone.id, self.place, None, cx)
                });
            }
        }
        self.draw_again(cx);
    }

    /// Starts the view of a mod.
    fn start(&self, one: ModView, cx: &mut Context<Self>) -> Running {
        let asked = Rc::new(RefCell::new(Asked::default()));
        // The views of its mod a view may open over the window.
        let overlays = self
            .browser
            .read(cx)
            .mods()
            .mods()
            .views(ViewPlace::Popover)
            .into_iter()
            .chain(self.browser.read(cx).mods().mods().views(ViewPlace::Dialog))
            .filter(|other| other.id == one.id)
            .map(|other| other.view_id)
            .collect();
        let options = Rc::new(RefCell::new(one.options.clone()));
        let host = WindowHost {
            id: one.id.clone(),
            overlays,
            window: self.window.clone(),
            stores: self.browser.read(cx).mod_stores(),
            asked: asked.clone(),
            private: self.private,
            kept: None,
            network: one.view.network.clone(),
            options: options.clone(),
        };
        log::info!("starting the {} of mod {}", self.place.view_named(), one.id);
        let view = View::load(
            &one.view.file,
            &one.view.script,
            &one.view.props,
            Box::new(host),
        );
        Running {
            id: one.id,
            name: one.name.into(),
            source: one.view,
            view,
            tree: None,
            fresh: true,
            reported: false,
            asked,
            options,
        }
    }

    /// Another window's view of the mod `id` changed its store: the views
    /// of that mod here are drawn again, from what it holds now.
    fn store_changed(&mut self, id: &str, cx: &mut Context<Self>) {
        for running in self.views.iter_mut().filter(|running| running.id == id) {
            if let Ok(view) = &mut running.view {
                view.refresh();
            }
        }
        self.draw_again(cx);
    }

    /// The user acted on a part of the view of the mod `id`.
    fn act_on(&mut self, id: &str, event: Event, cx: &mut Context<Self>) {
        if let Some(place) = self.views.iter().position(|running| running.id == id) {
            self.act(place, event, None, cx);
        }
    }

    /// The list `key` of the view at `place` was laid out with `shown`
    /// rows from `first` on: its view draws them, if it did not.
    fn show_rows(
        &mut self,
        place: usize,
        key: &str,
        first: u32,
        shown: u32,
        cx: &mut Context<Self>,
    ) {
        let Some(Ok(view)) = self.views.get_mut(place).map(|running| &mut running.view) else {
            return;
        };
        view.show_rows(key, first, shown);
        self.draw_again(cx);
    }

    /// Makes the fields the views draw, gives them what their views give,
    /// and lets go of those no view draws any more.
    fn keep_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut drawn = HashSet::new();
        for running in &self.views {
            let Some(tree) = &running.tree else { continue };
            let mut inputs = Vec::new();
            fields_in(tree, &mut inputs);
            for input in inputs {
                let Node::Input {
                    key,
                    value,
                    placeholder,
                    on_input,
                    on_submit,
                    ..
                } = input
                else {
                    continue;
                };
                let at = (running.id.clone(), key.clone());
                drawn.insert(at.clone());
                let placeholder = placeholder.clone().unwrap_or_default();
                match self.fields.get_mut(&at) {
                    Some(field) => {
                        field.on_input = *on_input;
                        field.on_submit = *on_submit;
                        let given = value != &field.given;
                        field.text.update(cx, |text, cx| {
                            // Only a value the view changed replaces what
                            // is typed: one it echoes leaves the caret be.
                            if given && text.text() != value.as_str() {
                                text.set_text(value.clone(), cx);
                            }
                            text.set_placeholder(placeholder, cx);
                        });
                        field.given = value.clone();
                    }
                    None => {
                        let text = cx.new(|cx| {
                            let mut text = TextField::new(window, cx).placeholder(placeholder);
                            text.set_text(value.clone(), cx);
                            text
                        });
                        let (id, key) = at.clone();
                        let changed = cx.subscribe(&text, move |views, text, event, cx| {
                            let TextFieldEvent::Changed = event;
                            let typed = text.read(cx).text().to_string();
                            let handler = views
                                .fields
                                .get(&(id.clone(), key.clone()))
                                .and_then(|field| field.on_input);
                            if let Some(handler) = handler {
                                views.act_on(&id, Event::Text(handler, typed), cx);
                            }
                        });
                        self.fields.insert(
                            at,
                            Field {
                                text,
                                given: value.clone(),
                                on_input: *on_input,
                                on_submit: *on_submit,
                                _changed: changed,
                            },
                        );
                    }
                }
            }
        }
        self.fields.retain(|at, _| drawn.contains(at));
    }

    /// The text of a field was submitted, with Enter.
    fn submit(&mut self, id: &str, key: &str, cx: &mut Context<Self>) {
        let Some(field) = self.fields.get(&(id.to_string(), key.to_string())) else {
            return;
        };
        let (Some(handler), text) = (field.on_submit, field.text.read(cx).text().to_string())
        else {
            return;
        };
        self.act_on(id, Event::Text(handler, text), cx);
    }

    /// The user acted on a part of the view at `place`: the part `from`,
    /// when it is one a popover may stand by.
    fn act(&mut self, place: usize, event: Event, from: Option<ElementId>, cx: &mut Context<Self>) {
        let Some(running) = self.views.get_mut(place) else {
            return;
        };
        let Ok(view) = &mut running.view else {
            return;
        };
        // A problem is the view's own, kept in it: it is reported as it is
        // drawn again.
        let _ = view.handle(event);
        view.refresh();
        // What the view opens over the window as it hears of the click
        // stands by what was clicked.
        for request in &mut running.asked.borrow_mut().requests {
            if let ModViewsEvent::Overlay { from: by, .. } = request {
                by.clone_from(&from);
            }
        }
        self.draw_again(cx);
    }

    /// The button of a notice the view of the mod `id` asked for was
    /// pressed.
    pub fn toast_action(&mut self, id: &str, cx: &mut Context<Self>) {
        for running in self.views.iter_mut().filter(|running| running.id == id) {
            if let Ok(view) = &mut running.view {
                // A problem is the view's own, kept in it.
                let _ = view.toast_action();
                view.refresh();
            }
        }
        self.draw_again(cx);
    }

    /// Has the engine send a request of the view of the mod `id`, and gives
    /// it up when it is not answered in time.
    fn send(
        &mut self,
        id: String,
        source: Arc<ViewSource>,
        request: u32,
        sent: mod_views::Request,
        cx: &mut Context<Self>,
    ) {
        let engine = self.browser.read(cx).engine().clone();
        let views = cx.weak_entity();
        let requests = cx.default_global::<Requests>();
        requests.sent += 1;
        let fetch = FetchId(FIRST_REQUEST + requests.sent);
        requests.waiting.insert(
            fetch,
            Waiting {
                views,
                id: id.clone(),
                source: source.clone(),
                request,
            },
        );
        log::info!("mod {id} asks {} {}", sent.method, sent.url);
        engine.request(
            fetch,
            engine::Request {
                method: sent.method,
                url: sent.url,
                headers: sent.headers,
                body: sent.body.map(String::into_bytes),
                limit: LARGEST_ANSWER,
            },
        );
        cx.spawn(async move |views, cx| {
            cx.background_executor().timer(REQUEST_TIME).await;
            let _ = views.update(cx, |views, cx| {
                let given_up = cx.global_mut::<Requests>().waiting.remove(&fetch);
                if given_up.is_some() {
                    engine.cancel_fetch(fetch);
                    let why = format!("no answer came in {} s", REQUEST_TIME.as_secs());
                    views.fetched(&id, &source, request, Err(why), cx);
                }
            });
        })
        .detach();
    }

    /// A request of the view of the mod `id`, started from `source`, was
    /// answered, or given up.
    fn fetched(
        &mut self,
        id: &str,
        source: &Arc<ViewSource>,
        request: u32,
        answer: Result<mod_views::Response, String>,
        cx: &mut Context<Self>,
    ) {
        let running = self
            .views
            .iter_mut()
            .find(|running| running.id == id && Arc::ptr_eq(&running.source, source));
        if let Some(Running { view: Ok(view), .. }) = running {
            // A problem is the view's own, kept in it.
            let _ = view.fetched(request, answer);
            view.refresh();
            self.draw_again(cx);
        }
    }

    /// Runs the timers of the views that are due.
    fn tick(&mut self, cx: &mut Context<Self>) {
        self.ticking = None;
        let now = Instant::now();
        for running in &mut self.views {
            if let Ok(view) = &mut running.view
                && view.next_tick().is_some_and(|due| due <= now)
            {
                let _ = view.tick(now);
                view.refresh();
            }
        }
        self.draw_again(cx);
    }

    /// Draws again the views that are to be, does what they asked, says
    /// which stopped, and waits for the next of their timers.
    fn draw_again(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        let mut stopped = Vec::new();
        let mut started = Vec::new();
        let mut asked = Vec::new();
        let mut wrote = Vec::new();
        let mut fetches = Vec::new();
        for running in &mut self.views {
            if let Ok(view) = &mut running.view
                && (running.fresh || view.wants_render())
            {
                let tree = view.render().ok().flatten();
                if running.tree != tree {
                    running.tree = tree;
                    changed = true;
                }
            }
            let was_fresh = std::mem::take(&mut running.fresh);
            let problem = running.problem().map(ToString::to_string);
            match problem {
                Some(problem) if !running.reported => {
                    running.reported = true;
                    running.tree = None;
                    changed = true;
                    stopped.push((running.id.clone(), problem));
                }
                Some(_) => {}
                None if was_fresh => started.push(running.id.clone()),
                None => {}
            }
            let mut by_view = running.asked.borrow_mut();
            asked.append(&mut by_view.requests);
            for (request, sent) in by_view.fetches.drain(..) {
                fetches.push((running.id.clone(), running.source.clone(), request, sent));
            }
            if std::mem::take(&mut by_view.wrote) {
                wrote.push(running.id.clone());
            }
        }

        let (by, place) = (cx.entity_id(), self.place);
        self.browser.update(cx, |browser, cx| {
            for (id, problem) in stopped {
                log::warn!("the {} of mod {id} stopped: {problem}", place.view_named());
                browser.mod_view_stopped(&id, place, Some(problem), cx);
            }
            for id in started {
                browser.mod_view_stopped(&id, place, None, cx);
            }
            for id in wrote {
                browser.mod_store_written(&id, by, cx);
            }
        });
        for request in asked {
            cx.emit(request);
        }
        for (id, source, request, sent) in fetches {
            self.send(id, source, request, sent, cx);
        }
        self.wait_for_timers(cx);
        let shows = self
            .views
            .iter()
            .any(|running| running.tree.is_some() || running.problem().is_some());
        if self.shows != shows {
            self.shows = shows;
            cx.emit(ModViewsEvent::Shown);
        }
        if changed {
            cx.notify();
        }
    }

    /// Whether a view of the mod `id` runs here and listens for its
    /// commands.
    pub fn takes_commands(&self, id: &str) -> bool {
        self.views.iter().any(|running| {
            running.id == id && running.view.as_ref().is_ok_and(View::takes_commands)
        })
    }

    /// Gives the mod `id`'s command `command`, with `args`, to each of its
    /// views here that listen for commands, and says how many did.
    pub fn command(
        &mut self,
        id: &str,
        command: &str,
        args: &str,
        cx: &mut Context<Self>,
    ) -> usize {
        let mut ran = 0;
        for running in self.views.iter_mut().filter(|running| running.id == id) {
            if let Ok(view) = &mut running.view
                && view.takes_commands()
            {
                // A problem is the view's own, kept in it: it is reported
                // as it is drawn again.
                let _ = view.command(command, args);
                view.refresh();
                ran += 1;
            }
        }
        if ran > 0 {
            self.draw_again(cx);
        }
        ran
    }

    /// Waits for the next timer of a view that is due, while there is one.
    fn wait_for_timers(&mut self, cx: &mut Context<Self>) {
        let next = self
            .views
            .iter()
            .filter_map(|running| running.view.as_ref().ok()?.next_tick())
            .min();
        let Some(due) = next else {
            self.ticking = None;
            return;
        };
        if self.ticking.as_ref().is_some_and(|(at, _)| *at == due) {
            return;
        }
        let wait = due.saturating_duration_since(Instant::now());
        let task = cx.spawn(async move |views, cx| {
            cx.background_executor().timer(wait).await;
            // The views went with their window meanwhile.
            let _ = views.update(cx, |views, cx| views.tick(cx));
        });
        self.ticking = Some((due, task));
    }
}

impl Render for ModViews {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_fields(window, cx);
        // Only what is drawn now is anywhere.
        self.drawn.borrow_mut().clear();
        let this = cx.weak_entity();
        let blocks: Vec<AnyElement> = self
            .views
            .iter()
            .enumerate()
            .filter_map(|(place, running)| {
                if running.problem().is_some() {
                    return Some(stopped_row(place, &running.name, cx));
                }
                let tree = running.tree.as_ref()?;
                let fields = self
                    .fields
                    .iter()
                    .filter(|((id, _), _)| *id == running.id)
                    .map(|((_, key), field)| (key.clone(), field.text.clone()))
                    .collect();
                let mut draw = Draw {
                    this: this.clone(),
                    place,
                    id: running.id.clone(),
                    key: format!("mod-view-{}-{}", self.place.field(), running.id).into(),
                    parts: 0,
                    fields: Rc::new(fields),
                    drawn: self.drawn.clone(),
                };
                Some(draw.block(tree, cx))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_2))
            .children(blocks)
    }
}

/// The row of a view that stopped: it leads to the settings, which say
/// why.
fn stopped_row(place: usize, name: &SharedString, cx: &mut Context<ModViews>) -> AnyElement {
    let colors = cx.theme().colors();
    let row = sidebar::row(
        ElementId::named_usize("mod-view-stopped", place),
        Icon::new(IconName::WarningCircle)
            .size(px(GLYPH))
            .color(colors.ink_3),
        format!("{name} stopped").into(),
        Fold::OPEN,
    )
    .font_weight(FontWeight::MEDIUM)
    .text_color(colors.ink_3)
    .active(|row| row.bg(colors.hover_2))
    .on_click(cx.listener(|_, _, _, cx| cx.emit(ModViewsEvent::ShowMods)));
    GlideList::new(
        ElementId::named_usize("mod-view-stopped-list", place),
        px(sidebar::ROW_HEIGHT),
    )
    .radius(px(ROW_RADIUS))
    .row("stopped", row)
    .into_any_element()
}

/// Draws the tree of one view.
#[derive(Clone)]
struct Draw {
    this: WeakEntity<ModViews>,
    /// The place of the view among the window's.
    place: usize,
    /// The id of its mod.
    id: String,
    /// What the ids of its parts are named from.
    key: SharedString,
    /// The parts given an id so far.
    parts: u64,
    /// The view's fields, by their keys.
    fields: Rc<HashMap<String, Entity<TextField>>>,
    /// Where its parts that can be clicked are drawn.
    drawn: Drawn,
}

/// The fields of a tree, in its order.
fn fields_in<'a>(node: &'a Node, out: &mut Vec<&'a Node>) {
    if matches!(node, Node::Input { .. }) {
        out.push(node);
    }
    for child in node.children() {
        fields_in(child, out);
    }
}

/// The item a part is, with the words of the tooltip around it if it has
/// one: an item stays a row of its list under a tooltip.
fn as_item(node: &Node) -> Option<(&Node, Option<&String>)> {
    match node {
        Node::Item { .. } => Some((node, None)),
        Node::Tooltip { text, children } => match children.as_slice() {
            [item @ Node::Item { .. }] => Some((item, Some(text))),
            _ => None,
        },
        _ => None,
    }
}

impl Draw {
    /// An id for the next part.
    fn id(&mut self) -> ElementId {
        self.parts += 1;
        ElementId::NamedInteger(self.key.clone(), self.parts)
    }

    /// What the part `id` does when the user acts on it: the view's
    /// handler runs.
    fn acting(&self, event: Event, id: ElementId) -> impl Fn(&mut App) + 'static {
        let (this, place) = (self.this.clone(), self.place);
        move |cx: &mut App| {
            // The views may have gone with their window.
            let _ = this.update(cx, |views, cx| {
                views.act(place, event.clone(), Some(id.clone()), cx)
            });
        }
    }

    /// Has the part `id` say where it is drawn, as it is: laid over a part
    /// that is positioned (`relative`), it takes no room of its own.
    fn noting(&self, id: ElementId) -> impl IntoElement {
        let drawn = self.drawn.clone();
        canvas(
            move |bounds, _, _| {
                drawn.borrow_mut().insert(id, bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
    }

    /// The whole view: its tree in the column of the sidebar's rows.
    fn block(&mut self, tree: &Node, cx: &App) -> AnyElement {
        match tree {
            Node::Stack { gap, children } => self.stack(*gap, children, cx),
            _ => self.stack(Gap::NONE, std::slice::from_ref(tree), cx),
        }
    }

    /// Parts one under the other. Items that follow each other are the
    /// rows of one list, as the tabs are, with one highlight that glides
    /// between them. A part other than an item or a rule stands where the
    /// texts of the rows start.
    fn stack(&mut self, gap: Gap, children: &[Node], cx: &App) -> AnyElement {
        let mut column = div().flex().flex_col().gap(space(gap));
        let mut list: Option<GlideList> = None;
        for child in children {
            if let Some((item, tip)) = as_item(child) {
                let row_key = self.id();
                let row = self.item(item, tip, cx);
                let rows = match list.take() {
                    Some(rows) => rows,
                    None => GlideList::new(self.id(), px(sidebar::ROW_HEIGHT))
                        .gap(px(ROW_GAP))
                        .radius(px(ROW_RADIUS)),
                };
                list = Some(match item {
                    Node::Item { on_click: None, .. } => rows.row_unpointed(row_key, row),
                    _ => rows.row(row_key, row),
                });
                continue;
            }
            if let Some(rows) = list.take() {
                column = column.child(rows);
            }
            let part = self.part(child, cx);
            column = column.child(match child {
                Node::Divider | Node::Stack { .. } | Node::Empty { .. } | Node::List { .. } => part,
                _ => div().px(px(ROW_INSET)).child(part).into_any_element(),
            });
        }
        if let Some(rows) = list {
            column = column.child(rows);
        }
        column.into_any_element()
    }

    /// One part, other than an item of a stack.
    fn part(&mut self, node: &Node, cx: &App) -> AnyElement {
        let colors = cx.theme().colors();
        match node {
            Node::Stack { gap, children } => self.stack(*gap, children, cx),
            Node::Row {
                gap,
                justify,
                children,
            } => {
                let parts: Vec<AnyElement> =
                    children.iter().map(|child| self.part(child, cx)).collect();
                div()
                    .flex()
                    .items_center()
                    .min_h(px(sidebar::ROW_HEIGHT))
                    .gap(space(*gap))
                    .map(|row| match justify {
                        Justify::Start => row.justify_start(),
                        Justify::Between => row.justify_between(),
                        Justify::End => row.justify_end(),
                    })
                    .children(parts)
                    .into_any_element()
            }
            Node::Text {
                text,
                tone,
                size,
                weight,
            } => div()
                .min_w_0()
                .text_size(px(match size {
                    TextSize::Sm => tokens::TEXT_SM,
                    TextSize::Xs => tokens::TEXT_XS,
                }))
                .font_weight(match weight {
                    Weight::Regular => FontWeight::NORMAL,
                    Weight::Medium => FontWeight::MEDIUM,
                })
                .text_color(match tone {
                    Tone::Default => colors.ink,
                    Tone::Muted => colors.ink_2,
                    Tone::Faint => colors.ink_3,
                })
                .child(text.clone())
                .into_any_element(),
            // An item in a row is a row of its own.
            Node::Item { .. } => self.item(node, None, cx),
            Node::Button {
                label,
                icon,
                variant,
                size,
                on_click,
            } => {
                let id = self.id();
                let mut button = Button::new(id.clone())
                    .variant(button_variant(*variant))
                    .size(button_size(*size))
                    .shape(Shape::Rounded);
                if let Some(label) = label {
                    button = button.label(label.clone());
                }
                if let Some(icon) = icon.as_deref().and_then(IconName::named) {
                    button = button.icon(icon);
                }
                let button = match on_click {
                    Some(handler) => {
                        let act = self.acting(Event::Click(*handler), id.clone());
                        button.on_click(move |_, _, cx| act(cx))
                    }
                    None => button.disabled(true),
                };
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .child(button)
                    .child(self.noting(id))
                    .into_any_element()
            }
            Node::Switch {
                label,
                on,
                on_change,
            } => {
                let switch = Switch::new(self.id(), *on).size(SwitchSize::Sm);
                let switch = match on_change {
                    Some(handler) => {
                        let (this, place, handler) = (self.this.clone(), self.place, *handler);
                        switch.on_change(move |on, _, cx| {
                            let _ = this.update(cx, |views, cx| {
                                views.act(place, Event::Switch(handler, on), None, cx)
                            });
                        })
                    }
                    None => switch.disabled(true),
                };
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(tokens::SPACE_2))
                    .h(px(sidebar::ROW_HEIGHT))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(tokens::TEXT_SM))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(colors.ink_2)
                            .child(label.clone()),
                    )
                    .child(switch)
                    .into_any_element()
            }
            Node::Icon { name } => match IconName::named(name) {
                Some(icon) => Icon::new(icon)
                    .size(px(GLYPH))
                    .color(colors.ink_2)
                    .into_any_element(),
                None => div().into_any_element(),
            },
            Node::Kbd { keys } => Kbd::new(keys.clone()).into_any_element(),
            Node::Count { value } => Count::new(value.to_string())
                .variant(CountVariant::Boxed)
                .size(CountSize::Sm)
                .into_any_element(),
            // fndn's separator: a hairline, with no room of its own.
            Node::Divider => div()
                .flex_none()
                .h(px(1.))
                .bg(colors.line)
                .into_any_element(),
            Node::Progress { value } => Progress::new(self.id(), *value)
                .size(ProgressSize::Sm)
                .into_any_element(),
            Node::Empty { title, hint, icon } => {
                let mut empty = EmptyState::new(title.clone()).size(EmptyStateSize::Row);
                if let Some(hint) = hint {
                    empty = empty.hint(hint.clone());
                }
                if let Some(icon) = icon.as_deref().and_then(IconName::named) {
                    empty = empty.icon(icon);
                }
                empty.into_any_element()
            }
            Node::Input {
                key,
                placeholder: _,
                icon,
                ..
            } => match self.fields.get(key).cloned() {
                Some(text) => {
                    let mut group = InputGroup::new(self.id(), text);
                    if let Some(icon) = icon.as_deref().and_then(IconName::named) {
                        group = group.start(icon);
                    }
                    let (this, id, key) = (self.this.clone(), self.id.clone(), key.clone());
                    div()
                        .flex_1()
                        .min_w_0()
                        .on_key_down(move |event, _, cx| {
                            let keystroke = &event.keystroke;
                            let held = keystroke.modifiers;
                            if keystroke.key == "enter"
                                && !(held.control || held.alt || held.platform || held.shift)
                            {
                                cx.stop_propagation();
                                let _ = this.update(cx, |views, cx| views.submit(&id, &key, cx));
                            }
                        })
                        .child(group)
                        .into_any_element()
                }
                // Made as the views were drawn: one is missing only for
                // the moment its view drew it first.
                None => div().into_any_element(),
            },
            Node::Select {
                options,
                selected,
                placeholder,
                on_change,
            } => {
                let at = selected.map_or(usize::MAX, |at| at as usize);
                let mut select = Select::new(self.id(), at, px(0.))
                    .fill()
                    .placeholder(placeholder.clone().unwrap_or_default());
                for option in options {
                    select = select.option(option.clone());
                }
                if let Some(handler) = *on_change {
                    let (this, place) = (self.this.clone(), self.place);
                    select = select.on_change(move |at, _, cx| {
                        let chosen = u32::try_from(at).unwrap_or(u32::MAX);
                        let _ = this.update(cx, |views, cx| {
                            views.act(place, Event::Choose(handler, chosen), None, cx)
                        });
                    });
                }
                // Beside a field or another select, it takes as much of
                // the row as each of them.
                div().flex_1().min_w_0().child(select).into_any_element()
            }
            Node::Menu {
                label,
                icon,
                variant,
                size,
                children,
            } => {
                let mut trigger = Button::new(self.id())
                    .variant(button_variant(*variant))
                    .size(button_size(*size))
                    .shape(Shape::Rounded);
                if let Some(label) = label {
                    trigger = trigger.label(label.clone());
                }
                if let Some(icon) = icon.as_deref().and_then(IconName::named) {
                    trigger = trigger.icon(icon);
                }
                let id = self.id();
                let mut menu = Menu::new(id.clone(), trigger);
                let mut handlers = Vec::new();
                for entry in children {
                    match entry {
                        Node::MenuItem {
                            label,
                            icon,
                            disabled,
                            danger,
                            on_select,
                        } => {
                            menu = menu.item(
                                MenuItem::new(label.clone())
                                    .icon(icon.as_deref().and_then(IconName::named))
                                    .danger(*danger)
                                    .disabled(*disabled || on_select.is_none()),
                            );
                            handlers.push(*on_select);
                        }
                        _ => menu = menu.separator(),
                    }
                }
                // What an action opens stands by the menu's button, the
                // menu gone.
                let (this, place, from) = (self.this.clone(), self.place, id.clone());
                let menu = menu.on_choose(move |action, _, cx| {
                    if let Some(Some(handler)) = handlers.get(action) {
                        let (handler, from) = (*handler, from.clone());
                        let _ = this.update(cx, |views, cx| {
                            views.act(place, Event::Click(handler), Some(from), cx)
                        });
                    }
                });
                div()
                    .relative()
                    .flex()
                    .flex_none()
                    .child(menu)
                    .child(self.noting(id))
                    .into_any_element()
            }
            // Drawn within its menu.
            Node::MenuItem { .. } => div().into_any_element(),
            Node::Tooltip { text, children } => {
                let Some(child) = children.first() else {
                    return div().into_any_element();
                };
                let part = self.part(child, cx);
                let text: SharedString = text.clone().into();
                div()
                    .id(self.id())
                    .flex()
                    .flex_none()
                    .child(part)
                    .tooltip(move |_, cx| Tooltip::build(text.clone(), None, cx))
                    .into_any_element()
            }
            Node::Tag {
                label,
                tone,
                variant,
                icon,
            } => div()
                // As wide as its label, under other parts as beside them.
                .flex()
                .child(
                    Tag::new(label.clone())
                        .tone(tag_tone(*tone))
                        .variant(match variant {
                            mod_views::TagVariant::Tint => TagVariant::Tint,
                            mod_views::TagVariant::Outline => TagVariant::Outline,
                        })
                        .icon(icon.as_deref().and_then(IconName::named)),
                )
                .into_any_element(),
            Node::Ring { value, tone, label } => ProgressRing::new(self.id(), *value)
                .size(RingSize::Sm)
                .color(match tone {
                    RingTone::Orange => colors.orange,
                    RingTone::Green => colors.green,
                    RingTone::Red => colors.red,
                    RingTone::Accent => colors.accent,
                })
                .children(label.clone().map(|label| {
                    div()
                        .text_size(px(tokens::TEXT_2XS))
                        .font_weight(FontWeight::SEMIBOLD)
                        .font_features(tabular_figures())
                        .line_height(gpui::relative(1.))
                        .text_color(colors.ink)
                        .child(label)
                }))
                .into_any_element(),
            Node::List {
                key,
                count,
                rows,
                first,
                children,
            } => self.list(key, *count, *rows, *first, children),
        }
    }

    /// A long list: the rows in view, each as high as a row of the
    /// sidebar, with fndn's scrollbar over its edge. Scrolled to rows its
    /// view did not draw, it has it draw them, and shows them blank
    /// meanwhile.
    fn list(
        &mut self,
        key: &str,
        count: u32,
        rows: u8,
        first: u32,
        children: &[Node],
    ) -> AnyElement {
        let id = self.id();
        let area = self.id();
        let drawn = Rc::new(children.to_vec());
        let draw = Draw {
            key: format!("{}-{key}", self.key).into(),
            parts: 0,
            ..self.clone()
        };
        let key: SharedString = key.to_string().into();
        let first = first as usize;
        let shown = f32::from(rows) * sidebar::ROW_HEIGHT;
        let list = uniform_list(id, count as usize, move |range, _, cx| {
            let covered = range.start >= first && range.end <= first + drawn.len();
            if !covered && range.end > range.start {
                let (this, place, key) = (draw.this.clone(), draw.place, key.clone());
                let (start, len) = (range.start as u32, range.len() as u32);
                cx.defer(move |cx| {
                    let _ =
                        this.update(cx, |views, cx| views.show_rows(place, &key, start, len, cx));
                });
            }
            range
                .map(|at| {
                    let mut row = Draw {
                        key: format!("{}-{at}", draw.key).into(),
                        parts: 0,
                        ..draw.clone()
                    };
                    let part = at.checked_sub(first).and_then(|index| drawn.get(index));
                    let content = match part.map(|node| (node, as_item(node))) {
                        Some((_, Some((item, tip)))) => {
                            let row_key = row.id();
                            let element = row.item(item, tip, cx);
                            let list = GlideList::new(row.id(), px(sidebar::ROW_HEIGHT))
                                .radius(px(ROW_RADIUS));
                            match item {
                                Node::Item { on_click: None, .. } => {
                                    list.row_unpointed(row_key, element)
                                }
                                _ => list.row(row_key, element),
                            }
                            .into_any_element()
                        }
                        Some((node, None)) => div()
                            .flex()
                            .items_center()
                            .h_full()
                            .px(px(ROW_INSET))
                            .child(row.part(node, cx))
                            .into_any_element(),
                        None => div().into_any_element(),
                    };
                    div()
                        .h(px(sidebar::ROW_HEIGHT))
                        .w_full()
                        .child(content)
                        .into_any_element()
                })
                .collect()
        })
        // The list measures a row by drawing it: one the view drew, so the
        // view is not asked for one out of sight.
        .with_width_from_item(Some(first))
        .h(px(shown));
        ScrollArea::list(area, list).into_any_element()
    }

    /// An item: a row of the sidebar, as a tab's, with what follows its
    /// label at its end.
    fn item(&mut self, node: &Node, tip: Option<&String>, cx: &App) -> AnyElement {
        let Node::Item {
            icon,
            label,
            detail,
            active,
            on_click,
        } = node
        else {
            return div().into_any_element();
        };
        let colors = cx.theme().colors();
        let glyph = icon
            .as_deref()
            .and_then(IconName::named)
            .map(|icon| Icon::new(icon).size(px(GLYPH)));
        let detail = detail.as_ref().map(|detail| match detail {
            Detail::Count(count) => Count::new(count.to_string())
                .size(CountSize::Sm)
                .into_any_element(),
            Detail::Text(text) => div()
                .flex_none()
                .text_size(px(tokens::TEXT_XS))
                .font_weight(FontWeight::NORMAL)
                .font_features(tabular_figures())
                .text_color(colors.ink_2)
                .child(text.clone())
                .into_any_element(),
        });
        let id = self.id();
        let row = sidebar::row(
            id.clone(),
            div().children(glyph),
            label.clone().into(),
            Fold::OPEN,
        )
        .font_weight(FontWeight::MEDIUM)
        .text_color(if *active { colors.ink } else { colors.ink_2 })
        .when(*active, |row| row.bg(colors.hover_2))
        .children(detail)
        .when_some(tip.cloned(), |row, tip| {
            let tip: SharedString = tip.into();
            row.tooltip(move |_, cx| Tooltip::build(tip.clone(), None, cx))
        });
        match on_click {
            Some(handler) => {
                let act = self.acting(Event::Click(*handler), id.clone());
                row.relative()
                    .active(|row| row.bg(colors.hover_2))
                    .on_click(move |_, _, cx| act(cx))
                    .child(self.noting(id))
                    .into_any_element()
            }
            None => row.cursor_default().into_any_element(),
        }
    }
}

fn button_variant(variant: mod_views::ButtonVariant) -> ButtonVariant {
    match variant {
        mod_views::ButtonVariant::Outline => ButtonVariant::Outline,
        mod_views::ButtonVariant::Ghost => ButtonVariant::Ghost,
        mod_views::ButtonVariant::Secondary => ButtonVariant::Secondary,
    }
}

fn button_size(size: mod_views::ButtonSize) -> ButtonSize {
    match size {
        mod_views::ButtonSize::Xs => ButtonSize::Xs,
        mod_views::ButtonSize::Sm => ButtonSize::Sm,
    }
}

fn tag_tone(tone: mod_views::TagTone) -> TagTone {
    match tone {
        mod_views::TagTone::Neutral => TagTone::Neutral,
        mod_views::TagTone::Accent => TagTone::Accent,
        mod_views::TagTone::Blue => TagTone::Blue,
        mod_views::TagTone::Green => TagTone::Green,
        mod_views::TagTone::Orange => TagTone::Orange,
        mod_views::TagTone::Red => TagTone::Red,
        mod_views::TagTone::Purple => TagTone::Purple,
        mod_views::TagTone::Cyan => TagTone::Cyan,
        mod_views::TagTone::Yellow => TagTone::Yellow,
        mod_views::TagTone::Pink => TagTone::Pink,
    }
}

/// The room a gap of a view stands for: a step of fndn's scale of space.
fn space(gap: Gap) -> gpui::Pixels {
    px(match gap.step() {
        0 => 0.,
        1 => tokens::SPACE_1,
        2 => tokens::SPACE_2,
        3 => tokens::SPACE_3,
        _ => tokens::SPACE_4,
    })
}

/// What a window lends the view of one mod.
struct WindowHost {
    /// The id of the mod.
    id: String,
    /// The views of the mod that open over the window, by id.
    overlays: Vec<String>,
    window: Rc<RefCell<Seen>>,
    stores: Rc<RefCell<ModStores>>,
    asked: Rc<RefCell<Asked>>,
    /// The window is private: what the view keeps stays in it, here.
    private: bool,
    kept: Option<String>,
    /// The hosts its mod declares.
    network: Network,
    /// What each of the mod's options is now, as JSON.
    options: Rc<RefCell<String>>,
}

impl Host for WindowHost {
    fn options(&self) -> String {
        self.options.borrow().clone()
    }

    fn tabs(&self) -> Vec<mod_views::Tab> {
        self.window.borrow().tabs.clone()
    }

    fn spaces(&self) -> Vec<mod_views::Space> {
        self.window.borrow().spaces.clone()
    }

    fn run(&mut self, name: &str) -> Result<(), String> {
        // A command is named as in keys: "new-tab", or a mod's, as
        // "focus-timer.start". One that takes arguments is no use here.
        let command = Invocation::named(name)?;
        self.asked
            .borrow_mut()
            .requests
            .push(ModViewsEvent::Run(command));
        Ok(())
    }

    fn open(&mut self, address: &str) -> Result<(), String> {
        let address = address.trim();
        // The mod's own page views, in a tab.
        if let Some(rest) = address.strip_prefix(browser_core::built_in::MOD_PAGE)
            && rest.split_once('/').is_some_and(|(id, _)| id == self.id)
        {
            self.asked
                .borrow_mut()
                .requests
                .push(ModViewsEvent::Open(address.to_string()));
            return Ok(());
        }
        let scheme = address
            .split_once("://")
            .map(|(scheme, _)| scheme.to_ascii_lowercase());
        if !matches!(scheme.as_deref(), Some("http" | "https")) {
            return Err(format!(
                "{address:?} is not an address of the web: a view opens http and https addresses"
            ));
        }
        self.asked
            .borrow_mut()
            .requests
            .push(ModViewsEvent::Open(address.to_string()));
        Ok(())
    }

    fn read_store(&self) -> Option<String> {
        if let Some(kept) = self.kept.clone() {
            return Some(kept);
        }
        self.stores.borrow_mut().read(&self.id)
    }

    fn write_store(&mut self, json: String) {
        if self.private {
            self.kept = Some(json);
            return;
        }
        self.stores.borrow_mut().write(&self.id, json);
        self.asked.borrow_mut().wrote = true;
    }

    fn log(&self, message: &str) {
        log::info!("mod {}: {message}", self.id);
    }

    fn knows_icon(&self, name: &str) -> bool {
        IconName::named(name).is_some()
    }

    fn toast(&mut self, text: &str, action: Option<&str>) {
        self.asked.borrow_mut().requests.push(ModViewsEvent::Toast {
            id: self.id.clone(),
            text: text.to_string(),
            action: action.map(str::to_string),
        });
    }

    fn fetch(&mut self, id: u32, request: mod_views::Request) -> Result<(), String> {
        let url = self.network.allows(&request.url)?;
        self.asked.borrow_mut().fetches.push((
            id,
            mod_views::Request {
                url: url.to_string(),
                ..request
            },
        ));
        Ok(())
    }

    fn layout_options(&self) -> String {
        self.window.borrow().options.clone()
    }

    fn open_overlay(&mut self, view: &str) -> Result<(), String> {
        if !self.overlays.iter().any(|had| had == view) {
            return Err(format!(
                "the mod has no view {view:?} whose place is \"popover\" or \"dialog\""
            ));
        }
        self.asked
            .borrow_mut()
            .requests
            .push(ModViewsEvent::Overlay {
                id: self.id.clone(),
                view: view.to_string(),
                from: None,
            });
        Ok(())
    }

    fn close_overlay(&mut self) {
        self.asked
            .borrow_mut()
            .requests
            .push(ModViewsEvent::CloseOverlay);
    }
}
