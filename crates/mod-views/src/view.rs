//! A view, running: one mod's script in a QuickJS runtime of its own.

use crate::{
    host::{Host, Request, Response},
    store,
    tree::{self, Event, LONGEST_INPUT, Node},
};
use rquickjs::{
    CatchResultExt as _, CaughtError, Context, Ctx, Exception, Function, Module, Object,
    Persistent, Runtime, Value,
    allocator::{Allocator, RustAllocator},
    context::intrinsic::{Date, Eval, Json, MapSet, Promise, RegExp, RegExpCompiler},
    prelude::Opt,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    fmt,
    rc::Rc,
    time::{Duration, Instant},
};

/// How long one call of the script may run: a render, or what a click or a
/// timer runs. One that runs longer is stopped, and its view with it.
pub const BUDGET: Duration = Duration::from_millis(50);
/// How long the script may take to be read and to start, `init` included.
pub const LOADING_BUDGET: Duration = Duration::from_millis(250);
/// The most memory a view's runtime takes.
pub const MEMORY: usize = 16 * 1024 * 1024;
/// How deep the script's calls may go, in bytes of the stack.
const STACK: usize = 512 * 1024;
/// The least time between two notices of a view: one asked for sooner is
/// not shown.
pub const TOAST_GAP: Duration = Duration::from_secs(2);

/// The module the script imports from.
const NAVI: &str = include_str!("navi.js");

/// What stopped the call under way, beyond what the script threw.
#[derive(Clone, Default)]
struct Stops {
    /// It ran past its deadline.
    overran: Rc<Cell<bool>>,
    /// The runtime was refused memory: see [`Allowance`].
    refused: Rc<Cell<bool>>,
}

impl Stops {
    fn clear(&self) {
        self.overran.set(false);
        self.refused.set(false);
    }
}

/// The runtime's memory, counted and held to [`MEMORY`]. QuickJS has a
/// limit of its own, but a script refused memory there is left throwing
/// whatever could still be made, `null` when nothing could: what refuses
/// it here says so, and the problem is named for what it is.
struct Allowance {
    used: usize,
    refused: Rc<Cell<bool>>,
}

impl Allowance {
    /// Whether `more` bytes, `freed` given back for them, fit.
    fn fits(&mut self, more: usize, freed: usize) -> bool {
        let fits = self
            .used
            .saturating_sub(freed)
            .checked_add(more)
            .is_some_and(|total| total <= MEMORY);
        if !fits {
            self.refused.set(true);
        }
        fits
    }

    fn taken(&mut self, ptr: *mut u8) -> *mut u8 {
        if !ptr.is_null() {
            // SAFETY: `ptr` is a live allocation of the allocator wrapped.
            self.used += unsafe { RustAllocator::usable_size(ptr) };
        }
        ptr
    }
}

// SAFETY: every allocation is made, sized, moved and freed by
// `RustAllocator`; this only counts them, and refuses some by returning
// null, as an allocator may.
unsafe impl Allocator for Allowance {
    fn alloc(&mut self, size: usize) -> *mut u8 {
        if !self.fits(size, 0) {
            return std::ptr::null_mut();
        }
        let ptr = RustAllocator.alloc(size);
        self.taken(ptr)
    }

    fn calloc(&mut self, count: usize, size: usize) -> *mut u8 {
        if !count
            .checked_mul(size)
            .is_some_and(|size| self.fits(size, 0))
        {
            self.refused.set(true);
            return std::ptr::null_mut();
        }
        let ptr = RustAllocator.calloc(count, size);
        self.taken(ptr)
    }

    unsafe fn dealloc(&mut self, ptr: *mut u8) {
        if !ptr.is_null() {
            // SAFETY: the caller gives back an allocation of this allocator.
            let size = unsafe { RustAllocator::usable_size(ptr) };
            self.used = self.used.saturating_sub(size);
        }
        // SAFETY: as above.
        unsafe { RustAllocator.dealloc(ptr) }
    }

