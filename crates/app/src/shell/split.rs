//! The tabs of a split in the page area: how a split is made and left,
//! where its panes are, the dividers between them, and how the panes open
//! and close.
//!
//! A split of two to four tabs stands in a row, in a column, or, of four,
//! in a grid of two rows of two (see [`browser_core::Arrangement`]). A
//! divider in each gutter resizes the panes on its sides; in a grid one
//! divider shares the width between the columns and one the height between
//! the rows.
//!
//! The pages of a split are the engine's, which can neither fade them nor
//! move them smoothly. While a split opens or closes, its panes move as
//! frames filled with the page's colour, and each page is put in its pane
//! once the pane is in its place, as the page of a peek is put in its card.
//! A grid comes and goes at once.

use super::{GUTTER, Intent, IntentHandler, Listing, Shell};
use browser_core::{Arrangement, BuiltIn, Edge, GridShares, JoinRefusal, Placement, TabId};
use fndn::{
    ActiveTheme as _,
    motion::{self, Timing, faded},
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, DragMoveEvent, ElementId, EmptyView,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Point,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};
use std::cell::Cell;

/// The narrowest a divider lets a pane be, and the narrowest a web panel
/// and the chat beside it make the page area.
pub(super) const LEAST_WIDTH: f32 = 240.;
/// The shortest a divider lets a pane be.
const LEAST_HEIGHT: f32 = 160.;

/// What the shell keeps of the tabs in the page area from one frame to the
/// next.
#[derive(Default)]
pub(super) struct SplitView {
    /// The tabs in the page area when the window was last drawn, in their
    /// order, and the share of their line each took.
    last: Vec<(TabId, f32)>,
    /// The split opening or closing, while it does.
    moving: Option<Moving>,
    /// The panes are in their places: their pages are in them.
    settled: bool,
    /// A divider is being dragged.
    dragging: bool,
    /// The tab carried over the page area, and the pane and the edge of it
    /// the pointer is at: see [`super::split_drop`].
    pub(super) dropping: Option<Dropping>,
    /// Where the frame of a tab carried over the page area was last drawn,
    /// as fractions of the area, until it has faded away.
    pub(super) drop_place: Cell<Option<[f32; 4]>>,
}

/// A split that opens from one of its tabs, or closes to one of them.
#[derive(Clone)]
struct Moving {
    /// The tabs of the split, in their order, and their shares.
    panes: Vec<(TabId, f32)>,
    /// The tab shown alone before it opened, or after it closed.
    alone: TabId,
}

/// How the tabs in the page area stand.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Shape {
    pub arrangement: Arrangement,
    /// The shares of a grid's first column and row.
    pub grid: GridShares,
}

/// Where the panes of the page area are in a frame.
pub(super) struct Layout {
    /// In their order.
    pub panes: Vec<Pane>,
    /// How far the split is open, from 0 to 1: the gutters between the
    /// panes are that much of their width.
    pub open: f32,
    /// The panes are in their places. Until they are, no page is in them.
    pub settled: bool,
    pub shape: Shape,
}

/// A pane of the page area.
pub(super) struct Pane {
    pub tab: TabId,
    /// The share of its line it takes, against the others'.
    pub grow: f32,
    /// Its place among the visible pages of the engine, in the panes'
    /// order. A pane that closes has none: its tab is no longer in view.
    pub place: Option<usize>,
}

