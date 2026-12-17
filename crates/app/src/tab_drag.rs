//! Dragging a tab to another position among the tabs.
//!
//! The sidebar and the tab strip both list the tabs along one axis, each tab
//! as long as the others, and both get the same behaviour from here. A tab
//! that is pressed and pulled is carried under the pointer, drawn by its list
//! as it looks there. Its place among the others stays, empty, and goes where
//! the tab would land, while the others travel to make that room. Let go, the
//! tab is there. Let go to the side of the list, it is where it was. A press
//! that pulled the tab nowhere is still a click on it.
//!
//! A list asks for its [`TabDrag`] each time it is drawn and learns from it
//! all it has to draw. Nothing is changed here: what the user let go is
//! reported as an [`Intent`].
//!
//! The drag itself is GPUI's. It tells a press from a pull, draws what is
//! carried at the pointer, and ends when the button is let go, wherever that
//! is. While it lasts it shows no tooltip, and nothing is under the pointer.

use crate::shell::{Intent, IntentHandler};
use browser_core::TabId;
use fndn::motion::{self, Timing};
use gpui::{
    AnyElement, App, AppContext as _, Axis, Context, Div, ElementId, Entity, InteractiveElement,
    IntoElement, MouseButton, Pixels, Point, Render, ScrollHandle, Stateful,
    StatefulInteractiveElement as _, Styled as _, Window, div, px,
};
use std::rc::Rc;

/// How far to the side of its list a tab can be carried and still land in it:
/// a hand does not keep to a line.
const REACH: f32 = 24.;

/// Where the tabs of a list are.
pub struct Slots {
    /// The way the tabs run.
    pub axis: Axis,
    /// What scrolls the tabs: where it is in the window, and how far it is
    /// scrolled.
    pub scroll: ScrollHandle,
    /// How far from the start of what is scrolled the first tab starts.
    pub first: f32,
    /// From the start of one tab to the start of the next.
    pub pitch: f32,
}

impl Slots {
    /// The position among `count` tabs at which a tab would land that is
    /// carried with its corner at `corner` by a pointer at `pointer`. None
    /// when the pointer is too far to the side of the list.
    fn landing(
        &self,
        corner: Point<Pixels>,
        pointer: Point<Pixels>,
        count: usize,
    ) -> Option<usize> {
        let list = self.scroll.bounds();
        let scrolled = self.scroll.offset();
        let (along, aside, breadth) = match self.axis {
            Axis::Vertical => (
                corner.y - list.top() - scrolled.y,
                pointer.x - list.left(),
                list.size.width,
            ),
            Axis::Horizontal => (
                corner.x - list.left() - scrolled.x,
                pointer.y - list.top(),
                list.size.height,
            ),
        };
        within_reach(f32::from(aside), f32::from(breadth)).then(|| {
            let middle = f32::from(along) - self.first + self.pitch / 2.;
            position_at(middle, self.pitch, count)
        })
    }
}

/// Whether a pointer `aside` from the near side of a list `breadth` wide is
/// over the list or within reach of it.
fn within_reach(aside: f32, breadth: f32) -> bool {
    (-REACH..=breadth + REACH).contains(&aside)
}

/// The position, among `count` tabs `pitch` apart, of the one whose middle
/// is `middle` from the start of the first: that of the tab its middle is
/// over. Before the first tab it is the first position, past the last the
/// last.
fn position_at(middle: f32, pitch: f32, count: usize) -> usize {
    if pitch <= 0. {
        return 0;
    }
    // The cast keeps to the positions there are: none is before the first.
    ((middle / pitch).floor() as usize).min(count.saturating_sub(1))
}

/// Moves the tab at position `from` to position `to` among `items`.
/// Positions count the items that are tabs: one that is none, a tab on its
/// way out for instance, keeps its neighbours.
fn rearrange<T>(items: &mut Vec<T>, is_tab: impl Fn(&T) -> bool, from: usize, to: usize) {
    let tabs: Vec<usize> = (0..items.len())
        .filter(|index| is_tab(&items[*index]))
        .collect();
    if let (Some(from), Some(to)) = (tabs.get(from), tabs.get(to)) {
        // The tab takes the place of the one that was there, which comes
        // after it when the tab moved earlier and before it otherwise.
        let item = items.remove(*from);
        items.insert(*to, item);
    }
}

/// The tab a drag carries: what GPUI's drag holds.
struct DraggedTab(TabId);

/// Draws a tab as it is carried: its list knows how it looks there.
type Draw = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// The tab under the pointer while it is carried, as its list draws it.
struct CarriedTab {
    draw: Draw,
}

impl Render for CarriedTab {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        (self.draw)(window, cx)
    }
}

/// What a list keeps of a drag from one frame to the next.
#[derive(Default)]
struct Kept {
    held: Option<Held>,
}