    unsafe fn realloc(&mut self, ptr: *mut u8, new_size: usize) -> *mut u8 {
        if ptr.is_null() {
            return self.alloc(new_size);
        }
        // SAFETY: the caller gives an allocation of this allocator.
        let old = unsafe { RustAllocator::usable_size(ptr) };
        // Refused, the allocation stays as it was, as realloc leaves it.
        if !self.fits(new_size, old) {
            return std::ptr::null_mut();
        }
        // SAFETY: as above.
        let moved = unsafe { RustAllocator.realloc(ptr, new_size) };
        if !moved.is_null() {
            self.used = self.used.saturating_sub(old);
        }
        self.taken(moved)
    }

    unsafe fn usable_size(ptr: *mut u8) -> usize {
        // SAFETY: the caller gives an allocation of this allocator.
        unsafe { RustAllocator::usable_size(ptr) }
    }
}

/// What went wrong with a view's script: the view stopped there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    message: String,
    line: Option<u32>,
}

impl Problem {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            line: None,
        }
    }

    /// What went wrong, in the script's words or the browser's.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The line of the script it went wrong at, when it is known.
    pub fn line(&self) -> Option<u32> {
        self.line
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.line {
            Some(line) => write!(f, "line {line}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for Problem {}

/// A timer of the script.
#[derive(Clone, Copy, Debug)]
struct Timer {
    every: Duration,
    next: Instant,
}

/// What the view's runtime and the browser's side of it share.
struct Shared {
    host: RefCell<Box<dyn Host>>,
    /// The script asked to be drawn again.
    wants_render: Cell<bool>,
    /// The script read the tabs or the spaces since this was last cleared.
    read_window: Cell<bool>,
    timers: RefCell<BTreeMap<u32, Timer>>,
    /// The script listens for its mod's commands: `cx.onCommand`.
    listens: Cell<bool>,
    /// The rows of each list in view as it was last laid out: the first,
    /// and how many.
    lists: RefCell<HashMap<String, (u32, u32)>>,
    /// When the view last told the user something.
    toasted: Cell<Option<Instant>>,
}

/// A promise the script rejected with nothing to catch it, and what it was
/// rejected with. Kept only while a call runs: one still there when it
/// ends stops the view.
type Rejections = Rc<RefCell<Vec<(Persistent<Value<'static>>, Problem)>>>;

/// One mod's view, running.
///
/// It is drawn from what [`View::render`] gives, and told what the user did
/// with [`View::handle`]. It asks to be drawn again ([`View::wants_render`])
/// when its script says it changed, or when the tabs it read did (tell it
/// with [`View::window_changed`]). Its timers run when [`View::tick`] is
/// called at the time [`View::next_tick`] gives.
///
/// The first time its script throws, or runs past its [`BUDGET`], the view
/// stops: it gives its [`Problem`] from then on, and runs nothing more.
pub struct View {
    // What lives in the runtime is let go before it.
    calls: Persistent<Object<'static>>,
    rejections: Rejections,
    context: Context,
    runtime: Runtime,
    shared: Rc<Shared>,
    /// When the call under way has to have ended. The runtime's interrupt
    /// handler reads it.
    deadline: Rc<Cell<Option<Instant>>>,
    /// What stopped the call under way, beyond what the script threw.
    stops: Stops,
    /// The script's file, as problems name it.
    name: String,
    /// The last render read the tabs or the spaces.
    reads_window: bool,
    stopped: Option<Problem>,
}

impl View {
    /// Reads the script of a view, a module written as `source` and named
    /// `name` (its file), and starts it: its class is made and given
    /// `props`, a JSON value. `host` is what the view is lent.
    pub fn load(
        name: &str,
        source: &str,
        props: &str,
        host: Box<dyn Host>,
    ) -> Result<View, Problem> {
        let stops = Stops::default();
        // The allowance holds the runtime to its memory: QuickJS is given
        // no limit of its own, which it would check first.
        let runtime = Runtime::new_with_alloc(Allowance {
            used: 0,
            refused: stops.refused.clone(),
        })
        .map_err(|error| Problem::new(error.to_string()))?;
        runtime.set_max_stack_size(STACK);
        let deadline: Rc<Cell<Option<Instant>>> = Rc::default();
        runtime.set_interrupt_handler(Some(Box::new({
            let (deadline, overran) = (deadline.clone(), stops.overran.clone());
            move || {
                let over = deadline.get().is_some_and(|end| Instant::now() > end);
                if over {
                    overran.set(true);
                }
                over
            }
        })));
        // What a view's script is given of JavaScript: no typed arrays,
        // proxies or weak references, none of which a view needs. `Eval` is
        // what modules are compiled with; the module takes `eval` itself
        // away from the script.
        let context =
            Context::custom::<(Date, Eval, RegExpCompiler, RegExp, Json, MapSet, Promise)>(
                &runtime,
            )
            .map_err(|error| Problem::new(error.to_string()))?;
        let shared = Rc::new(Shared {
            host: RefCell::new(host),
            wants_render: Cell::new(true),
            read_window: Cell::new(false),
            timers: RefCell::default(),
            listens: Cell::new(false),
            lists: RefCell::default(),
            toasted: Cell::new(None),
        });
        let rejections = Rejections::default();
        runtime.set_host_promise_rejection_tracker(Some(Box::new({
            let (rejections, name) = (rejections.clone(), name.to_string());
            move |ctx: Ctx<'_>, promise: Value<'_>, reason: Value<'_>, handled: bool| {
                let mut rejections = rejections.borrow_mut();
                if handled {
                    rejections.retain(|(rejected, _)| {
                        rejected.clone().restore(&ctx).ok().as_ref() != Some(&promise)
                    });
                } else {
                    let problem = rejected(&reason, &name);
                    rejections.push((Persistent::save(&ctx, promise), problem));
                }
            }
        })));

        deadline.set(Some(Instant::now() + LOADING_BUDGET));
        let calls = context.with(|ctx| {
            let started = (|| {
                lend(&ctx, &shared)?;
                let (navi, evaluated) = Module::declare(ctx.clone(), "navi", NAVI)?.eval()?;
                evaluated.finish::<()>()?;
                let calls: Object = navi.get("__runtime")?;

                let (script, evaluated) = Module::declare(ctx.clone(), name, source)?.eval()?;
                evaluated.finish::<()>()?;
                let class: Value = script.get("default")?;
                let start: Function = calls.get("start")?;
                start.call::<_, ()>((class, props))?;
                drain_jobs(&ctx)?;
                Ok(calls)
            })();
            let unhandled = take_rejection(&rejections);
            let calls = started
                .catch(&ctx)
                .map(|calls| Persistent::save(&ctx, calls))
                .map_err(|error| imports_only_navi(problem(&ctx, name, error, &stops)))?;
            match unhandled {
                Some(problem) => Err(problem),
                None => Ok(calls),
            }
        });
        deadline.set(None);
        let calls = calls?;
        Ok(View {
            calls,
            rejections,
            context,
            runtime,
            shared,
            deadline,
            stops,
            name: name.to_string(),
            reads_window: false,
            stopped: None,
        })
    }

    /// Why the view stopped, once it has.
    pub fn problem(&self) -> Option<&Problem> {
        self.stopped.as_ref()
    }

    /// Whether the view is to be drawn again: its script asked, or the
    /// tabs it read changed.
    pub fn wants_render(&self) -> bool {
        self.stopped.is_none() && self.shared.wants_render.get()
    }

    /// The tabs or the spaces of the window changed: a view that read them
    /// as it was last drawn is to be drawn again.
    pub fn window_changed(&mut self) {
        if self.reads_window {
            self.shared.wants_render.set(true);
        }
    }

    /// The view is to be drawn again: what it shows may have changed, as
    /// after the user acted on it, or when another window's view of the
    /// same mod changed the store.
    pub fn refresh(&mut self) {
        self.shared.wants_render.set(true);
    }

    /// Has the script draw the view: what it shows now, nothing for a view
    /// that shows nothing.
    pub fn render(&mut self) -> Result<Option<Node>, Problem> {
        self.shared.read_window.set(false);
        let json: String = self.call("render", ())?;
        self.reads_window = self.shared.read_window.get();
        self.shared.wants_render.set(false);
        tree::read(&json).map_err(|message| self.stop(Problem::new(message)))
    }

    /// Runs what the part the user acted on runs, in the tree last drawn.
    pub fn handle(&mut self, event: Event) -> Result<(), Problem> {
        let handler = event.handler().0;
        match event {
            Event::Click(_) => self.call("dispatch", (handler,)),
            Event::Switch(_, on) => self.call("dispatch", (handler, on)),
            Event::Text(_, mut text) => {
                if let Some((end, _)) = text.char_indices().nth(LONGEST_INPUT) {
                    text.truncate(end);
                }
                self.call("dispatch", (handler, text))
            }
            Event::Choose(_, at) => self.call("dispatch", (handler, at)),
        }
    }

    /// Whether the view runs its mod's commands: it is running, and its
    /// script gave `cx.onCommand` what runs them.
    pub fn takes_commands(&self) -> bool {
        self.stopped.is_none() && self.shared.listens.get()
    }

    /// Runs the mod's command `id`, given `args`, a JSON object, with what
    /// the script gave `cx.onCommand`. A view that does not listen does
    /// nothing.
    pub fn command(&mut self, id: &str, args: &str) -> Result<(), Problem> {
        if !self.takes_commands() {
            return Ok(());
        }
        self.call("command", (id.to_string(), args.to_string()))
    }

    /// The list of `key` was laid out with `shown` rows in view from
    /// `first` on: when the view did not draw them, it is to be drawn
    /// again, and its list then draws them and those around them.
    pub fn show_rows(&mut self, key: &str, first: u32, shown: u32) {
        let mut lists = self.shared.lists.borrow_mut();
        if lists.get(key) != Some(&(first, shown)) {
            lists.insert(key.to_string(), (first, shown));
            self.shared.wants_render.set(true);
        }
    }

    /// The button of the view's last notice was pressed: what its action
    /// runs, runs.
    pub fn toast_action(&mut self) -> Result<(), Problem> {
        self.call("toastAction", ())
    }

    /// The request `id` of the view was answered, or why not: its
    /// promise settles, and what waited for it runs.
    pub fn fetched(&mut self, id: u32, answer: Result<Response, String>) -> Result<(), Problem> {
        let (ok, said) = match answer {
            Ok(response) => (
                true,
                serde_json::to_string(&response).unwrap_or_else(|_| "null".into()),
            ),
            Err(why) => (false, why),
        };
        self.call("settle", (id, ok, said))
    }

    /// When the next of the view's timers is due, while it has any.
    pub fn next_tick(&self) -> Option<Instant> {
        if self.stopped.is_some() {
            return None;
        }
        self.shared
            .timers
            .borrow()
            .values()
            .map(|timer| timer.next)
            .min()
    }

    /// Runs the timers due by `now`, each once: one that is late does not
    /// run again to catch up.
    pub fn tick(&mut self, now: Instant) -> Result<(), Problem> {
        let due: Vec<u32> = {
            let mut timers = self.shared.timers.borrow_mut();
            timers
                .iter_mut()
                .filter(|(_, timer)| timer.next <= now)
                .map(|(id, timer)| {
                    timer.next = now + timer.every;
                    *id
                })
                .collect()
        };
        for timer in due {
            // A timer stopped by one that ran before it does not run.
            if self.shared.timers.borrow().contains_key(&timer) {
                self.call::<()>("fire", (timer,))?;
            }
        }
        Ok(())
    }

    /// Calls one of the functions the module gives the browser, within the
    /// budget, and runs what the script left to be done after it: the
    /// reactions of its promises.
    fn call<R>(
        &mut self,
        function: &str,
        args: impl for<'js> IntoArgsOnce<'js>,
    ) -> Result<R, Problem>
    where
        R: for<'js> rquickjs::FromJs<'js>,
    {
        if let Some(problem) = &self.stopped {
            return Err(problem.clone());
        }
        self.stops.clear();
        self.deadline.set(Some(Instant::now() + BUDGET));
        let calls = self.calls.clone();
        let name = self.name.clone();
        let stops = self.stops.clone();
        let rejections = self.rejections.clone();
        let result = self.context.with(|ctx| {
            let result = (|| {
                let calls = calls.restore(&ctx)?;
                let function: Function = calls.get(function)?;
                let returned: R = args.call(&function)?;
                drain_jobs(&ctx)?;
                Ok(returned)
            })();
            let unhandled = take_rejection(&rejections);
            let returned = result
                .catch(&ctx)
                .map_err(|error| problem(&ctx, &name, error, &stops))?;
            match unhandled {
                Some(problem) => Err(problem),
                None => Ok(returned),
            }
        });
        self.deadline.set(None);
        result.map_err(|problem| self.stop(problem))
    }

    /// Stops the view for `problem`, which it gives from then on.
    fn stop(&mut self, problem: Problem) -> Problem {
        log::warn!("the view of {} stopped: {problem}", self.name);
        self.shared.timers.borrow_mut().clear();
        self.stopped = Some(problem.clone());
        problem
    }

    /// How much memory the view's runtime holds, in bytes.
    pub fn memory(&self) -> u64 {
        u64::try_from(self.runtime.memory_usage().memory_used_size).unwrap_or(0)
    }
}

/// The arguments of a call, given once.
trait IntoArgsOnce<'js> {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R>;
}

impl<'js> IntoArgsOnce<'js> for () {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(())
    }
}

impl<'js> IntoArgsOnce<'js> for (u32,) {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(self)
    }
}