impl SplitView {
    /// Where the panes are this frame, `shown` being the tabs in the page
    /// area in their order with the share each takes, standing as `shape`
    /// says. A line that opens from the tab that was alone, or closes to
    /// one of its tabs, moves to its new shape; any other change is there
    /// at once.
    pub fn lay_out(
        &mut self,
        shown: Vec<(TabId, f32)>,
        shape: Shape,
        window: &mut Window,
        cx: &mut App,
    ) -> Layout {
        let ids = |panes: &[(TabId, f32)]| panes.iter().map(|(tab, _)| *tab).collect::<Vec<_>>();
        let (now, last) = (ids(&shown), ids(&self.last));
        if now != last {
            self.moving = match (last.as_slice(), now.as_slice()) {
                _ if shape.arrangement == Arrangement::Grid => None,
                ([alone], [_, _, ..]) if now.contains(alone) => Some(Moving {
                    panes: shown.clone(),
                    alone: *alone,
                }),
                ([_, _, ..], [alone]) if last.contains(alone) => Some(Moving {
                    panes: self.last.clone(),
                    alone: *alone,
                }),
                _ => None,
            };
        }
        let target = if now.len() > 1 { 1. } else { 0. };
        let open = motion::follow(
            "split-open",
            target,
            Timing::MOVE.unless(self.moving.is_none()),
            window,
            cx,
        );
        // Once there, it is at rest: it is exactly where it was going.
        if open == target {
            self.moving = None;
        }
        let place = |tab: TabId| now.iter().position(|shown| *shown == tab);
        let panes = match &self.moving {
            Some(moving) => moving
                .panes
                .iter()
                .map(|(tab, share)| Pane {
                    tab: *tab,
                    grow: if *tab == moving.alone {
                        1. + (share - 1.) * open
                    } else {
                        share * open
                    },
                    place: place(*tab),
                })
                .collect(),
            None => shown
                .iter()
                .enumerate()
                .map(|(at, (tab, share))| Pane {
                    tab: *tab,
                    grow: *share,
                    place: Some(at),
                })
                .collect(),
        };
        self.settled = self.moving.is_none();
        if !cx.has_active_drag() {
            self.dragging = false;
            self.dropping = None;
        }
        self.last = shown;
        Layout {
            panes,
            open,
            settled: self.settled,
            shape,
        }
    }

    pub fn is_settled(&self) -> bool {
        self.settled
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }
}

impl Layout {
    /// The places of the engine's visible pages that have no pane in them
    /// in their place this frame, of the `count` there are: those of the
    /// panes on their way, and those not drawn.
    pub fn places_unseen(&self, count: usize, drawn: impl Fn(&Pane) -> bool) -> Vec<usize> {
        (0..count)
            .filter(|place| {
                !self.settled
                    || !self
                        .panes
                        .iter()
                        .any(|pane| pane.place == Some(*place) && drawn(pane))
            })
            .collect()
    }
}

/// What is needed to draw the panes in their places.
pub(super) struct Panes {
    /// Each pane, as drawn, with its tab and whether the keys are in it.
    pub panes: Vec<(TabId, AnyElement, bool)>,
    pub layout: Layout,
    /// A press in a pane that is not the focused one goes to the shell, and
    /// focuses it: the page under a peek gives the mouse to the shell.
    pub catch_presses: bool,
    /// A divider is being dragged.
    pub dragging: bool,
    pub shell: WeakEntity<Shell>,
    pub on_intent: IntentHandler,
}

/// What the shell is asked about a split, by its dividers and by a tab let
/// go over the page area.
#[derive(Clone, Debug, PartialEq)]
pub enum SplitAsk {
    /// Give the grid this tab is in these shares of its first column and
    /// first row.
    ResizeGrid(TabId, f32, f32),
    /// Put a tab carried over the page area in the split there: see
    /// [`browser_core::Session::drop_into_split`].
    Join(Dropping),
}

/// A tab carried over the page area, and where the pointer is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dropping {
    pub tab: TabId,
    /// The tab of the pane under the pointer.
    pub onto: TabId,
    /// The edge of that pane the pointer is nearest.
    pub edge: Edge,
}

/// A divider, as GPUI's drag carries it: the tab of the split it resizes,
/// and which divider it is.
struct DraggedDivider {
    tab: TabId,
    of: Divider,
}

/// Which divider of a split.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Divider {
    /// The one after the pane at this place along a line.
    Line(usize),
    /// The one between a grid's columns.
    Columns,
    /// The one between a grid's rows.
    Rows,
}