/// A tab the pointer holds.
struct Held {
    tab: TabId,
    /// Where on the tab the pointer took it, from the tab's corner.
    grip: Point<Pixels>,
    /// It was carried away from its place, even if it is back there: letting
    /// it go is no longer a click.
    strayed: bool,
}

/// The tab a drag carries, as its list is to draw it this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Carried {
    tab: TabId,
    /// Its position among the tabs, and the one it would land at.
    from: usize,
    to: usize,
    strayed: bool,
}

impl Carried {
    /// What letting the tab go asks for.
    fn release(self) -> Option<Intent> {
        if self.to != self.from {
            Some(Intent::MoveTab(self.tab, self.to))
        } else if self.strayed {
            None
        } else {
            // A hand that shook on the press pulled the tab nowhere: it
            // clicked.
            Some(Intent::Activate(self.tab))
        }
    }
}

/// The drag of one list of tabs, as it stands on this frame.
pub struct TabDrag {
    kept: Entity<Kept>,
    carried: Option<Carried>,
    /// The tabs travel to their places: a drag moves them about, or has
    /// just ended and they go back.
    travelling: bool,
}

impl TabDrag {
    /// The drag of the list named `key`, which lists `tabs` in this order
    /// and has them at `slots`.
    pub fn of(
        key: impl Into<ElementId>,
        tabs: &[TabId],
        slots: &Slots,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let kept = window.use_keyed_state(key, cx, |_, _| Kept::default());
        let dragging = cx.has_active_drag();
        let pointer = window.mouse_position();
        let (carried, travelling) = kept.update(cx, |kept, _| {
            let travelling = kept.held.is_some();
            // GPUI ended the drag: the tab was let go away from the list.
            if !dragging {
                kept.held = None;
            }
            let carried = kept.held.as_mut().and_then(|held| {
                // A tab that closed while it was carried lands nowhere.
                let from = tabs.iter().position(|tab| *tab == held.tab)?;
                let to = slots.landing(pointer - held.grip, pointer, tabs.len());
                held.strayed |= to != Some(from);
                Some(Carried {
                    tab: held.tab,
                    from,
                    to: to.unwrap_or(from),
                    strayed: held.strayed,
                })
            });
            (carried, travelling)
        });
        Self {
            kept,
            carried,
            travelling,
        }
    }

    /// Whether a tab of the list is carried.
    pub fn is_on(&self) -> bool {
        self.carried.is_some()
    }

    /// Whether `tab` is the one carried: it is under the pointer, and its
    /// place in the list is drawn empty.
    pub fn carries(&self, tab: TabId) -> bool {
        self.carried.is_some_and(|carried| carried.tab == tab)
    }

    /// Puts the carried tab where it would land among `items`, which are in
    /// the order of the tabs. `id` names the tab of an item, and gives none
    /// for an item that is no tab of the list any more: one on its way out.
    pub fn arrange<T>(&self, items: &mut Vec<T>, id: impl Fn(&T) -> Option<TabId>) {
        if let Some(carried) = self.carried {
            rearrange(items, |item| id(item).is_some(), carried.from, carried.to);
        }
    }

    /// How far from its place a tab is to be drawn, when its place is `place`
    /// along the list. A tab travels to its place while a drag moves the
    /// tabs about. The rest of the time it is there at once: moved from the
    /// keyboard, or following the tabs that come and go before it.
    pub fn offset(
        &self,
        key: impl Into<ElementId>,
        place: f32,
        window: &mut Window,
        cx: &mut App,
    ) -> f32 {
        let timing = if self.travelling {
            Timing::MOVE
        } else {
            Timing::NONE
        };
        motion::follow(key, place, timing, window, cx) - place
    }