impl<'js> IntoArgsOnce<'js> for (u32, bool) {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(self)
    }
}

impl<'js> IntoArgsOnce<'js> for (String, String) {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(self)
    }
}

impl<'js> IntoArgsOnce<'js> for (u32, u32) {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(self)
    }
}

impl<'js> IntoArgsOnce<'js> for (u32, String) {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(self)
    }
}

impl<'js> IntoArgsOnce<'js> for (u32, bool, String) {
    fn call<R: rquickjs::FromJs<'js>>(self, function: &Function<'js>) -> rquickjs::Result<R> {
        function.call(self)
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // What the tracker kept of the runtime goes before the runtime.
        self.rejections.borrow_mut().clear();
    }
}

/// The first promise left rejected with nothing to catch it, as the
/// problem it is; and nothing more is kept of the others.
fn take_rejection(rejections: &Rejections) -> Option<Problem> {
    let mut rejections = rejections.borrow_mut();
    let first = rejections.first().map(|(_, problem)| problem.clone());
    rejections.clear();
    first
}

/// What a promise was rejected with, as a problem of the script `name`.
fn rejected(reason: &Value<'_>, name: &str) -> Problem {
    if let Some(exception) = reason.as_exception() {
        let kind: Option<String> = exception.get("name").ok();
        let message = exception.message().unwrap_or_default();
        let message = match kind {
            Some(kind) if !kind.is_empty() && kind != "Error" => format!("{kind}: {message}"),
            _ => message,
        };
        let line = exception.stack().and_then(|stack| line_in(&stack, name));
        return Problem { message, line };
    }
    let said = reason
        .ctx()
        .json_stringify(reason.clone())
        .ok()
        .flatten()
        .and_then(|text| text.to_string().ok())
        .unwrap_or_else(|| "something that is not an error".into());
    Problem::new(format!("a promise was rejected with {said}"))
}