impl Divider {
    /// Whether it stands between panes side by side: a line from top to
    /// bottom, the pointer resizing across it.
    fn upright(self, arrangement: Arrangement) -> bool {
        match self {
            Divider::Line(_) => arrangement != Arrangement::Column,
            Divider::Columns => true,
            Divider::Rows => false,
        }
    }

    /// Its key among the dividers of the split.
    fn key(self) -> u64 {
        match self {
            Divider::Line(left) => left as u64,
            Divider::Columns => 100,
            Divider::Rows => 101,
        }
    }
}

impl Panes {
    /// The panes, with a gutter between each two and the divider in it. A
    /// pane alone is drawn as it is.
    pub fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        if self.panes.len() == 1 && self.layout.open <= 0. {
            return self
                .panes
                .into_iter()
                .next()
                .map(|(_, pane, _)| pane)
                .unwrap_or_else(|| div().into_any_element());
        }
        match self.layout.shape.arrangement {
            Arrangement::Grid if self.panes.len() == 4 => self.grid(window, cx),
            _ => self.line(window, cx),
        }
    }

    /// The panes in a row or a column.
    fn line(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Panes {
            panes,
            layout,
            catch_presses,
            dragging,
            shell,
            on_intent,
        } = self;
        let column = layout.shape.arrangement == Arrangement::Column;
        let count = panes.len();
        let grows: Vec<f32> = layout.panes.iter().map(|pane| pane.grow).collect();
        let split_tab = panes.first().map(|(tab, _, _)| *tab);
        let mut line = div()
            .id("split-line")
            .flex()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .h_full()
            .when(column, |line| line.flex_col())
            .on_drag_move::<DraggedDivider>({
                let on_intent = on_intent.clone();
                let shell = shell.clone();
                let grows = grows.clone();
                move |event: &DragMoveEvent<DraggedDivider>, window, cx| {
                    let dragged = event.drag(cx);
                    let (tab, Divider::Line(left)) = (dragged.tab, dragged.of) else {
                        return;
                    };
                    let _ = shell.update(cx, |shell, _| shell.split_view.dragging = true);
                    let (pointer, origin, size, least) = along(event, column);
                    let shares = dragged_to(&grows, left, pointer - origin, size, least);
                    on_intent(Intent::ResizeSplit(tab, shares), window, cx);
                }
            });
        for (at, ((tab, pane, focused), grow)) in panes.into_iter().zip(&grows).enumerate() {
            if at > 0 {
                line = line.child(divider(
                    split_tab,
                    Divider::Line(at - 1),
                    count,
                    layout.shape.arrangement,
                    layout.open,
                    dragging,
                    layout.settled,
                    on_intent.clone(),
                    window,
                    cx,
                ));
            }
            let mut pane_box = pane_box(
                tab,
                pane,
                focused,
                count,
                layout.open,
                catch_presses,
                &on_intent,
                window,
                cx,
            )
            .flex_basis(px(0.))
            .map(|pane| {
                if column {
                    pane.w_full().min_h_0()
                } else {
                    pane.h_full().min_w_0()
                }
            });
            pane_box.style().flex_grow = Some(grow.max(0.));
            pane_box.style().flex_shrink = Some(1.);
            line = line.child(pane_box);
        }
        line.into_any_element()
    }

    /// Four panes in two rows of two.
    fn grid(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Panes {
            panes,
            layout,
            catch_presses,
            dragging,
            shell,
            on_intent,
        } = self;
        let GridShares { column, row } = layout.shape.grid;
        let tab = panes.first().map(|(tab, _, _)| *tab);
        let arrangement = layout.shape.arrangement;
        let count = panes.len();
        let mut boxes: Vec<Div> = panes
            .into_iter()
            .map(|(tab, pane, focused)| {
                pane_box(
                    tab,
                    pane,
                    focused,
                    count,
                    layout.open,
                    catch_presses,
                    &on_intent,
                    window,
                    cx,
                )
                .h_full()
                .min_w_0()
                .flex_basis(px(0.))
            })
            .collect();
        let divider = |of: Divider, window: &mut Window, cx: &mut App| {
            divider(
                tab,
                of,
                count,
                arrangement,
                layout.open,
                dragging,
                layout.settled,
                on_intent.clone(),
                window,
                cx,
            )
        };
        let mut rows = Vec::new();
        for (at, share) in [row, 1. - row].into_iter().enumerate() {
            let mut cells: Vec<Div> = boxes.drain(..2).collect();
            cells[0].style().flex_grow = Some(column);
            cells[1].style().flex_grow = Some(1. - column);
            let [left, right] = <[Div; 2]>::try_from(cells).unwrap_or_else(|_| unreachable!());
            // Each row's divider is told from the other's by its row.
            let mut line = div()
                .id(ElementId::NamedInteger("split-grid-row".into(), at as u64))
                .flex()
                .w_full()
                .min_h_0()
                .flex_basis(px(0.))
                .child(left)
                .child(divider(Divider::Columns, window, cx))
                .child(right);
            line.style().flex_grow = Some(share);
            if at == 1 {
                rows.push(divider(Divider::Rows, window, cx));
            }
            rows.push(line.into_any_element());
        }
        div()
            .id("split-grid")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .on_drag_move::<DraggedDivider>(
                move |event: &DragMoveEvent<DraggedDivider>, window, cx| {
                    let dragged = event.drag(cx);
                    let (tab, of) = (dragged.tab, dragged.of);
                    let upright = of == Divider::Columns;
                    if !upright && of != Divider::Rows {
                        return;
                    }
                    let _ = shell.update(cx, |shell, _| shell.split_view.dragging = true);
                    let (pointer, origin, size, least) = along(event, !upright);
                    let room = (size - GUTTER).max(1.);
                    let least = (least / room).min(0.5);
                    let share = ((pointer - origin - GUTTER / 2.) / room).clamp(least, 1. - least);
                    let (column, row) = if upright {
                        (share, row)
                    } else {
                        (column, share)
                    };
                    on_intent(
                        Intent::Split(SplitAsk::ResizeGrid(tab, column, row)),
                        window,
                        cx,
                    );
                },
            )
            .children(rows)
            .into_any_element()
    }
}

