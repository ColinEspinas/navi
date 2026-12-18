//! The tabs of a split, side by side in the page area: how a split is made
//! and left, where its panes are, the divider between them, and how the
//! panes open and close.
//!
//! The pages of a split are the engine's, which can neither fade them nor
//! move them smoothly. While a split opens or closes, its panes move as
//! frames filled with the page's colour, and each page is put in its pane
//! once the pane is in its place, as the page of a peek is put in its card.

use super::{GUTTER, Intent, IntentHandler, Listing, Shell};
use browser_core::{BuiltIn, Placement, TabId};
use fndn::{
    ActiveTheme as _,
    motion::{self, Timing, faded, mix},
    tokens,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, DragMoveEvent, ElementId, EmptyView,
    InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    StatefulInteractiveElement as _, Styled as _, WeakEntity, Window, div,
    prelude::FluentBuilder as _, px,
};

/// The narrowest the divider lets a pane be.
const LEAST_WIDTH: f32 = 240.;

/// What the  keeps of the tabs in the page area from one frame to the
/// next.
#[derive(Default)]
pub(super) struct SplitView {
    /// The tabs in the page area when the window was last drawn, from the
    /// left, and the share of its width each took.
    last: Vec<(TabId, f32)>,
    /// The split opening or closing, while it does.
    moving: Option<Moving>,
    /// The panes are in their places: their pages are in them.
    settled: bool,
    /// The divider is being dragged.
    dragging: bool,
}

/// A split that opens from one of its tabs, or closes to one of them.
#[derive(Clone)]
struct Moving {
    /// The tabs of the split, from the left, and their shares.
    panes: Vec<(TabId, f32)>,
    /// The tab shown alone before it opened, or after it closed.
    alone: TabId,
}

/// Where the panes of the page area are in a frame.
pub(super) struct Layout {
    /// From the left.
    pub panes: Vec<Pane>,
    /// How far the split is open, from 0 to 1: the gutters between the
    /// panes are that much of their width.
    pub open: f32,
    /// The panes are in their places. Until they are, no page is in them.
    pub settled: bool,
}

/// A pane of the page area.
pub(super) struct Pane {
    pub tab: TabId,
    /// The share of the page area's width it takes, against the others'.
    pub grow: f32,
    /// Its place among the visible pages of the engine, counted from the
    /// left. A pane that closes has none: its tab is no longer in view.
    pub place: Option<usize>,
}