/// Lends the module what the browser gives a view, as `globalThis.__navi`,
/// which the module takes away as it is read.
fn lend<'js>(ctx: &Ctx<'js>, shared: &Rc<Shared>) -> rquickjs::Result<()> {
    let navi = Object::new(ctx.clone())?;

    let shared_ = shared.clone();
    navi.set(
        "notify",
        Function::new(ctx.clone(), move || shared_.wants_render.set(true))?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "tabs",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
            shared_.read_window.set(true);
            let tabs = shared_.host.borrow().tabs();
            serde_json::to_string(&tabs).map_err(|error| thrown(&ctx, &error.to_string()))
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "spaces",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>| {
            shared_.read_window.set(true);
            let spaces = shared_.host.borrow().spaces();
            serde_json::to_string(&spaces).map_err(|error| thrown(&ctx, &error.to_string()))
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "run",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, command: String| {
            let ran = shared_.host.borrow_mut().run(&command);
            ran.map_err(|why| Exception::throw_type(&ctx, &format!("cx.run: {why}")))
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "open",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, address: String| {
            let opened = shared_.host.borrow_mut().open(&address);
            opened.map_err(|why| Exception::throw_type(&ctx, &format!("cx.open: {why}")))
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "listen",
        Function::new(ctx.clone(), move || shared_.listens.set(true))?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "layoutOptions",
        Function::new(ctx.clone(), move || {
            // They change with the window: the view is drawn again then.
            shared_.read_window.set(true);
            shared_.host.borrow().layout_options()
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "openOverlay",
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, view: String| {
            let opened = shared_.host.borrow_mut().open_overlay(&view);
            opened.map_err(|why| Exception::throw_type(&ctx, &format!("cx.openOverlay: {why}")))
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "closeOverlay",
        Function::new(ctx.clone(), move || {
            shared_.host.borrow_mut().close_overlay()
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "storeGet",
        Function::new(ctx.clone(), move |key: String| {
            let stored = shared_.host.borrow().read_store();
            store::get(stored.as_deref(), &key)
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "storeSet",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>, key: String, value: Opt<String>| {
                let stored = shared_.host.borrow().read_store();
                let kept = store::set(stored.as_deref(), &key, value.0.as_deref())
                    .map_err(|why| Exception::throw_range(&ctx, &format!("cx.store.set: {why}")))?;
                shared_.host.borrow_mut().write_store(kept);
                Ok::<_, rquickjs::Error>(())
            },
        )?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "log",
        Function::new(ctx.clone(), move |message: String| {
            shared_.host.borrow().log(&message)
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "knowsIcon",
        Function::new(ctx.clone(), move |name: String| {
            shared_.host.borrow().knows_icon(&name)
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "listWindow",
        Function::new(ctx.clone(), move |key: String| {
            shared_
                .lists
                .borrow()
                .get(&key)
                .map(|(first, shown)| vec![*first, *shown])
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "toast",
        Function::new(ctx.clone(), move |text: String, action: Option<String>| {
            let now = Instant::now();
            let soon = shared_
                .toasted
                .get()
                .is_some_and(|last| now.duration_since(last) < TOAST_GAP);
            if soon {
                shared_.host.borrow().log(&format!(
                    "a notice came too soon after the last, and was not shown: {text}"
                ));
                return false;
            }
            shared_.toasted.set(Some(now));
            shared_.host.borrow_mut().toast(&text, action.as_deref());
            true
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "fetch",
        Function::new(
            ctx.clone(),
            move |ctx: Ctx<'js>,
                  id: u32,
                  method: String,
                  url: String,
                  headers: String,
                  body: Option<String>| {
                let fail = |why: String| Exception::throw_type(&ctx, &format!("cx.fetch: {why}"));
                let headers: Vec<(String, String)> =
                    serde_json::from_str(&headers).map_err(|error| fail(error.to_string()))?;
                let request = Request::checked(method, url, headers, body).map_err(fail)?;
                let sent = shared_.host.borrow_mut().fetch(id, request);
                sent.map_err(fail)
            },
        )?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "options",
        Function::new(ctx.clone(), move || shared_.host.borrow().options())?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "timer",
        Function::new(ctx.clone(), move |id: u32, milliseconds: u32| {
            let every = Duration::from_millis(milliseconds.into());
            let next = Instant::now() + every;
            shared_
                .timers
                .borrow_mut()
                .insert(id, Timer { every, next });
        })?,
    )?;
    let shared_ = shared.clone();
    navi.set(
        "stopTimer",
        Function::new(ctx.clone(), move |id: u32| {
            shared_.timers.borrow_mut().remove(&id);
        })?,
    )?;
    ctx.globals().set("__navi", navi)
}

/// Runs what the script left to be done: the reactions of its promises.
/// One that throws is thrown again here.
fn drain_jobs(ctx: &Ctx<'_>) -> rquickjs::Result<()> {
    ctx.drain_jobs().map_err(|job| match job.into_value(ctx) {
        Ok(value) => ctx.throw(value),
        Err(error) => error,
    })
}

/// Throws a plain error with these words.
fn thrown(ctx: &Ctx<'_>, message: &str) -> rquickjs::Error {
    Exception::throw_message(ctx, message)
}

/// A script that cannot be read because it imports what is not there:
/// its words say so.
fn imports_only_navi(problem: Problem) -> Problem {
    if problem.message.contains("could not load module") {
        Problem {
            message: format!(
                "{}: a view's script imports from \"navi\" only",
                problem.message
            ),
            ..problem
        }
    } else {
        problem
    }
}

/// What a script that threw, or was stopped, did wrong, with the line of
/// the script `name` it was at.
fn problem<'js>(ctx: &Ctx<'js>, name: &str, error: CaughtError<'js>, stops: &Stops) -> Problem {
    // Refused memory, a script throws what could still be made, if
    // anything: the refusal is what it did wrong.
    if stops.refused.get() {
        return Problem::new(format!(
            "it took more than {} MiB of memory, and was stopped",
            MEMORY / 1024 / 1024
        ));
    }
    if stops.overran.get() {
        return Problem::new(format!(
            "it ran for longer than {} ms, and was stopped",
            BUDGET.as_millis()
        ));
    }
    match error {
        CaughtError::Exception(exception) => {
            let kind: Option<String> = exception.get("name").ok();
            let message = exception.message().unwrap_or_default();
            let message = match kind {
                Some(kind) if !kind.is_empty() && kind != "Error" => format!("{kind}: {message}"),
                _ => message,
            };
            let line = exception.stack().and_then(|stack| line_in(&stack, name));
            Problem { message, line }
        }
        CaughtError::Value(value) => {
            let said = ctx
                .json_stringify(value)
                .ok()
                .flatten()
                .and_then(|text| text.to_string().ok())
                .unwrap_or_else(|| "something that is not an error".into());
            Problem::new(format!("the script threw {said}"))
        }
        CaughtError::Error(error) => Problem::new(error.to_string()),
    }
}

/// The line of the script `name` that a stack of QuickJS's names first:
/// it reads `at render (clock.js:12:5)`.
fn line_in(stack: &str, name: &str) -> Option<u32> {
    let mark = format!("{name}:");
    stack.lines().find_map(|frame| {
        let after = &frame[frame.find(&mark)? + mark.len()..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    })
}

#[cfg(test)]
mod tests {
    use super::line_in;

    #[test]
    fn the_line_of_a_problem_is_the_first_of_the_script_in_its_stack() {
        let stack =
            "    at fail (navi:40:9)\n    at item (navi:120:3)\n    at render (clock.js:12:20)\n";
        assert_eq!(line_in(stack, "clock.js"), Some(12));
        assert_eq!(line_in("    at clock.js:3:7\n", "clock.js"), Some(3));
        assert_eq!(line_in("    at fail (navi:40:9)\n", "clock.js"), None);
    }
}