/// The pane of `tab`, ringed when the keys are in it, and pressed to put
/// them there.
#[allow(clippy::too_many_arguments)]
fn pane_box(
    tab: TabId,
    pane: AnyElement,
    focused: bool,
    count: usize,
    open: f32,
    catch_presses: bool,
    on_intent: &IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let colors = cx.theme().colors();
    // The pane the keys are in is ringed as a field with the keys is,
    // faintly: the ring follows the page's rounded edge.
    let ring = motion::follow(
        ElementId::NamedInteger("split-focus".into(), tab.as_u64()),
        if focused && count > 1 { 1. } else { 0. },
        Timing::FAST,
        window,
        cx,
    ) * open;
    div()
        .relative()
        .flex()
        .child(pane)
        .when(ring > 0., |pane| {
            pane.child(
                div()
                    .absolute()
                    .inset_0()
                    .rounded(px(tokens::RADIUS_CARD))
                    .border_1()
                    .border_color(faded(colors.accent, ring)),
            )
        })
        .when(!focused && catch_presses, |pane| {
            let on_intent = on_intent.clone();
            pane.child(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        on_intent(Intent::Activate(tab), window, cx)
                    }),
            )
        })
        .when(!focused, |pane| {
            // What the shell draws in a pane hears the press too.
            let on_intent = on_intent.clone();
            pane.capture_any_mouse_down(move |_, window, cx| {
                on_intent(Intent::Activate(tab), window, cx)
            })
        })
}