    /// What `tab` is dragged by, to lay over it as its last child: all of
    /// the tab but `spared` at its end, where a press is its close button's.
    /// `draw` draws the tab as it is carried under the pointer.
    pub fn grip(
        &self,
        key: impl Into<ElementId>,
        tab: TabId,
        spared: f32,
        draw: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Stateful<Div> {
        let kept = self.kept.clone();
        let draw: Draw = Rc::new(draw);
        div()
            .id(key)
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .right(px(spared))
            // The pointer keeps this shape while it carries the tab.
            .cursor_pointer()
            // GPUI calls this once, when the press becomes a pull.
            .on_drag(DraggedTab(tab), move |dragged, grip, _, cx| {
                let held = Held {
                    tab: dragged.0,
                    grip,
                    strayed: false,
                };
                kept.update(cx, |kept, cx| {
                    kept.held = Some(held);
                    cx.notify();
                });
                let draw = draw.clone();
                cx.new(|_| CarriedTab { draw })
            })
    }

    /// Has `list`, which holds the tabs, take the tab that is let go over it
    /// or within reach of it, and report what that asks for.
    pub fn landing_on<E: InteractiveElement>(&self, list: E, on_intent: IntentHandler) -> E {
        let kept = self.kept.clone();
        let carried = self.carried;
        let let_go = Rc::new(move |window: &mut Window, cx: &mut App| {
            // A button let go with no tab of this list carried is not ours.
            let Some(held) = kept.update(cx, |kept, _| kept.held.take()) else {
                return;
            };
            let asked = match carried.filter(|carried| carried.tab == held.tab) {
                Some(carried) => carried.release(),
                // Let go before a frame was drawn with the tab carried: the
                // press hardly moved.
                None => Some(Intent::Activate(held.tab)),
            };
            if let Some(intent) = asked {
                on_intent(intent, window, cx);
            }
        });
        // Over the list GPUI reports a drop. Beside it the drag ends with
        // the button let go, which is all GPUI tells of it.
        list.on_drop::<DraggedTab>({
            let let_go = let_go.clone();
            move |_, window, cx| let_go(window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, move |_, window, cx| let_go(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_lands_at_the_position_its_middle_is_over() {
        // Five rows of 32 a pixel apart.
        assert_eq!(position_at(16., 33., 5), 0);
        assert_eq!(position_at(32.9, 33., 5), 0);
        assert_eq!(position_at(33., 33., 5), 1);
        assert_eq!(position_at(100., 33., 5), 3);
        assert_eq!(position_at(164., 33., 5), 4);
    }

    #[test]
    fn a_tab_carried_past_an_end_of_the_tabs_lands_at_that_end() {
        assert_eq!(position_at(-40., 33., 5), 0);
        assert_eq!(position_at(165., 33., 5), 4);
        assert_eq!(position_at(4000., 33., 5), 4);
        // A tab alone has one position to be at.
        assert_eq!(position_at(90., 33., 1), 0);
        // Tabs with no room at all are all at the start.
        assert_eq!(position_at(90., 0., 5), 0);
    }

    #[test]
    fn a_tab_lands_in_its_list_from_within_reach_of_it() {
        // A strip 26 high: the pointer over it, and a little off it.
        assert!(within_reach(0., 26.));
        assert!(within_reach(13., 26.));
        assert!(within_reach(-REACH, 26.));
        assert!(within_reach(26. + REACH, 26.));
        assert!(!within_reach(-REACH - 1., 26.));
        assert!(!within_reach(27. + REACH, 26.));
    }

    fn rearranged(items: &[i32], from: usize, to: usize) -> Vec<i32> {
        let mut items = items.to_vec();
        // The negative ones are tabs on their way out.
        rearrange(&mut items, |item| *item >= 0, from, to);
        items
    }

    #[test]
    fn a_carried_tab_takes_the_position_it_would_land_at() {
        assert_eq!(rearranged(&[0, 1, 2, 3], 0, 2), [1, 2, 0, 3]);
        assert_eq!(rearranged(&[0, 1, 2, 3], 3, 0), [3, 0, 1, 2]);
        assert_eq!(rearranged(&[0, 1, 2, 3], 1, 1), [0, 1, 2, 3]);
        assert_eq!(rearranged(&[0, 1, 2, 3], 1, 3), [0, 2, 3, 1]);
        // A position there is no tab at changes nothing.
        assert_eq!(rearranged(&[0, 1, 2, 3], 1, 4), [0, 1, 2, 3]);
    }

    #[test]
    fn positions_do_not_count_the_tabs_on_their_way_out() {
        // The third tab goes first, the last goes second.
        assert_eq!(rearranged(&[0, -1, 1, 2], 2, 0), [2, 0, -1, 1]);
        assert_eq!(rearranged(&[0, -1, 1, 2], 2, 1), [0, -1, 2, 1]);
        // The first goes last, past the one that leaves.
        assert_eq!(rearranged(&[0, -1, 1, 2], 0, 2), [-1, 1, 2, 0]);
    }

    fn carried(from: usize, to: usize, strayed: bool) -> Carried {
        Carried {
            tab: TabId::from_u64(7),
            from,
            to,
            strayed,
        }
    }

    #[test]
    fn a_tab_let_go_at_another_position_is_moved_there() {
        let tab = TabId::from_u64(7);
        assert_eq!(carried(1, 3, true).release(), Some(Intent::MoveTab(tab, 3)));
        assert_eq!(carried(2, 0, true).release(), Some(Intent::MoveTab(tab, 0)));
    }

    #[test]
    fn a_press_that_pulled_the_tab_nowhere_is_a_click_on_it() {
        let tab = TabId::from_u64(7);
        assert_eq!(carried(2, 2, false).release(), Some(Intent::Activate(tab)));
    }

    #[test]
    fn a_tab_brought_back_to_its_place_stays_as_it_was() {
        assert_eq!(carried(2, 2, true).release(), None);
    }
}