impl SplitView {
    /// Where the panes are this frame, `shown` being the tabs in the page
    /// area from the left with the share each takes. A split that opens
    /// from the tab that was alone, or closes to one of its tabs, moves to
    /// its new shape; any other change is there at once.
    pub fn lay_out(
        &mut self,
        shown: Vec<(TabId, f32)>,
        window: &mut Window,
        cx: &mut App,
    ) -> Layout {
        let ids = |panes: &[(TabId, f32)]| panes.iter().map(|(tab, _)| *tab).collect::<Vec<_>>();
        let (now, last) = (ids(&shown), ids(&self.last));
        if now != last {
            self.moving = match (last.as_slice(), now.as_slice()) {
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
        }
        self.last = shown;
        Layout {
            panes,
            open,
            settled: self.settled,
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

/// What is needed to draw the panes side by side.
pub(super) struct Row {
    /// Each pane, as drawn, with its tab and whether the keys are in it.
    pub panes: Vec<(TabId, AnyElement, bool)>,
    pub layout: Layout,
    /// A press in a pane that is not the focused one goes to the shell, and
    /// focuses it: the page under a peek gives the mouse to the shell.
    pub catch_presses: bool,
    /// The divider is being dragged.
    pub dragging: bool,
    pub shell: WeakEntity<Shell>,
    pub on_intent: IntentHandler,
}

/// The divider between two panes, as GPUI's drag carries it: the tab of the
/// split it resizes, and the pane on its left.
struct DraggedDivider {
    tab: TabId,
    left: usize,
}

impl Row {
    /// The panes, with a gutter between each two and the divider in it. A
    /// pane alone is drawn as it is.
    pub fn render(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let Row {
            panes,
            layout,
            catch_presses,
            dragging,
            shell,
            on_intent,
        } = self;
        if panes.len() == 1 && layout.open <= 0. {
            return panes
                .into_iter()
                .next()
                .map(|(_, pane, _)| pane)
                .unwrap_or_else(|| div().into_any_element());
        }
        let colors = cx.theme().colors();
        let count = panes.len();
        let grows: Vec<f32> = layout.panes.iter().map(|pane| pane.grow).collect();
        let split_tab = panes.first().map(|(tab, _, _)| *tab);
        let mut row = div()
            .id("split-row")
            .flex()
            .flex_1()
            .min_w_0()
            .h_full()
            .on_drag_move::<DraggedDivider>({
                let on_intent = on_intent.clone();
                let shell = shell.clone();
                let grows = grows.clone();
                move |event: &DragMoveEvent<DraggedDivider>, window, cx| {
                    let dragged = event.drag(cx);
                    let (tab, left) = (dragged.tab, dragged.left);
                    let _ = shell.update(cx, |shell, _| shell.split_view.dragging = true);
                    let shares = dragged_to(&grows, left, event, count);
                    on_intent(Intent::ResizeSplit(tab, shares), window, cx);
                }
            });
        for (at, ((tab, pane, focused), grow)) in panes.into_iter().zip(&grows).enumerate() {
            if at > 0 {
                row = row.child(divider(
                    split_tab,
                    at - 1,
                    count,
                    layout.open,
                    dragging,
                    layout.settled,
                    on_intent.clone(),
                    window,
                    cx,
                ));
            }
            // The pane the keys are in is ringed as a field with the keys
            // is, faintly: the ring follows the page's rounded edge.
            let ring = motion::follow(
                ElementId::NamedInteger("split-focus".into(), tab.as_u64()),
                if focused && count > 1 { 1. } else { 0. },
                Timing::FAST,
                window,
                cx,
            ) * layout.open;
            let mut pane_box = div()
                .relative()
                .flex()
                .h_full()
                .min_w_0()
                .flex_basis(px(0.))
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
                });
            pane_box.style().flex_grow = Some(grow.max(0.));
            pane_box.style().flex_shrink = Some(1.);
            row = row.child(pane_box);
        }
        row.into_any_element()
    }
}

/// The shares of the panes once the divider on the right of the pane at
/// `left` is where the pointer is: the two panes beside it share what they
/// had between them, neither narrower than a pane is let be.
fn dragged_to(
    grows: &[f32],
    left: usize,
    event: &DragMoveEvent<DraggedDivider>,
    count: usize,
) -> Vec<f32> {
    let total: f32 = grows.iter().sum::<f32>().max(f32::EPSILON);
    let mut shares: Vec<f32> = grows.iter().map(|grow| grow / total).collect();
    let gutters = GUTTER * (count.saturating_sub(1)) as f32;
    let room = (f32::from(event.bounds.size.width) - gutters).max(1.);
    let pointer = f32::from(event.event.position.x - event.bounds.origin.x)
        - GUTTER * left as f32
        - GUTTER / 2.;
    let before: f32 = shares[..left].iter().sum();
    let both = shares[left] + shares[left + 1];
    let least = (LEAST_WIDTH / room).min(both / 2.);
    let share = (pointer / room - before).clamp(least, both - least);
    shares[left] = share;
    shares[left + 1] = both - share;
    shares
}

/// The gutter between the pane at `left` and the next one, and the divider
/// in it: a hairline that darkens under the pointer and takes the accent
/// while it is dragged, as fndn's splitter does. A double click shares the
/// page area evenly again.
#[allow(clippy::too_many_arguments)]
fn divider(
    tab: Option<TabId>,
    left: usize,
    count: usize,
    open: f32,
    dragging: bool,
    settled: bool,
    on_intent: IntentHandler,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let colors = cx.theme().colors();
    let (hovered, on_hover) = motion::hover(
        ElementId::NamedInteger("split-divider".into(), left as u64),
        window,
        cx,
    );
    let rule = if dragging {
        colors.accent
    } else {
        mix(colors.line, colors.ink_3, hovered)
    };
    let gutter = div()
        .id(ElementId::NamedInteger("split-gutter".into(), left as u64))
        .relative()
        .flex_none()
        .h_full()
        .w(px(GUTTER * open))
        .bg(crate::material::canvas(cx));
    let Some(tab) = tab.filter(|_| settled) else {
        return gutter.into_any_element();
    };
    gutter
        .cursor_col_resize()
        .on_hover(on_hover)
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px((GUTTER - 1.) / 2.))
                .w(px(1.))
                .bg(rule),
        )
        .on_drag(DraggedDivider { tab, left }, |_, _, _, cx| {
            cx.new(|_| EmptyView)
        })
        .on_click(move |event, window, cx| {
            if event.click_count() == 2 {
                let even = vec![1. / count as f32; count];
                on_intent(Intent::ResizeSplit(tab, even), window, cx);
            }
        })
        .into_any_element()
}

/// Making and leaving splits.
impl Shell {
    /// Shows the active tab beside a new tab, on its right, and opens the
    /// command bar in the new one: where the user says what goes there. A
    /// tab of a split is split no further.
    pub(super) fn split_with_new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.session.active() else {
            return self.settle(window, cx);
        };
        let (active, pinned) = (active.id(), active.is_pinned());
        if self.session.split_of(active).is_some() {
            self.tell(active, "Already in a split view", cx);
            return self.settle(window, cx);
        }
        let tab = self
            .session
            .open(BuiltIn::NewTab.url(), Placement::OpenedBy(active), false);
        // A split is of pinned tabs or of others.
        if pinned {
            self.session.pin(tab);
        }
        self.session.split(active, tab);
        self.session.activate(tab);
        self.open_bar(Listing::Places, window, cx)
    }

    /// Shows `tab` beside the active tab, on its right, and moves the keys
    /// to it. On the active tab itself, a new tab is shown beside it.
    pub(super) fn split_with(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        match self.session.active_id() {
            Some(active) if active == tab => self.split_with_new_tab(window, cx),
            Some(active) => {
                if self.session.split(active, tab) {
                    self.session.activate(tab);
                }
                self.settle(window, cx);
            }
            None => self.settle(window, cx),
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

    /// The tabs in the page area from the left, with the share of its width
    /// each takes.
    pub(super) fn shown_with_shares(&self) -> Vec<(TabId, f32)> {
        let shown = self.session.shown_tabs();
        match shown.first().and_then(|tab| self.session.split_of(*tab)) {
            Some(split) => split.tabs().zip(split.shares()).collect(),
            None => shown.into_iter().map(|tab| (tab, 1.)).collect(),
        }
    }
}