/// Where the pointer of a divider's drag is along the line it resizes, a
/// column's when `down`, a row's otherwise: the pointer, where the line
/// starts, how long it is, and the least a pane takes of it.
fn along(event: &DragMoveEvent<DraggedDivider>, down: bool) -> (f32, f32, f32, f32) {
    let (position, bounds) = (event.event.position, event.bounds);
    if down {
        (
            f32::from(position.y),
            f32::from(bounds.origin.y),
            f32::from(bounds.size.height),
            LEAST_HEIGHT,
        )
    } else {
        (
            f32::from(position.x),
            f32::from(bounds.origin.x),
            f32::from(bounds.size.width),
            LEAST_WIDTH,
        )
    }
}

/// The shares of the panes once the divider after the pane at `left` is at
/// `pointer`, that far along a line `size` long: the two panes beside it
/// share what they had between them, neither less than `least` long.
fn dragged_to(grows: &[f32], left: usize, pointer: f32, size: f32, least: f32) -> Vec<f32> {
    let count = grows.len();
    let total: f32 = grows.iter().sum::<f32>().max(f32::EPSILON);
    let mut shares: Vec<f32> = grows.iter().map(|grow| grow / total).collect();
    let gutters = GUTTER * (count.saturating_sub(1)) as f32;
    let room = (size - gutters).max(1.);
    let pointer = pointer - GUTTER * left as f32 - GUTTER / 2.;
    let before: f32 = shares[..left].iter().sum();
    let both = shares[left] + shares[left + 1];
    let least = (least / room).min(both / 2.);
    let share = (pointer / room - before).clamp(least, both - least);
    shares[left] = share;
    shares[left + 1] = both - share;
    shares
}

/// The gutter a divider stands in, and the divider: a hairline that darkens
/// under the pointer and takes the accent while it is dragged, as fndn's
/// splitter does. A double click shares the room evenly again.
#[allow(clippy::too_many_arguments)]
fn divider(
    tab: Option<TabId>,
    of: Divider,
    count: usize,
    arrangement: Arrangement,
    open: f32,
    dragging: bool,
    settled: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (hovered, on_hover) = motion::hover_after(
        ElementId::NamedInteger("split-divider".into(), of.key()),
        fndn::SplitterHandle::REST,
        window,
        cx,
    );
    let upright = of.upright(arrangement);
    let gutter = div()
        .id(ElementId::NamedInteger("split-gutter".into(), of.key()))
        .relative()
        .flex_none()
        .bg(crate::material::canvas(cx))
        // It stretches across its line: a row of a grid has no height of
        // its own to take a share of.
        .map(|gutter| {
            if upright {
                gutter.w(px(GUTTER * open))
            } else {
                gutter.h(px(GUTTER * open))
            }
        });
    let Some(tab) = tab.filter(|_| settled) else {
        return gutter.into_any_element();
    };
    let grip = if upright {
        fndn::SplitterHandle::upright(hovered, dragging)
    } else {
        fndn::SplitterHandle::across(hovered, dragging)
    };
    gutter
        .map(|gutter| {
            if upright {
                gutter.cursor_col_resize()
            } else {
                gutter.cursor_row_resize()
            }
        })
        .on_hover(on_hover)
        .child(grip)
        .on_drag(DraggedDivider { tab, of }, |_, _, _, cx| {
            cx.new(|_| EmptyView)
        })
        .on_click(move |event, window, cx| {
            if event.click_count() != 2 {
                return;
            }
            let even = match of {
                Divider::Line(_) => Intent::ResizeSplit(tab, vec![1.; count]),
                Divider::Columns => Intent::Split(SplitAsk::ResizeGrid(tab, 0.5, f32::NAN)),
                Divider::Rows => Intent::Split(SplitAsk::ResizeGrid(tab, f32::NAN, 0.5)),
            };
            on_intent(even, window, cx);
        })
        .into_any_element()
}

