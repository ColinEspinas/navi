//! A name the user gives a tab, in place of what its page is called, as
//! Arc and Zen let a tab be renamed.
//!
//! It is written where the tab's title is, in its row of the sidebar, as a
//! folder's name is: the row becomes the field, the name all selected.
//! Where the tab has no row to write in (a favorite, a tab of the strip, a
//! sidebar folded to a rail or hidden), the field is in a small card
//! instead: fndn's popover, by where the user asked, or under the top of
//! the window for the command. Enter keeps the name, Escape leaves it as it
//! was; a press elsewhere keeps it in the row, as in a folder's, and backs
//! out of the card, as a popover does. A name of nothing gives the tab its
//! page's title back.

use crate::shell::{Intent, IntentHandler};
use browser_core::TabId;
use fndn::{Button, ButtonSize, ButtonVariant, InputGroup, Popover, Shape, TextField, tokens};
use gpui::{
    App, Bounds, ClickEvent, Entity, InteractiveElement as _, IntoElement, KeyDownEvent,
    ParentElement as _, Pixels, Point, RenderOnce, Styled as _, Window, div, point, px, size,
};

/// The width of the card: a name of a few words, and the action under it.
const WIDTH: f32 = 260.;

/// What the user asks about the name of a tab.
#[derive(Clone, Debug, PartialEq)]
pub enum TabNameAsk {
    /// Have the user name this tab: in its row, or in the card by this
    /// place of the window when it has none.
    Rename(TabId, Option<Point<Pixels>>),
    /// Give the tab the name its field says, or leave it as it was.
    Named(bool),
}

/// What a key in the field asks: Enter keeps the name, Escape leaves it.
/// Any other key is the field's.
pub fn keyed(event: &KeyDownEvent) -> Option<TabNameAsk> {
    match event.keystroke.key.as_str() {
        "enter" => Some(TabNameAsk::Named(true)),
        "escape" => Some(TabNameAsk::Named(false)),
        _ => None,
    }
}

/// The card a tab is named in when it has no row to be named in.
#[derive(IntoElement)]
pub struct NameCard {
    open: bool,
    /// Where it was asked for, which it stands by. None: under the top of
    /// the window, in its middle.
    at: Option<Point<Pixels>>,
    field: Entity<TextField>,
    on_intent: IntentHandler,
}

impl NameCard {
    pub fn new(
        open: bool,
        at: Option<Point<Pixels>>,
        field: Entity<TextField>,
        on_intent: IntentHandler,
    ) -> Self {
        Self {
            open,
            at,
            field,
            on_intent,
        }
    }
}

impl RenderOnce for NameCard {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let viewport = window.viewport_size();
        let at = self
            .at
            .unwrap_or_else(|| point((viewport.width - px(WIDTH)) / 2., px(tokens::SPACE_4 * 3.)));
        let bounds = Bounds::new(at, size(px(0.), px(0.)));
        let above = at.y > viewport.height / 2.;
        let (keys, save, dismiss) = (
            self.on_intent.clone(),
            self.on_intent.clone(),
            self.on_intent,
        );
        let action = Button::new("tab-name-save")
            .label("Save")
            .variant(ButtonVariant::Primary)
            .size(ButtonSize::Xs)
            .shape(Shape::Rounded)
            .on_click(move |_: &ClickEvent, window, cx| {
                save(Intent::TabName(TabNameAsk::Named(true)), window, cx)
            });
        let body = div()
            .id("tab-name-card")
            .flex()
            .flex_col()
            .gap(px(tokens::SPACE_3))
            .on_key_down(move |event, window, cx| {
                if let Some(asked) = keyed(event) {
                    cx.stop_propagation();
                    keys(Intent::TabName(asked), window, cx);
                }
            })
            .child(InputGroup::new("tab-name-field", self.field))
            .child(div().flex().justify_end().child(action));
        let mut popover = Popover::new("tab-name-popover", self.open)
            .attach(bounds)
            .width(px(WIDTH))
            .title("Rename tab")
            .on_dismiss(move |window, cx| {
                dismiss(Intent::TabName(TabNameAsk::Named(false)), window, cx)
            })
            .child(body);
        if above {
            popover = popover.above();
        }
        div().child(popover)
    }
}
