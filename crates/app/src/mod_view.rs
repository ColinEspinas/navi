//! The views mods add to the sidebar and to the new tab page, as a window
//! runs and draws them.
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
//! A view that stops (it threw, ran too long, took too much memory) shows
//! a row that says so, and its mod says why in the settings and in its
//! folder, until the mod is changed and the view starts again.
//!
//! Each part of a view is one of fndn's components; the items are the
//! sidebar's own rows.

use crate::{
    browser::{Browser, BrowserEvent},
    profile_mods::ModStores,
    sidebar::{self, Fold, GLYPH, ROW_GAP, ROW_INSET, ROW_RADIUS},
};
use browser_core::{
    Invocation, Session,
    mods::{ModView, ViewPlace, ViewSource},
};
use fndn::{
    ActiveTheme as _, Button, ButtonSize, ButtonVariant, Count, CountSize, CountVariant,
    EmptyState, EmptyStateSize, GlideList, Icon, IconName, Kbd, Progress, ProgressSize, Shape,
    Switch, SwitchSize, tabular_figures, tokens,
};
use gpui::{
    AnyElement, App, Context, ElementId, Entity, EventEmitter, FontWeight, IntoElement,
    ParentElement as _, Render, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    WeakEntity, Window, div, prelude::FluentBuilder as _, px,
};
use mod_views::{Detail, Event, Gap, Host, Justify, Node, Problem, TextSize, Tone, View, Weight};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Instant};

/// The views of mods in one place of one window: its sidebar, or its new
/// tab page.
pub struct ModViews {
    browser: Entity<Browser>,
    place: ViewPlace,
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
}

impl EventEmitter<ModViewsEvent> for ModViews {}

/// The tabs and the spaces of a window, as a view reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Seen {
    tabs: Vec<mod_views::Tab>,
    spaces: Vec<mod_views::Space>,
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
        cx.subscribe(&browser, |views, _, event, cx| match event {
            BrowserEvent::ModsChanged => views.follow(cx),
            BrowserEvent::ModStoreWritten { id, by } if *by != cx.entity_id() => {
                views.store_changed(id, cx)
            }
            _ => {}
        })
        .detach();
        let mut views = Self {
            browser,
            place,
            private,
            window: Rc::new(RefCell::new(seen)),
            views: Vec::new(),
            ticking: None,
            shows: false,
        };
        views.follow(cx);
        views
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
        let wanted = self.browser.read(cx).mods().mods().views(self.place);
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
        let host = WindowHost {
            id: one.id.clone(),
            window: self.window.clone(),
            stores: self.browser.read(cx).mod_stores(),
            asked: asked.clone(),
            private: self.private,
            kept: None,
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

    /// The user acted on a part of the view at `place`.
    fn act(&mut self, place: usize, event: Event, cx: &mut Context<Self>) {
        let Some(Ok(view)) = self.views.get_mut(place).map(|running| &mut running.view) else {
            return;
        };
        // A problem is the view's own, kept in it: it is reported as it is
        // drawn again.
        let _ = view.handle(event);
        view.refresh();
        self.draw_again(cx);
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                let mut draw = Draw {
                    this: this.clone(),
                    place,
                    key: format!("mod-view-{}-{}", self.place.field(), running.id).into(),
                    parts: 0,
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
struct Draw {
    this: WeakEntity<ModViews>,
    /// The place of the view among the window's.
    place: usize,
    /// What the ids of its parts are named from.
    key: SharedString,
    /// The parts given an id so far.
    parts: u64,
}

impl Draw {
    /// An id for the next part.
    fn id(&mut self) -> ElementId {
        self.parts += 1;
        ElementId::NamedInteger(self.key.clone(), self.parts)
    }

    /// What a part does when the user acts on it: the view's handler runs.
    fn acting(&self, event: Event) -> impl Fn(&mut App) + 'static {
        let (this, place) = (self.this.clone(), self.place);
        move |cx: &mut App| {
            // The views may have gone with their window.
            let _ = this.update(cx, |views, cx| views.act(place, event, cx));
        }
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
            if matches!(child, Node::Item { .. }) {
                let row_key = self.id();
                let row = self.item(child, cx);
                let rows = match list.take() {
                    Some(rows) => rows,
                    None => GlideList::new(self.id(), px(sidebar::ROW_HEIGHT))
                        .gap(px(ROW_GAP))
                        .radius(px(ROW_RADIUS)),
                };
                list = Some(match child {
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
                Node::Divider | Node::Stack { .. } | Node::Empty { .. } => part,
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
            Node::Item { .. } => self.item(node, cx),
            Node::Button {
                label,
                icon,
                variant,
                size,
                on_click,
            } => {
                let mut button = Button::new(self.id())
                    .variant(match variant {
                        mod_views::ButtonVariant::Outline => ButtonVariant::Outline,
                        mod_views::ButtonVariant::Ghost => ButtonVariant::Ghost,
                        mod_views::ButtonVariant::Secondary => ButtonVariant::Secondary,
                    })
                    .size(match size {
                        mod_views::ButtonSize::Xs => ButtonSize::Xs,
                        mod_views::ButtonSize::Sm => ButtonSize::Sm,
                    })
                    .shape(Shape::Rounded);
                if let Some(label) = label {
                    button = button.label(label.clone());
                }
                if let Some(icon) = icon.as_deref().and_then(IconName::named) {
                    button = button.icon(icon);
                }
                match on_click {
                    Some(handler) => {
                        let act = self.acting(Event::Click(*handler));
                        button.on_click(move |_, _, cx| act(cx))
                    }
                    None => button.disabled(true),
                }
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
                                views.act(place, Event::Switch(handler, on), cx)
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
        }
    }

    /// An item: a row of the sidebar, as a tab's, with what follows its
    /// label at its end.
    fn item(&mut self, node: &Node, cx: &App) -> AnyElement {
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
        let row = sidebar::row(
            self.id(),
            div().children(glyph),
            label.clone().into(),
            Fold::OPEN,
        )
        .font_weight(FontWeight::MEDIUM)
        .text_color(if *active { colors.ink } else { colors.ink_2 })
        .when(*active, |row| row.bg(colors.hover_2))
        .children(detail);
        match on_click {
            Some(handler) => {
                let act = self.acting(Event::Click(*handler));
                row.active(|row| row.bg(colors.hover_2))
                    .on_click(move |_, _, cx| act(cx))
                    .into_any_element()
            }
            None => row.cursor_default().into_any_element(),
        }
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
    window: Rc<RefCell<Seen>>,
    stores: Rc<RefCell<ModStores>>,
    asked: Rc<RefCell<Asked>>,
    /// The window is private: what the view keeps stays in it, here.
    private: bool,
    kept: Option<String>,
}

impl Host for WindowHost {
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
}