/// Making and leaving splits.
impl Shell {
    /// Shows the active tab beside a new tab, on its right, and opens the
    /// command bar in the new one: where the user says what goes there. A
    /// split with room takes the new tab at the end of its line.
    pub(super) fn split_with_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.session.active() else {
            return self.settle(window, cx);
        };
        let (active, pinned) = (active.id(), active.is_pinned());
        // A favorite is no space's tab: there is no split for it to be in,
        // and a new tab would only open alone.
        let refusal = if self.session.is_favorite(active) {
            Some(JoinRefusal::Favorite)
        } else if self
            .session
            .split_of(active)
            .is_some_and(|split| !split.has_room())
        {
            Some(JoinRefusal::Full)
        } else {
            None
        };
        if let Some(why) = refusal.and_then(refused) {
            self.tell(active, why, cx);
            return self.settle(window, cx);
        }
        let tab = self
            .session
            .open(BuiltIn::NewTab.url(), Placement::OpenedBy(active), false);
        // A split is of pinned tabs or of others.
        if pinned {
            self.session.pin(tab);
        }
        self.session.join_split(active, tab, self.line_end(active));
        self.session.activate(tab);
        self.split_blank = Some(tab);
        self.open_bar(Listing::Places, window, cx)
    }

    /// The new tab of a split the command bar is open in to say what goes
    /// there, as "Split view" leaves it: the bar then offers the open tabs
    /// that may go in its pane (see [`Shell::fill_split_blank`]).
    pub(super) fn filling(&self) -> Option<TabId> {
        self.split_blank.filter(|blank| {
            self.bar == Some(Listing::Places)
                && self.session.active_id() == Some(*blank)
                && self.session.split_of(*blank).is_some()
                && self
                    .session
                    .tab(*blank)
                    .is_some_and(|tab| tab.built_in() == Some(BuiltIn::NewTab))
        })
    }

    /// Puts `tab`, chosen in the command bar, in the pane of the new tab
    /// the bar was open in, which goes.
    pub(super) fn fill_split_blank(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(blank) = self.filling() else {
            return;
        };
        self.split_blank = None;
        if let Err(refusal) = self.session.fill_pane(blank, tab)
            && let Some(why) = refused(refusal)
        {
            self.tell(blank, why, cx);
        }
    }

    /// Shows `tab` with the active tab, at the end of its split's line or
    /// on its right, and moves the keys to it. On the active tab itself, a
    /// new tab is shown beside it.
    pub(super) fn split_with(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        match self.session.active_id() {
            Some(active) if active == tab => self.split_with_new_tab(window, cx),
            Some(active) => {
                if self.session.join_split(active, tab, self.line_end(active)) {
                    self.session.activate(tab);
                }
                self.settle(window, cx);
            }
            None => self.settle(window, cx),
        }
    }

    /// The edge a tab joins `tab`'s split at to go at the end of its line:
    /// the bottom of a column, the right of anything else.
    fn line_end(&self, tab: TabId) -> Edge {
        match self.session.split_of(tab).map(|split| split.arrangement()) {
            Some(Arrangement::Column) => Edge::Bottom,
            _ => Edge::Right,
        }
    }

    /// Does what was asked about a split.
    pub(super) fn on_split(&mut self, asked: SplitAsk, cx: &mut Context<Self>) {
        match asked {
            SplitAsk::ResizeGrid(tab, column, row) => {
                self.session.resize_grid(tab, column, row);
            }
            SplitAsk::Join(Dropping { tab, onto, edge }) => {
                self.split_view.dropping = None;
                match self.session.drop_into_split(onto, tab, edge) {
                    Ok(()) => self.session.activate(tab),
                    Err(refusal) => {
                        if let Some(why) = refused(refusal) {
                            self.tell(onto, why, cx);
                        }
                    }
                }
            }
        }
    }

    /// Puts `tab`, let go among the rows of a split in a list, in that
    /// split beside `beside`: before it, or `after` it. The list keeps a
    /// tab out of a split it cannot join, so a refusal is rare: it is told
    /// as one over the page area is.
    pub(super) fn split_beside(
        &mut self,
        tab: TabId,
        beside: TabId,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        if let Err(refusal) = self.session.join_split_beside(tab, beside, after)
            && let Some(why) = refused(refusal)
        {
            self.tell(beside, why, cx);
        }
    }

    /// The user pressed in the page of `tab`: when it is shown beside the
    /// active tab, the keys and what the commands act on go to it.
    pub(super) fn focus_side(&mut self, tab: TabId) {
        let beside =
            self.session.active_id() != Some(tab) && self.session.shown_tabs().contains(&tab);
        if beside {
            self.session.activate(tab);
        }
    }

    /// The tabs in the page area in their order, with the share of their
    /// line each takes, and how they stand.
    pub(super) fn shown_with_shares(&self) -> (Vec<(TabId, f32)>, Shape) {
        let shown = self.session.shown_tabs();
        match shown.first().and_then(|tab| self.session.split_of(*tab)) {
            Some(split) => (
                split.tabs().zip(split.shares()).collect(),
                Shape {
                    arrangement: split.arrangement(),
                    grid: split.grid().unwrap_or_default(),
                },
            ),
            None => (
                shown.into_iter().map(|tab| (tab, 1.)).collect(),
                Shape::default(),
            ),
        }
    }
}

/// Where a pane of a split stands in the page area, as fractions of it:
/// its left, top, width and height, the gutters left out.
pub(super) fn pane_place(split: &browser_core::Split, at: usize) -> Option<[f32; 4]> {
    let shares: Vec<f32> = split.shares().collect();
    if at >= shares.len() {
        return None;
    }
    let before: f32 = shares[..at].iter().sum();
    Some(match (split.arrangement(), split.grid()) {
        (Arrangement::Grid, Some(GridShares { column, row })) => {
            let (left, width) = if at.is_multiple_of(2) {
                (0., column)
            } else {
                (column, 1. - column)
            };
            let (top, height) = if at < 2 { (0., row) } else { (row, 1. - row) };
            [left, top, width, height]
        }
        (Arrangement::Column, _) => [0., before, 1., shares[at]],
        _ => [before, 0., shares[at], 1.],
    })
}

/// The places of the panes of the page area, as [`pane_place`] has them,
/// with their tabs: of `split`, or of `alone`, all the area, without one.
pub(super) fn pane_places(
    split: Option<&browser_core::Split>,
    alone: TabId,
) -> Vec<(TabId, [f32; 4])> {
    match split {
        Some(split) => split
            .tabs()
            .enumerate()
            .filter_map(|(at, tab)| Some((tab, pane_place(split, at)?)))
            .collect(),
        None => vec![(alone, [0., 0., 1., 1.])],
    }
}

/// The pane a point at `at` in the page area is over, the area being `size`
/// large and its panes at `places` (see [`pane_places`]), and the edge of
/// that pane the point is nearest. Over a gutter, the pane nearest.
pub(super) fn drop_target(
    places: &[(TabId, [f32; 4])],
    at: Point<Pixels>,
    size: gpui::Size<Pixels>,
) -> Option<(TabId, Edge)> {
    let (width, height) = (
        f32::from(size.width).max(1.),
        f32::from(size.height).max(1.),
    );
    let (x, y) = (f32::from(at.x) / width, f32::from(at.y) / height);
    // How far the point is from a place, as fractions of the area: none
    // inside it.
    let away = |[left, top, w, h]: [f32; 4]| {
        let dx = (left - x).max(x - left - w).max(0.);
        let dy = (top - y).max(y - top - h).max(0.);
        dx.hypot(dy)
    };
    let (tab, [left, top, w, h]) = places
        .iter()
        .min_by(|a, b| away(a.1).total_cmp(&away(b.1)))?;
    let within = Point::new(px((x - left) * width), px((y - top) * height));
    let pane = gpui::Size::new(px(w * width), px(h * height));
    Some((*tab, nearest_edge(within, pane)))
}

/// What the user is told when a tab does not join a split: nothing when
/// it would have changed nothing.
pub(super) fn refused(refusal: JoinRefusal) -> Option<&'static str> {
    match refusal {
        JoinRefusal::Nothing => None,
        JoinRefusal::Favorite => Some("A favorite can't be split"),
        JoinRefusal::OtherSpace => Some("That tab is in another space"),
        JoinRefusal::OtherKind => Some("Pinned and unpinned tabs can't share a split"),
        JoinRefusal::Full => Some("Split view is full"),
    }
}

/// The edge of an area `size` large nearest a point at `at` in it.
pub(super) fn nearest_edge(at: Point<Pixels>, size: gpui::Size<Pixels>) -> Edge {
    let (x, y) = (f32::from(at.x), f32::from(at.y));
    let (width, height) = (
        f32::from(size.width).max(1.),
        f32::from(size.height).max(1.),
    );
    let distances = [
        (x / width, Edge::Left),
        (1. - x / width, Edge::Right),
        (y / height, Edge::Top),
        (1. - y / height, Edge::Bottom),
    ];
    distances
        .into_iter()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(Edge::Right, |(_, edge)| edge)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, size};

    #[test]
    fn a_tab_carried_over_the_page_area_joins_at_the_edge_it_is_nearest() {
        let area = size(px(1000.), px(500.));
        assert_eq!(nearest_edge(point(px(100.), px(250.)), area), Edge::Left);
        assert_eq!(nearest_edge(point(px(900.), px(250.)), area), Edge::Right);
        assert_eq!(nearest_edge(point(px(500.), px(50.)), area), Edge::Top);
        assert_eq!(nearest_edge(point(px(500.), px(450.)), area), Edge::Bottom);
    }

    #[test]
    fn a_tab_carried_over_a_split_lands_by_the_edge_of_the_pane_it_is_over() {
        let (a, b, c) = (TabId::from_u64(1), TabId::from_u64(2), TabId::from_u64(3));
        // A row of three: a half, then two quarters.
        let places = [
            (a, [0., 0., 0.5, 1.]),
            (b, [0.5, 0., 0.25, 1.]),
            (c, [0.75, 0., 0.25, 1.]),
        ];
        let area = size(px(1000.), px(500.));
        let at = |x: f32, y: f32| drop_target(&places, point(px(x), px(y)), area);
        assert_eq!(at(100., 250.), Some((a, Edge::Left)));
        assert_eq!(at(400., 250.), Some((a, Edge::Right)));
        assert_eq!(at(560., 250.), Some((b, Edge::Left)));
        assert_eq!(at(700., 250.), Some((b, Edge::Right)));
        assert_eq!(at(880., 10.), Some((c, Edge::Top)));
        assert_eq!(at(880., 495.), Some((c, Edge::Bottom)));
        // Past the area, the pane nearest.
        assert_eq!(at(1010., 250.), Some((c, Edge::Right)));
        // A page alone is all the area.
        let alone = pane_places(None, a);
        assert_eq!(
            drop_target(&alone, point(px(500.), px(20.)), area),
            Some((a, Edge::Top))
        );
        assert_eq!(drop_target(&[], point(px(0.), px(0.)), area), None);
    }

    #[test]
    fn a_divider_dragged_shares_the_two_panes_beside_it_and_no_more() {
        // Three panes along 1016 pixels, two gutters of 8: 1000 to share.
        let shares = dragged_to(&[1., 1., 2.], 1, 512., 1016., 100.);
        assert!((shares[0] - 0.25).abs() < 1e-4, "{shares:?}");
        assert!((shares[1] - 0.25).abs() < 1e-4, "{shares:?}");
        assert!((shares[2] - 0.5).abs() < 1e-4, "{shares:?}");
        // Neither is made less than the least a pane takes.
        let shares = dragged_to(&[1., 1.], 0, 0., 1008., 240.);
        assert!((shares[0] - 0.24).abs() < 1e-4, "{shares:?}");
    }
}
